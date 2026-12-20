//! Exact vanilla 1.8.9 Superflat preset parser and Flat / Debug chunk generators.

use std::collections::BTreeMap;

use valkyria_core::ChunkPos;

use crate::{BLOCK_ID_COUNT, ChunkColumn, block_props, blocks};

use super::biomes;
use super::lighting::{compute_chunk_blocklight, compute_chunk_skylight};

// ============================================================================
// 3. Exact Vanilla 1.8.9 Superflat Generator
// ============================================================================

/// One horizontal layer in a Minecraft 1.8.9 Superflat preset (`FlatLayerInfo.java`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlatLayerInfo {
    /// Number of vertical blocks in this layer.
    pub layer_count: usize,
    /// Full 16-bit 1.8.9 block state `(block_id << 4) | metadata`.
    pub block_state: u16,
    /// Starting Y coordinate of this layer (`0..256`).
    pub min_y: usize,
}

impl FlatLayerInfo {
    /// Creates a new layer with `min_y = 0` (computed by `FlatGeneratorInfo::recompute_min_y`).
    pub const fn new(layer_count: usize, block_state: u16) -> Self {
        Self {
            layer_count,
            block_state,
            min_y: 0,
        }
    }
}

/// Parsed Minecraft 1.8.9 Superflat world configuration (`FlatGeneratorInfo.java`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatGeneratorInfo {
    pub layers: Vec<FlatLayerInfo>,
    pub biome_id: u8,
    pub features: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for FlatGeneratorInfo {
    fn default() -> Self {
        Self::default_preset()
    }
}

impl FlatGeneratorInfo {
    /// Vanilla 1.8.9 Classic Flat preset:
    /// `"3;minecraft:bedrock,2*minecraft:dirt,minecraft:grass;1;village"`.
    pub fn default_preset() -> Self {
        let mut info = Self {
            layers: vec![
                FlatLayerInfo::new(1, blocks::BEDROCK),
                FlatLayerInfo::new(2, blocks::DIRT),
                FlatLayerInfo::new(1, blocks::GRASS),
            ],
            biome_id: biomes::PLAINS,
            features: BTreeMap::new(),
        };
        info.recompute_min_y();
        info.features.insert("village".to_string(), BTreeMap::new());
        info
    }

    /// Recomputes `min_y` for every layer sequentially from `y = 0` (`FlatGeneratorInfo.func_82645_d`).
    pub fn recompute_min_y(&mut self) {
        let mut y = 0usize;
        for layer in &mut self.layers {
            layer.min_y = y;
            y = y.saturating_add(layer.layer_count);
        }
    }

    /// Total non-air surface height (`ChunkProviderFlat.java:79-100` sea level),
    /// ignoring trailing air layers above the highest non-air layer.
    pub fn total_height(&self) -> usize {
        let mut height = 0usize;
        let mut pending_air = 0usize;
        for layer in &self.layers {
            if blocks::block_id(layer.block_state) == 0 {
                pending_air = pending_air.saturating_add(layer.layer_count);
            } else {
                height = height
                    .saturating_add(layer.layer_count)
                    .saturating_add(pending_air);
                pending_air = 0;
            }
        }
        height.min(256)
    }

    /// Serializes back to a version-3 1.8.9 Superflat preset string matching `FlatGeneratorInfo.toString()`.
    pub fn to_preset_string(&self) -> String {
        let mut out = String::from("3;");
        for (i, layer) in self.layers.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            if layer.layer_count > 1 {
                out.push_str(&format!("{}*", layer.layer_count));
            }
            let props = block_props(layer.block_state);
            let meta = blocks::meta(layer.block_state);
            out.push_str("minecraft:");
            out.push_str(props.name);
            if meta != 0 {
                out.push_str(&format!(":{meta}"));
            }
        }
        out.push(';');
        out.push_str(&self.biome_id.to_string());
        out.push(';');
        for (idx, (feat_name, params)) in self.features.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str(&feat_name.to_ascii_lowercase());
            if !params.is_empty() {
                out.push('(');
                for (p_idx, (k, v)) in params.iter().enumerate() {
                    if p_idx > 0 {
                        out.push(' ');
                    }
                    out.push_str(k);
                    out.push('=');
                    out.push_str(v);
                }
                out.push(')');
            }
        }
        out
    }
}

