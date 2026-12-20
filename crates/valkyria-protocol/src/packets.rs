//! Minecraft 1.8.9 (Protocol 47) Play-state serverbound and clientbound packet codecs.
//!
//! Wire formats match the vanilla 1.8.9 client (`net.minecraft.network.play.*`).

use std::io::{self, Cursor, Read, Write};

use valkyria_core::BlockPos;
use valkyria_nbt::{
    ItemStack, NbtCompound, NbtError, read_item_stack, read_optional_nbt, write_item_stack,
};

use crate::{ProtoError, read_varint, read_varlong, write_string, write_varint};

/// Single chunk column inside `S26PacketMapChunkBulk` (0x26).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkChunkData {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub bitmask: u16,
    pub data: Vec<u8>,
}

/// Single block update record inside `S22PacketMultiBlockChange` (0x22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockChangeRecord {
    pub local_x: u8,
    pub y: u8,
    pub local_z: u8,
    pub state_id: u16,
}

/// Single player entry inside `S38PacketPlayerListItem` (0x38).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerListEntry {
    pub uuid: [u8; 16],
    pub name: Option<String>,
    /// GameProfile properties (`(name, value, signature)`) populated on `ADD_PLAYER` (action 0).
    pub properties: Vec<(String, String, Option<String>)>,
    pub gamemode: Option<i32>,
    pub ping: Option<i32>,
    pub display_name: Option<String>,
}

/// Decoded `S44PacketWorldBorder` (0x44) action payload (`S44PacketWorldBorder.java:36-67`).
#[derive(Debug, Clone, PartialEq)]
pub enum WorldBorderEvent {
    /// Action 0 (`SET_SIZE`): immediately set border diameter.
    SetSize { diameter: f64 },
    /// Action 1 (`LERP_SIZE`): smoothly interpolate diameter over `speed` milliseconds.
    LerpSize {
        old_diameter: f64,
        new_diameter: f64,
        speed: i64,
    },
    /// Action 2 (`SET_CENTER`): update world border center `(x, z)`.
    SetCenter { x: f64, z: f64 },
    /// Action 3 (`INITIALIZE`): full border state snapshot.
    ///
    /// Wire order matches vanilla 1.8.9 `S44PacketWorldBorder.java:57-66`:
    /// `centerX`, `centerZ`, `diameter` (`old_diameter`), `targetSize` (`new_diameter`),
    /// `timeUntilTarget` (`speed`), `size` (`portal_boundary`),
    /// `warningDistance` (`warning_blocks`), `warningTime` (`warning_time`).
    Initialize {
        x: f64,
        z: f64,
        old_diameter: f64,
        new_diameter: f64,
        speed: i64,
        portal_boundary: i32,
        warning_blocks: i32,
        warning_time: i32,
    },
    /// Action 4 (`SET_WARNING_TIME`): warning time in seconds.
    SetWarningTime { warning_time: i32 },
    /// Action 5 (`SET_WARNING_BLOCKS`): warning distance in blocks.
    SetWarningBlocks { warning_blocks: i32 },
}

/// Decoded value of a single Protocol 47 `DataWatcher` entry (`DataWatcher.readWatchedListFromPacketBuffer`).
#[derive(Debug, Clone, PartialEq)]
pub enum EntityMetadataValue {
    /// Type 0: signed byte (`Byte`).
    Byte(i8),
    /// Type 1: signed 16-bit integer (`Short`).
    Short(i16),
    /// Type 2: signed 32-bit integer (`Integer`).
    Int(i32),
    /// Type 3: 32-bit IEEE 754 float (`Float`).
    Float(f32),
    /// Type 4: UTF-8 string (`String`).
    String(String),
    /// Type 5: optional `ItemStack` (`ItemStack`).
    ItemStack(Option<ItemStack>),
    /// Type 6: block coordinates (`3 * i32` -> `BlockPos`).
    BlockPos(BlockPos),
    /// Type 7: Euler angles (`3 * f32` -> `Rotations`).
    Rotations([f32; 3]),
}

/// Single decoded `DataWatcher` entry (`index` in `0..=31`, plus typed `value`).
#[derive(Debug, Clone, PartialEq)]
pub struct EntityMetadataEntry {
    pub index: u8,
    pub value: EntityMetadataValue,
}

/// Single attribute modifier inside `EntityProperty` (`S20PacketEntityProperties`, 0x20).
#[derive(Debug, Clone, PartialEq)]
pub struct EntityAttributeModifier {
    pub uuid: [u8; 16],
    pub amount: f64,
    pub operation: i8,
}

/// Single entity attribute snapshot inside `S20PacketEntityProperties` (0x20).
#[derive(Debug, Clone, PartialEq)]
pub struct EntityProperty {
    pub key: String,
    pub base_value: f64,
    pub modifiers: Vec<EntityAttributeModifier>,
}

/// Decoded Play-state clientbound (Server -> Client) packet for Protocol 47.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerPacket {
    /// 0x00 `S00PacketKeepAlive`
    KeepAlive(i32),
    /// 0x01 `S01PacketJoinGame`
    JoinGame {
        entity_id: i32,
        gamemode: u8,
        dimension: i8,
        difficulty: u8,
        max_players: u8,
        level_type: String,
        reduced_debug_info: bool,
    },
    /// 0x02 `S02PacketChat`
    Chat { json: String, position: i8 },
    /// 0x03 `S03PacketTimeUpdate`
    TimeUpdate { world_age: i64, time_of_day: i64 },
    /// 0x04 `S04PacketEntityEquipment`
    EntityEquipment {
        entity_id: i32,
        slot: i16,
        item: Option<ItemStack>,
    },
    /// 0x05 `S05PacketSpawnPosition`
    SpawnPosition(BlockPos),
    /// 0x06 `S06PacketUpdateHealth`
    UpdateHealth {
        health: f32,
        food: i32,
        saturation: f32,
    },
    /// 0x07 `S07PacketRespawn`
    Respawn {
        dimension: i32,
        difficulty: u8,
        gamemode: u8,
        level_type: String,
    },
    /// 0x08 `S08PacketPlayerPosLook`
    PlayerPosLook {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        flags: u8,
    },
    /// 0x09 `S09PacketHeldItemChange`
    HeldItemChange(i8),
    /// 0x0A `S0APacketUseBed`
    UseBed { entity_id: i32, pos: BlockPos },
    /// 0x0B `S0BPacketAnimation` (0=swing, 1=hurt, 2=leave_bed, 3=eat, 4=crit, 5=magic_crit)
    EntityAnimation { entity_id: i32, animation: u8 },
    /// 0x0C `S0CPacketSpawnPlayer`
    SpawnPlayer {
        entity_id: i32,
        uuid: [u8; 16],
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        yaw: i8,
        pitch: i8,
        current_item: i16,
        metadata: Vec<EntityMetadataEntry>,
    },
    /// 0x0D `S0DPacketCollectItem`
    CollectItem {
        collected_eid: i32,
        collector_eid: i32,
    },
    /// 0x0E `S0EPacketSpawnObject` (`vx/vy/vz` read only when `data > 0`)
    SpawnObject {
        entity_id: i32,
        obj_type: u8,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        pitch: i8,
        yaw: i8,
        data: i32,
        vx: i16,
        vy: i16,
        vz: i16,
    },
    /// 0x0F `S0FPacketSpawnMob`
    SpawnMob {
        entity_id: i32,
        mob_type: u8,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        yaw: i8,
        pitch: i8,
        head_pitch: i8,
        vx: i16,
        vy: i16,
        vz: i16,
        metadata: Vec<EntityMetadataEntry>,
    },
    /// 0x10 `S10PacketSpawnPainting`
    SpawnPainting {
        entity_id: i32,
        title: String,
        pos: BlockPos,
        direction: u8,
    },
    /// 0x11 `S11PacketSpawnExperienceOrb`
    SpawnXpOrb {
        entity_id: i32,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        count: i16,
    },
    /// 0x12 `S12PacketEntityVelocity`
    EntityVelocity {
        entity_id: i32,
        vx: i16,
        vy: i16,
        vz: i16,
    },
    /// 0x13 `S13PacketDestroyEntities`
    DestroyEntities(Vec<i32>),
    /// 0x14 `S14PacketEntity`
    EntityIdle { entity_id: i32 },
    /// 0x15 `S14PacketEntity.S15PacketEntityRelMove`
    EntityRelMove {
        entity_id: i32,
        dx: i8,
        dy: i8,
        dz: i8,
        on_ground: bool,
    },
    /// 0x16 `S14PacketEntity.S16PacketEntityLook`
    EntityLook {
        entity_id: i32,
        yaw: i8,
        pitch: i8,
        on_ground: bool,
    },
    /// 0x17 `S14PacketEntity.S17PacketEntityLookMove`
    EntityLookMove {
        entity_id: i32,
        dx: i8,
        dy: i8,
        dz: i8,
        yaw: i8,
        pitch: i8,
        on_ground: bool,
    },
    /// 0x18 `S18PacketEntityTeleport`
    EntityTeleport {
        entity_id: i32,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        yaw: i8,
        pitch: i8,
        on_ground: bool,
    },
    /// 0x19 `S19PacketEntityHeadLook`
    EntityHeadLook { entity_id: i32, head_yaw: i8 },
    /// 0x1A `S19PacketEntityStatus`
    EntityStatus { entity_id: i32, status: i8 },
    /// 0x1B `S1BPacketEntityAttach`
    EntityAttach {
        entity_id: i32,
        vehicle_id: i32,
        leash: bool,
    },
    /// 0x1C `S1CPacketEntityMetadata`
    EntityMetadata {
        entity_id: i32,
        entries: Vec<EntityMetadataEntry>,
    },
    /// 0x1D `S1DPacketEntityEffect`
    EntityEffect {
        entity_id: i32,
        effect_id: i8,
        amplifier: i8,
        duration: i32,
        /// `true` when particles are hidden (inverted from wire byte: `1` = show particles, `0` = hide,
        /// matching `S1DPacketEntityEffect.java:29`).
        hide_particles: bool,
    },
    /// 0x1E `S1EPacketRemoveEntityEffect`
    RemoveEntityEffect { entity_id: i32, effect_id: i8 },
    /// 0x1F `S1FPacketSetExperience`
    SetExperience {
        bar: f32,
        level: i32,
        total_exp: i32,
    },
    /// 0x20 `S20PacketEntityProperties`
    EntityProperties {
        entity_id: i32,
        properties: Vec<EntityProperty>,
    },
    /// 0x21 `S21PacketChunkData`
    ChunkData {
        chunk_x: i32,
        chunk_z: i32,
        ground_up: bool,
        bitmask: u16,
        data: Vec<u8>,
    },
    /// 0x22 `S22PacketMultiBlockChange`
    MultiBlockChange {
        chunk_x: i32,
        chunk_z: i32,
        records: Vec<BlockChangeRecord>,
    },
    /// 0x23 `S23PacketBlockChange`
    BlockChange { pos: BlockPos, state_id: u16 },
    /// 0x24 `S24PacketBlockAction`
    BlockAction {
        pos: BlockPos,
        byte1: u8,
        byte2: u8,
        block_id: i32,
    },
    /// 0x25 `S25PacketBlockBreakAnim`
    BlockBreakAnim {
        breaker_id: i32,
        pos: BlockPos,
        destroy_stage: i8,
    },
    /// 0x26 `S26PacketMapChunkBulk`
    MapChunkBulk {
        has_sky: bool,
        chunks: Vec<BulkChunkData>,
    },
    /// 0x27 `S27PacketExplosion`
    Explosion {
        x: f32,
        y: f32,
        z: f32,
        radius: f32,
        affected_blocks: Vec<(i8, i8, i8)>,
        player_motion: [f32; 3],
    },
    /// 0x28 `S28PacketEffect`
    Effect {
        effect_id: i32,
        pos: BlockPos,
        data: i32,
        disable_relative_volume: bool,
    },
    /// 0x29 `S29PacketSoundEffect`
    SoundEffect {
        sound_name: String,
        x_fixed8: i32,
        y_fixed8: i32,
        z_fixed8: i32,
        volume: f32,
        pitch: u8,
    },
    /// 0x2A `S2APacketParticles`
    Particles {
        particle_id: i32,
        long_distance: bool,
        x: f32,
        y: f32,
        z: f32,
        offset_x: f32,
        offset_y: f32,
        offset_z: f32,
        particle_data: f32,
        count: i32,
        extra_args: Vec<i32>,
    },
    /// 0x2B `S2BPacketChangeGameState`
    ChangeGameState { reason: u8, value: f32 },
    /// 0x2C `S2CPacketSpawnGlobalEntity`
    SpawnGlobalEntity {
        entity_id: i32,
        kind: i8,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
    },
    /// 0x2D `S2DPacketOpenWindow` (`entity_id` present only when `window_type == "EntityHorse"`)
    OpenWindow {
        window_id: u8,
        window_type: String,
        title_json: String,
        slot_count: u8,
        entity_id: Option<i32>,
    },
    /// 0x2E `S2EPacketCloseWindow`
    CloseWindow(u8),
    /// 0x2F `S2FPacketSetSlot`
    SetSlot {
        window_id: i8,
        slot: i16,
        item: Option<ItemStack>,
    },
    /// 0x30 `S30PacketWindowItems`
    WindowItems {
        window_id: u8,
        items: Vec<Option<ItemStack>>,
    },
    /// 0x31 `S31PacketWindowProperty`
    WindowProperty {
        window_id: u8,
        property: i16,
        value: i16,
    },
    /// 0x32 `S32PacketConfirmTransaction`
    ConfirmTransaction {
        window_id: u8,
        action_number: i16,
        accepted: bool,
    },
    /// 0x33 `S33PacketUpdateSign`
    UpdateSign {
        pos: BlockPos,
        lines_json: [String; 4],
    },
    /// 0x34 `S34PacketMaps`
    MapData {
        map_id: i32,
        scale: i8,
        raw_tail: Vec<u8>,
    },
    /// 0x35 `S35PacketUpdateTileEntity`
    UpdateTileEntity {
        pos: BlockPos,
        action: u8,
        nbt: Option<NbtCompound>,
    },
    /// 0x36 `S36PacketSignEditorOpen`
    SignEditorOpen(BlockPos),
    /// 0x37 `S37PacketStatistics`
    Statistics(Vec<(String, i32)>),
    /// 0x38 `S38PacketPlayerListItem`
    PlayerListUpdate {
        action: i32,
        entries: Vec<PlayerListEntry>,
    },
    /// 0x39 `S39PacketPlayerAbilities`
    PlayerAbilities {
        flags: u8,
        fly_speed: f32,
        walk_speed: f32,
    },
    /// 0x3A `S3APacketTabComplete`
    TabComplete(Vec<String>),
    /// 0x3B `S3BPacketScoreboardObjective`
    ScoreboardObjective {
        name: String,
        mode: i8,
        value: Option<String>,
        render_type: Option<String>,
    },
    /// 0x3C `S3CPacketUpdateScore`
    UpdateScore {
        item_name: String,
        action: i8,
        objective_name: String,
        value: i32,
    },
    /// 0x3D `S3DPacketDisplayScoreboard`
    DisplayScoreboard { position: i8, score_name: String },
    /// 0x3E `S3EPacketTeams`
    Teams {
        name: String,
        mode: i8,
        display_name: Option<String>,
        prefix: Option<String>,
        suffix: Option<String>,
        friendly_flags: u8,
        name_tag_visibility: Option<String>,
        color: i8,
        players: Vec<String>,
    },
    /// 0x3F `S3FPacketCustomPayload`
    CustomPayload { channel: String, data: Vec<u8> },
    /// 0x40 `S40PacketDisconnect`
    Disconnect(String),
    /// 0x41 `S41PacketServerDifficulty`
    ServerDifficulty(u8),
    /// 0x42 `S42PacketCombatEvent`
    CombatEvent { event: i32, raw_tail: Vec<u8> },
    /// 0x43 `S43PacketCamera`
    Camera(i32),
    /// 0x44 `S44PacketWorldBorder`
    WorldBorder { action: i32, raw_tail: Vec<u8> },
    /// 0x45 `S45PacketTitle`
    Title {
        action: i32,
        text_json: Option<String>,
        fade_in: i32,
        stay: i32,
        fade_out: i32,
    },
    /// 0x46 `S46PacketSetCompressionLevel`
    SetCompression(i32),
    /// 0x47 `S47PacketPlayerListHeaderFooter`
    PlayerListHeaderFooter {
        header_json: String,
        footer_json: String,
    },
    /// 0x48 `S48PacketResourcePackSend`
    ResourcePackSend { url: String, hash: String },
    /// 0x49 `S49PacketUpdateEntityNBT`
    UpdateEntityNbt {
        entity_id: i32,
        nbt: Option<NbtCompound>,
    },
    /// Any other Play packet ID outside `0x00..=0x49`, safely skipped.
    Unknown { id: i32, len: usize },
}

