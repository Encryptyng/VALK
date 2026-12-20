//! Minecraft 1.8.9 binary NBT (Named Binary Tag) reader and writer.
//!
//! Matches vanilla `net.minecraft.nbt.*` and `CompressedStreamTools` / `PacketBuffer`:
//! - Big-endian numeric encodings
//! - All 12 1.8.9 tag types (`End=0` through `IntArray=11`)
//! - Java Modified UTF-8 (`DataInput.readUTF` / `DataOutput.writeUTF`) for tag names and `TAG_String`
//! - Nesting depth limit of 512 (`NBTTagCompound.read` / `NBTTagList.read`)
//! - 2 MiB size tracker for network NBT (`PacketBuffer.readNBTTagCompoundFromBuffer`)

use std::collections::BTreeMap;
use std::io::{self, Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use thiserror::Error;

/// Maximum compound/list nesting depth allowed by vanilla 1.8.9 (`> 512` fails).
pub const MAX_NBT_DEPTH: usize = 512;

/// Maximum decompressed NBT byte budget allowed by `PacketBuffer.readNBTTagCompoundFromBuffer` (2 MiB).
pub const MAX_NETWORK_NBT_BYTES: usize = 2_097_152;

/// Errors produced while reading or writing Minecraft 1.8.9 binary NBT.
#[derive(Debug, Error)]
pub enum NbtError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("unknown NBT tag type id: {0}")]
    InvalidTagType(u8),
    #[error("root NBT tag must be a compound (10), got tag type {0}")]
    InvalidRootTag(u8),
    #[error("NBT nesting depth exceeded maximum of {MAX_NBT_DEPTH}")]
    MaxDepthExceeded,
    #[error("NBT payload exceeded size limit of {limit} bytes (tracked {read} bytes)")]
    SizeLimitExceeded { read: usize, limit: usize },
    #[error("negative length in NBT collection: {0}")]
    NegativeLength(i32),
    #[error("non-empty TAG_List cannot have element type TAG_End (0)")]
    MissingListElementType,
    #[error("TAG_List elements must all share the same tag type (expected {expected:?}, got {actual:?})")]
    ListElementTypeMismatch {
        expected: TagType,
        actual: TagType,
    },
    #[error("TAG_End cannot be stored as a value inside a compound or list")]
    UnexpectedEndTag,
    #[error("invalid Java Modified UTF-8 string")]
    InvalidUtf8,
    #[error("NBT string exceeds 65535 encoded bytes ({0} bytes)")]
    StringTooLong(usize),
    #[error("NBT collection length exceeds i32::MAX ({0})")]
    CollectionTooLong(usize),
}

/// All 12 Minecraft 1.8.9 NBT tag type IDs (`NBTBase.java`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagType {
    End = 0,
    Byte = 1,
    Short = 2,
    Int = 3,
    Long = 4,
    Float = 5,
    Double = 6,
    ByteArray = 7,
    String = 8,
    List = 9,
    Compound = 10,
    IntArray = 11,
}

impl TagType {
    /// Convert a raw NBT tag type byte into a [`TagType`].
    pub fn from_u8(id: u8) -> Result<Self, NbtError> {
        match id {
            0 => Ok(Self::End),
            1 => Ok(Self::Byte),
            2 => Ok(Self::Short),
            3 => Ok(Self::Int),
            4 => Ok(Self::Long),
            5 => Ok(Self::Float),
            6 => Ok(Self::Double),
            7 => Ok(Self::ByteArray),
            8 => Ok(Self::String),
            9 => Ok(Self::List),
            10 => Ok(Self::Compound),
            11 => Ok(Self::IntArray),
            other => Err(NbtError::InvalidTagType(other)),
        }
    }

    /// Return the numeric wire ID (`0..=11`) for this tag type.
    #[inline]
    pub const fn id(self) -> u8 {
        self as u8
    }
}

/// A Minecraft 1.8.9 NBT value covering all 12 tag types.
#[derive(Debug, Clone, PartialEq)]
pub enum NbtTag {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(Vec<NbtTag>),
    Compound(NbtCompound),
    IntArray(Vec<i32>),
}

impl NbtTag {
    /// Return the [`TagType`] discriminant of this tag.
    pub fn tag_type(&self) -> TagType {
        match self {
            Self::End => TagType::End,
            Self::Byte(_) => TagType::Byte,
            Self::Short(_) => TagType::Short,
            Self::Int(_) => TagType::Int,
            Self::Long(_) => TagType::Long,
            Self::Float(_) => TagType::Float,
            Self::Double(_) => TagType::Double,
            Self::ByteArray(_) => TagType::ByteArray,
            Self::String(_) => TagType::String,
            Self::List(_) => TagType::List,
            Self::Compound(_) => TagType::Compound,
            Self::IntArray(_) => TagType::IntArray,
        }
    }

    /// Return the wire tag type ID (`0..=11`).
    #[inline]
    pub fn id(&self) -> u8 {
        self.tag_type().id()
    }

    /// Interpret any numeric primitive tag (`Byte`, `Short`, `Int`, `Long`, `Float`, `Double`)
    /// as an `i16`, matching `NBTBase.NBTPrimitive.getShort()` in vanilla 1.8.9
    /// (`NBTTagFloat.java:70`, `NBTTagDouble.java:72`: `(short)(MathHelper.floor_*(data) & 65535)`).
    pub fn as_i16_lossy(&self) -> Option<i16> {
        match *self {
            Self::Byte(v) => Some(v as i16),
            Self::Short(v) => Some(v),
            Self::Int(v) => Some(v as i16),
            Self::Long(v) => Some(v as i16),
            Self::Float(v) => Some((v.floor() as i32) as i16),
            Self::Double(v) => Some((v.floor() as i32) as i16),
            _ => None,
        }
    }