/// Resolves a vanilla 1.8.9 block name (with or without `minecraft:` prefix) or numeric block ID
/// string (`Block.getBlockFromName`, `Block.java:141-152`) to its numeric block ID.
fn resolve_block_id_by_name(raw: &str) -> Option<u16> {
    let trimmed = raw.trim();
    let name = trimmed
        .strip_prefix("minecraft:")
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    for id in 0..BLOCK_ID_COUNT {
        let props = block_props((id as u16) << 4);
        if props.name == name {
            return Some(id as u16);
        }
    }
    if let Ok(id) = trimmed.parse::<u16>() {
        if (id as usize) < BLOCK_ID_COUNT {
            return Some(id);
        }
    }
    None
}

/// Parses a single layer spec matching `FlatGeneratorInfo.func_180715_a`.
fn parse_flat_layer(version: i32, spec: &str, current_y: usize) -> Option<FlatLayerInfo> {
    let sep = if version >= 3 { '*' } else { 'x' };
    let (mut count, block_part) = match spec.split_once(sep) {
        Some((count_str, rest)) => {
            let mut parsed = count_str.trim().parse::<i32>().ok()?;
            // Exact `FlatGeneratorInfo.java:103-109`: clamp to `256 - current_y`, then clamp negative to `0`.
            if current_y as i32 + parsed >= 256 {
                parsed = 256 - current_y as i32;
            }
            if parsed < 0 {
                parsed = 0;
            }
            (parsed as usize, rest.trim())
        }
        None => (if current_y < 256 { 1 } else { 0 }, spec.trim()),
    };

    if current_y >= 256 {
        count = 0;
    }

    let (block_id, mut meta): (u16, u8) = if version < 3 {
        let mut parts = block_part.splitn(2, ':');
        let id = parts.next()?.trim().parse::<u16>().ok()?;
        if (id as usize) >= BLOCK_ID_COUNT {
            return None;
        }
        let m = match parts.next() {
            Some(ms) => ms.trim().parse::<i32>().ok()?,
            None => 0,
        };
        let m_clamped = if (0..=15).contains(&m) { m as u8 } else { 0 };
        (id, m_clamped)
    } else {
        let parts: Vec<&str> = block_part.splitn(3, ':').collect();
        let (id, parsed_meta) = if parts.len() > 1 {
            let combined = format!("{}:{}", parts[0].trim(), parts[1].trim());
            if let Some(id) = resolve_block_id_by_name(&combined) {
                let m = if parts.len() > 2 {
                    parts[2].trim().parse::<i32>().ok()?
                } else {
                    0
                };
                (id, m)
            } else {
                let id = resolve_block_id_by_name(parts[0])?;
                let m = parts[1].trim().parse::<i32>().ok()?;
                (id, m)
            }
        } else {
            let id = resolve_block_id_by_name(parts[0])?;
            (id, 0)
        };
        let m_clamped = if (0..=15).contains(&parsed_meta) {
            parsed_meta as u8
        } else {
            0
        };
        (id, m_clamped)
    };

    if block_id == 0 {
        meta = 0;
    }

    Some(FlatLayerInfo {
        layer_count: count,
        block_state: (block_id << 4) | (meta as u16),
        min_y: current_y,
    })
}

/// Parses an official Minecraft 1.8.9 Superflat preset string (versions `0..=3`),
/// matching `FlatGeneratorInfo.createFlatGeneratorFromString`.
///
/// Examples:
/// - `"3;minecraft:bedrock,2*minecraft:dirt,minecraft:grass;1;village"`
/// - `"3;minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone;2;village,biome_1,decoration,stronghold,mineshaft,dungeon"`
/// - `"2;7,2x3,2;1;village(size=1 distance=9)"`
pub fn parse_flat_preset(preset: &str) -> FlatGeneratorInfo {
    let trimmed = preset.trim();
    if trimmed.is_empty() {
        return FlatGeneratorInfo::default_preset();
    }

    let parts: Vec<&str> = trimmed.split(';').collect();
    let version = if parts.len() == 1 {
        0
    } else {
        parts[0].trim().parse::<i32>().unwrap_or(0)
    };
    if !(0..=3).contains(&version) {
        return FlatGeneratorInfo::default_preset();
    }

    let mut cursor = if parts.len() == 1 { 0 } else { 1 };
    if cursor >= parts.len() || parts[cursor].trim().is_empty() {
        return FlatGeneratorInfo::default_preset();
    }

    let mut layers = Vec::new();
    let mut y = 0usize;
    for layer_spec in parts[cursor].split(',') {
        let Some(layer) = parse_flat_layer(version, layer_spec, y) else {
            return FlatGeneratorInfo::default_preset();
        };
        y = y.saturating_add(layer.layer_count);
        layers.push(layer);
    }
    cursor += 1;

    if layers.is_empty() {
        return FlatGeneratorInfo::default_preset();
    }

    let mut biome_id = biomes::PLAINS;
    if version > 0 && cursor < parts.len() {
        if let Ok(parsed_biome) = parts[cursor].trim().parse::<i32>() {
            if (0..=255).contains(&parsed_biome) {
                biome_id = parsed_biome as u8;
            }
        }
        cursor += 1;
    }

    let mut features: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    if version > 0 && cursor < parts.len() {
        let feature_str = parts[cursor].trim().to_ascii_lowercase();
        for token in feature_str.split(',') {
            let tok = token.trim();
            if tok.is_empty() {
                continue;
            }
            let (name, rest) = match tok.split_once('(') {
                Some((n, r)) => (n.trim(), Some(r.trim())),
                None => (tok, None),
            };
            if name.is_empty() {
                continue;
            }
            let mut params = BTreeMap::new();
            if let Some(r) = rest {
                if let Some(inner) = r.strip_suffix(')') {
                    for kv in inner.split_whitespace() {
                        if let Some((k, v)) = kv.split_once('=') {
                            params.insert(k.to_string(), v.to_string());
                        }
                    }
                }
            }
            features.insert(name.to_string(), params);
        }
    } else {
        features.insert("village".to_string(), BTreeMap::new());
    }

    let mut info = FlatGeneratorInfo {
        layers,
        biome_id,
        features,
    };
    info.recompute_min_y();
    info
}