/// Play-state serverbound (Client -> Server) packet for Protocol 47.
#[derive(Debug, Clone, PartialEq)]
pub enum ClientPacket {
    /// 0x00 `C00PacketKeepAlive`
    KeepAlive(i32),
    /// 0x01 `C01PacketChatMessage`
    ChatMessage(String),
    /// 0x02 `C02PacketUseEntity` (`0=Interact`, `1=Attack`; for `2=InteractAt`, prefer `UseEntityAt`)
    UseEntity { target_id: i32, action: i32 },
    /// 0x02 `C02PacketUseEntity` with `Action.INTERACT_AT` (`2`) and exact target hit vector (`3 * f32`).
    UseEntityAt {
        target_id: i32,
        hit_x: f32,
        hit_y: f32,
        hit_z: f32,
    },
    /// 0x03 `C03PacketPlayer`
    PlayerOnGround(bool),
    /// 0x04 `C03PacketPlayer.C04PacketPlayerPosition`
    PlayerPosition {
        x: f64,
        y: f64,
        z: f64,
        on_ground: bool,
    },
    /// 0x05 `C03PacketPlayer.C05PacketPlayerLook`
    PlayerLook {
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    /// 0x06 `C03PacketPlayer.C06PacketPlayerPosLook`
    PlayerPosLook {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    /// 0x07 `C07PacketPlayerDigging`
    PlayerDigging {
        status: i8,
        pos: BlockPos,
        face: i8,
    },
    /// 0x08 `C08PacketPlayerBlockPlacement` (legacy lightweight form: encodes `count = 1, damage = 0, nbt = None` when `held_item_id >= 0`).
    ///
    /// Prefer [`ClientPacket::PlayerBlockPlacementStack`] when placing blocks with metadata/damage (wool, planks, logs, slabs, stairs) or NBT.
    PlayerBlockPlacement {
        pos: BlockPos,
        face: i8,
        held_item_id: i16,
        cursor_x: u8,
        cursor_y: u8,
        cursor_z: u8,
    },
    /// 0x08 `C08PacketPlayerBlockPlacement` with a complete 1.8.9 `ItemStack` (id, count, damage/metadata, optional NBT).
    PlayerBlockPlacementStack {
        pos: BlockPos,
        face: i8,
        held_item: Option<ItemStack>,
        cursor_x: u8,
        cursor_y: u8,
        cursor_z: u8,
    },
    /// 0x09 `C09PacketHeldItemChange`
    HeldItemChange(i16),
    /// 0x0A `C0APacketAnimation`
    Animation,
    /// 0x0B `C0BPacketEntityAction`
    EntityAction {
        entity_id: i32,
        action_id: i32,
        action_param: i32,
    },
    /// 0x0C `C0CPacketInput`
    SteerVehicle {
        sideways: f32,
        forward: f32,
        flags: u8,
    },
    /// 0x0D `C0DPacketCloseWindow`
    CloseWindow(u8),
    /// 0x0E `C0EPacketClickWindow`
    ClickWindow {
        window_id: u8,
        slot: i16,
        button: i8,
        action_number: i16,
        mode: i8,
        clicked_item: Option<ItemStack>,
    },
    /// 0x0F `C0FPacketConfirmTransaction`
    ConfirmTransaction {
        window_id: u8,
        action_number: i16,
        accepted: bool,
    },
    /// 0x10 `C10PacketCreativeInventoryAction`
    CreativeInventoryAction {
        slot: i16,
        item: Option<ItemStack>,
    },
    /// 0x11 `C11PacketEnchantItem`
    EnchantItem { window_id: u8, enchantment: i8 },
    /// 0x12 `C12PacketUpdateSign`
    UpdateSign {
        pos: BlockPos,
        lines_json: [String; 4],
    },
    /// 0x13 `C13PacketPlayerAbilities`
    PlayerAbilities {
        flags: u8,
        fly_speed: f32,
        walk_speed: f32,
    },
    /// 0x14 `C14PacketTabComplete`
    TabComplete {
        text: String,
        looked_at_block: Option<BlockPos>,
    },
    /// 0x15 `C15PacketClientSettings`
    ClientSettings {
        locale: String,
        view_distance: i8,
        chat_mode: i8,
        chat_colors: bool,
        displayed_skin_parts: u8,
    },
    /// 0x16 `C16PacketClientStatus` (`0=PerformRespawn`)
    ClientStatus(i32),
    /// 0x17 `C17PacketCustomPayload`
    CustomPayload { channel: String, data: Vec<u8> },
    /// 0x18 `C18PacketSpectate`
    Spectate([u8; 16]),
    /// 0x19 `C19PacketResourcePackStatus` (`0=Loaded, 1=Declined, 2=FailedDownload, 3=Accepted`)
    ResourcePackStatus { hash: String, result: i32 },
}

/// Compute the byte size of an extracted 1.8.9 chunk column (`S21PacketChunkData.func_180737_a`).
#[inline]
pub const fn chunk_data_byte_len(section_count: usize, has_sky: bool, ground_up: bool) -> usize {
    let blocks = section_count * 2 * 16 * 16 * 16;
    let block_light = section_count * (16 * 16 * 16 / 2);
    let sky_light = if has_sky {
        section_count * (16 * 16 * 16 / 2)
    } else {
        0
    };
    let biomes = if ground_up { 256 } else { 0 };
    blocks + block_light + sky_light + biomes
}

fn read_u8<R: Read>(r: &mut R) -> Result<u8, ProtoError> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

fn read_i8<R: Read>(r: &mut R) -> Result<i8, ProtoError> {
    Ok(read_u8(r)? as i8)
}

fn read_bool<R: Read>(r: &mut R) -> Result<bool, ProtoError> {
    Ok(read_u8(r)? != 0)
}

fn read_i16<R: Read>(r: &mut R) -> Result<i16, ProtoError> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(i16::from_be_bytes(b))
}

fn read_u16<R: Read>(r: &mut R) -> Result<u16, ProtoError> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_be_bytes(b))
}