    /// Interpret any numeric primitive tag as an `i32`, matching `NBTBase.NBTPrimitive.getInt()`.
    pub fn as_i32_lossy(&self) -> Option<i32> {
        match *self {
            Self::Byte(v) => Some(v as i32),
            Self::Short(v) => Some(v as i32),
            Self::Int(v) => Some(v),
            Self::Long(v) => Some(v as i32),
            Self::Float(v) => Some(v.floor() as i32),
            Self::Double(v) => Some(v.floor() as i32),
            _ => None,
        }
    }

    /// Interpret any numeric primitive tag as an `i64`, matching `NBTBase.NBTPrimitive.getLong()`
    /// in vanilla 1.8.9 (`NBTTagDouble.java:61`: `(long)Math.floor(data)` vs
    /// `NBTTagFloat.java:62`: `(long)data` truncation toward zero).
    pub fn as_i64_lossy(&self) -> Option<i64> {
        match *self {
            Self::Byte(v) => Some(i64::from(v)),
            Self::Short(v) => Some(i64::from(v)),
            Self::Int(v) => Some(i64::from(v)),
            Self::Long(v) => Some(v),
            Self::Float(v) => Some(v as i64),
            Self::Double(v) => Some(v.floor() as i64),
            _ => None,
        }
    }
}

/// An ordered key-value map of named NBT tags (`NBTTagCompound`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NbtCompound {
    entries: BTreeMap<String, NbtTag>,
}

impl NbtCompound {
    /// Create an empty `NbtCompound`.
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Return `true` if this compound has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Return the number of entries in this compound.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Return `true` if `key` is present.
    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// Insert a named tag, returning any previous tag under the same key.
    pub fn insert(&mut self, key: impl Into<String>, tag: NbtTag) -> Option<NbtTag> {
        self.entries.insert(key.into(), tag)
    }

    /// Remove and return the tag under `key`, if present.
    pub fn remove(&mut self, key: &str) -> Option<NbtTag> {
        self.entries.remove(key)
    }

    /// Look up a tag by key.
    pub fn get(&self, key: &str) -> Option<&NbtTag> {
        self.entries.get(key)
    }