/// Generates a full `16x256x16` Superflat `ChunkColumn` matching `ChunkProviderFlat.provideChunk`,
/// complete with block states, biome IDs, and accurate skylight.
pub fn generate_flat_chunk(info: &FlatGeneratorInfo, chunk_x: i32, chunk_z: i32) -> ChunkColumn {
    let mut chunk = ChunkColumn::new(ChunkPos::new(chunk_x, chunk_z));
    chunk.biomes.fill(info.biome_id);

    for layer in &info.layers {
        if blocks::block_id(layer.block_state) == 0 || layer.layer_count == 0 {
            continue;
        }
        let y_end = (layer.min_y + layer.layer_count).min(256);
        for y in layer.min_y..y_end {
            for lz in 0..16 {
                for lx in 0..16 {
                    chunk.set_block(lx, y, lz, layer.block_state);
                }
            }
        }
    }

    compute_chunk_skylight(&mut chunk);
    compute_chunk_blocklight(&mut chunk);
    chunk.dirty = true;
    chunk
}

/// Generates a vanilla 1.8.9 Debug Mode (`WorldType.DEBUG_WORLD` / `debug_all_block_states`)
/// `ChunkColumn` matching `ChunkProviderDebug.java:29-71, 136-143`:
/// - `minecraft:barrier` (`166:0`) across every `(lx, 60, lz)`.
/// - All registered 1.8.9 block states placed at `y = 70` on odd positive `(world_x, world_z)`
///   grid cells (`gx = world_x / 2, gz = world_z / 2`, index `|gx * width + gz|`).
pub fn generate_debug_chunk(chunk_x: i32, chunk_z: i32) -> ChunkColumn {
    let mut states: Vec<u16> = Vec::with_capacity(BLOCK_ID_COUNT);
    for id in 0..BLOCK_ID_COUNT {
        let st = (id as u16) << 4;
        if id == 0 || !block_props(st).name.is_empty() {
            states.push(st);
        }
    }
    let count = states.len();
    let grid_w = (count as f32).sqrt().ceil() as i32;
    let grid_h = ((count as f32) / (grid_w.max(1) as f32)).ceil() as i32;
    const BARRIER: u16 = 166 << 4;

    let mut chunk = ChunkColumn::new(ChunkPos::new(chunk_x, chunk_z));
    chunk.biomes.fill(biomes::PLAINS);
    for lx in 0..16usize {
        for lz in 0..16usize {
            let wx = chunk_x * 16 + lx as i32;
            let wz = chunk_z * 16 + lz as i32;
            chunk.set_block(lx, 60, lz, BARRIER);
            if wx > 0 && wz > 0 && (wx % 2 != 0) && (wz % 2 != 0) {
                let gx = wx / 2;
                let gz = wz / 2;
                if gx <= grid_w && gz <= grid_h {
                    let idx = (gx * grid_w + gz).abs() as usize;
                    if idx < states.len() {
                        chunk.set_block(lx, 70, lz, states[idx]);
                    }
                }
            }
        }
    }
    compute_chunk_skylight(&mut chunk);
    compute_chunk_blocklight(&mut chunk);
    chunk.dirty = true;
    chunk
}