fn read_i32<R: Read>(r: &mut R) -> Result<i32, ProtoError> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(i32::from_be_bytes(b))
}

fn read_i64<R: Read>(r: &mut R) -> Result<i64, ProtoError> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(i64::from_be_bytes(b))
}

fn read_f32<R: Read>(r: &mut R) -> Result<f32, ProtoError> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(f32::from_be_bytes(b))
}

fn read_f64<R: Read>(r: &mut R) -> Result<f64, ProtoError> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(f64::from_be_bytes(b))
}

fn read_block_pos<R: Read>(r: &mut R) -> Result<BlockPos, ProtoError> {
    Ok(BlockPos::from_long_189(read_i64(r)?))
}

fn read_uuid<R: Read>(r: &mut R) -> Result<[u8; 16], ProtoError> {
    let mut b = [0u8; 16];
    r.read_exact(&mut b)?;
    Ok(b)
}

#[cfg(test)]
fn skip_bytes(cur: &mut Cursor<&[u8]>, count: usize) -> Result<(), ProtoError> {
    let pos = cur.position() as usize;
    let end = pos
        .checked_add(count)
        .ok_or_else(|| ProtoError::InvalidPacket("byte skip overflow".into()))?;
    if end > cur.get_ref().len() {
        return Err(ProtoError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "unexpected EOF while skipping bytes",
        )));
    }
    cur.set_position(end as u64);
    Ok(())
}

#[cfg(test)]
fn skip_nbt_payload(cur: &mut Cursor<&[u8]>, tag_type: u8, depth: usize) -> Result<(), ProtoError> {
    if depth > 512 {
        return Err(ProtoError::InvalidPacket(
            "NBT nesting depth exceeded 512".into(),
        ));
    }
    match tag_type {
        0 => Ok(()),
        1 => skip_bytes(cur, 1),
        2 => skip_bytes(cur, 2),
        3 | 5 => skip_bytes(cur, 4),
        4 | 6 => skip_bytes(cur, 8),
        7 => {
            let len = read_i32(cur)?;
            if len < 0 {
                return Err(ProtoError::InvalidLength(len));
            }
            skip_bytes(cur, len as usize)
        }
        8 => {
            let len = read_u16(cur)? as usize;
            skip_bytes(cur, len)
        }
        9 => {
            let elem_type = read_u8(cur)?;
            let count = read_i32(cur)?;
            if count < 0 {
                return Err(ProtoError::InvalidLength(count));
            }
            if count > 0 && elem_type == 0 {
                return Err(ProtoError::InvalidPacket(
                    "NBT list with TAG_End elements".into(),
                ));
            }
            if (count as usize) > remaining_bytes(cur) {
                return Err(ProtoError::Io(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "truncated NBT list payload",
                )));
            }
            for _ in 0..count {
                skip_nbt_payload(cur, elem_type, depth + 1)?;
            }
            Ok(())
        }
        10 => {
            loop {
                let child_type = read_u8(cur)?;
                if child_type == 0 {
                    break;
                }
                let name_len = read_u16(cur)? as usize;
                skip_bytes(cur, name_len)?;
                skip_nbt_payload(cur, child_type, depth + 1)?;
            }
            Ok(())
        }
        11 => {
            let len = read_i32(cur)?;
            if len < 0 {
                return Err(ProtoError::InvalidLength(len));
            }
            let byte_len = (len as usize)
                .checked_mul(4)
                .ok_or(ProtoError::InvalidLength(len))?;
            skip_bytes(cur, byte_len)
        }
        other => Err(ProtoError::InvalidPacket(format!(
            "unknown NBT tag type: {other}"
        ))),
    }
}

#[cfg(test)]
fn skip_nbt_optional(cur: &mut Cursor<&[u8]>) -> Result<(), ProtoError> {
    let root_type = read_u8(cur)?;
    if root_type == 0 {
        return Ok(());
    }
    if root_type != 10 {
        return Err(ProtoError::InvalidPacket(format!(
            "expected root NBT compound tag (10), got {root_type}"
        )));
    }
    let name_len = read_u16(cur)? as usize;
    skip_bytes(cur, name_len)?;
    skip_nbt_payload(cur, 10, 0)
}

/// Decode a 1.8.9 `DataWatcher` entity metadata list (`DataWatcher.readWatchedListFromPacketBuffer`).
pub fn read_entity_metadata(cur: &mut Cursor<&[u8]>) -> Result<Vec<EntityMetadataEntry>, ProtoError> {
    let mut entries = Vec::new();
    loop {
        let item = read_u8(cur)?;
        if item == 127 {
            break;
        }
        let type_id = item >> 5;
        let index = item & 31;
        let value = match type_id {
            0 => EntityMetadataValue::Byte(read_i8(cur)?),
            1 => EntityMetadataValue::Short(read_i16(cur)?),
            2 => EntityMetadataValue::Int(read_i32(cur)?),
            3 => EntityMetadataValue::Float(read_f32(cur)?),
            4 => EntityMetadataValue::String(read_string_cur(cur)?),
            5 => EntityMetadataValue::ItemStack(read_item_stack(cur)?),
            6 => {
                let x = read_i32(cur)?;
                let y = read_i32(cur)?;
                let z = read_i32(cur)?;
                EntityMetadataValue::BlockPos(BlockPos::new(x, y, z))
            }
            7 => {
                let x = read_f32(cur)?;
                let y = read_f32(cur)?;
                let z = read_f32(cur)?;
                EntityMetadataValue::Rotations([x, y, z])
            }
            _ => unreachable!("u8 >> 5 is always in 0..=7"),
        };
        entries.push(EntityMetadataEntry { index, value });
    }
    Ok(entries)
}

/// Skip a 1.8.9 `DataWatcher` entity metadata list (`DataWatcher.readWatchedListFromPacketBuffer`).
#[cfg(test)]
fn skip_entity_metadata(cur: &mut Cursor<&[u8]>) -> Result<(), ProtoError> {
    loop {
        let item = read_u8(cur)?;
        if item == 127 {
            break;
        }
        let type_id = item >> 5;
        match type_id {
            0 => skip_bytes(cur, 1)?,
            1 => skip_bytes(cur, 2)?,
            2 | 3 => skip_bytes(cur, 4)?,
            4 => {
                let _ = read_string_cur(cur)?;
            }
            5 => {
                let item_id = read_i16(cur)?;
                if item_id >= 0 {
                    let _count = read_u8(cur)?;
                    let _damage = read_i16(cur)?;
                    skip_nbt_optional(cur)?;
                }
            }
            6 | 7 => skip_bytes(cur, 12)?,
            _ => unreachable!("u8 >> 5 is always in 0..=7"),
        }
    }
    Ok(())
}

fn nbt_err_to_io(err: NbtError) -> io::Error {
    match err {
        NbtError::Io(e) => e,
        other => io::Error::new(io::ErrorKind::InvalidData, other),
    }
}

/// Encode a complete Protocol 47 `C08PacketPlayerBlockPlacement` (0x08) payload with full `ItemStack` wire parity
/// (item ID, count, damage/metadata, and optional NBT via `PacketBuffer.writeItemStackToBuffer`).
pub fn encode_block_placement_stack(
    pos: BlockPos,
    face: i8,
    held_item: Option<&ItemStack>,
    cursor_x: u8,
    cursor_y: u8,
    cursor_z: u8,
) -> io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(20);
    buf.write_all(&pos.to_long_189().to_be_bytes())?;
    buf.write_all(&[face as u8])?;
    write_item_stack(&mut buf, held_item).map_err(nbt_err_to_io)?;
    buf.write_all(&[cursor_x, cursor_y, cursor_z])?;
    Ok(buf)
}

/// Truncate a UTF-8 string so its Java UTF-16 `String.length()` does not exceed `max_units`,
/// without splitting a UTF-8 scalar boundary.
fn truncate_utf16(s: &str, max_units: usize) -> &str {
    let mut units = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        let ch_units = ch.len_utf16();
        if units + ch_units > max_units {
            return &s[..byte_idx];
        }
        units += ch_units;
    }
    s
}

#[inline]
fn remaining_bytes(cur: &Cursor<&[u8]>) -> usize {
    cur.get_ref().len().saturating_sub(cur.position() as usize)
}

/// Bounded UTF-8 string reader matching `PacketBuffer.readStringFromBuffer` that validates
/// `len <= remaining_bytes(cur)` before allocating so truncated packets cannot trigger large
/// transient allocations.
fn read_string_cur(cur: &mut Cursor<&[u8]>) -> Result<String, ProtoError> {
    let len = read_varint(cur)?;
    if !(0..=1_048_576).contains(&len) {
        return Err(ProtoError::InvalidLength(len));
    }
    let len_usize = len as usize;
    if len_usize > remaining_bytes(cur) {
        return Err(ProtoError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "unexpected EOF while reading string",
        )));
    }
    let mut buf = vec![0u8; len_usize];
    cur.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn read_byte_array(cur: &mut Cursor<&[u8]>) -> Result<Vec<u8>, ProtoError> {
    let len = read_varint(cur)?;
    if !(0..=crate::MAX_UNCOMPRESSED_PACKET_LEN).contains(&len) {
        return Err(ProtoError::InvalidLength(len));
    }
    let len_usize = len as usize;
    if len_usize > remaining_bytes(cur) {
        return Err(ProtoError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "unexpected EOF while reading byte array",
        )));
    }
    let mut buf = vec![0u8; len_usize];
    cur.read_exact(&mut buf)?;
    Ok(buf)
}