    /// Mutably look up a tag by key.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut NbtTag> {
        self.entries.get_mut(key)
    }

    /// Iterate over `(key, tag)` pairs in deterministic sorted key order.
    pub fn iter(&self) -> std::collections::btree_map::Iter<'_, String, NbtTag> {
        self.entries.iter()
    }

    /// Borrow the underlying map.
    pub fn entries(&self) -> &BTreeMap<String, NbtTag> {
        &self.entries
    }

    /// Mutably borrow the underlying map.
    pub fn entries_mut(&mut self) -> &mut BTreeMap<String, NbtTag> {
        &mut self.entries
    }

    // --- Typed getters ---

    pub fn get_byte(&self, key: &str) -> Option<i8> {
        match self.entries.get(key) {
            Some(NbtTag::Byte(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get_byte(key).map(|v| v != 0)
    }

    pub fn get_short(&self, key: &str) -> Option<i16> {
        match self.entries.get(key) {
            Some(NbtTag::Short(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_int(&self, key: &str) -> Option<i32> {
        match self.entries.get(key) {
            Some(NbtTag::Int(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_long(&self, key: &str) -> Option<i64> {
        match self.entries.get(key) {
            Some(NbtTag::Long(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_float(&self, key: &str) -> Option<f32> {
        match self.entries.get(key) {
            Some(NbtTag::Float(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_double(&self, key: &str) -> Option<f64> {
        match self.entries.get(key) {
            Some(NbtTag::Double(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_byte_array(&self, key: &str) -> Option<&[i8]> {
        match self.entries.get(key) {
            Some(NbtTag::ByteArray(v)) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn get_int_array(&self, key: &str) -> Option<&[i32]> {
        match self.entries.get(key) {
            Some(NbtTag::IntArray(v)) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn get_string(&self, key: &str) -> Option<&str> {
        match self.entries.get(key) {
            Some(NbtTag::String(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn get_list(&self, key: &str) -> Option<&[NbtTag]> {
        match self.entries.get(key) {
            Some(NbtTag::List(items)) => Some(items.as_slice()),
            _ => None,
        }
    }

    pub fn get_compound(&self, key: &str) -> Option<&NbtCompound> {
        match self.entries.get(key) {
            Some(NbtTag::Compound(c)) => Some(c),
            _ => None,
        }
    }

    // --- Typed setters ---

    pub fn set_byte(&mut self, key: impl Into<String>, value: i8) {
        self.insert(key, NbtTag::Byte(value));
    }

    pub fn set_bool(&mut self, key: impl Into<String>, value: bool) {
        self.insert(key, NbtTag::Byte(i8::from(value)));
    }

    pub fn set_short(&mut self, key: impl Into<String>, value: i16) {
        self.insert(key, NbtTag::Short(value));
    }

    pub fn set_int(&mut self, key: impl Into<String>, value: i32) {
        self.insert(key, NbtTag::Int(value));
    }

    pub fn set_long(&mut self, key: impl Into<String>, value: i64) {
        self.insert(key, NbtTag::Long(value));
    }

    pub fn set_float(&mut self, key: impl Into<String>, value: f32) {
        self.insert(key, NbtTag::Float(value));
    }

    pub fn set_double(&mut self, key: impl Into<String>, value: f64) {
        self.insert(key, NbtTag::Double(value));
    }

    pub fn set_byte_array(&mut self, key: impl Into<String>, value: Vec<i8>) {
        self.insert(key, NbtTag::ByteArray(value));
    }

    pub fn set_int_array(&mut self, key: impl Into<String>, value: Vec<i32>) {
        self.insert(key, NbtTag::IntArray(value));
    }

    pub fn set_string(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.insert(key, NbtTag::String(value.into()));
    }

    pub fn set_list(&mut self, key: impl Into<String>, value: Vec<NbtTag>) {
        self.insert(key, NbtTag::List(value));
    }

    pub fn set_compound(&mut self, key: impl Into<String>, value: NbtCompound) {
        self.insert(key, NbtTag::Compound(value));
    }
}

/// Tracks decompressed/decoded byte budget (mirrors `NBTSizeTracker`).
#[derive(Debug, Clone, Copy)]
struct SizeTracker {
    read: usize,
    limit: Option<usize>,
}

impl SizeTracker {
    fn unlimited() -> Self {
        Self {
            read: 0,
            limit: None,
        }
    }

    fn with_limit(limit: usize) -> Self {
        Self {
            read: 0,
            limit: Some(limit),
        }
    }

    /// Account `bits` bits (matching vanilla `NBTSizeTracker.read(bits)` which adds `bits / 8`).
    fn account_bits(&mut self, bits: usize) -> Result<(), NbtError> {
        let bytes = bits / 8;
        self.read = self.read.saturating_add(bytes);
        if let Some(limit) = self.limit
            && self.read > limit
        {
            return Err(NbtError::SizeLimitExceeded {
                read: self.read,
                limit,
            });
        }
        Ok(())
    }
}

// --- Public Root & GZip APIs ---

/// Read a named root `TAG_Compound` (`0x0A`, root name, compound body).
///
/// Mirrors `CompressedStreamTools.read(DataInputStream)`.
pub fn read_named_root_nbt<R: Read>(reader: &mut R) -> Result<(String, NbtCompound), NbtError> {
    let mut tracker = SizeTracker::unlimited();
    read_named_root_with_tracker(reader, &mut tracker)
}

/// Read a root `TAG_Compound`, discarding its root name (which is `""` on the wire).
///
/// Mirrors `CompressedStreamTools.read(DataInputStream)`.
pub fn read_root_nbt<R: Read>(reader: &mut R) -> Result<NbtCompound, NbtError> {
    let (_, compound) = read_named_root_nbt(reader)?;
    Ok(compound)
}

/// Read an optional network root `TAG_Compound` as used in `PacketBuffer.readNBTTagCompoundFromBuffer`.
///
/// - Leading `0x00` (`TAG_End`) returns `Ok(None)`.
/// - Leading `0x0A` (`TAG_Compound`) reads the root name and compound with the vanilla 2 MiB budget.
/// - Any other leading tag ID returns `Err(NbtError::InvalidRootTag(_))`.
pub fn read_optional_nbt<R: Read>(reader: &mut R) -> Result<Option<NbtCompound>, NbtError> {
    let tag_id = read_u8(reader)?;
    if tag_id == TagType::End.id() {
        return Ok(None);
    }
    if tag_id != TagType::Compound.id() {
        return Err(NbtError::InvalidRootTag(tag_id));
    }
    let mut tracker = SizeTracker::with_limit(MAX_NETWORK_NBT_BYTES);
    let _root_name = read_mutf8(reader)?;
    let compound = read_compound_payload(reader, 0, &mut tracker)?;
    Ok(Some(compound))
}

/// Write a root `TAG_Compound` with an explicit root name (`0x0A`, root name, compound body).
pub fn write_named_root_nbt<W: Write>(
    writer: &mut W,
    name: &str,
    compound: &NbtCompound,
) -> Result<(), NbtError> {
    write_u8(writer, TagType::Compound.id())?;
    write_mutf8(writer, name)?;
    write_compound_payload(writer, compound)
}

/// Write a root `TAG_Compound` with an empty root name `""` (`0x0A 0x00 0x00 ... 0x00`).
///
/// Mirrors `CompressedStreamTools.write(NBTTagCompound, DataOutput)`.
pub fn write_root_nbt<W: Write>(writer: &mut W, compound: &NbtCompound) -> Result<(), NbtError> {
    write_named_root_nbt(writer, "", compound)
}

/// Write an optional network `TAG_Compound` (`PacketBuffer.writeNBTTagCompoundToBuffer`).
///
/// Writes a single `0x00` byte for `None`, or a full unnamed root compound for `Some`.
pub fn write_optional_nbt<W: Write>(
    writer: &mut W,
    compound: Option<&NbtCompound>,
) -> Result<(), NbtError> {
    match compound {
        None => write_u8(writer, TagType::End.id()),
        Some(c) => write_root_nbt(writer, c),
    }
}

/// Read a GZip-compressed root `TAG_Compound` (`CompressedStreamTools.readCompressed`).
pub fn read_gzip_nbt<R: Read>(reader: R) -> Result<NbtCompound, NbtError> {
    let mut decoder = GzDecoder::new(reader);
    read_root_nbt(&mut decoder)
}

/// Write a GZip-compressed root `TAG_Compound` (`CompressedStreamTools.writeCompressed`).
pub fn write_gzip_nbt<W: Write>(writer: W, compound: &NbtCompound) -> Result<(), NbtError> {
    let mut encoder = GzEncoder::new(writer, Compression::default());
    write_root_nbt(&mut encoder, compound)?;
    encoder.finish()?;
    Ok(())
}

// --- Internal Reader ---

fn read_named_root_with_tracker<R: Read>(
    reader: &mut R,
    tracker: &mut SizeTracker,
) -> Result<(String, NbtCompound), NbtError> {
    let tag_id = read_u8(reader)?;
    if tag_id != TagType::Compound.id() {
        return Err(NbtError::InvalidRootTag(tag_id));
    }
    let root_name = read_mutf8(reader)?;
    let compound = read_compound_payload(reader, 0, tracker)?;
    Ok((root_name, compound))
}

enum ReadFrame {
    Compound {
        entries: NbtCompound,
        pending_key: Option<String>,
    },
    List {
        elem_type: TagType,
        remaining: usize,
        items: Vec<NbtTag>,
    },
}

fn read_compound_payload<R: Read>(
    reader: &mut R,
    initial_depth: usize,
    tracker: &mut SizeTracker,
) -> Result<NbtCompound, NbtError> {
    tracker.account_bits(384)?;
    if initial_depth > MAX_NBT_DEPTH {
        return Err(NbtError::MaxDepthExceeded);
    }

    let mut stack = vec![ReadFrame::Compound {
        entries: NbtCompound::new(),
        pending_key: None,
    }];

    loop {
        let current_depth = initial_depth + stack.len();
        enum Step {
            Push(ReadFrame),
            PopValue(NbtTag),
            Continue,
        }

        let step = match stack.last_mut().expect("stack non-empty") {
            ReadFrame::Compound {
                entries,
                pending_key,
            } => {
                let tag_type = TagType::from_u8(read_u8(reader)?)?;
                if tag_type == TagType::End {
                    let completed = std::mem::take(entries);
                    Step::PopValue(NbtTag::Compound(completed))
                } else {
                    let key = read_mutf8(reader)?;
                    let key_utf16_len = key.encode_utf16().count();
                    tracker.account_bits(
                        224usize.saturating_add(16usize.saturating_mul(key_utf16_len)),
                    )?;
                    match tag_type {
                        TagType::Compound => {
                            tracker.account_bits(384)?;
                            if current_depth > MAX_NBT_DEPTH {
                                return Err(NbtError::MaxDepthExceeded);
                            }
                            *pending_key = Some(key);
                            Step::Push(ReadFrame::Compound {
                                entries: NbtCompound::new(),
                                pending_key: None,
                            })
                        }
                        TagType::List => {
                            let list_frame = start_list_frame(reader, current_depth, tracker)?;
                            match list_frame {
                                Some(frame) => {
                                    *pending_key = Some(key);
                                    Step::Push(frame)
                                }
                                None => {
                                    if entries.insert(key, NbtTag::List(Vec::new())).is_some() {
                                        tracker.account_bits(288)?;
                                    }
                                    Step::Continue
                                }
                            }
                        }
                        scalar => {
                            let val = read_scalar_payload(reader, scalar, tracker)?;
                            if entries.insert(key, val).is_some() {
                                tracker.account_bits(288)?;
                            }
                            Step::Continue
                        }
                    }
                }
            }
            ReadFrame::List {
                elem_type,
                remaining,
                items,
            } => {
                if *remaining == 0 {
                    let completed = std::mem::take(items);
                    Step::PopValue(NbtTag::List(completed))
                } else {
                    *remaining -= 1;
                    match *elem_type {
                        TagType::Compound => {
                            tracker.account_bits(384)?;
                            if current_depth > MAX_NBT_DEPTH {
                                return Err(NbtError::MaxDepthExceeded);
                            }
                            Step::Push(ReadFrame::Compound {
                                entries: NbtCompound::new(),
                                pending_key: None,
                            })
                        }
                        TagType::List => {
                            let list_frame = start_list_frame(reader, current_depth, tracker)?;
                            match list_frame {
                                Some(frame) => Step::Push(frame),
                                None => {
                                    items.push(NbtTag::List(Vec::new()));
                                    Step::Continue
                                }
                            }
                        }
                        scalar => {
                            let val = read_scalar_payload(reader, scalar, tracker)?;
                            items.push(val);
                            Step::Continue
                        }
                    }
                }
            }
        };

        match step {
            Step::Continue => {}
            Step::Push(frame) => stack.push(frame),
            Step::PopValue(val) => {
                stack.pop();
                match stack.last_mut() {
                    None => match val {
                        NbtTag::Compound(c) => return Ok(c),
                        _ => unreachable!("root frame is always Compound"),
                    },
                    Some(ReadFrame::Compound {
                        entries,
                        pending_key,
                    }) => {
                        let key = pending_key
                            .take()
                            .expect("pending key set before pushing child frame");
                        if entries.insert(key, val).is_some() {
                            tracker.account_bits(288)?;
                        }
                    }
                    Some(ReadFrame::List { items, .. }) => {
                        items.push(val);
                    }
                }
            }
        }
    }
}

fn start_list_frame<R: Read>(
    reader: &mut R,
    depth: usize,
    tracker: &mut SizeTracker,
) -> Result<Option<ReadFrame>, NbtError> {
    tracker.account_bits(296)?;
    if depth > MAX_NBT_DEPTH {
        return Err(NbtError::MaxDepthExceeded);
    }
    let elem_type = TagType::from_u8(read_u8(reader)?)?;
    let len = read_i32(reader)?;
    if len < 0 {
        return Err(NbtError::NegativeLength(len));
    }
    if elem_type == TagType::End && len > 0 {
        return Err(NbtError::MissingListElementType);
    }
    let len_usize = len as usize;
    tracker.account_bits(32usize.saturating_mul(len_usize))?;
    if len_usize == 0 {
        Ok(None)
    } else {
        Ok(Some(ReadFrame::List {
            elem_type,
            remaining: len_usize,
            items: Vec::with_capacity(len_usize.min(4096)),
        }))
    }
}

fn read_scalar_payload<R: Read>(
    reader: &mut R,
    tag_type: TagType,
    tracker: &mut SizeTracker,
) -> Result<NbtTag, NbtError> {
    match tag_type {
        TagType::End => {
            tracker.account_bits(64)?;
            Ok(NbtTag::End)
        }
        TagType::Byte => {
            tracker.account_bits(72)?;
            Ok(NbtTag::Byte(read_u8(reader)? as i8))
        }
        TagType::Short => {
            tracker.account_bits(80)?;
            Ok(NbtTag::Short(read_i16(reader)?))
        }
        TagType::Int => {
            tracker.account_bits(96)?;
            Ok(NbtTag::Int(read_i32(reader)?))
        }
        TagType::Long => {
            tracker.account_bits(128)?;
            Ok(NbtTag::Long(read_i64(reader)?))
        }
        TagType::Float => {
            tracker.account_bits(96)?;
            Ok(NbtTag::Float(f32::from_bits(read_u32(reader)?)))
        }
        TagType::Double => {
            tracker.account_bits(128)?;
            Ok(NbtTag::Double(f64::from_bits(read_u64(reader)?)))
        }
        TagType::ByteArray => {
            tracker.account_bits(192)?;
            let len = read_i32(reader)?;
            if len < 0 {
                return Err(NbtError::NegativeLength(len));
            }
            let len_usize = len as usize;
            tracker.account_bits(8usize.saturating_mul(len_usize))?;
            let mut raw = Vec::new();
            reader.take(len_usize as u64).read_to_end(&mut raw)?;
            if raw.len() != len_usize {
                return Err(NbtError::Io(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "unexpected EOF while reading TAG_Byte_Array",
                )));
            }
            let signed = raw.into_iter().map(|b| b as i8).collect();
            Ok(NbtTag::ByteArray(signed))
        }
        TagType::String => {
            tracker.account_bits(288)?;
            let s = read_mutf8(reader)?;
            let utf16_len = s.encode_utf16().count();
            tracker.account_bits(16usize.saturating_mul(utf16_len))?;
            Ok(NbtTag::String(s))
        }
        TagType::IntArray => {
            tracker.account_bits(192)?;
            let len = read_i32(reader)?;
            if len < 0 {
                return Err(NbtError::NegativeLength(len));
            }
            let len_usize = len as usize;
            tracker.account_bits(32usize.saturating_mul(len_usize))?;
            let mut ints = Vec::with_capacity(len_usize.min(4096));
            for _ in 0..len_usize {
                ints.push(read_i32(reader)?);
            }
            Ok(NbtTag::IntArray(ints))
        }
        TagType::List | TagType::Compound => {
            unreachable!("container tags are handled iteratively on the frame stack")
        }
    }
}

// --- Internal Writer ---

fn write_compound_payload<W: Write>(writer: &mut W, compound: &NbtCompound) -> Result<(), NbtError> {
    for (key, value) in compound.iter() {
        if matches!(value, NbtTag::End) {
            return Err(NbtError::UnexpectedEndTag);
        }
        write_u8(writer, value.id())?;
        write_mutf8(writer, key)?;
        write_tag_payload(writer, value)?;
    }
    write_u8(writer, TagType::End.id())
}

fn write_tag_payload<W: Write>(writer: &mut W, tag: &NbtTag) -> Result<(), NbtError> {
    match tag {
        NbtTag::End => Ok(()),
        NbtTag::Byte(v) => write_u8(writer, *v as u8),
        NbtTag::Short(v) => writer.write_all(&v.to_be_bytes()).map_err(NbtError::Io),
        NbtTag::Int(v) => writer.write_all(&v.to_be_bytes()).map_err(NbtError::Io),
        NbtTag::Long(v) => writer.write_all(&v.to_be_bytes()).map_err(NbtError::Io),
        NbtTag::Float(v) => writer
            .write_all(&v.to_bits().to_be_bytes())
            .map_err(NbtError::Io),
        NbtTag::Double(v) => writer
            .write_all(&v.to_bits().to_be_bytes())
            .map_err(NbtError::Io),
        NbtTag::ByteArray(arr) => {
            let len = i32::try_from(arr.len())
                .map_err(|_| NbtError::CollectionTooLong(arr.len()))?;
            writer.write_all(&len.to_be_bytes())?;
            let bytes: Vec<u8> = arr.iter().map(|&b| b as u8).collect();
            writer.write_all(&bytes)?;
            Ok(())
        }
        NbtTag::String(s) => write_mutf8(writer, s),
        NbtTag::List(items) => {
            let len = i32::try_from(items.len())
                .map_err(|_| NbtError::CollectionTooLong(items.len()))?;
            let elem_type = match items.first() {
                None => TagType::End,
                Some(first) => {
                    let ty = first.tag_type();
                    if ty == TagType::End {
                        return Err(NbtError::UnexpectedEndTag);
                    }
                    for item in &items[1..] {
                        let actual = item.tag_type();
                        if actual != ty {
                            return Err(NbtError::ListElementTypeMismatch {
                                expected: ty,
                                actual,
                            });
                        }
                    }
                    ty
                }
            };
            write_u8(writer, elem_type.id())?;
            writer.write_all(&len.to_be_bytes())?;
            for item in items {
                write_tag_payload(writer, item)?;
            }
            Ok(())
        }
        NbtTag::Compound(c) => write_compound_payload(writer, c),
        NbtTag::IntArray(arr) => {
            let len = i32::try_from(arr.len())
                .map_err(|_| NbtError::CollectionTooLong(arr.len()))?;
            writer.write_all(&len.to_be_bytes())?;
            for &v in arr {
                writer.write_all(&v.to_be_bytes())?;
            }
            Ok(())
        }
    }
}

// --- Primitive I/O & Java Modified UTF-8 ---

fn read_u8<R: Read>(reader: &mut R) -> Result<u8, NbtError> {
    let mut buf = [0u8; 1];
    reader.read_exact(&mut buf)?;
    Ok(buf[0])
}

fn read_u16<R: Read>(reader: &mut R) -> Result<u16, NbtError> {
    let mut buf = [0u8; 2];
    reader.read_exact(&mut buf)?;
    Ok(u16::from_be_bytes(buf))
}

fn read_i16<R: Read>(reader: &mut R) -> Result<i16, NbtError> {
    let mut buf = [0u8; 2];
    reader.read_exact(&mut buf)?;
    Ok(i16::from_be_bytes(buf))
}

fn read_u32<R: Read>(reader: &mut R) -> Result<u32, NbtError> {
    let mut buf = [0u8; 4];
    reader.read_exact(&mut buf)?;
    Ok(u32::from_be_bytes(buf))
}

fn read_i32<R: Read>(reader: &mut R) -> Result<i32, NbtError> {
    let mut buf = [0u8; 4];
    reader.read_exact(&mut buf)?;
    Ok(i32::from_be_bytes(buf))
}

fn read_u64<R: Read>(reader: &mut R) -> Result<u64, NbtError> {
    let mut buf = [0u8; 8];
    reader.read_exact(&mut buf)?;
    Ok(u64::from_be_bytes(buf))
}

fn read_i64<R: Read>(reader: &mut R) -> Result<i64, NbtError> {
    let mut buf = [0u8; 8];
    reader.read_exact(&mut buf)?;
    Ok(i64::from_be_bytes(buf))
}

fn write_u8<W: Write>(writer: &mut W, value: u8) -> Result<(), NbtError> {
    writer.write_all(&[value]).map_err(NbtError::Io)
}

/// Read a Java `DataInput.readUTF()` string (2-byte BE length + Modified UTF-8 bytes).
///
/// Vanilla `CompressedStreamTools`/`NBTTagCompound`/`NBTTagString` account exact UTF-16
/// `16 * str.length()` bits in the caller (and 0 for the root name), never double-charging
/// raw MUTF-8 byte length here.
fn read_mutf8<R: Read>(reader: &mut R) -> Result<String, NbtError> {
    let byte_len = read_u16(reader)? as usize;
    let mut bytes = vec![0u8; byte_len];
    reader.read_exact(&mut bytes)?;
    decode_mutf8(&bytes)
}

/// Write a Java `DataOutput.writeUTF()` string (2-byte BE length + Modified UTF-8 bytes).
fn write_mutf8<W: Write>(writer: &mut W, s: &str) -> Result<(), NbtError> {
    let encoded = encode_mutf8(s);
    let len = u16::try_from(encoded.len())
        .map_err(|_| NbtError::StringTooLong(encoded.len()))?;
    writer.write_all(&len.to_be_bytes())?;
    writer.write_all(&encoded)?;
    Ok(())
}

/// Encode a Rust UTF-8 string into Java Modified UTF-8.
fn encode_mutf8(s: &str) -> Vec<u8> {
    // Fast path: if no NUL bytes and no 4-byte supplementary UTF-8 sequences,
    // standard UTF-8 is byte-for-byte identical to Java Modified UTF-8.
    let needs_mutf8 = s.bytes().any(|b| b == 0 || b >= 0xF0);
    if !needs_mutf8 {
        return s.as_bytes().to_vec();
    }

    let mut out = Vec::with_capacity(s.len());
    for ch in s.chars() {
        let mut units = [0u16; 2];
        for &mut u in ch.encode_utf16(&mut units) {
            if u >= 0x0001 && u <= 0x007F {
                out.push(u as u8);
            } else if u <= 0x07FF {
                out.push(0xC0 | ((u >> 6) as u8 & 0x1F));
                out.push(0x80 | (u as u8 & 0x3F));
            } else {
                out.push(0xE0 | ((u >> 12) as u8 & 0x0F));
                out.push(0x80 | ((u >> 6) as u8 & 0x3F));
                out.push(0x80 | (u as u8 & 0x3F));
            }
        }
    }
    out
}

/// Decode Java Modified UTF-8 (supporting `0xC0 0x80` NUL and CESU-8 surrogate pairs)
/// as well as standard UTF-8.
fn decode_mutf8(bytes: &[u8]) -> Result<String, NbtError> {
    // Fast path: valid standard UTF-8 without MUTF-8-only sequences.
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok(s.to_owned());
    }

    let mut utf16 = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 < 0x80 {
            utf16.push(b0 as u16);
            i += 1;
        } else if (b0 & 0xE0) == 0xC0 {
            if i + 1 >= bytes.len() {
                return Err(NbtError::InvalidUtf8);
            }
            let b1 = bytes[i + 1];
            if (b1 & 0xC0) != 0x80 {
                return Err(NbtError::InvalidUtf8);
            }
            let unit = (((b0 & 0x1F) as u16) << 6) | ((b1 & 0x3F) as u16);
            utf16.push(unit);
            i += 2;
        } else if (b0 & 0xF0) == 0xE0 {
            if i + 2 >= bytes.len() {
                return Err(NbtError::InvalidUtf8);
            }
            let b1 = bytes[i + 1];
            let b2 = bytes[i + 2];
            if (b1 & 0xC0) != 0x80 || (b2 & 0xC0) != 0x80 {
                return Err(NbtError::InvalidUtf8);
            }
            let unit = (((b0 & 0x0F) as u16) << 12)
                | (((b1 & 0x3F) as u16) << 6)
                | ((b2 & 0x3F) as u16);
            utf16.push(unit);
            i += 3;
        } else if (b0 & 0xF8) == 0xF0 {
            if i + 3 >= bytes.len() {
                return Err(NbtError::InvalidUtf8);
            }
            let (b1, b2, b3) = (bytes[i + 1], bytes[i + 2], bytes[i + 3]);
            if (b1 & 0xC0) != 0x80 || (b2 & 0xC0) != 0x80 || (b3 & 0xC0) != 0x80 {
                return Err(NbtError::InvalidUtf8);
            }
            let cp = (((b0 & 0x07) as u32) << 18)
                | (((b1 & 0x3F) as u32) << 12)
                | (((b2 & 0x3F) as u32) << 6)
                | ((b3 & 0x3F) as u32);
            if let Some(ch) = char::from_u32(cp) {
                let mut pair = [0u16; 2];
                utf16.extend_from_slice(ch.encode_utf16(&mut pair));
            } else {
                utf16.push(0xFFFD);
            }
            i += 4;
        } else {
            return Err(NbtError::InvalidUtf8);
        }
    }

    Ok(String::from_utf16_lossy(&utf16))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn roundtrip_all_tag_types_and_nesting() {
        let mut inner = NbtCompound::new();
        inner.set_string("nested_name", "§6Golden §lSword");
        inner.set_int("nested_int", -42);

        let mut list_item_1 = NbtCompound::new();
        list_item_1.set_short("id", 16);
        list_item_1.set_short("lvl", 5);

        let mut list_item_2 = NbtCompound::new();
        list_item_2.set_short("id", 20);
        list_item_2.set_short("lvl", 2);

        let mut root = NbtCompound::new();
        root.set_byte("t_byte", -120);
        root.set_short("t_short", -12345);
        root.set_int("t_int", 0x1234_5678);
        root.set_long("t_long", -9_000_000_000_000_000_000);
        root.set_float("t_float", 3.25);
        root.set_double("t_double", -123456.7890123);
        root.set_byte_array("t_bytes", vec![-128, -1, 0, 1, 127]);
        root.set_string("t_string", "Hello Minecraft 1.8.9! 😀\0tail");
        root.set_list(
            "t_list_compounds",
            vec![NbtTag::Compound(list_item_1), NbtTag::Compound(list_item_2)],
        );
        root.set_list(
            "t_list_strings",
            vec![
                NbtTag::String("line 1".to_owned()),
                NbtTag::String("line 2".to_owned()),
            ],
        );
        root.set_list("t_empty_list", vec![]);
        root.set_compound("t_compound", inner);
        root.set_int_array("t_ints", vec![i32::MIN, -1, 0, 1, i32::MAX]);

        let mut bytes = Vec::new();
        write_root_nbt(&mut bytes, &root).expect("write root NBT");

        // Verify wire header: TAG_Compound (0x0A), empty root name (0x00, 0x00)
        assert_eq!(&bytes[..3], &[0x0A, 0x00, 0x00]);
        // Verify trailing TAG_End
        assert_eq!(*bytes.last().unwrap(), 0x00);

        let mut cursor = Cursor::new(&bytes);
        let decoded = read_root_nbt(&mut cursor).expect("read root NBT");
        assert_eq!(cursor.position() as usize, bytes.len());
        assert_eq!(decoded, root);

        // Verify helper getters
        assert_eq!(decoded.get_byte("t_byte"), Some(-120));
        assert_eq!(decoded.get_short("t_short"), Some(-12345));
        assert_eq!(decoded.get_int("t_int"), Some(0x1234_5678));
        assert_eq!(decoded.get_long("t_long"), Some(-9_000_000_000_000_000_000));
        assert_eq!(decoded.get_float("t_float"), Some(3.25));
        assert_eq!(decoded.get_double("t_double"), Some(-123456.7890123));
        assert_eq!(decoded.get_byte_array("t_bytes"), Some(&[-128, -1, 0, 1, 127][..]));
        assert_eq!(decoded.get_string("t_string"), Some("Hello Minecraft 1.8.9! 😀\0tail"));
        assert_eq!(decoded.get_int_array("t_ints"), Some(&[i32::MIN, -1, 0, 1, i32::MAX][..]));
        assert_eq!(
            decoded
                .get_compound("t_compound")
                .and_then(|c| c.get_string("nested_name")),
            Some("§6Golden §lSword")
        );
        assert_eq!(
            decoded.get_list("t_list_compounds").map(|l| l.len()),
            Some(2)
        );
        assert_eq!(decoded.get_list("t_empty_list"), Some(&[][..]));
    }

    #[test]
    fn roundtrip_gzip_nbt() {
        let mut root = NbtCompound::new();
        root.set_string("LevelName", "Hypixel Test");
        root.set_int("DataVersion", 0);
        root.set_long("RandomSeed", 42_424_242);
        root.set_int_array("HeightMap", vec![64; 256]);

        let mut gz_bytes = Vec::new();
        write_gzip_nbt(&mut gz_bytes, &root).expect("write gzip NBT");
        // Verify GZip magic header
        assert_eq!(&gz_bytes[..2], &[0x1F, 0x8B]);

        let decoded = read_gzip_nbt(Cursor::new(&gz_bytes)).expect("read gzip NBT");
        assert_eq!(decoded, root);
    }

    #[test]
    fn optional_nbt_null_and_present() {
        let mut buf = Vec::new();
        write_optional_nbt(&mut buf, None).expect("write null NBT");
        assert_eq!(buf, vec![0x00]);
        let decoded = read_optional_nbt(&mut Cursor::new(&buf)).expect("read null NBT");
        assert_eq!(decoded, None);

        let mut tag = NbtCompound::new();
        tag.set_bool("Unbreakable", true);
        buf.clear();
        write_optional_nbt(&mut buf, Some(&tag)).expect("write present NBT");
        let decoded = read_optional_nbt(&mut Cursor::new(&buf)).expect("read present NBT");
        assert_eq!(decoded, Some(tag));
    }

    #[test]
    fn rejects_mismatched_list_and_excessive_depth() {
        let mut bad = NbtCompound::new();
        bad.set_list("mixed", vec![NbtTag::Int(1), NbtTag::Short(2)]);
        let mut out = Vec::new();
        assert!(matches!(
            write_root_nbt(&mut out, &bad),
            Err(NbtError::ListElementTypeMismatch {
                expected: TagType::Int,
                actual: TagType::Short
            })
        ));

        // Build depth-515 nested compound bytes directly
        let mut deep = vec![0x0A, 0x00, 0x00];
        for _ in 0..515 {
            deep.extend_from_slice(&[0x0A, 0x00, 0x01, b'a']);
        }
        deep.extend(std::iter::repeat_n(0x00, 516));
        assert!(matches!(
            read_root_nbt(&mut Cursor::new(&deep)),
            Err(NbtError::MaxDepthExceeded)
        ));
    }

    #[test]
    fn roundtrip_nested_lists_and_named_root() {
        let mut cell = NbtCompound::new();
        cell.set_int("x", 10);

        let mut root = NbtCompound::new();
        root.set_list(
            "matrix",
            vec![
                NbtTag::List(vec![NbtTag::Int(1), NbtTag::Int(2)]),
                NbtTag::List(vec![]),
                NbtTag::List(vec![NbtTag::Int(3)]),
            ],
        );
        root.set_list("nested_compounds", vec![NbtTag::List(vec![NbtTag::Compound(cell)])]);

        let mut bytes = Vec::new();
        write_named_root_nbt(&mut bytes, "Level", &root).expect("write named root");
        let (name, decoded) = read_named_root_nbt(&mut Cursor::new(&bytes)).expect("read named root");
        assert_eq!(name, "Level");
        assert_eq!(decoded, root);
    }

    #[test]
    fn optional_nbt_enforces_2mib_network_size_limit() {
        // Root compound with a ByteArray claiming 3_000_000 bytes (exceeds MAX_NETWORK_NBT_BYTES)
        let mut wire = vec![
            0x0A, 0x00, 0x00, // root compound ""
            0x07, 0x00, 0x01, b'x', // TAG_Byte_Array named "x"
        ];
        wire.extend_from_slice(&(3_000_000i32).to_be_bytes());
        assert!(matches!(
            read_optional_nbt(&mut Cursor::new(&wire)),
            Err(NbtError::SizeLimitExceeded { .. })
        ));
    }

    #[test]
    fn pass23_size_tracker_utf16_no_double_charge_and_primitive_coercion_1to1() {
        // 1. Vanilla NBTSizeTracker charges 288 + 16*utf16_len bits per TAG_String (2 bytes/ASCII char),
        //    NOT 3 bytes/ASCII char. 16 strings of 60_000 ASCII chars = ~1.92 MiB (< 2 MiB limit).
        let mut big = NbtCompound::new();
        let chunk_str = "A".repeat(60_000);
        for idx in 0..16 {
            big.set_string(format!("p{idx:02}"), chunk_str.clone());
        }
        let mut wire = Vec::new();
        write_optional_nbt(&mut wire, Some(&big)).unwrap();
        let decoded = read_optional_nbt(&mut Cursor::new(&wire))
            .expect("1.92 MiB string compound must fit under vanilla 2 MiB NBTSizeTracker")
            .unwrap();
        assert_eq!(decoded.len(), 16);

        // 2. NBTTagFloat.getLong() truncates toward zero (-1.5f -> -1) while
        //    NBTTagDouble.getLong() floors (-1.5d -> -2) (`NBTTagFloat.java:62`, `NBTTagDouble.java:61`).
        assert_eq!(NbtTag::Float(-1.5).as_i64_lossy(), Some(-1));
        assert_eq!(NbtTag::Double(-1.5).as_i64_lossy(), Some(-2));

        // 3. NBTTagDouble/Float.getShort() saturates through i32 before narrowing to i16
        //    (`(short)(MathHelper.floor_double(1e15) & 65535) == -1`, `NBTTagDouble.java:72`).
        assert_eq!(NbtTag::Double(1.0e15).as_i16_lossy(), Some(-1));
        assert_eq!(NbtTag::Float(-1.2).as_i16_lossy(), Some(-2));
    }
}
