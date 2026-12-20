//! Shared internal helpers across `valkyria-server` submodules (chunk lookup, lighting,
//! geometry, gamerules, and NBT parsing/matching). All helpers are `pub(crate)`.

use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};
use valkyria_region::anvil_writer::item_stack_from_nbt;

use crate::{ChunkColumnData, ChunkSectionData, ServerWorld, WeatherKind, block_states, parse_item_id};

// ============================================================================
// Dimension Chunk & Block Lookups
// ============================================================================

/// Immutable chunk map for `dim` (`-1` = Nether, `1` = End, `_` = Overworld).
#[inline]
pub(crate) fn dim_chunks(world: &ServerWorld, dimension: i32) -> &HashMap<(i32, i32), ChunkColumnData> {
    match dimension {
        -1 => &world.nether_chunks,
        1 => &world.end_chunks,
        _ => &world.chunks,
    }
}

/// Mutable chunk map for `dim` (`-1` = Nether, `1` = End, `_` = Overworld).
#[inline]
pub(crate) fn dim_chunks_mut(
    world: &mut ServerWorld,
    dimension: i32,
) -> &mut HashMap<(i32, i32), ChunkColumnData> {
    match dimension {
        -1 => &mut world.nether_chunks,
        1 => &mut world.end_chunks,
        _ => &mut world.chunks,
    }
}

/// Returns `true` iff chunk `(cx, cz)` is currently loaded in dimension `dim`.
#[inline]
pub(crate) fn is_chunk_loaded_in_dim(world: &ServerWorld, dimension: i32, cx: i32, cz: i32) -> bool {
    dim_chunks(world, dimension).contains_key(&(cx, cz))
}

/// Read-only block state lookup from already-loaded chunks in `dim` (no chunk generation).
#[inline]
pub(crate) fn get_loaded_block_in_dim(
    world: &ServerWorld,
    dimension: i32,
    x: i32,
    y: i32,
    z: i32,
) -> u16 {
    if !(0..256).contains(&y) {
        return block_states::AIR;
    }
    let cx = x >> 4;
    let cz = z >> 4;
    let lx = (x & 15) as usize;
    let lz = (z & 15) as usize;
    dim_chunks(world, dimension)
        .get(&(cx, cz))
        .map(|c| c.get_block(lx, y as usize, lz))
        .unwrap_or(block_states::AIR)
}

// ============================================================================
// Lighting & Sky Helpers
// ============================================================================

/// Read `(sky_light, block_light)` nibbles (`0..=15`) from an already-loaded chunk in `dim`
/// without generating unloaded chunks. Returns `None` if `y` is out of `0..256` or the chunk
/// is not loaded; returns `Some((15, 0))` for unallocated air sections.
#[inline]
pub(crate) fn loaded_sky_block_light_in_dim(
    world: &ServerWorld,
    dimension: i32,
    pos: BlockPos,
) -> Option<(u8, u8)> {
    if !(0..256).contains(&pos.y) {
        return None;
    }
    let chunk = dim_chunks(world, dimension).get(&(pos.x >> 4, pos.z >> 4))?;
    let lx = (pos.x & 15) as usize;
    let lz = (pos.z & 15) as usize;
    let sec_idx = (pos.y as usize) >> 4;
    let ly = (pos.y as usize) & 15;
    Some(match &chunk.sections[sec_idx] {
        Some(sec) => {
            let idx = ChunkSectionData::index(lx, ly, lz);
            let shift = if (idx & 1) == 0 { 0 } else { 4 };
            (
                (sec.sky_light[idx >> 1] >> shift) & 0x0F,
                (sec.block_light[idx >> 1] >> shift) & 0x0F,
            )
        }
        None => (15, 0),
    })
}

/// Read block light (`0..=15`) at `(dim, pos)` without generating unloaded chunks.
#[inline]
pub(crate) fn loaded_block_light_in_dim(world: &ServerWorld, dimension: i32, pos: BlockPos) -> u8 {
    loaded_sky_block_light_in_dim(world, dimension, pos)
        .map(|(_, bl)| bl)
        .unwrap_or(0)
}