impl ServerPacket {
    /// Decode a Play-state serverbound->clientbound packet from its packet ID and uncompressed payload.
    pub fn decode(packet_id: i32, payload: &[u8]) -> Result<Self, ProtoError> {
        let mut cur = Cursor::new(payload);
        match packet_id {
            0x00 => Ok(Self::KeepAlive(read_varint(&mut cur)?)),
            0x01 => {
                let entity_id = read_i32(&mut cur)?;
                let gamemode = read_u8(&mut cur)?;
                let dimension = read_i8(&mut cur)?;
                let difficulty = read_u8(&mut cur)?;
                let max_players = read_u8(&mut cur)?;
                let level_type = read_string_cur(&mut cur)?;
                let reduced_debug_info = read_bool(&mut cur)?;
                Ok(Self::JoinGame {
                    entity_id,
                    gamemode,
                    dimension,
                    difficulty,
                    max_players,
                    level_type,
                    reduced_debug_info,
                })
            }
            0x02 => {
                let json = read_string_cur(&mut cur)?;
                let position = read_i8(&mut cur)?;
                Ok(Self::Chat { json, position })
            }
            0x03 => {
                let world_age = read_i64(&mut cur)?;
                let time_of_day = read_i64(&mut cur)?;
                Ok(Self::TimeUpdate {
                    world_age,
                    time_of_day,
                })
            }
            0x04 => {
                let entity_id = read_varint(&mut cur)?;
                let slot = read_i16(&mut cur)?;
                let item = read_item_stack(&mut cur)?;
                Ok(Self::EntityEquipment {
                    entity_id,
                    slot,
                    item,
                })
            }
            0x05 => Ok(Self::SpawnPosition(read_block_pos(&mut cur)?)),
            0x06 => {
                let health = read_f32(&mut cur)?;
                let food = read_varint(&mut cur)?;
                let saturation = read_f32(&mut cur)?;
                Ok(Self::UpdateHealth {
                    health,
                    food,
                    saturation,
                })
            }
            0x07 => {
                let dimension = read_i32(&mut cur)?;
                let difficulty = read_u8(&mut cur)?;
                let gamemode = read_u8(&mut cur)?;
                let level_type = read_string_cur(&mut cur)?;
                Ok(Self::Respawn {
                    dimension,
                    difficulty,
                    gamemode,
                    level_type,
                })
            }
            0x08 => {
                let x = read_f64(&mut cur)?;
                let y = read_f64(&mut cur)?;
                let z = read_f64(&mut cur)?;
                let yaw = read_f32(&mut cur)?;
                let pitch = read_f32(&mut cur)?;
                let flags = read_u8(&mut cur)?;
                Ok(Self::PlayerPosLook {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    flags,
                })
            }
            0x09 => Ok(Self::HeldItemChange(read_i8(&mut cur)?)),
            0x0A => {
                let entity_id = read_varint(&mut cur)?;
                let pos = read_block_pos(&mut cur)?;
                Ok(Self::UseBed { entity_id, pos })
            }
            0x0B => {
                let entity_id = read_varint(&mut cur)?;
                let animation = read_u8(&mut cur)?;
                Ok(Self::EntityAnimation {
                    entity_id,
                    animation,
                })
            }
            0x0C => {
                let entity_id = read_varint(&mut cur)?;
                let uuid = read_uuid(&mut cur)?;
                let x_fixed = read_i32(&mut cur)?;
                let y_fixed = read_i32(&mut cur)?;
                let z_fixed = read_i32(&mut cur)?;
                let yaw = read_i8(&mut cur)?;
                let pitch = read_i8(&mut cur)?;
                let current_item = read_i16(&mut cur)?;
                let metadata = read_entity_metadata(&mut cur)?;
                Ok(Self::SpawnPlayer {
                    entity_id,
                    uuid,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    yaw,
                    pitch,
                    current_item,
                    metadata,
                })
            }
            0x0D => {
                let collected_eid = read_varint(&mut cur)?;
                let collector_eid = read_varint(&mut cur)?;
                Ok(Self::CollectItem {
                    collected_eid,
                    collector_eid,
                })
            }
            0x0E => {
                let entity_id = read_varint(&mut cur)?;
                let obj_type = read_u8(&mut cur)?;
                let x_fixed = read_i32(&mut cur)?;
                let y_fixed = read_i32(&mut cur)?;
                let z_fixed = read_i32(&mut cur)?;
                let pitch = read_i8(&mut cur)?;
                let yaw = read_i8(&mut cur)?;
                let data = read_i32(&mut cur)?;
                let (vx, vy, vz) = if data > 0 {
                    (read_i16(&mut cur)?, read_i16(&mut cur)?, read_i16(&mut cur)?)
                } else {
                    (0, 0, 0)
                };
                Ok(Self::SpawnObject {
                    entity_id,
                    obj_type,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    pitch,
                    yaw,
                    data,
                    vx,
                    vy,
                    vz,
                })
            }
            0x0F => {
                let entity_id = read_varint(&mut cur)?;
                let mob_type = read_u8(&mut cur)?;
                let x_fixed = read_i32(&mut cur)?;
                let y_fixed = read_i32(&mut cur)?;
                let z_fixed = read_i32(&mut cur)?;
                let yaw = read_i8(&mut cur)?;
                let pitch = read_i8(&mut cur)?;
                let head_pitch = read_i8(&mut cur)?;
                let vx = read_i16(&mut cur)?;
                let vy = read_i16(&mut cur)?;
                let vz = read_i16(&mut cur)?;
                let metadata = read_entity_metadata(&mut cur)?;
                Ok(Self::SpawnMob {
                    entity_id,
                    mob_type,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    yaw,
                    pitch,
                    head_pitch,
                    vx,
                    vy,
                    vz,
                    metadata,
                })
            }
            0x10 => {
                let entity_id = read_varint(&mut cur)?;
                let title = read_string_cur(&mut cur)?;
                let pos = read_block_pos(&mut cur)?;
                let direction = read_u8(&mut cur)?;
                Ok(Self::SpawnPainting {
                    entity_id,
                    title,
                    pos,
                    direction,
                })
            }
            0x11 => {
                let entity_id = read_varint(&mut cur)?;
                let x_fixed = read_i32(&mut cur)?;
                let y_fixed = read_i32(&mut cur)?;
                let z_fixed = read_i32(&mut cur)?;
                let count = read_i16(&mut cur)?;
                Ok(Self::SpawnXpOrb {
                    entity_id,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    count,
                })
            }
            0x12 => {
                let entity_id = read_varint(&mut cur)?;
                let vx = read_i16(&mut cur)?;
                let vy = read_i16(&mut cur)?;
                let vz = read_i16(&mut cur)?;
                Ok(Self::EntityVelocity {
                    entity_id,
                    vx,
                    vy,
                    vz,
                })
            }
            0x13 => {
                let count = read_varint(&mut cur)?;
                if !(0..=1_048_576).contains(&count) {
                    return Err(ProtoError::InvalidLength(count));
                }
                let cap = (count as usize).min(remaining_bytes(&cur));
                let mut ids = Vec::with_capacity(cap);
                for _ in 0..count {
                    ids.push(read_varint(&mut cur)?);
                }
                Ok(Self::DestroyEntities(ids))
            }
            0x14 => {
                let entity_id = read_varint(&mut cur)?;
                Ok(Self::EntityIdle { entity_id })
            }
            0x15 => {
                let entity_id = read_varint(&mut cur)?;
                let dx = read_i8(&mut cur)?;
                let dy = read_i8(&mut cur)?;
                let dz = read_i8(&mut cur)?;
                let on_ground = read_bool(&mut cur)?;
                Ok(Self::EntityRelMove {
                    entity_id,
                    dx,
                    dy,
                    dz,
                    on_ground,
                })
            }
            0x16 => {
                let entity_id = read_varint(&mut cur)?;
                let yaw = read_i8(&mut cur)?;
                let pitch = read_i8(&mut cur)?;
                let on_ground = read_bool(&mut cur)?;
                Ok(Self::EntityLook {
                    entity_id,
                    yaw,
                    pitch,
                    on_ground,
                })
            }
            0x17 => {
                let entity_id = read_varint(&mut cur)?;
                let dx = read_i8(&mut cur)?;
                let dy = read_i8(&mut cur)?;
                let dz = read_i8(&mut cur)?;
                let yaw = read_i8(&mut cur)?;
                let pitch = read_i8(&mut cur)?;
                let on_ground = read_bool(&mut cur)?;
                Ok(Self::EntityLookMove {
                    entity_id,
                    dx,
                    dy,
                    dz,
                    yaw,
                    pitch,
                    on_ground,
                })
            }
            0x18 => {
                let entity_id = read_varint(&mut cur)?;
                let x_fixed = read_i32(&mut cur)?;
                let y_fixed = read_i32(&mut cur)?;
                let z_fixed = read_i32(&mut cur)?;
                let yaw = read_i8(&mut cur)?;
                let pitch = read_i8(&mut cur)?;
                let on_ground = read_bool(&mut cur)?;
                Ok(Self::EntityTeleport {
                    entity_id,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    yaw,
                    pitch,
                    on_ground,
                })
            }
            0x19 => {
                let entity_id = read_varint(&mut cur)?;
                let head_yaw = read_i8(&mut cur)?;
                Ok(Self::EntityHeadLook {
                    entity_id,
                    head_yaw,
                })
            }
            0x1A => {
                let entity_id = read_i32(&mut cur)?;
                let status = read_i8(&mut cur)?;
                Ok(Self::EntityStatus { entity_id, status })
            }
            0x1B => {
                let entity_id = read_i32(&mut cur)?;
                let vehicle_id = read_i32(&mut cur)?;
                let leash = read_bool(&mut cur)?;
                Ok(Self::EntityAttach {
                    entity_id,
                    vehicle_id,
                    leash,
                })
            }
            0x1C => {
                let entity_id = read_varint(&mut cur)?;
                let entries = read_entity_metadata(&mut cur)?;
                Ok(Self::EntityMetadata { entity_id, entries })
            }
            0x1D => {
                let entity_id = read_varint(&mut cur)?;
                let effect_id = read_i8(&mut cur)?;
                let amplifier = read_i8(&mut cur)?;
                let duration = read_varint(&mut cur)?;
                // Vanilla S1DPacketEntityEffect.java:29 writes `(byte)(isShowParticles ? 1 : 0)`.
                // Therefore `1` on the wire means SHOW particles (`hide_particles = false`) and
                // `0` means HIDE particles (`hide_particles = true`).
                let hide_particles = !read_bool(&mut cur)?;
                Ok(Self::EntityEffect {
                    entity_id,
                    effect_id,
                    amplifier,
                    duration,
                    hide_particles,
                })
            }
            0x1E => {
                let entity_id = read_varint(&mut cur)?;
                // Vanilla S1EPacketRemoveEntityEffect.java:24 reads an unsigned byte (`0..=255`).
                // Stored in `i8` for backwards compatibility; use `ServerPacket::effect_id_u8()`
                // to read the full unsigned `0..=255` value.
                let effect_id = read_u8(&mut cur)? as i8;
                Ok(Self::RemoveEntityEffect {
                    entity_id,
                    effect_id,
                })
            }
            0x1F => {
                let bar = read_f32(&mut cur)?;
                let level = read_varint(&mut cur)?;
                let total_exp = read_varint(&mut cur)?;
                Ok(Self::SetExperience {
                    bar,
                    level,
                    total_exp,
                })
            }
            0x20 => {
                let entity_id = read_varint(&mut cur)?;
                let prop_count = read_i32(&mut cur)?;
                if !(0..=65_536).contains(&prop_count) {
                    return Err(ProtoError::InvalidLength(prop_count));
                }
                // Minimum wire size per property: 1 (empty key len) + 8 (f64) + 1 (mod_count=0) = 10 bytes.
                let prop_cap = (prop_count as usize).min(remaining_bytes(&cur) / 10);
                let mut properties = Vec::with_capacity(prop_cap);
                for _ in 0..prop_count {
                    let key = read_string_cur(&mut cur)?;
                    let base_value = read_f64(&mut cur)?;
                    let mod_count = read_varint(&mut cur)?;
                    if !(0..=65_536).contains(&mod_count) {
                        return Err(ProtoError::InvalidLength(mod_count));
                    }
                    // Each modifier is 16 (UUID) + 8 (f64) + 1 (i8) = 25 bytes.
                    let mod_cap = (mod_count as usize).min(remaining_bytes(&cur) / 25);
                    let mut modifiers = Vec::with_capacity(mod_cap);
                    for _ in 0..mod_count {
                        let uuid = read_uuid(&mut cur)?;
                        let amount = read_f64(&mut cur)?;
                        let operation = read_i8(&mut cur)?;
                        modifiers.push(EntityAttributeModifier {
                            uuid,
                            amount,
                            operation,
                        });
                    }
                    properties.push(EntityProperty {
                        key,
                        base_value,
                        modifiers,
                    });
                }
                Ok(Self::EntityProperties {
                    entity_id,
                    properties,
                })
            }
            0x21 => {
                let chunk_x = read_i32(&mut cur)?;
                let chunk_z = read_i32(&mut cur)?;
                let ground_up = read_bool(&mut cur)?;
                let bitmask = read_u16(&mut cur)?;
                let data = read_byte_array(&mut cur)?;
                Ok(Self::ChunkData {
                    chunk_x,
                    chunk_z,
                    ground_up,
                    bitmask,
                    data,
                })
            }
            0x22 => {
                let chunk_x = read_i32(&mut cur)?;
                let chunk_z = read_i32(&mut cur)?;
                let count = read_varint(&mut cur)?;
                if !(0..=65_536).contains(&count) {
                    return Err(ProtoError::InvalidLength(count));
                }
                // Each record is at least 3 bytes (u16 crammed + 1-byte VarInt state).
                let cap = (count as usize).min(remaining_bytes(&cur) / 3);
                let mut records = Vec::with_capacity(cap);
                for _ in 0..count {
                    let crammed = read_u16(&mut cur)?;
                    let state_id = read_varint(&mut cur)? as u16;
                    let local_x = ((crammed >> 12) & 0x0F) as u8;
                    let local_z = ((crammed >> 8) & 0x0F) as u8;
                    let y = (crammed & 0xFF) as u8;
                    records.push(BlockChangeRecord {
                        local_x,
                        y,
                        local_z,
                        state_id,
                    });
                }
                Ok(Self::MultiBlockChange {
                    chunk_x,
                    chunk_z,
                    records,
                })
            }
            0x23 => {
                let pos = read_block_pos(&mut cur)?;
                let state_id = read_varint(&mut cur)? as u16;
                Ok(Self::BlockChange { pos, state_id })
            }
            0x24 => {
                let pos = read_block_pos(&mut cur)?;
                let byte1 = read_u8(&mut cur)?;
                let byte2 = read_u8(&mut cur)?;
                let block_id = read_varint(&mut cur)? & 0x0FFF;
                Ok(Self::BlockAction {
                    pos,
                    byte1,
                    byte2,
                    block_id,
                })
            }
            0x25 => {
                let breaker_id = read_varint(&mut cur)?;
                let pos = read_block_pos(&mut cur)?;
                // Vanilla S25PacketBlockBreakAnim.java:27 reads an unsigned byte (`0..=255`).
                // Stored in `i8` for backwards compatibility; use `ServerPacket::destroy_stage_u8()`
                // to read the full unsigned `0..=255` value.
                let destroy_stage = read_u8(&mut cur)? as i8;
                Ok(Self::BlockBreakAnim {
                    breaker_id,
                    pos,
                    destroy_stage,
                })
            }
            0x26 => {
                let has_sky = read_bool(&mut cur)?;
                let count = read_varint(&mut cur)?;
                if !(0..=4_096).contains(&count) {
                    return Err(ProtoError::InvalidLength(count));
                }
                // Minimum wire size per chunk column: 10-byte header + 256-byte biomes = 266 bytes.
                let cap = (count as usize).min(remaining_bytes(&cur) / 266);
                let mut headers = Vec::with_capacity(cap);
                for _ in 0..count {
                    let chunk_x = read_i32(&mut cur)?;
                    let chunk_z = read_i32(&mut cur)?;
                    let bitmask = read_u16(&mut cur)?;
                    headers.push((chunk_x, chunk_z, bitmask));
                }
                let mut chunks = Vec::with_capacity(headers.len());
                for (chunk_x, chunk_z, bitmask) in headers {
                    let sections = bitmask.count_ones() as usize;
                    let data_len = chunk_data_byte_len(sections, has_sky, true);
                    if data_len > remaining_bytes(&cur) {
                        return Err(ProtoError::Io(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "truncated S26PacketMapChunkBulk chunk column data",
                        )));
                    }
                    let mut data = vec![0u8; data_len];
                    cur.read_exact(&mut data)?;
                    chunks.push(BulkChunkData {
                        chunk_x,
                        chunk_z,
                        bitmask,
                        data,
                    });
                }
                Ok(Self::MapChunkBulk { has_sky, chunks })
            }
            0x27 => {
                let x = read_f32(&mut cur)?;
                let y = read_f32(&mut cur)?;
                let z = read_f32(&mut cur)?;
                let radius = read_f32(&mut cur)?;
                let count = read_i32(&mut cur)?;
                if !(0..=1_048_576).contains(&count) {
                    return Err(ProtoError::InvalidLength(count));
                }
                let cap = (count as usize).min(remaining_bytes(&cur) / 3);
                let mut affected_blocks = Vec::with_capacity(cap);
                for _ in 0..count {
                    let dx = read_i8(&mut cur)?;
                    let dy = read_i8(&mut cur)?;
                    let dz = read_i8(&mut cur)?;
                    affected_blocks.push((dx, dy, dz));
                }
                let player_motion = [
                    read_f32(&mut cur)?,
                    read_f32(&mut cur)?,
                    read_f32(&mut cur)?,
                ];
                Ok(Self::Explosion {
                    x,
                    y,
                    z,
                    radius,
                    affected_blocks,
                    player_motion,
                })
            }
            0x28 => {
                let effect_id = read_i32(&mut cur)?;
                let pos = read_block_pos(&mut cur)?;
                let data = read_i32(&mut cur)?;
                let disable_relative_volume = read_bool(&mut cur)?;
                Ok(Self::Effect {
                    effect_id,
                    pos,
                    data,
                    disable_relative_volume,
                })
            }
            0x29 => {
                let sound_name = read_string_cur(&mut cur)?;
                let x_fixed8 = read_i32(&mut cur)?;
                let y_fixed8 = read_i32(&mut cur)?;
                let z_fixed8 = read_i32(&mut cur)?;
                let volume = read_f32(&mut cur)?;
                let pitch = read_u8(&mut cur)?;
                Ok(Self::SoundEffect {
                    sound_name,
                    x_fixed8,
                    y_fixed8,
                    z_fixed8,
                    volume,
                    pitch,
                })
            }
            0x2A => {
                let particle_id = read_i32(&mut cur)?;
                let long_distance = read_bool(&mut cur)?;
                let x = read_f32(&mut cur)?;
                let y = read_f32(&mut cur)?;
                let z = read_f32(&mut cur)?;
                let offset_x = read_f32(&mut cur)?;
                let offset_y = read_f32(&mut cur)?;
                let offset_z = read_f32(&mut cur)?;
                let particle_data = read_f32(&mut cur)?;
                let count = read_i32(&mut cur)?;
                let arg_count = match particle_id {
                    36 => 2,
                    37 | 38 => 1,
                    _ => 0,
                };
                let mut extra_args = Vec::with_capacity(arg_count);
                for _ in 0..arg_count {
                    extra_args.push(read_varint(&mut cur)?);
                }
                Ok(Self::Particles {
                    particle_id,
                    long_distance,
                    x,
                    y,
                    z,
                    offset_x,
                    offset_y,
                    offset_z,
                    particle_data,
                    count,
                    extra_args,
                })
            }
            0x2B => {
                let reason = read_u8(&mut cur)?;
                let value = read_f32(&mut cur)?;
                Ok(Self::ChangeGameState { reason, value })
            }
            0x2C => {
                let entity_id = read_varint(&mut cur)?;
                let kind = read_i8(&mut cur)?;
                let x_fixed = read_i32(&mut cur)?;
                let y_fixed = read_i32(&mut cur)?;
                let z_fixed = read_i32(&mut cur)?;
                Ok(Self::SpawnGlobalEntity {
                    entity_id,
                    kind,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                })
            }
            0x2D => {
                let window_id = read_u8(&mut cur)?;
                let window_type = read_string_cur(&mut cur)?;
                let title_json = read_string_cur(&mut cur)?;
                let slot_count = read_u8(&mut cur)?;
                let entity_id = if window_type == "EntityHorse" {
                    Some(read_i32(&mut cur)?)
                } else {
                    None
                };
                Ok(Self::OpenWindow {
                    window_id,
                    window_type,
                    title_json,
                    slot_count,
                    entity_id,
                })
            }
            0x2E => Ok(Self::CloseWindow(read_u8(&mut cur)?)),
            0x2F => {
                let window_id = read_i8(&mut cur)?;
                let slot = read_i16(&mut cur)?;
                let item = read_item_stack(&mut cur)?;
                Ok(Self::SetSlot {
                    window_id,
                    slot,
                    item,
                })
            }
            0x30 => {
                let window_id = read_u8(&mut cur)?;
                let count = read_i16(&mut cur)?;
                if count < 0 {
                    return Err(ProtoError::InvalidLength(i32::from(count)));
                }
                // Minimum wire size per slot is 2 bytes (-1i16 empty slot).
                let cap = (count as usize).min(remaining_bytes(&cur) / 2);
                let mut items = Vec::with_capacity(cap);
                for _ in 0..count {
                    items.push(read_item_stack(&mut cur)?);
                }
                Ok(Self::WindowItems { window_id, items })
            }
            0x31 => {
                let window_id = read_u8(&mut cur)?;
                let property = read_i16(&mut cur)?;
                let value = read_i16(&mut cur)?;
                Ok(Self::WindowProperty {
                    window_id,
                    property,
                    value,
                })
            }
            0x32 => {
                let window_id = read_u8(&mut cur)?;
                let action_number = read_i16(&mut cur)?;
                let accepted = read_bool(&mut cur)?;
                Ok(Self::ConfirmTransaction {
                    window_id,
                    action_number,
                    accepted,
                })
            }
            0x33 => {
                let pos = read_block_pos(&mut cur)?;
                let lines_json = [
                    read_string_cur(&mut cur)?,
                    read_string_cur(&mut cur)?,
                    read_string_cur(&mut cur)?,
                    read_string_cur(&mut cur)?,
                ];
                Ok(Self::UpdateSign { pos, lines_json })
            }
            0x34 => {
                let map_id = read_varint(&mut cur)?;
                let scale = read_i8(&mut cur)?;
                let pos = cur.position() as usize;
                let raw_tail = payload.get(pos..).unwrap_or(&[]).to_vec();
                Ok(Self::MapData {
                    map_id,
                    scale,
                    raw_tail,
                })
            }
            0x35 => {
                let pos = read_block_pos(&mut cur)?;
                let action = read_u8(&mut cur)?;
                let nbt = read_optional_nbt(&mut cur)?;
                Ok(Self::UpdateTileEntity { pos, action, nbt })
            }
            0x36 => Ok(Self::SignEditorOpen(read_block_pos(&mut cur)?)),
            0x37 => {
                let count = read_varint(&mut cur)?;
                if !(0..=65_536).contains(&count) {
                    return Err(ProtoError::InvalidLength(count));
                }
                let cap = (count as usize).min(remaining_bytes(&cur) / 2);
                let mut stats = Vec::with_capacity(cap);
                for _ in 0..count {
                    let name = read_string_cur(&mut cur)?;
                    let value = read_varint(&mut cur)?;
                    stats.push((name, value));
                }
                Ok(Self::Statistics(stats))
            }
            0x38 => {
                let action = read_varint(&mut cur)?;
                let count = read_varint(&mut cur)?;
                if !(0..=65_536).contains(&count) {
                    return Err(ProtoError::InvalidLength(count));
                }
                // Each entry starts with a 16-byte UUID.
                let cap = (count as usize).min(remaining_bytes(&cur) / 16);
                let mut entries = Vec::with_capacity(cap);
                for _ in 0..count {
                    let uuid = read_uuid(&mut cur)?;
                    let mut name = None;
                    let mut properties = Vec::new();
                    let mut gamemode = None;
                    let mut ping = None;
                    let mut display_name = None;
                    match action {
                        0 => {
                            name = Some(read_string_cur(&mut cur)?);
                            let prop_count = read_varint(&mut cur)?;
                            if !(0..=65_536).contains(&prop_count) {
                                return Err(ProtoError::InvalidLength(prop_count));
                            }
                            // Minimum wire size per property: 1 (name len) + 1 (val len) + 1 (signed bool) = 3 bytes.
                            let prop_cap = (prop_count as usize).min(remaining_bytes(&cur) / 3);
                            properties.reserve(prop_cap);
                            for _ in 0..prop_count {
                                let prop_name = read_string_cur(&mut cur)?;
                                let prop_val = read_string_cur(&mut cur)?;
                                let sig = if read_bool(&mut cur)? {
                                    Some(read_string_cur(&mut cur)?)
                                } else {
                                    None
                                };
                                properties.push((prop_name, prop_val, sig));
                            }
                            gamemode = Some(read_varint(&mut cur)?);
                            ping = Some(read_varint(&mut cur)?);
                            if read_bool(&mut cur)? {
                                display_name = Some(read_string_cur(&mut cur)?);
                            }
                        }
                        1 => {
                            gamemode = Some(read_varint(&mut cur)?);
                        }
                        2 => {
                            ping = Some(read_varint(&mut cur)?);
                        }
                        3 => {
                            if read_bool(&mut cur)? {
                                display_name = Some(read_string_cur(&mut cur)?);
                            }
                        }
                        4 => {}
                        other => {
                            return Err(ProtoError::InvalidPacket(format!(
                                "unknown S38PacketPlayerListItem action: {other}"
                            )));
                        }
                    }
                    entries.push(PlayerListEntry {
                        uuid,
                        name,
                        properties,
                        gamemode,
                        ping,
                        display_name,
                    });
                }
                Ok(Self::PlayerListUpdate { action, entries })
            }
            0x39 => {
                let flags = read_u8(&mut cur)?;
                let fly_speed = read_f32(&mut cur)?;
                let walk_speed = read_f32(&mut cur)?;
                Ok(Self::PlayerAbilities {
                    flags,
                    fly_speed,
                    walk_speed,
                })
            }
            0x3A => {
                let count = read_varint(&mut cur)?;
                if !(0..=65_536).contains(&count) {
                    return Err(ProtoError::InvalidLength(count));
                }
                let cap = (count as usize).min(remaining_bytes(&cur));
                let mut matches = Vec::with_capacity(cap);
                for _ in 0..count {
                    matches.push(read_string_cur(&mut cur)?);
                }
                Ok(Self::TabComplete(matches))
            }
            0x3B => {
                let name = read_string_cur(&mut cur)?;
                let mode = read_i8(&mut cur)?;
                let (value, render_type) = if mode == 0 || mode == 2 {
                    (
                        Some(read_string_cur(&mut cur)?),
                        Some(read_string_cur(&mut cur)?),
                    )
                } else {
                    (None, None)
                };
                Ok(Self::ScoreboardObjective {
                    name,
                    mode,
                    value,
                    render_type,
                })
            }
            0x3C => {
                let item_name = read_string_cur(&mut cur)?;
                let action_raw = read_varint(&mut cur)?;
                if !(0..=1).contains(&action_raw) {
                    return Err(ProtoError::InvalidPacket(format!(
                        "unknown S3CPacketUpdateScore action: {action_raw}"
                    )));
                }
                let action = action_raw as i8;
                let objective_name = read_string_cur(&mut cur)?;
                let value = if action != 1 {
                    read_varint(&mut cur)?
                } else {
                    0
                };
                Ok(Self::UpdateScore {
                    item_name,
                    action,
                    objective_name,
                    value,
                })
            }
            0x3D => {
                let position = read_i8(&mut cur)?;
                let score_name = read_string_cur(&mut cur)?;
                Ok(Self::DisplayScoreboard {
                    position,
                    score_name,
                })
            }
            0x3E => {
                let name = read_string_cur(&mut cur)?;
                let mode = read_i8(&mut cur)?;
                let (display_name, prefix, suffix, friendly_flags, name_tag_visibility, color) =
                    if mode == 0 || mode == 2 {
                        let display_name = Some(read_string_cur(&mut cur)?);
                        let prefix = Some(read_string_cur(&mut cur)?);
                        let suffix = Some(read_string_cur(&mut cur)?);
                        let friendly_flags = read_u8(&mut cur)?;
                        let name_tag_visibility = Some(read_string_cur(&mut cur)?);
                        let color = read_i8(&mut cur)?;
                        (
                            display_name,
                            prefix,
                            suffix,
                            friendly_flags,
                            name_tag_visibility,
                            color,
                        )
                    } else {
                        (None, None, None, 0, None, -1)
                    };
                let players = if mode == 0 || mode == 3 || mode == 4 {
                    let count = read_varint(&mut cur)?;
                    if !(0..=65_536).contains(&count) {
                        return Err(ProtoError::InvalidLength(count));
                    }
                    let cap = (count as usize).min(remaining_bytes(&cur));
                    let mut list = Vec::with_capacity(cap);
                    for _ in 0..count {
                        list.push(read_string_cur(&mut cur)?);
                    }
                    list
                } else {
                    Vec::new()
                };
                Ok(Self::Teams {
                    name,
                    mode,
                    display_name,
                    prefix,
                    suffix,
                    friendly_flags,
                    name_tag_visibility,
                    color,
                    players,
                })
            }
            0x3F => {
                let channel = read_string_cur(&mut cur)?;
                let pos = cur.position() as usize;
                let remaining = payload.len().saturating_sub(pos);
                if remaining > 1_048_576 {
                    return Err(ProtoError::InvalidLength(
                        remaining.min(i32::MAX as usize) as i32,
                    ));
                }
                let data = payload.get(pos..).unwrap_or(&[]).to_vec();
                Ok(Self::CustomPayload { channel, data })
            }
            0x40 => Ok(Self::Disconnect(read_string_cur(&mut cur)?)),
            0x41 => Ok(Self::ServerDifficulty(read_u8(&mut cur)?)),
            0x42 => {
                let event = read_varint(&mut cur)?;
                let pos = cur.position() as usize;
                let raw_tail = payload.get(pos..).unwrap_or(&[]).to_vec();
                Ok(Self::CombatEvent { event, raw_tail })
            }
            0x43 => Ok(Self::Camera(read_varint(&mut cur)?)),
            0x44 => {
                let action = read_varint(&mut cur)?;
                let pos = cur.position() as usize;
                let raw_tail = payload.get(pos..).unwrap_or(&[]).to_vec();
                Ok(Self::WorldBorder { action, raw_tail })
            }
            0x45 => {
                let action = read_varint(&mut cur)?;
                match action {
                    0 | 1 => {
                        let text_json = Some(read_string_cur(&mut cur)?);
                        Ok(Self::Title {
                            action,
                            text_json,
                            fade_in: 0,
                            stay: 0,
                            fade_out: 0,
                        })
                    }
                    2 => {
                        let fade_in = read_i32(&mut cur)?;
                        let stay = read_i32(&mut cur)?;
                        let fade_out = read_i32(&mut cur)?;
                        Ok(Self::Title {
                            action,
                            text_json: None,
                            fade_in,
                            stay,
                            fade_out,
                        })
                    }
                    3 | 4 => Ok(Self::Title {
                        action,
                        text_json: None,
                        fade_in: 0,
                        stay: 0,
                        fade_out: 0,
                    }),
                    other => Err(ProtoError::InvalidPacket(format!(
                        "unknown S45PacketTitle action: {other}"
                    ))),
                }
            }
            0x46 => Ok(Self::SetCompression(read_varint(&mut cur)?)),
            0x47 => {
                let header_json = read_string_cur(&mut cur)?;
                let footer_json = read_string_cur(&mut cur)?;
                Ok(Self::PlayerListHeaderFooter {
                    header_json,
                    footer_json,
                })
            }
            0x48 => {
                let url = read_string_cur(&mut cur)?;
                let hash = read_string_cur(&mut cur)?;
                Ok(Self::ResourcePackSend { url, hash })
            }
            0x49 => {
                let entity_id = read_varint(&mut cur)?;
                let nbt = read_optional_nbt(&mut cur)?;
                Ok(Self::UpdateEntityNbt { entity_id, nbt })
            }
            id => Ok(Self::Unknown {
                id,
                len: payload.len(),
            }),
        }
    }

    /// Return the unsigned byte (`0..=255`) potion effect ID for `S1DPacketEntityEffect` or
    /// `S1EPacketRemoveEntityEffect` (matching vanilla `PacketBuffer.readUnsignedByte()`).
    pub const fn effect_id_u8(&self) -> Option<u8> {
        match *self {
            Self::EntityEffect { effect_id, .. } | Self::RemoveEntityEffect { effect_id, .. } => {
                Some(effect_id as u8)
            }
            _ => None,
        }
    }

    /// Return the unsigned byte (`0..=255`) block destroy stage for `S25PacketBlockBreakAnim`
    /// (matching vanilla `S25PacketBlockBreakAnim.java:27` `readUnsignedByte()`).
    pub const fn destroy_stage_u8(&self) -> Option<u8> {
        match *self {
            Self::BlockBreakAnim { destroy_stage, .. } => Some(destroy_stage as u8),
            _ => None,
        }
    }

    /// Decode a `ServerPacket::WorldBorder` payload tail into a structured [`WorldBorderEvent`].
    pub fn world_border_event(&self) -> Option<WorldBorderEvent> {
        match self {
            Self::WorldBorder { action, raw_tail } => decode_world_border_tail(*action, raw_tail),
            _ => None,
        }
    }

    /// Decode a `ServerPacket::MapData` payload tail into a structured [`MapDataTail`].
    pub fn map_data_tail(&self) -> Option<MapDataTail> {
        match self {
            Self::MapData { raw_tail, .. } => decode_s34_maps_tail(raw_tail),
            _ => None,
        }
    }

    /// Decode a `ServerPacket::CombatEvent` payload tail into a structured [`CombatEvent`].
    pub fn combat_event(&self) -> Option<CombatEvent> {
        match self {
            Self::CombatEvent { event, raw_tail } => decode_s42_combat_event_tail(*event, raw_tail),
            _ => None,
        }
    }
}

impl ClientPacket {
    /// Protocol 47 Play-state serverbound packet ID.
    pub const fn packet_id(&self) -> i32 {
        match self {
            Self::KeepAlive(_) => 0x00,
            Self::ChatMessage(_) => 0x01,
            Self::UseEntity { .. } | Self::UseEntityAt { .. } => 0x02,
            Self::PlayerOnGround(_) => 0x03,
            Self::PlayerPosition { .. } => 0x04,
            Self::PlayerLook { .. } => 0x05,
            Self::PlayerPosLook { .. } => 0x06,
            Self::PlayerDigging { .. } => 0x07,
            Self::PlayerBlockPlacement { .. } | Self::PlayerBlockPlacementStack { .. } => 0x08,
            Self::HeldItemChange(_) => 0x09,
            Self::Animation => 0x0A,
            Self::EntityAction { .. } => 0x0B,
            Self::SteerVehicle { .. } => 0x0C,
            Self::CloseWindow(_) => 0x0D,
            Self::ClickWindow { .. } => 0x0E,
            Self::ConfirmTransaction { .. } => 0x0F,
            Self::CreativeInventoryAction { .. } => 0x10,
            Self::EnchantItem { .. } => 0x11,
            Self::UpdateSign { .. } => 0x12,
            Self::PlayerAbilities { .. } => 0x13,
            Self::TabComplete { .. } => 0x14,
            Self::ClientSettings { .. } => 0x15,
            Self::ClientStatus(_) => 0x16,
            Self::CustomPayload { .. } => 0x17,
            Self::Spectate(_) => 0x18,
            Self::ResourcePackStatus { .. } => 0x19,
        }
    }