/// Read actual chunk `block_light` nibble (`0..=15`) at `pos` in `dim` (loading/generating chunk if needed).
#[inline]
pub(crate) fn local_block_light_at(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> u8 {
    if !(0..256).contains(&pos.y) {
        return 0;
    }
    let chunk_pos = pos.chunk_pos();
    let lx = pos.x.rem_euclid(16) as usize;
    let lz = pos.z.rem_euclid(16) as usize;
    world
        .get_or_generate_chunk_in_dim(dimension, chunk_pos.x, chunk_pos.z)
        .get_block_light(lx, pos.y as usize, lz)
}

/// Exact vanilla 1.8.9 `Chunk.canSeeSky` / `World.canSeeSky`: `true` iff no block at or above `pos.y`
/// has `light_opacity > 0`.
pub(crate) fn can_pos_see_sky_in_dim(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> bool {
    if pos.y < 0 {
        return false;
    }
    if pos.y >= 256 {
        return true;
    }
    let chunk_pos = pos.chunk_pos();
    let lx = pos.x.rem_euclid(16) as usize;
    let lz = pos.z.rem_euclid(16) as usize;
    let chunk = world.get_or_generate_chunk_in_dim(dimension, chunk_pos.x, chunk_pos.z);
    for y in (pos.y as usize)..256 {
        let block_state = chunk.get_block(lx, y, lz);
        if block_state != 0 && valkyria_world::block_registry::block_props(block_state).light_opacity > 0 {
            return false;
        }
    }
    true
}

/// Read true vanilla 1.8.9 combined light level (`max(block_light, sky_light - world_skylight_subtracted)`)
/// from the chunk section's actual `block_light` & `sky_light` nibbles, accounting for time of day and weather.
pub(crate) fn local_combined_light_at(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> u8 {
    if pos.y < 0 {
        return 0;
    }
    if pos.y >= 256 {
        if dimension != 0 {
            return 0;
        }
        return 15u8.saturating_sub(world_skylight_subtracted(world.time_of_day, world.weather));
    }
    let chunk_pos = pos.chunk_pos();
    let lx = pos.x.rem_euclid(16) as usize;
    let lz = pos.z.rem_euclid(16) as usize;
    let (block_light, sky_light) = {
        let chunk = world.get_or_generate_chunk_in_dim(dimension, chunk_pos.x, chunk_pos.z);
        (
            chunk.get_block_light(lx, pos.y as usize, lz),
            if dimension == 0 {
                chunk.get_sky_light(lx, pos.y as usize, lz)
            } else {
                0
            },
        )
    };
    if dimension != 0 {
        return block_light;
    }
    let sub = world_skylight_subtracted(world.time_of_day, world.weather);
    block_light.max(sky_light.saturating_sub(sub))
}

/// Vanilla 1.8.9 `World.calculateSkylightSubtracted` (`0` midday -> `11` midnight, darkened by rain/thunder).
pub(crate) fn world_skylight_subtracted(time_of_day: i64, weather: WeatherKind) -> u8 {
    let t = (time_of_day.rem_euclid(24_000) as f64) / 24_000.0 - 0.25;
    let f = t.rem_euclid(1.0);
    let f1 = 1.0 - ((f * std::f64::consts::PI).cos() + 1.0) * 0.5;
    let angle = (f + (f1 - f) / 3.0) * std::f64::consts::TAU;
    let f2 = (1.0 - (angle.cos() * 2.0 + 0.5)).clamp(0.0, 1.0);
    let mut d0 = 1.0 - f2;
    match weather {
        WeatherKind::Clear => {}
        WeatherKind::Rain => {
            d0 *= 1.0 - (5.0 / 16.0);
        }
        WeatherKind::Thunder => {
            d0 *= (1.0 - (5.0 / 16.0)) * (1.0 - (5.0 / 16.0));
        }
    }
    ((1.0 - d0) * 11.0).clamp(0.0, 11.0) as u8
}

/// Fast piecewise `World.calculateSkylightSubtracted` approximation (`0..=11`) used by mob spawning/AI.
#[inline]
pub(crate) fn skylight_subtracted(time_of_day: i64, weather: WeatherKind) -> u8 {
    let dt = time_of_day.rem_euclid(24_000);
    let base = if dt < 12_000 {
        0u8
    } else if dt < 13_000 {
        (((dt - 12_000) * 11) / 1000) as u8
    } else if dt < 23_000 {
        11u8
    } else {
        (((24_000 - dt) * 11) / 1000) as u8
    };
    let weather_sub = match weather {
        WeatherKind::Clear => 0u8,
        WeatherKind::Rain => 2u8,
        WeatherKind::Thunder => 3u8,
    };
    base.saturating_add(weather_sub).min(11)
}

// ============================================================================
// Geometry & GameRule Helpers
// ============================================================================

/// Strict AABB overlap check matching vanilla `AxisAlignedBB.intersectsWith`.
#[inline]
pub(crate) fn aabb_intersects(
    a_min: [f64; 3],
    a_max: [f64; 3],
    b_min: [f64; 3],
    b_max: [f64; 3],
) -> bool {
    a_min[0] < b_max[0]
        && a_max[0] > b_min[0]
        && a_min[1] < b_max[1]
        && a_max[1] > b_min[1]
        && a_min[2] < b_max[2]
        && a_max[2] > b_min[2]
}

/// Query a boolean gamerule by name with a fallback default.
#[inline]
pub(crate) fn gamerule_bool(world: &ServerWorld, name: &str, default_val: bool) -> bool {
    match world.gamerules.get(name) {
        Some(v) => matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes"),
        None => default_val,
    }
}

// ============================================================================
// NBT Extraction, Item Parsing & Subset Matching Helpers
// ============================================================================

pub(crate) use valkyria_nbt::snbt::{nbt_tag_as_f64, nbt_tag_matches_subset};

#[inline]
pub(crate) fn nbt_get_number(tag: &NbtCompound, key: &str) -> Option<f64> {
    tag.get(key).and_then(nbt_tag_as_f64)
}

#[inline]
pub(crate) fn nbt_get_bool(tag: &NbtCompound, key: &str) -> Option<bool> {
    nbt_get_number(tag, key).map(|v| v != 0.0)
}

/// Resolve an item ID (`i16`) from an NBT item compound whose `id` may be numeric or a string name.
pub(crate) fn nbt_item_id_from_compound(item_tag: &NbtCompound) -> Option<i16> {
    item_stack_from_nbt(item_tag).map(|st| st.item_id).or_else(|| {
        item_tag.get("id").and_then(|tag| match tag {
            NbtTag::String(s) => parse_item_id(s),
            other => other.as_i16_lossy(),
        })
    })
}

/// Parse an SNBT/command `Item` compound (`{id:..., Count:..., Damage:..., tag:{...}}`) into an [`ItemStack`].
pub(crate) fn parse_item_stack_from_nbt(item_tag: &NbtCompound) -> Option<ItemStack> {
    let item_id = item_tag.get("id").and_then(|t| match t {
        NbtTag::String(s) => parse_item_id(s),
        other => other.as_i16_lossy(),
    })?;
    let count = nbt_get_number(item_tag, "Count")
        .map(|v| (v as i32).clamp(1, 64) as u8)
        .unwrap_or(1);
    let damage = nbt_get_number(item_tag, "Damage").map(|v| v as i16).unwrap_or(0);
    let mut stack = ItemStack::new(item_id, count, damage);
    if let Some(sub) = item_tag.get_compound("tag") {
        stack.nbt = Some(sub.clone());
    }
    Some(stack)
}

/// Parse an Anvil MCA `Item` compound via `item_stack_from_nbt` with fallback to string/lossy item IDs.
pub(crate) fn parse_mca_item_stack(item_tag: &NbtCompound) -> Option<ItemStack> {
    item_stack_from_nbt(item_tag).or_else(|| {
        let item_id = nbt_item_id_from_compound(item_tag)?;
        let count = item_tag.get_byte("Count").unwrap_or(1).max(1) as u8;
        let damage = item_tag.get_short("Damage").unwrap_or(0);
        let mut stack = ItemStack::new(item_id, count, damage);
        stack.nbt = item_tag.get_compound("tag").cloned();
        Some(stack)
    })
}