    /// Encode this packet's payload bytes (without packet ID or frame length).
    pub fn encode_payload(&self) -> io::Result<Vec<u8>> {
        let mut buf = Vec::new();
        match self {
            Self::KeepAlive(id) => {
                write_varint(&mut buf, *id)?;
            }
            Self::ChatMessage(msg) => {
                // Vanilla C01PacketChatMessage truncates to 100 UTF-16 code units (`readStringFromBuffer(100)`).
                write_string(&mut buf, truncate_utf16(msg, 100))?;
            }
            Self::UseEntity { target_id, action } => {
                write_varint(&mut buf, *target_id)?;
                write_varint(&mut buf, *action)?;
                if *action == 2 {
                    // C02PacketUseEntity.Action.INTERACT_AT requires 3 floats (hitVec) on the wire.
                    buf.write_all(&0.0f32.to_be_bytes())?;
                    buf.write_all(&0.0f32.to_be_bytes())?;
                    buf.write_all(&0.0f32.to_be_bytes())?;
                }
            }
            Self::UseEntityAt {
                target_id,
                hit_x,
                hit_y,
                hit_z,
            } => {
                write_varint(&mut buf, *target_id)?;
                write_varint(&mut buf, 2)?;
                buf.write_all(&hit_x.to_be_bytes())?;
                buf.write_all(&hit_y.to_be_bytes())?;
                buf.write_all(&hit_z.to_be_bytes())?;
            }
            Self::PlayerOnGround(on_ground) => {
                buf.write_all(&[u8::from(*on_ground)])?;
            }
            Self::PlayerPosition { x, y, z, on_ground } => {
                buf.write_all(&x.to_be_bytes())?;
                buf.write_all(&y.to_be_bytes())?;
                buf.write_all(&z.to_be_bytes())?;
                buf.write_all(&[u8::from(*on_ground)])?;
            }
            Self::PlayerLook {
                yaw,
                pitch,
                on_ground,
            } => {
                buf.write_all(&yaw.to_be_bytes())?;
                buf.write_all(&pitch.to_be_bytes())?;
                buf.write_all(&[u8::from(*on_ground)])?;
            }
            Self::PlayerPosLook {
                x,
                y,
                z,
                yaw,
                pitch,
                on_ground,
            } => {
                buf.write_all(&x.to_be_bytes())?;
                buf.write_all(&y.to_be_bytes())?;
                buf.write_all(&z.to_be_bytes())?;
                buf.write_all(&yaw.to_be_bytes())?;
                buf.write_all(&pitch.to_be_bytes())?;
                buf.write_all(&[u8::from(*on_ground)])?;
            }
            Self::PlayerDigging { status, pos, face } => {
                write_varint(&mut buf, i32::from(*status))?;
                buf.write_all(&pos.to_long_189().to_be_bytes())?;
                buf.write_all(&[*face as u8])?;
            }
            Self::PlayerBlockPlacement {
                pos,
                face,
                held_item_id,
                cursor_x,
                cursor_y,
                cursor_z,
            } => {
                buf.write_all(&pos.to_long_189().to_be_bytes())?;
                buf.write_all(&[*face as u8])?;
                if *held_item_id < 0 {
                    buf.write_all(&(-1i16).to_be_bytes())?;
                } else {
                    buf.write_all(&held_item_id.to_be_bytes())?;
                    buf.write_all(&[1u8])?;
                    buf.write_all(&0i16.to_be_bytes())?;
                    buf.write_all(&[0u8])?;
                }
                buf.write_all(&[*cursor_x, *cursor_y, *cursor_z])?;
            }
            Self::PlayerBlockPlacementStack {
                pos,
                face,
                held_item,
                cursor_x,
                cursor_y,
                cursor_z,
            } => {
                buf = encode_block_placement_stack(
                    *pos,
                    *face,
                    held_item.as_ref(),
                    *cursor_x,
                    *cursor_y,
                    *cursor_z,
                )?;
            }
            Self::HeldItemChange(slot) => {
                buf.write_all(&slot.to_be_bytes())?;
            }
            Self::Animation => {}
            Self::EntityAction {
                entity_id,
                action_id,
                action_param,
            } => {
                write_varint(&mut buf, *entity_id)?;
                write_varint(&mut buf, *action_id)?;
                write_varint(&mut buf, *action_param)?;
            }
            Self::SteerVehicle {
                sideways,
                forward,
                flags,
            } => {
                buf.write_all(&sideways.to_be_bytes())?;
                buf.write_all(&forward.to_be_bytes())?;
                buf.write_all(&[*flags])?;
            }
            Self::CloseWindow(window_id) => {
                buf.write_all(&[*window_id])?;
            }
            Self::ClickWindow {
                window_id,
                slot,
                button,
                action_number,
                mode,
                clicked_item,
            } => {
                buf.write_all(&[*window_id])?;
                buf.write_all(&slot.to_be_bytes())?;
                buf.write_all(&[*button as u8])?;
                buf.write_all(&action_number.to_be_bytes())?;
                buf.write_all(&[*mode as u8])?;
                write_item_stack(&mut buf, clicked_item.as_ref()).map_err(nbt_err_to_io)?;
            }
            Self::ConfirmTransaction {
                window_id,
                action_number,
                accepted,
            } => {
                buf.write_all(&[*window_id])?;
                buf.write_all(&action_number.to_be_bytes())?;
                buf.write_all(&[u8::from(*accepted)])?;
            }
            Self::CreativeInventoryAction { slot, item } => {
                buf.write_all(&slot.to_be_bytes())?;
                write_item_stack(&mut buf, item.as_ref()).map_err(nbt_err_to_io)?;
            }
            Self::EnchantItem {
                window_id,
                enchantment,
            } => {
                buf.write_all(&[*window_id, *enchantment as u8])?;
            }
            Self::UpdateSign { pos, lines_json } => {
                buf.write_all(&pos.to_long_189().to_be_bytes())?;
                for line in lines_json {
                    // Vanilla C12PacketUpdateSign.java:28 reads each JSON line via `readStringFromBuffer(384)`.
                    write_string(&mut buf, truncate_utf16(line, 384))?;
                }
            }
            Self::PlayerAbilities {
                flags,
                fly_speed,
                walk_speed,
            } => {
                buf.write_all(&[*flags])?;
                buf.write_all(&fly_speed.to_be_bytes())?;
                buf.write_all(&walk_speed.to_be_bytes())?;
            }
            Self::TabComplete {
                text,
                looked_at_block,
            } => {
                write_string(&mut buf, truncate_utf16(text, 32_767))?;
                match looked_at_block {
                    Some(pos) => {
                        buf.write_all(&[1u8])?;
                        buf.write_all(&pos.to_long_189().to_be_bytes())?;
                    }
                    None => {
                        buf.write_all(&[0u8])?;
                    }
                }
            }
            Self::ClientSettings {
                locale,
                view_distance,
                chat_mode,
                chat_colors,
                displayed_skin_parts,
            } => {
                // Vanilla C15PacketClientSettings.java:29 reads locale via `readStringFromBuffer(7)`.
                write_string(&mut buf, truncate_utf16(locale, 7))?;
                buf.write_all(&[*view_distance as u8])?;
                buf.write_all(&[*chat_mode as u8])?;
                buf.write_all(&[u8::from(*chat_colors)])?;
                buf.write_all(&[*displayed_skin_parts])?;
            }
            Self::ClientStatus(status) => {
                write_varint(&mut buf, *status)?;
            }
            Self::CustomPayload { channel, data } => {
                if channel.encode_utf16().count() > 20 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "C17PacketCustomPayload channel exceeds 20 UTF-16 code units",
                    ));
                }
                if data.len() > 32_767 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "C17PacketCustomPayload payload exceeds 32767 bytes",
                    ));
                }
                write_string(&mut buf, channel)?;
                buf.write_all(data)?;
            }
            Self::Spectate(uuid) => {
                buf.write_all(uuid)?;
            }
            Self::ResourcePackStatus { hash, result } => {
                // Vanilla C19PacketResourcePackStatus truncates hash to 40 UTF-16 code units.
                write_string(&mut buf, truncate_utf16(hash, 40))?;
                write_varint(&mut buf, *result)?;
            }
        }
        Ok(buf)
    }

    /// Encode this packet into `(packet_id, payload_bytes)`.
    pub fn encode(&self) -> io::Result<(i32, Vec<u8>)> {
        Ok((self.packet_id(), self.encode_payload()?))
    }
}

/// Build a Protocol 47 `C17PacketCustomPayload` (`MC|ItemName`) for anvil item renaming.
pub fn c17_item_name(name: &str) -> ClientPacket {
    let mut data = Vec::with_capacity(name.len() + 5);
    let _ = write_string(&mut data, name);
    ClientPacket::CustomPayload {
        channel: "MC|ItemName".to_owned(),
        data,
    }
}

/// Build a Protocol 47 `C17PacketCustomPayload` (`MC|Beacon`) for beacon effect selection.
pub fn c17_beacon(primary_effect: i32, secondary_effect: i32) -> ClientPacket {
    let mut data = Vec::with_capacity(8);
    data.extend_from_slice(&primary_effect.to_be_bytes());
    data.extend_from_slice(&secondary_effect.to_be_bytes());
    ClientPacket::CustomPayload {
        channel: "MC|Beacon".to_owned(),
        data,
    }
}

/// Build a Protocol 47 `C17PacketCustomPayload` (`MC|TrSel`) for villager trade selection.
pub fn c17_trade_select(slot: i32) -> ClientPacket {
    ClientPacket::CustomPayload {
        channel: "MC|TrSel".to_owned(),
        data: slot.to_be_bytes().to_vec(),
    }
}

/// Build a Protocol 47 `C17PacketCustomPayload` (`MC|BEdit` or `MC|BSign`) for editing/signing a book.
pub fn c17_book_edit(stack: &ItemStack, sign: bool) -> ClientPacket {
    let mut data = Vec::new();
    let _ = write_item_stack(&mut data, Some(stack));
    ClientPacket::CustomPayload {
        channel: if sign {
            "MC|BSign".to_owned()
        } else {
            "MC|BEdit".to_owned()
        },
        data,
    }
}

/// Build a Protocol 47 `C17PacketCustomPayload` (`MC|AdvCdm`) for updating a block command block.
pub fn c17_command_block(
    x: i32,
    y: i32,
    z: i32,
    command: &str,
    track_output: bool,
) -> ClientPacket {
    let mut data = Vec::with_capacity(1 + 12 + 5 + command.len() + 1);
    data.push(0u8); // mode 0 = TileEntityCommandBlock (block coords)
    data.extend_from_slice(&x.to_be_bytes());
    data.extend_from_slice(&y.to_be_bytes());
    data.extend_from_slice(&z.to_be_bytes());
    let _ = write_string(&mut data, command);
    data.push(u8::from(track_output));
    ClientPacket::CustomPayload {
        channel: "MC|AdvCdm".to_owned(),
        data,
    }
}

/// Decoded single villager merchant offer from `S3FPacketCustomPayload` (`MC|TrList`).
#[derive(Debug, Clone, PartialEq)]
pub struct MerchantOfferWire {
    pub buy_a: ItemStack,
    pub sell: ItemStack,
    pub buy_b: Option<ItemStack>,
    pub disabled: bool,
    pub uses: i32,
    pub max_uses: i32,
}

/// Decode a Protocol 47 `S3FPacketCustomPayload` (`MC|TrList`) buffer into `(window_id, offers)`.
///
/// Matches vanilla 1.8.9 `NetHandlerPlayClient.handleCustomPayload("MC|TrList")` and
/// `MerchantRecipeList.readFromBuf(PacketBuffer)`.
pub fn decode_s3f_trade_list(data: &[u8]) -> Option<(i32, Vec<MerchantOfferWire>)> {
    let mut cur = Cursor::new(data);
    let window_id = read_i32(&mut cur).ok()?;
    let count = read_u8(&mut cur).ok()? as usize;
    let cap = count.min(remaining_bytes(&cur) / 14);
    let mut offers = Vec::with_capacity(cap);
    for _ in 0..count {
        let buy_a = read_item_stack(&mut cur).ok()??;
        let sell = read_item_stack(&mut cur).ok()??;
        let has_second = read_bool(&mut cur).ok()?;
        let buy_b = if has_second {
            read_item_stack(&mut cur).ok()?
        } else {
            None
        };
        let disabled = read_bool(&mut cur).ok()?;
        let uses = read_i32(&mut cur).ok()?;
        let max_uses = read_i32(&mut cur).ok()?;
        offers.push(MerchantOfferWire {
            buy_a,
            sell,
            buy_b,
            disabled,
            uses,
            max_uses,
        });
    }
    Some((window_id, offers))
}

/// Decoded map icon entry from `S34PacketMaps` (`Vec4b` in vanilla 1.8.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapIconWire {
    /// Upper 4 bits of the packed byte (`(b >> 4) & 0x0F`).
    pub icon_type: u8,
    /// Lower 4 bits of the packed byte (`b & 0x0F`, 0..=15 heading).
    pub direction: u8,
    /// Map X coordinate (`-128..=127`).
    pub x: i8,
    /// Map Z coordinate (`-128..=127`).
    pub z: i8,
}

/// Decoded payload tail of `S34PacketMaps` (`0x34`, after `map_id` and `scale`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapDataTail {
    pub icons: Vec<MapIconWire>,
    /// Updated columns (`mapMaxX`). When `0`, `rows`/`x`/`z`/`data` are omitted on the wire.
    pub columns: u8,
    /// Updated rows (`mapMaxY`).
    pub rows: u8,
    /// Starting X offset (`mapMinX`).
    pub x: u8,
    /// Starting Z/Y offset (`mapMinY`).
    pub z: u8,
    /// Packed map color bytes (`columns * rows` bytes when `columns > 0`).
    pub data: Vec<u8>,
}

/// Decode the payload tail of `ServerPacket::MapData { raw_tail, .. }` according to
/// vanilla 1.8.9 `S34PacketMaps.java:45-59`.
pub fn decode_s34_maps_tail(raw_tail: &[u8]) -> Option<MapDataTail> {
    let mut cur = Cursor::new(raw_tail);
    let icon_count = read_varint(&mut cur).ok()?;
    if !(0..=65_536).contains(&icon_count) {
        return None;
    }
    let icon_cap = (icon_count as usize).min(remaining_bytes(&cur) / 3);
    let mut icons = Vec::with_capacity(icon_cap);
    for _ in 0..icon_count {
        let dir_and_type = read_u8(&mut cur).ok()?;
        let x = read_i8(&mut cur).ok()?;
        let z = read_i8(&mut cur).ok()?;
        icons.push(MapIconWire {
            icon_type: (dir_and_type >> 4) & 0x0F,
            direction: dir_and_type & 0x0F,
            x,
            z,
        });
    }
    let columns = read_u8(&mut cur).ok()?;
    let (rows, x, z, data) = if columns > 0 {
        let rows = read_u8(&mut cur).ok()?;
        let x = read_u8(&mut cur).ok()?;
        let z = read_u8(&mut cur).ok()?;
        let data = read_byte_array(&mut cur).ok()?;
        (rows, x, z, data)
    } else {
        (0, 0, 0, Vec::new())
    };
    Some(MapDataTail {
        icons,
        columns,
        rows,
        x,
        z,
        data,
    })
}

/// Decoded event from `S42PacketCombatEvent` (`0x42`, `S42PacketCombatEvent.java:36-46`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatEvent {
    /// `0` (`ENTER_COMBAT`)
    EnterCombat,
    /// `1` (`END_COMBAT`)
    EndCombat { duration: i32, entity_id: i32 },
    /// `2` (`ENTITY_DIED`)
    EntityDied {
        player_id: i32,
        entity_id: i32,
        message: String,
    },
}

/// Decode the payload tail of `ServerPacket::CombatEvent { event, raw_tail }` according to
/// vanilla 1.8.9 `S42PacketCombatEvent.java:36-46`.
pub fn decode_s42_combat_event_tail(event: i32, raw_tail: &[u8]) -> Option<CombatEvent> {
    let mut cur = Cursor::new(raw_tail);
    match event {
        0 => Some(CombatEvent::EnterCombat),
        1 => {
            let duration = read_varint(&mut cur).ok()?;
            let entity_id = read_i32(&mut cur).ok()?;
            Some(CombatEvent::EndCombat {
                duration,
                entity_id,
            })
        }
        2 => {
            let player_id = read_varint(&mut cur).ok()?;
            let entity_id = read_i32(&mut cur).ok()?;
            let message = read_string_cur(&mut cur).ok()?;
            Some(CombatEvent::EntityDied {
                player_id,
                entity_id,
                message,
            })
        }
        _ => None,
    }
}

/// Decode the payload tail of `ServerPacket::WorldBorder { action, raw_tail }` according to
/// vanilla 1.8.9 `S44PacketWorldBorder.java:36-67`.
pub fn decode_world_border_tail(action: i32, raw_tail: &[u8]) -> Option<WorldBorderEvent> {
    let mut cur = Cursor::new(raw_tail);
    match action {
        0 => Some(WorldBorderEvent::SetSize {
            diameter: read_f64(&mut cur).ok()?,
        }),
        1 => Some(WorldBorderEvent::LerpSize {
            old_diameter: read_f64(&mut cur).ok()?,
            new_diameter: read_f64(&mut cur).ok()?,
            speed: read_varlong(&mut cur).ok()?,
        }),
        2 => Some(WorldBorderEvent::SetCenter {
            x: read_f64(&mut cur).ok()?,
            z: read_f64(&mut cur).ok()?,
        }),
        3 => {
            let x = read_f64(&mut cur).ok()?;
            let z = read_f64(&mut cur).ok()?;
            let old_diameter = read_f64(&mut cur).ok()?;
            let new_diameter = read_f64(&mut cur).ok()?;
            let speed = read_varlong(&mut cur).ok()?;
            let portal_boundary = read_varint(&mut cur).ok()?;
            // Vanilla 1.8.9 S44PacketWorldBorder.java:64-65 reads warningDistance (blocks)
            // before warningTime (seconds).
            let warning_blocks = read_varint(&mut cur).ok()?;
            let warning_time = read_varint(&mut cur).ok()?;
            Some(WorldBorderEvent::Initialize {
                x,
                z,
                old_diameter,
                new_diameter,
                speed,
                portal_boundary,
                warning_blocks,
                warning_time,
            })
        }
        4 => Some(WorldBorderEvent::SetWarningTime {
            warning_time: read_varint(&mut cur).ok()?,
        }),
        5 => Some(WorldBorderEvent::SetWarningBlocks {
            warning_blocks: read_varint(&mut cur).ok()?,
        }),
        _ => None,
    }
}

/// Encode a plain-text sign line into a valid JSON string literal (`"..."`) capped to
/// Protocol 47's 384 UTF-16 code-unit limit (`C12PacketUpdateSign.java:28-29`), properly
/// escaping quotes, backslashes, and all ASCII control characters (`\n`, `\r`, `\t`, `< 0x20`).
#[cfg(test)]
fn escape_json_sign_line(text: &str) -> String {
    const MAX_JSON_UTF16_UNITS: usize = 384;
    let mut out = String::with_capacity(text.len().min(MAX_JSON_UTF16_UNITS) + 2);
    out.push('"');
    // Reserve 2 UTF-16 code units for the enclosing '"' quotes.
    let mut units = 2usize;
    for ch in text.chars() {
        let mut scratch = [0u8; 6];
        let escaped: &str = match ch {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\n' => "\\n",
            '\r' => "\\r",
            '\t' => "\\t",
            '\u{0008}' => "\\b",
            '\u{000C}' => "\\f",
            c if (c as u32) < 0x20 => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                let code = c as u8;
                scratch = [
                    b'\\',
                    b'u',
                    b'0',
                    b'0',
                    HEX[(code >> 4) as usize],
                    HEX[(code & 0x0F) as usize],
                ];
                std::str::from_utf8(&scratch).unwrap_or("")
            }
            c => c.encode_utf8(&mut scratch),
        };
        let add_units: usize = escaped.chars().map(char::len_utf16).sum();
        if units + add_units > MAX_JSON_UTF16_UNITS {
            break;
        }
        out.push_str(escaped);
        units += add_units;
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests;
