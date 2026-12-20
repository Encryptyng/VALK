use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_nbt::{
    ItemStack, NbtCompound, NbtTag, item_name, read_gzip_nbt, read_root_nbt,
    write_gzip_nbt, write_root_nbt,
};
use valkyria_region::anvil_writer::{
    LevelDatExtras, PlayerAbilitiesSave, PlayerInventorySlot, PlayerSaveData, SavedPotionEffect,
    atomic_write_file, check_session_lock, extract_chunk_inhabited_time,
    generator_version_for_name, item_stack_from_nbt, item_stack_to_nbt, parse_ender_items,
    region_dir_for_dimension, save_level_dat_with_patch, save_player_dat,
    save_world_chunks_in_dim_with_metadata,
};
use valkyria_region::{
    LevelDat, RegionFile, decode_anvil_chunk, extract_chunk_entities, extract_chunk_tile_entities,
    local_chunk_coords, region_coords, region_filename,
};
use valkyria_world::{ChunkColumn, ChunkSection};

use crate::*;

// ============================================================================
// Anvil World & Player Persistence Helpers
// ============================================================================

#[cfg(test)]
pub(crate) fn chunk_data_to_world_column(data: &ChunkColumnData) -> ChunkColumn {
    chunk_data_to_world_column_with_sky(data, true)
}

pub(crate) fn chunk_data_to_world_column_with_sky(
    data: &ChunkColumnData,
    has_sky: bool,
) -> ChunkColumn {
    let mut chunk = ChunkColumn::new(ChunkPos::new(data.chunk_x, data.chunk_z));
    chunk.has_sky = has_sky;
    chunk.biomes = data.biomes;
    for (idx, sec_opt) in data.sections.iter().enumerate() {
        if let Some(sec) = sec_opt {
            let mut dst = ChunkSection::new_empty();
            dst.states.copy_from_slice(&sec.states[..]);
            dst.block_light.copy_from_slice(&sec.block_light[..]);
            if has_sky {
                dst.sky_light.copy_from_slice(&sec.sky_light[..]);
            } else {
                dst.sky_light.fill(0x00);
            }
            dst.non_air_count = sec.non_air_count;
            chunk.sections[idx] = Some(dst);
        }
    }
    chunk
}

pub(crate) fn world_column_to_chunk_data(chunk: &ChunkColumn) -> ChunkColumnData {
    let mut out = ChunkColumnData::new(chunk.pos.x, chunk.pos.z);
    out.biomes = chunk.biomes;
    for (idx, sec_opt) in chunk.sections.iter().enumerate() {
        if let Some(sec) = sec_opt {
            let mut dst = ChunkSectionData::new_empty();
            dst.states.copy_from_slice(&sec.states[..]);
            dst.block_light.copy_from_slice(&sec.block_light[..]);
            dst.sky_light.copy_from_slice(&sec.sky_light[..]);
            dst.non_air_count = sec.non_air_count;
            out.sections[idx] = Some(dst);
        }
    }
    out
}

pub(super) fn parse_mca_items(compound: &NbtCompound, size: usize) -> Vec<Option<ItemStack>> {
    let mut slots = vec![None; size];
    if let Some(list) = compound.get_list("Items") {
        for itag in list {
            let NbtTag::Compound(ic) = itag else { continue };
            let Some(slot_idx) = ic.get_byte("Slot").map(|b| b as u8 as usize) else {
                continue;
            };
            if slot_idx >= slots.len() {
                continue;
            }
            if let Some(st) = parse_mca_item_stack(ic) {
                slots[slot_idx] = Some(st);
            }
        }
    }
    slots
}

pub(super) fn read_mca_pos(compound: &NbtCompound) -> Option<(f64, f64, f64)> {
    let list = compound.get_list("Pos")?;
    if list.len() < 3 {
        return None;
    }
    let x = nbt_tag_as_f64(&list[0])?;
    let y = nbt_tag_as_f64(&list[1])?;
    let z = nbt_tag_as_f64(&list[2])?;
    if x.is_finite() && y.is_finite() && z.is_finite() {
        Some((x, y, z))
    } else {
        None
    }
}

pub(super) fn read_mca_motion(compound: &NbtCompound) -> (f64, f64, f64) {
    let clamp_vel = |v: f64| if v.is_finite() && v.abs() <= 10.0 { v } else { 0.0 };
    if let Some(list) = compound.get_list("Motion")
        && list.len() >= 3
        && let (Some(vx), Some(vy), Some(vz)) = (
            nbt_tag_as_f64(&list[0]),
            nbt_tag_as_f64(&list[1]),
            nbt_tag_as_f64(&list[2]),
        )
    {
        return (clamp_vel(vx), clamp_vel(vy), clamp_vel(vz));
    }
    (0.0, 0.0, 0.0)
}

pub(super) fn read_mca_rotation(compound: &NbtCompound) -> (f32, f32) {
    if let Some(list) = compound.get_list("Rotation")
        && list.len() >= 2
        && let (Some(yaw), Some(pitch)) = (nbt_tag_as_f64(&list[0]), nbt_tag_as_f64(&list[1]))
    {
        let y = if yaw.is_finite() { yaw as f32 } else { 0.0 };
        let p = if pitch.is_finite() { pitch as f32 } else { 0.0 };
        return (y, p);
    }
    (0.0, 0.0)
}

pub(super) fn parse_pose_vec3(pose: &NbtCompound, key: &str, default: [f32; 3]) -> [f32; 3] {
    if let Some(list) = pose.get_list(key)
        && list.len() >= 3
        && let (Some(x), Some(y), Some(z)) =
            (nbt_tag_as_f64(&list[0]), nbt_tag_as_f64(&list[1]), nbt_tag_as_f64(&list[2]))
    {
        return [x as f32, y as f32, z as f32];
    }
    default
}

pub(super) fn serialize_pose_vec3(v: [f32; 3]) -> Vec<NbtTag> {
    vec![NbtTag::Float(v[0]), NbtTag::Float(v[1]), NbtTag::Float(v[2])]
}

pub(super) fn parse_display_tile_id(compound: &NbtCompound) -> i32 {
    match compound.get("DisplayTile") {
        Some(NbtTag::String(s)) => {
            if let Ok(num) = s.parse::<i32>() {
                num
            } else {
                let stripped = s.strip_prefix("minecraft:").unwrap_or(s);
                for block_id in 0..=197i16 {
                    if item_name(block_id) == stripped {
                        return i32::from(block_id);
                    }
                }
                parse_item_id(s).map(i32::from).unwrap_or(0)
            }
        }
        Some(other) => other.as_i32_lossy().unwrap_or(0),
        None => 0,
    }
}

pub(super) fn parse_villager_offers(offers_c: &NbtCompound) -> Vec<MerchantTrade> {
    let Some(recipes) = offers_c.get_list("Recipes") else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(recipes.len());
    for tag in recipes {
        let NbtTag::Compound(rc) = tag else { continue };
        let Some(buy_a) = rc.get_compound("buy").and_then(item_stack_from_nbt) else {
            continue;
        };
        let Some(sell) = rc.get_compound("sell").and_then(item_stack_from_nbt) else {
            continue;
        };
        let buy_b = rc.get_compound("buyB").and_then(item_stack_from_nbt);
        let uses = rc.get("uses").and_then(NbtTag::as_i32_lossy).unwrap_or(0);
        let max_uses = rc
            .get("maxUses")
            .and_then(NbtTag::as_i32_lossy)
            .unwrap_or(7)
            .max(1);
        out.push(MerchantTrade {
            buy_a,
            buy_b,
            sell,
            uses,
            max_uses,
        });
    }
    out
}

pub(super) fn serialize_villager_offers(offers: &[MerchantTrade]) -> NbtCompound {
    let mut recipes = Vec::with_capacity(offers.len());
    for tr in offers {
        let mut rc = NbtCompound::new();
        rc.set_compound("buy", item_stack_to_nbt(&tr.buy_a));
        if let Some(ref b) = tr.buy_b {
            rc.set_compound("buyB", item_stack_to_nbt(b));
        }
        rc.set_compound("sell", item_stack_to_nbt(&tr.sell));
        rc.set_int("uses", tr.uses);
        rc.set_int("maxUses", tr.max_uses);
        rc.set_bool("rewardExp", true);
        recipes.push(NbtTag::Compound(rc));
    }
    let mut offers_c = NbtCompound::new();
    offers_c.set_list("Recipes", recipes);
    offers_c
}

pub(super) fn parse_active_effects(list: &[NbtTag]) -> HashMap<u8, ActivePotionEffect> {
    let mut out = HashMap::new();
    for tag in list {
        let NbtTag::Compound(ec) = tag else { continue };
        let Some(id) = ec
            .get("Id")
            .and_then(NbtTag::as_i32_lossy)
            .filter(|&v| (1..=127).contains(&v))
        else {
            continue;
        };
        let amplifier = ec
            .get("Amplifier")
            .and_then(NbtTag::as_i32_lossy)
            .unwrap_or(0)
            .clamp(0, 255) as u8;
        let duration = ec
            .get("Duration")
            .and_then(NbtTag::as_i32_lossy)
            .unwrap_or(0);
        if duration <= 0 {
            continue;
        }
        let ambient = ec.get_bool("Ambient").unwrap_or(false);
        let show_particles = ec.get_bool("ShowParticles").unwrap_or(true);
        out.insert(
            id as u8,
            ActivePotionEffect {
                amplifier,
                duration,
                ambient,
                show_particles,
            },
        );
    }
    out
}

pub(super) fn serialize_active_effects(effects: &HashMap<u8, ActivePotionEffect>) -> Vec<NbtTag> {
    let mut keys: Vec<u8> = effects.keys().copied().collect();
    keys.sort_unstable();
    let mut out = Vec::with_capacity(keys.len());
    for eff_id in keys {
        if let Some(eff) = effects.get(&eff_id)
            && eff.duration > 0
        {
            let mut compound = NbtCompound::new();
            compound.set_byte("Id", eff_id as i8);
            compound.set_byte("Amplifier", eff.amplifier as i8);
            compound.set_int("Duration", eff.duration);
            compound.set_bool("Ambient", eff.ambient);
            compound.set_bool("ShowParticles", eff.show_particles);
            out.push(NbtTag::Compound(compound));
        }
    }
    out
}

pub(super) fn collect_entity_and_te_chunks(world: &ServerWorld) -> HashSet<(i8, i32, i32)> {
    let mut out: HashSet<(i8, i32, i32)> = HashSet::new();
    let norm_dim = |d: i32| -> i8 {
        match d {
            -1 => -1,
            1 => 1,
            _ => 0,
        }
    };
    for v in &world.vehicles {
        out.insert((norm_dim(v.dimension), (v.x.floor() as i32) >> 4, (v.z.floor() as i32) >> 4));
    }
    for a in &world.armor_stands {
        out.insert((norm_dim(a.dimension), (a.x.floor() as i32) >> 4, (a.z.floor() as i32) >> 4));
    }
    for d in &world.dropped_items {
        out.insert((norm_dim(d.dimension), (d.x.floor() as i32) >> 4, (d.z.floor() as i32) >> 4));
    }
    for o in &world.xp_orbs {
        out.insert((norm_dim(o.dimension), (o.x.floor() as i32) >> 4, (o.z.floor() as i32) >> 4));
    }
    for t in &world.primed_tnts {
        out.insert((norm_dim(t.dimension), (t.x.floor() as i32) >> 4, (t.z.floor() as i32) >> 4));
    }
    for p in &world.projectiles {
        out.insert((norm_dim(p.dimension), (p.x.floor() as i32) >> 4, (p.z.floor() as i32) >> 4));
    }
    for f in &world.item_frames {
        out.insert((norm_dim(f.dimension), f.hanging_pos.x >> 4, f.hanging_pos.z >> 4));
    }
    for p in &world.paintings {
        out.insert((norm_dim(p.dimension), p.hanging_pos.x >> 4, p.hanging_pos.z >> 4));
    }
    for m in &world.mobs {
        out.insert((norm_dim(m.dimension), (m.x.floor() as i32) >> 4, (m.z.floor() as i32) >> 4));
    }
    for ec in &world.ender_crystals {
        out.insert((norm_dim(ec.dimension), (ec.x.floor() as i32) >> 4, (ec.z.floor() as i32) >> 4));
    }
    for &(dim, pos) in world
        .tile_inventories
        .keys()
        .chain(world.furnaces.keys())
        .chain(world.brewing_stands.keys())
        .chain(world.beacons.keys())
        .chain(world.jukeboxes.keys())
        .chain(world.jukebox_record_items.keys())
        .chain(world.sign_lines.keys())
        .chain(world.command_blocks.keys())
        .chain(world.command_block_meta.keys())
        .chain(world.skulls.keys())
        .chain(world.banners.keys())
        .chain(world.mob_spawners.keys())
        .chain(world.note_pitches.keys())
        .chain(world.comparator_outputs.keys())
        .chain(world.flower_pots.keys())
        .chain(world.tile_custom_names.keys())
        .chain(world.tile_locks.keys())
    {
        out.insert((dim, pos.x >> 4, pos.z >> 4));
    }
    out
}

pub(crate) fn load_chunk_from_save_dir_in_dim(
    save_dir: &Path,
    dim: i8,
    cx: i32,
    cz: i32,
) -> Option<(ChunkColumnData, Vec<NbtCompound>, Vec<NbtCompound>, i64)> {
    let (rx, rz) = region_coords(cx, cz);
    let path = region_dir_for_dimension(save_dir, dim).join(region_filename(rx, rz));
    let reg = RegionFile::open(&path).ok()?;
    let (lx, lz) = local_chunk_coords(cx, cz);
    let nbt = reg.read_chunk_nbt(lx, lz).ok()??;
    let tile_entities = extract_chunk_tile_entities(&nbt);
    let entities = extract_chunk_entities(&nbt);
    let inhabited_time = extract_chunk_inhabited_time(&nbt);
    let chunk = decode_anvil_chunk(&nbt).ok()?;
    Some((
        world_column_to_chunk_data(&chunk),
        tile_entities,
        entities,
        inhabited_time,
    ))
}

pub(crate) fn save_player_ender_items(dir: &Path, uuid_str: &str, ender_chest: &[Option<ItemStack>]) {
    let path = dir.join("playerdata").join(format!("{uuid_str}.dat"));
    let Ok(file) = File::open(&path) else {
        return;
    };
    let Ok(mut root) = read_gzip_nbt(BufReader::new(file)) else {
        return;
    };
    let mut ender_list = Vec::new();
    for (idx, slot) in ender_chest.iter().enumerate().take(27) {
        if let Some(st) = slot {
            let mut ic = item_stack_to_nbt(st);
            ic.set_byte("Slot", idx as i8);
            ender_list.push(NbtTag::Compound(ic));
        }
    }
    root.set_list("EnderItems", ender_list);
    let mut gz_bytes = Vec::new();
    if write_gzip_nbt(&mut gz_bytes, &root).is_ok() {
        let _ = atomic_write_file(&path, &gz_bytes);
    }
}

pub(crate) fn load_player_ender_items(dir: &Path, uuid_str: &str, ender_chest: &mut [Option<ItemStack>]) {
    let pdata_path = dir.join("playerdata").join(format!("{uuid_str}.dat"));
    let compound_opt = File::open(&pdata_path)
        .ok()
        .and_then(|f| read_gzip_nbt(BufReader::new(f)).ok())
        .or_else(|| {
            File::open(dir.join("level.dat"))
                .ok()
                .and_then(|f| read_gzip_nbt(BufReader::new(f)).ok())
                .and_then(|r| r.get_compound("Data").and_then(|d| d.get_compound("Player")).cloned())
        });
    let Some(root) = compound_opt else {
        return;
    };
    if root.get_list("EnderItems").is_some() {
        ender_chest.fill(None);
        for entry in parse_ender_items(&root) {
            let slot_idx = usize::from(entry.slot);
            if slot_idx < ender_chest.len() {
                ender_chest[slot_idx] = Some(entry.item);
            }
        }
    }
}

/// Exact vanilla 1.8.9 `StatList.replaceAllSimilarBlocks` (`StatList.java:216-244`):
/// merges paired/lit/double block IDs into their canonical `mineBlock` statistic ID.
#[inline]
pub(crate) fn canonical_mine_block_stat_id(block_id: u16) -> u16 {
    match block_id {
        2 | 60 => 3,  // Grass / Farmland -> Dirt
        62 => 61,     // Lit Furnace -> Furnace
        74 => 73,     // Lit Redstone Ore -> Redstone Ore
        124 => 123,   // Lit Redstone Lamp -> Redstone Lamp
        94 => 93,     // Powered Repeater -> Unpowered Repeater
        150 => 149,   // Powered Comparator -> Unpowered Comparator
        75 => 76,     // Unlit Redstone Torch -> Redstone Torch
        91 => 86,     // Lit Pumpkin -> Pumpkin
        43 => 44,     // Double Stone Slab -> Stone Slab
        125 => 126,   // Double Wooden Slab -> Wooden Slab
        181 => 182,   // Double Stone Slab 2 -> Stone Slab 2
        _ => block_id,
    }
}

fn parse_stat_item_or_block_id(suffix: &str) -> Option<i16> {
    if let Ok(num) = suffix.parse::<i16>() {
        return Some(num);
    }
    if let Some(name) = suffix.strip_prefix("minecraft.") {
        return parse_item_id(&format!("minecraft:{name}"));
    }
    parse_item_id(suffix)
}

/// Build all vanilla 1.8.9 `S37PacketStatistics` `(stat_key, value)` entries for `p`.
pub(crate) fn collect_player_stats(player: &ConnectedPlayer) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    out.push(("stat.playOneMinute".to_string(), player.ticks_played));
    out.push(("stat.walkOneCm".to_string(), player.walk_cm));
    let mut gen_keys: Vec<&String> = player.stats_general.keys().collect();
    gen_keys.sort();
    for key in gen_keys {
        if let Some(&cnt) = player.stats_general.get(key)
            && cnt > 0
        {
            out.push((key.clone(), cnt));
        }
    }
    let mut mine_keys: Vec<u16> = player.stats_mine_block.keys().copied().collect();
    mine_keys.sort_unstable();
    for bid in mine_keys {
        if let Some(&cnt) = player.stats_mine_block.get(&bid)
            && cnt > 0
        {
            out.push((format!("stat.mineBlock.{bid}"), cnt));
        }
    }
    let mut use_keys: Vec<i16> = player.stats_use_item.keys().copied().collect();
    use_keys.sort_unstable();
    for iid in use_keys {
        if let Some(&cnt) = player.stats_use_item.get(&iid)
            && cnt > 0
        {
            out.push((format!("stat.useItem.{iid}"), cnt));
        }
    }
    let mut craft_keys: Vec<i16> = player.stats_craft_item.keys().copied().collect();
    craft_keys.sort_unstable();
    for iid in craft_keys {
        if let Some(&cnt) = player.stats_craft_item.get(&iid)
            && cnt > 0
        {
            out.push((format!("stat.craftItem.{iid}"), cnt));
        }
    }
    let mut break_keys: Vec<i16> = player.stats_break_item.keys().copied().collect();
    break_keys.sort_unstable();
    for iid in break_keys {
        if let Some(&cnt) = player.stats_break_item.get(&iid)
            && cnt > 0
        {
            out.push((format!("stat.breakItem.{iid}"), cnt));
        }
    }
    let mut kill_keys: Vec<&String> = player.stats_kill_entity.keys().collect();
    kill_keys.sort();
    for name in kill_keys {
        if let Some(&cnt) = player.stats_kill_entity.get(name)
            && cnt > 0
        {
            out.push((format!("stat.killEntity.{name}"), cnt));
        }
    }
    let mut killed_by_keys: Vec<&String> = player.stats_killed_by.keys().collect();
    killed_by_keys.sort();
    for name in killed_by_keys {
        if let Some(&cnt) = player.stats_killed_by.get(name)
            && cnt > 0
        {
            out.push((format!("stat.entityKilledBy.{name}"), cnt));
        }
    }
    let mut ach_keys: Vec<&String> = player.achievements.keys().collect();
    ach_keys.sort();
    for ach in ach_keys {
        if let Some(&val) = player.achievements.get(ach)
            && val > 0
        {
            out.push((ach.clone(), val));
        }
    }
    out
}

/// Persist player statistics & achievements to vanilla `<save_dir>/stats/<uuid>.json`.
pub(crate) fn save_player_stats_json(dir: &Path, player: &ConnectedPlayer) {
    let stats_dir = dir.join("stats");
    let _ = std::fs::create_dir_all(&stats_dir);
    let path = stats_dir.join(format!("{}.json", player.uuid_str));
    let pairs = collect_player_stats(player);
    let mut json = String::with_capacity(64 + pairs.len() * 32);
    json.push('{');
    for (idx, (k, v)) in pairs.iter().enumerate() {
        if idx > 0 {
            json.push(',');
        }
        json.push('"');
        json.push_str(&escape_json_str(k));
        json.push_str("\":");
        json.push_str(&v.to_string());
    }
    json.push('}');
    let _ = atomic_write_file(&path, json.as_bytes());
}

/// Load persisted player statistics & achievements from `<save_dir>/stats/<uuid>.json`.
pub(crate) fn load_player_stats_json(dir: &Path, player: &mut ConnectedPlayer) {
    let path = dir.join("stats").join(format!("{}.json", player.uuid_str));
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return;
    };
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let skip_ws = |idx: &mut usize| {
        while *idx < len && bytes[*idx].is_ascii_whitespace() {
            *idx += 1;
        }
    };
    let parse_str = |idx: &mut usize| -> Option<String> {
        if *idx >= len || bytes[*idx] != b'"' {
            return None;
        }
        *idx += 1;
        let mut s = String::new();
        while *idx < len {
            let b = bytes[*idx];
            if b == b'\\' && *idx + 1 < len {
                *idx += 1;
                match bytes[*idx] {
                    b'"' => s.push('"'),
                    b'\\' => s.push('\\'),
                    b'/' => s.push('/'),
                    b'n' => s.push('\n'),
                    b'r' => s.push('\r'),
                    b't' => s.push('\t'),
                    other => s.push(other as char),
                }
                *idx += 1;
            } else if b == b'"' {
                *idx += 1;
                return Some(s);
            } else {
                s.push(b as char);
                *idx += 1;
            }
        }
        None
    };
    skip_ws(&mut i);
    if i >= len || bytes[i] != b'{' {
        return;
    }
    i += 1;
    loop {
        skip_ws(&mut i);
        if i >= len || bytes[i] == b'}' {
            break;
        }
        let Some(key) = parse_str(&mut i) else {
            break;
        };
        skip_ws(&mut i);
        if i >= len || bytes[i] != b':' {
            break;
        }
        i += 1;
        skip_ws(&mut i);
        if i >= len {
            break;
        }
        // Handle both integer values (`123`) and vanilla nested stat objects (`{"value":123,...}`)
        let mut parsed_val: Option<i32> = None;
        if bytes[i] == b'{' {
            let mut depth = 1usize;
            let obj_start = i;
            i += 1;
            while i < len && depth > 0 {
                if bytes[i] == b'"' {
                    let _ = parse_str(&mut i);
                } else if bytes[i] == b'{' {
                    depth += 1;
                    i += 1;
                } else if bytes[i] == b'}' {
                    depth -= 1;
                    i += 1;
                } else {
                    i += 1;
                }
            }
            if let Some(pos) = raw[obj_start..i].find("\"value\"") {
                let rest = &raw[obj_start + pos + 7..i];
                if let Some(colon) = rest.find(':') {
                    let num_str: String = rest[colon + 1..]
                        .trim_start()
                        .chars()
                        .take_while(|c| c.is_ascii_digit() || *c == '-')
                        .collect();
                    parsed_val = num_str.parse::<i32>().ok();
                }
            }
        } else {
            let start = i;
            if bytes[i] == b'-' {
                i += 1;
            }
            while i < len && bytes[i].is_ascii_digit() {
                i += 1;
            }
            parsed_val = raw[start..i].parse::<i32>().ok();
        }
        if let Some(val) = parsed_val {
            if key == "stat.playOneMinute" {
                player.ticks_played = val.max(0);
            } else if key == "stat.walkOneCm" {
                player.walk_cm = val.max(0);
            } else if let Some(rest) = key.strip_prefix("stat.mineBlock.") {
                if let Some(block_id) = parse_stat_item_or_block_id(rest).filter(|&v| v >= 0)
                    && val > 0
                {
                    let cbid = canonical_mine_block_stat_id(block_id as u16);
                    *player.stats_mine_block.entry(cbid).or_insert(0) += val;
                    player.blocks_broken = player.blocks_broken.saturating_add(val);
                }
            } else if let Some(rest) = key.strip_prefix("stat.useItem.") {
                if let Some(iid) = parse_stat_item_or_block_id(rest)
                    && val > 0
                {
                    *player.stats_use_item.entry(iid).or_insert(0) += val;
                    player.blocks_placed = player.blocks_placed.saturating_add(val);
                }
            } else if let Some(rest) = key.strip_prefix("stat.craftItem.") {
                if let Some(iid) = parse_stat_item_or_block_id(rest)
                    && val > 0
                {
                    *player.stats_craft_item.entry(iid).or_insert(0) += val;
                }
            } else if let Some(rest) = key.strip_prefix("stat.breakItem.") {
                if let Some(iid) = parse_stat_item_or_block_id(rest)
                    && val > 0
                {
                    *player.stats_break_item.entry(iid).or_insert(0) += val;
                }
            } else if let Some(rest) = key.strip_prefix("stat.killEntity.") {
                if !rest.is_empty() && val > 0 {
                    player.stats_kill_entity.insert(rest.to_string(), val);
                }
            } else if let Some(rest) = key.strip_prefix("stat.entityKilledBy.") {
                if !rest.is_empty() && val > 0 {
                    player.stats_killed_by.insert(rest.to_string(), val);
                }
            } else if key.starts_with("stat.") && val > 0 {
                player.stats_general.insert(key, val);
            } else if key.starts_with("achievement.") && val > 0 {
                player.achievements.insert(key, val);
            }
        }
        skip_ws(&mut i);
        if i < len && bytes[i] == b',' {
            i += 1;
        }
    }
}

pub(crate) fn player_to_save_data_with_extra(
    player: &ConnectedPlayer,
    extra: Option<&PlayerExtraState>,
) -> PlayerSaveData {
    let mut inv = Vec::new();
    // Vanilla InventoryPlayer NBT slot numbering:
    // 0..=8 hotbar (container 36..=44), 9..=35 main (container 9..=35),
    // 100=boots (8), 101=leggings (7), 102=chestplate (6), 103=helmet (5).
    for hotbar_idx in 0..9usize {
        if let Some(item) = player.inventory.get(36 + hotbar_idx).and_then(|s| s.as_ref()) {
            inv.push(PlayerInventorySlot::new(hotbar_idx as u8, item.clone()));
        }
    }
    for main_idx in 9..36usize {
        if let Some(item) = player.inventory.get(main_idx).and_then(|s| s.as_ref()) {
            inv.push(PlayerInventorySlot::new(main_idx as u8, item.clone()));
        }
    }
    for (container_slot, nbt_slot) in [(8usize, 100u8), (7, 101), (6, 102), (5, 103)] {
        if let Some(item) = player.inventory.get(container_slot).and_then(|s| s.as_ref()) {
            inv.push(PlayerInventorySlot::new(nbt_slot, item.clone()));
        }
    }

    let mut eff_keys: Vec<u8> = player.effects.keys().copied().collect();
    eff_keys.sort_unstable();
    let mut active_effects = Vec::with_capacity(eff_keys.len());
    for eff_id in eff_keys {
        if let Some(eff) = player.effects.get(&eff_id)
            && eff.duration > 0
        {
            active_effects.push(SavedPotionEffect {
                id: eff_id as i8,
                amplifier: eff.amplifier as i8,
                duration: eff.duration,
                ambient: eff.ambient,
                show_particles: eff.show_particles,
            });
        }
    }

    let motion = extra
        .map(|ex| [ex.vx, ex.vy, ex.vz])
        .unwrap_or([0.0, 0.0, 0.0]);
    let absorption_amount = extra.map(|ex| ex.absorption_amount.max(0.0)).unwrap_or(0.0);

    let gm = player.gamemode & 0x03;
    PlayerSaveData {
        pos: [player.x, player.y, player.z],
        motion,
        rotation: [player.yaw, player.pitch],
        health: player.health,
        food_level: player.food,
        food_saturation: player.saturation,
        food_exhaustion: player.food_exhaustion,
        food_tick_timer: player.food_tick_timer,
        xp_level: player.xp_level,
        xp_progress: player.xp_bar,
        xp_total: player.xp_total,
        xp_seed: player.enchant_xp_seed,
        selected_item_slot: i32::from(player.held_slot.min(8)),
        inventory: inv,
        dimension: player.dimension,
        game_type: i32::from(gm),
        on_ground: player.on_ground,
        fall_distance: player.fall_distance.max(0.0),
        air: player.air_ticks,
        fire: player.fire_ticks,
        absorption_amount,
        score: player.score,
        active_effects,
        spawn: player.spawn_point.map(|sp| (sp.x, sp.y, sp.z, player.spawn_forced)),
        abilities: PlayerAbilitiesSave {
            invulnerable: gm == 1 || gm == 3,
            flying: player.is_flying,
            may_fly: gm == 1 || gm == 3,
            instabuild: gm == 1,
            may_build: gm != 2 && gm != 3,
            fly_speed: player.fly_speed,
            walk_speed: player.walk_speed,
        },
    }
}

pub(crate) fn apply_player_save_data_with_extra(
    player: &mut ConnectedPlayer,
    data: &PlayerSaveData,
    extra: Option<&mut PlayerExtraState>,
) {
    if data.pos[0].is_finite() && data.pos[1].is_finite() && data.pos[2].is_finite() {
        player.x = data.pos[0];
        player.y = data.pos[1];
        player.z = data.pos[2];
    }
    if data.rotation[0].is_finite() && data.rotation[1].is_finite() {
        player.yaw = data.rotation[0];
        player.pitch = data.rotation[1];
    }
    player.dimension = match data.dimension {
        -1 => -1,
        1 => 1,
        _ => 0,
    };
    if let Some((sx, sy, sz, forced)) = data.spawn {
        player.spawn_point = Some(BlockPos::new(sx, sy.clamp(1, 255), sz));
        player.spawn_forced = forced;
    }
    player.on_ground = data.on_ground;
    player.fall_distance = if data.fall_distance.is_finite() {
        data.fall_distance.max(0.0)
    } else {
        0.0
    };
    player.air_ticks = data.air;
    player.fire_ticks = data.fire;
    player.score = data.score;

    // Restore ActiveEffects BEFORE clamping health so Health Boost (`id == 21`) is NOT truncated to 20.0!
    player.effects.clear();
    for eff in &data.active_effects {
        if eff.id > 0 && eff.duration > 0 {
            player.effects.insert(
                eff.id as u8,
                ActivePotionEffect {
                    amplifier: eff.amplifier.max(0) as u8,
                    duration: eff.duration,
                    ambient: eff.ambient,
                    show_particles: eff.show_particles,
                },
            );
        }
    }
    let max_hp = player_max_health(player);
    player.health = data.health.clamp(0.0, max_hp);
    player.food = data.food_level.clamp(0, 20);
    player.saturation = data.food_saturation.clamp(0.0, 20.0);
    player.food_exhaustion = data.food_exhaustion.clamp(0.0, 40.0);
    player.food_tick_timer = data.food_tick_timer.max(0);
    player.xp_level = data.xp_level.max(0);
    player.xp_total = data.xp_total.max(0);
    player.xp_bar = data.xp_progress.clamp(0.0, 1.0);
    if data.xp_seed != 0 {
        player.enchant_xp_seed = data.xp_seed;
    }
    player.is_dead = player.health <= 0.0;
    player.gamemode = (data.game_type & 0x03) as u8;
    player.is_flying = data.abilities.flying && (player.gamemode == 1 || player.gamemode == 3);
    player.fly_speed = if data.abilities.fly_speed.is_finite() && data.abilities.fly_speed > 0.0 {
        data.abilities.fly_speed
    } else {
        0.05
    };
    player.walk_speed = if data.abilities.walk_speed.is_finite() && data.abilities.walk_speed > 0.0 {
        data.abilities.walk_speed
    } else {
        0.1
    };
    if let Some(ex) = extra {
        ex.absorption_amount = if data.absorption_amount.is_finite() {
            data.absorption_amount.max(0.0)
        } else {
            0.0
        };
        if data.motion[0].is_finite()
            && data.motion[1].is_finite()
            && data.motion[2].is_finite()
        {
            ex.vx = data.motion[0];
            ex.vy = data.motion[1];
            ex.vz = data.motion[2];
        }
        ex.synced_air = player.air_ticks;
    }
    player.held_slot = data.selected_item_slot.clamp(0, 8) as u8;
    player.inventory.fill(None);
    for entry in &data.inventory {
        let container_idx = match entry.slot {
            0..=8 => Some(36 + usize::from(entry.slot)),
            9..=35 => Some(usize::from(entry.slot)),
            100 => Some(8),
            101 => Some(7),
            102 => Some(6),
            103 => Some(5),
            _ => None,
        };
        if let Some(idx) = container_idx
            && idx < player.inventory.len()
        {
            player.inventory[idx] = Some(entry.item.clone());
        }
    }
    player.last_chunk = ChunkPos::new((player.x.floor() as i32) >> 4, (player.z.floor() as i32) >> 4);
}

pub(super) fn serialize_tile_items(slots: &[Option<ItemStack>]) -> Vec<NbtTag> {
    let mut items = Vec::new();
    for (idx, slot) in slots.iter().enumerate() {
        if let Some(st) = slot {
            let mut ic = item_stack_to_nbt(st);
            ic.set_byte("Slot", idx as i8);
            items.push(NbtTag::Compound(ic));
        }
    }
    items
}

/// Serialize all vanilla 1.8.9 `TileEntities` residing inside chunk `cp` of `dim_i8`
/// (`AnvilChunkLoader.java:248-256`, `TileEntity.java:190-212`).
pub(super) fn collect_chunk_tile_entities(
    dim_i8: i8,
    chunk_pos: ChunkPos,
    col: &ChunkColumnData,
    world: &ServerWorld,
) -> Vec<NbtCompound> {
    let mut out = Vec::new();
    let base_x = chunk_pos.x * 16;
    let base_z = chunk_pos.z * 16;

    for (sec_y, sec_opt) in col.sections.iter().enumerate() {
        let Some(sec) = sec_opt else {
            continue;
        };
        if sec.non_air_count == 0 {
            continue;
        }
        let base_y = (sec_y as i32) * 16;
        for (idx, &state) in sec.states.iter().enumerate() {
            let block_id = state >> 4;
            if !matches!(
                block_id,
                23 | 25
                    | 52
                    | 54
                    | 61
                    | 62
                    | 63
                    | 68
                    | 84
                    | 116
                    | 117
                    | 130
                    | 137
                    | 138
                    | 140
                    | 144
                    | 146
                    | 149
                    | 150
                    | 151
                    | 154
                    | 158
                    | 176
                    | 177
                    | 178
            ) {
                continue;
            }
            let pos = BlockPos::new(
                base_x + (idx & 0x0F) as i32,
                base_y + ((idx >> 8) & 0x0F) as i32,
                base_z + ((idx >> 4) & 0x0F) as i32,
            );
            let key = (dim_i8, pos);
            let mut te = NbtCompound::new();
            te.set_int("x", pos.x);
            te.set_int("y", pos.y);
            te.set_int("z", pos.z);

            match block_id {
                54 | 146 => {
                    te.set_string("id", "Chest");
                    let items = world
                        .tile_inventories
                        .get(&key)
                        .map(|s| serialize_tile_items(s))
                        .unwrap_or_default();
                    te.set_list("Items", items);
                }
                61 | 62 => {
                    te.set_string("id", "Furnace");
                    let f = world.furnaces.get(&key).copied().unwrap_or_default();
                    te.set_short("BurnTime", f.burn_time);
                    te.set_short("CookTime", f.cook_time);
                    te.set_short("CookTimeTotal", f.total_cook_time);
                    let items = world
                        .tile_inventories
                        .get(&key)
                        .map(|s| serialize_tile_items(s))
                        .unwrap_or_default();
                    te.set_list("Items", items);
                }
                154 => {
                    te.set_string("id", "Hopper");
                    let cd = world.hopper_cooldowns.get(&key).copied().unwrap_or(0);
                    te.set_int("TransferCooldown", i32::from(cd));
                    let items = world
                        .tile_inventories
                        .get(&key)
                        .map(|s| serialize_tile_items(s))
                        .unwrap_or_default();
                    te.set_list("Items", items);
                }
                23 => {
                    te.set_string("id", "Trap");
                    let items = world
                        .tile_inventories
                        .get(&key)
                        .map(|s| serialize_tile_items(s))
                        .unwrap_or_default();
                    te.set_list("Items", items);
                }
                158 => {
                    te.set_string("id", "Dropper");
                    let items = world
                        .tile_inventories
                        .get(&key)
                        .map(|s| serialize_tile_items(s))
                        .unwrap_or_default();
                    te.set_list("Items", items);
                }
                117 => {
                    te.set_string("id", "Cauldron");
                    let b = world.brewing_stands.get(&key).copied().unwrap_or_default();
                    te.set_short("BrewTime", b.brew_time);
                    let items = world
                        .tile_inventories
                        .get(&key)
                        .map(|s| serialize_tile_items(s))
                        .unwrap_or_default();
                    te.set_list("Items", items);
                }
                63 | 68 => {
                    te.set_string("id", "Sign");
                    let lines = world.sign_lines.get(&key);
                    te.set_string("Text1", lines.map(|l| l[0].as_str()).unwrap_or(""));
                    te.set_string("Text2", lines.map(|l| l[1].as_str()).unwrap_or(""));
                    te.set_string("Text3", lines.map(|l| l[2].as_str()).unwrap_or(""));
                    te.set_string("Text4", lines.map(|l| l[3].as_str()).unwrap_or(""));
                }
                138 => {
                    te.set_string("id", "Beacon");
                    let b = world.beacons.get(&key).copied().unwrap_or_default();
                    te.set_int("Levels", i32::from(b.levels));
                    te.set_int("Primary", b.primary);
                    te.set_int("Secondary", b.secondary);
                }
                137 => {
                    te.set_string("id", "Control");
                    let (cmd, track) = world
                        .command_blocks
                        .get(&key)
                        .map(|(c, t)| (c.as_str(), *t))
                        .unwrap_or(("", true));
                    let (success_count, last_output) = world
                        .command_block_meta
                        .get(&key)
                        .map(|(sc, lo)| (*sc, lo.as_str()))
                        .unwrap_or((0, ""));
                    let custom_name = world
                        .tile_custom_names
                        .get(&key)
                        .filter(|s| !s.is_empty())
                        .map(String::as_str)
                        .unwrap_or("@");
                    te.set_string("Command", cmd);
                    te.set_int("SuccessCount", success_count);
                    te.set_string("CustomName", custom_name);
                    te.set_bool("TrackOutput", track);
                    if !last_output.is_empty() {
                        te.set_string("LastOutput", last_output);
                    }
                }
                84 => {
                    te.set_string("id", "RecordPlayer");
                    if let Some(rec_stack) = world.jukebox_record_items.get(&key)
                        && rec_stack.item_id > 0
                    {
                        te.set_int("Record", i32::from(rec_stack.item_id));
                        te.set_compound("RecordItem", item_stack_to_nbt(rec_stack));
                    } else if let Some(&rec) = world.jukeboxes.get(&key)
                        && rec > 0
                    {
                        te.set_int("Record", i32::from(rec));
                        te.set_compound("RecordItem", item_stack_to_nbt(&ItemStack::new(rec, 1, 0)));
                    }
                }
                25 => {
                    te.set_string("id", "Music");
                    let note = world.note_pitches.get(&key).copied().unwrap_or(0);
                    te.set_byte("note", note as i8);
                }
                52 => {
                    te.set_string("id", "MobSpawner");
                    let sp = world
                        .mob_spawners
                        .get(&key)
                        .cloned()
                        .unwrap_or_default();
                    te.set_string("EntityId", &sp.entity_id);
                    te.set_short("Delay", sp.delay);
                    te.set_short("MinSpawnDelay", sp.min_spawn_delay);
                    te.set_short("MaxSpawnDelay", sp.max_spawn_delay);
                    te.set_short("SpawnCount", sp.spawn_count);
                    te.set_short("MaxNearbyEntities", sp.max_nearby_entities);
                    te.set_short("RequiredPlayerRange", sp.required_player_range);
                    te.set_short("SpawnRange", sp.spawn_range);
                    if let Some(ref sd) = sp.spawn_data {
                        te.set_compound("SpawnData", sd.clone());
                    }
                    if let Some(ref pots) = sp.spawn_potentials {
                        te.set_list("SpawnPotentials", pots.clone());
                    }
                }
                140 => {
                    te.set_string("id", "FlowerPot");
                    let (item_id, data) = world.flower_pots.get(&key).copied().unwrap_or((0, 0));
                    let item_str = if item_id > 0 {
                        let nm = item_name(item_id);
                        if nm != "unknown" {
                            format!("minecraft:{nm}")
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    };
                    te.set_string("Item", &item_str);
                    te.set_int("Data", i32::from(data));
                }
                176 | 177 => {
                    te.set_string("id", "Banner");
                    if let Some(banner) = world.banners.get(&key) {
                        te.set_int("Base", banner.base_color);
                        te.set_list("Patterns", banner.patterns.clone());
                    } else {
                        te.set_int("Base", 0);
                        te.set_list("Patterns", Vec::new());
                    }
                }
                144 => {
                    te.set_string("id", "Skull");
                    if let Some(skull) = world.skulls.get(&key) {
                        te.set_byte("SkullType", skull.skull_type);
                        te.set_byte("Rot", skull.rot);
                        if let Some(ref owner) = skull.owner {
                            te.set_compound("Owner", owner.clone());
                        } else if let Some(ref et) = skull.extra_type {
                            te.set_string("ExtraType", et);
                        }
                    } else {
                        te.set_byte("SkullType", 0);
                        te.set_byte("Rot", 0);
                    }
                }
                151 | 178 => {
                    te.set_string("id", "DLDetector");
                }
                149 | 150 => {
                    te.set_string("id", "Comparator");
                    let sig = world.comparator_outputs.get(&key).copied().unwrap_or(0);
                    te.set_int("OutputSignal", i32::from(sig));
                }
                116 => {
                    te.set_string("id", "EnchantTable");
                }
                130 => {
                    te.set_string("id", "EnderChest");
                }
                _ => continue,
            }

            if matches!(block_id, 23 | 54 | 61 | 62 | 116 | 117 | 138 | 146 | 154 | 158)
                && let Some(cname) = world.tile_custom_names.get(&key)
                && !cname.is_empty()
            {
                te.set_string("CustomName", cname);
            }
            if matches!(block_id, 23 | 54 | 61 | 62 | 117 | 138 | 146 | 154 | 158)
                && let Some(lock) = world.tile_locks.get(&key)
                && !lock.is_empty()
            {
                te.set_string("Lock", lock);
            }

            out.push(te);
        }
    }

    out
}

fn serialize_vehicle_nbt(v: &ServerVehicle, world: &ServerWorld) -> NbtCompound {
    let id = match v.kind {
        VehicleKind::Boat => "Boat",
        VehicleKind::Minecart => "MinecartRideable",
        VehicleKind::ChestMinecart => "MinecartChest",
        VehicleKind::FurnaceMinecart => "MinecartFurnace",
        VehicleKind::TntMinecart => "MinecartTNT",
        VehicleKind::HopperMinecart => "MinecartHopper",
        VehicleKind::CommandBlockMinecart => "MinecartCommandBlock",
    };
    let mut compound = NbtCompound::new();
    compound.set_string("id", id);
    compound.set_list(
        "Pos",
        vec![NbtTag::Double(v.x), NbtTag::Double(v.y), NbtTag::Double(v.z)],
    );
    compound.set_list(
        "Motion",
        vec![
            NbtTag::Double(v.vx),
            NbtTag::Double(v.vy),
            NbtTag::Double(v.vz),
        ],
    );
    compound.set_list("Rotation", vec![NbtTag::Float(v.yaw), NbtTag::Float(0.0)]);
    match v.kind {
        VehicleKind::ChestMinecart => {
            compound.set_list("Items", serialize_tile_items(&v.inventory));
        }
        VehicleKind::HopperMinecart => {
            compound.set_list("Items", serialize_tile_items(&v.inventory));
            compound.set_int("TransferCooldown", i32::from(v.hopper_cooldown));
        }
        VehicleKind::FurnaceMinecart => {
            compound.set_short("Fuel", v.fuel_ticks.min(i16::MAX as u16) as i16);
            let (px, pz) = world
                .vehicle_extra
                .get(&v.entity_id)
                .map(|ex| (ex.push_x, ex.push_z))
                .unwrap_or((0.0, 0.0));
            compound.set_double("PushX", px);
            compound.set_double("PushZ", pz);
        }
        VehicleKind::TntMinecart => {
            compound.set_int("TNTFuse", i32::from(v.tnt_fuse));
        }
        VehicleKind::CommandBlockMinecart => {
            if let Some(vex) = world.vehicle_extra.get(&v.entity_id) {
                compound.set_string("Command", &vex.command_block_command);
                compound.set_int("SuccessCount", vex.command_block_success_count);
                compound.set_bool("TrackOutput", vex.command_block_track_output);
                if vex.command_block_track_output && !vex.command_block_last_output.is_empty() {
                    compound.set_string("LastOutput", &vex.command_block_last_output);
                }
            }
        }
        VehicleKind::Boat | VehicleKind::Minecart => {}
    }
    if let Some(vex) = world.vehicle_extra.get(&v.entity_id) {
        if vex.custom_display_tile {
            compound.set_bool("CustomDisplayTile", true);
            compound.set_int("DisplayTile", vex.display_tile);
            compound.set_int("DisplayData", vex.display_data);
            compound.set_int("DisplayOffset", vex.display_offset);
        }
        if let Some(ref cname) = vex.custom_name
            && !cname.is_empty()
        {
            compound.set_string("CustomName", cname);
        }
    }
    compound
}

fn serialize_mob_nbt_with_riding(
    mob: &ServerMob,
    dim_i32: i32,
    world: &ServerWorld,
    ridden_vehicle_ids: &mut HashSet<i32>,
    depth: usize,
) -> Option<NbtCompound> {
    let spec = mob_spec(mob.mob_type)?;
    let mut compound = NbtCompound::new();
    compound.set_string("id", spec.name);
    compound.set_list(
        "Pos",
        vec![NbtTag::Double(mob.x), NbtTag::Double(mob.y), NbtTag::Double(mob.z)],
    );
    compound.set_list(
        "Motion",
        vec![
            NbtTag::Double(mob.vx),
            NbtTag::Double(mob.vy),
            NbtTag::Double(mob.vz),
        ],
    );
    compound.set_list("Rotation", vec![NbtTag::Float(mob.yaw), NbtTag::Float(mob.pitch)]);
    compound.set_bool("OnGround", mob.on_ground);
    compound.set_float("HealF", mob.hp);
    if mob.dragon.as_ref().is_some_and(|d| d.no_ai) {
        compound.set_bool("NoAI", true);
    }
    compound.set_short("Health", mob.hp.ceil() as i16);
    compound.set_short("Fire", mob.fire_ticks);
    compound.set_short("Air", mob.air_ticks);
    compound.set_bool("PersistenceRequired", mob.persistent);
    if let Some(ref cname) = mob.custom_name {
        compound.set_string("CustomName", cname);
    }
    if mob.custom_name_visible {
        compound.set_bool("CustomNameVisible", true);
    }

    let extra = world.mob_extra.get(&mob.entity_id);
    if mob.mob_type == 54 || mob.mob_type == 57 {
        if mob.is_baby {
            compound.set_bool("IsBaby", true);
        }
    } else if mob.is_baby {
        compound.set_int("Age", mob.growth_ticks.min(-1));
    } else if mob.breed_cooldown > 0 {
        compound.set_int("Age", i32::from(mob.breed_cooldown));
    }
    if mob.in_love_ticks > 0 {
        compound.set_int("InLove", i32::from(mob.in_love_ticks));
    }

    match mob.mob_type {
        91 => {
            compound.set_byte("Color", (mob.sheep_color & 0x0F) as i8);
            compound.set_bool("Sheared", mob.sheared);
        }
        90 => {
            compound.set_bool("Saddle", mob.saddled);
        }
        95 => {
            if let Some(ref owner) = mob.owner_uuid {
                compound.set_string("OwnerUUID", owner);
            }
            compound.set_bool("Sitting", mob.sitting);
            compound.set_byte("CollarColor", (mob.collar_color & 0x0F) as i8);
            if extra.is_some_and(|e| e.wolf_angry) {
                compound.set_bool("Angry", true);
            }
        }
        98 => {
            compound.set_int("CatType", i32::from(mob.cat_type));
            if let Some(ref owner) = mob.owner_uuid {
                compound.set_string("OwnerUUID", owner);
            }
            compound.set_bool("Sitting", mob.sitting);
        }
        101 => {
            compound.set_int("RabbitType", i32::from(mob.rabbit_type));
        }
        100 => {
            if let Some(stats) = extra.and_then(|ex| ex.horse_attributes.as_deref()) {
                stats.write(&mut compound);
            }
            compound.set_bool("Tame", mob.tamed);
            compound.set_int("Type", i32::from(mob.cat_type));
            compound.set_bool("Saddle", mob.saddled);
            if let Some(ref owner) = mob.owner_uuid {
                compound.set_string("OwnerUUID", owner);
            }
            let variant = extra.map(|e| e.horse_variant).unwrap_or(0);
            let temper = extra.map(|e| e.horse_temper).unwrap_or(0);
            compound.set_int("Variant", variant);
            compound.set_int("Temper", temper);
            if let Some(hinv) = world.horse_inventories.get(&mob.entity_id) {
                if let Some(Some(saddle)) = hinv.first() {
                    compound.set_compound("SaddleItem", item_stack_to_nbt(saddle));
                } else if mob.saddled {
                    compound.set_compound("SaddleItem", item_stack_to_nbt(&ItemStack::new(329, 1, 0)));
                }
                if let Some(Some(armor)) = hinv.get(1) {
                    compound.set_compound("ArmorItem", item_stack_to_nbt(armor));
                } else if let Some(ex) = extra
                    && (1..=3).contains(&ex.horse_armor)
                {
                    let aid = match ex.horse_armor {
                        1 => 417,
                        2 => 418,
                        _ => 419,
                    };
                    compound.set_compound("ArmorItem", item_stack_to_nbt(&ItemStack::new(aid, 1, 0)));
                }
                if hinv.len() > 2 {
                    compound.set_bool("ChestedHorse", true);
                    let mut chest_items = Vec::new();
                    for (idx, slot) in hinv.iter().enumerate().skip(2) {
                        if let Some(st) = slot {
                            let mut ic = item_stack_to_nbt(st);
                            ic.set_byte("Slot", idx as i8);
                            chest_items.push(NbtTag::Compound(ic));
                        }
                    }
                    compound.set_list("Items", chest_items);
                }
            } else {
                if mob.saddled {
                    compound.set_compound("SaddleItem", item_stack_to_nbt(&ItemStack::new(329, 1, 0)));
                }
                if let Some(ex) = extra
                    && (1..=3).contains(&ex.horse_armor)
                {
                    let aid = match ex.horse_armor {
                        1 => 417,
                        2 => 418,
                        _ => 419,
                    };
                    compound.set_compound("ArmorItem", item_stack_to_nbt(&ItemStack::new(aid, 1, 0)));
                }
            }
        }
        120 => {
            let prof = extra
                .map(|e| e.horse_variant.rem_euclid(5))
                .unwrap_or_else(|| mob.entity_id.rem_euclid(5));
            compound.set_int("Profession", prof);
            if let Some(ex) = extra {
                compound.set_int("Career", i32::from(ex.villager_career_id));
                compound.set_int("CareerLevel", i32::from(ex.villager_career_level));
                compound.set_int("Riches", ex.villager_riches);
                compound.set_bool("Willing", ex.villager_willing_to_mate);
                if !ex.villager_offers.is_empty() {
                    compound.set_compound("Offers", serialize_villager_offers(&ex.villager_offers));
                }
            }
        }
        54 => {
            if let Some(ex) = extra {
                if ex.is_zombie_villager {
                    compound.set_bool("IsVillager", true);
                }
                if ex.conversion_ticks > 0 {
                    compound.set_int("ConversionTime", ex.conversion_ticks);
                }
                if ex.can_break_doors {
                    compound.set_bool("CanBreakDoors", true);
                }
            }
        }
        58 => {
            if let Some(ex) = extra
                && let Some((cbid, cmeta)) = ex.enderman_carried_block
            {
                compound.set_short("carried", cbid as i16);
                compound.set_short("carriedData", i16::from(cmeta));
            }
        }
        51 => {
            compound.set_byte("SkeletonType", i8::from(extra.is_some_and(|e| e.is_wither_skeleton)));
        }
        55 | 62 => {
            if let Some(ex) = extra
                && ex.slime_size > 0
            {
                compound.set_int("Size", i32::from(ex.slime_size.saturating_sub(1)));
            }
        }
        50 => {
            if let Some(ex) = extra {
                if ex.creeper_charged {
                    compound.set_bool("powered", true);
                }
                if ex.creeper_max_fuse > 0 {
                    compound.set_short("Fuse", ex.creeper_max_fuse);
                }
                if ex.creeper_ignited {
                    compound.set_bool("ignited", true);
                }
            }
        }
        67 => {
            if extra.is_some_and(|e| e.endermite_player_spawned) {
                compound.set_bool("PlayerSpawned", true);
            }
        }
        68 => {
            if extra.is_some_and(|e| e.is_elder) {
                compound.set_bool("Elder", true);
            }
        }
        99 => {
            if extra.is_some_and(|e| e.player_created) {
                compound.set_bool("PlayerCreated", true);
            }
        }
        57 => {
            if let Some(ex) = extra
                && ex.pigzombie_anger > 0
            {
                compound.set_short("Anger", ex.pigzombie_anger.min(i32::from(i16::MAX)) as i16);
            }
        }
        93 => {
            if extra.is_some_and(|e| e.is_chicken_jockey) {
                compound.set_bool("IsChickenJockey", true);
            }
        }
        _ => {}
    }

    if let Some((fpos, _)) = mob.leashed_to_fence {
        compound.set_bool("Leashed", true);
        let mut leash = NbtCompound::new();
        leash.set_int("X", fpos.x);
        leash.set_int("Y", fpos.y);
        leash.set_int("Z", fpos.z);
        compound.set_compound("Leash", leash);
    }

    if let Some(ex) = extra {
        if ex.equipment.iter().any(Option::is_some) {
            let mut eq_list = Vec::with_capacity(5);
            for slot in &ex.equipment {
                if let Some(st) = slot {
                    eq_list.push(NbtTag::Compound(item_stack_to_nbt(st)));
                } else {
                    eq_list.push(NbtTag::Compound(NbtCompound::new()));
                }
            }
            compound.set_list("Equipment", eq_list);
        }
        if let Some(dc) = ex.drop_chances {
            compound.set_list(
                "DropChances",
                dc.iter().map(|&v| NbtTag::Float(v)).collect(),
            );
        }
        if ex.can_pick_up_loot {
            compound.set_bool("CanPickUpLoot", true);
        }
        if !ex.effects.is_empty() {
            compound.set_list("ActiveEffects", serialize_active_effects(&ex.effects));
        }
    }

    // Recursively serialize `Riding` chains (mob-on-mob Spider/Chicken Jockeys + vehicles,
    // matching `AnvilChunkLoader.java:237-245` & `Entity.writeToNBTOptional`).
    if depth < 16 {
        if let Some(mount_eid) = extra.and_then(|e| e.riding_mob_id)
            && mount_eid != mob.entity_id
            && let Some(mount_mob) = world
                .mobs
                .iter()
                .find(|other| other.entity_id == mount_eid && other.dimension == dim_i32)
            && let Some(mount_nbt) = serialize_mob_nbt_with_riding(
                mount_mob,
                dim_i32,
                world,
                ridden_vehicle_ids,
                depth + 1,
            )
        {
            compound.set_compound("Riding", mount_nbt);
        } else if let Some(v) = world
            .vehicles
            .iter()
            .find(|v| v.dimension == dim_i32 && v.rider_mob_id == Some(mob.entity_id))
        {
            compound.set_compound("Riding", serialize_vehicle_nbt(v, world));
            ridden_vehicle_ids.insert(v.entity_id);
        }
    }

    Some(compound)
}

/// Serialize all live non-player `Entities` belonging to `chunk_set` in `dim_i8`
/// (`AnvilChunkLoader.java:235-247`).
pub(crate) fn collect_chunk_entities(
    dim_i8: i8,
    chunk_set: &HashSet<ChunkPos>,
    world: &ServerWorld,
) -> HashMap<ChunkPos, Vec<NbtCompound>> {
    let dim_i32 = i32::from(dim_i8);
    let mut out: HashMap<ChunkPos, Vec<NbtCompound>> = HashMap::new();
    let mut ridden_vehicle_ids: HashSet<i32> = HashSet::new();
    // Vanilla `Entity.writeToNBTOptional`: entities currently ridden by another entity are
    // serialized exclusively inside their rider's `"Riding"` compound (never as separate top-level entries).
    let ridden_mob_ids: HashSet<i32> = world
        .mobs
        .iter()
        .filter(|m| m.dimension == dim_i32)
        .filter_map(|m| {
            world
                .mob_extra
                .get(&m.entity_id)
                .and_then(|ex| ex.riding_mob_id)
                .filter(|&mount_eid| mount_eid != m.entity_id)
        })
        .collect();

    for m in &world.mobs {
        if m.dimension != dim_i32 || ridden_mob_ids.contains(&m.entity_id) {
            continue;
        }
        let chunk_pos = ChunkPos::new((m.x.floor() as i32) >> 4, (m.z.floor() as i32) >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        if let Some(c) =
            serialize_mob_nbt_with_riding(m, dim_i32, world, &mut ridden_vehicle_ids, 0)
        {
            out.entry(chunk_pos).or_default().push(c);
        }
    }

    for it in &world.dropped_items {
        if it.dimension != dim_i32 {
            continue;
        }
        let chunk_pos = ChunkPos::new((it.x.floor() as i32) >> 4, (it.z.floor() as i32) >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        let mut c = NbtCompound::new();
        c.set_string("id", "Item");
        c.set_list(
            "Pos",
            vec![NbtTag::Double(it.x), NbtTag::Double(it.y), NbtTag::Double(it.z)],
        );
        c.set_list(
            "Motion",
            vec![
                NbtTag::Double(it.vx),
                NbtTag::Double(it.vy),
                NbtTag::Double(it.vz),
            ],
        );
        c.set_list("Rotation", vec![NbtTag::Float(0.0), NbtTag::Float(0.0)]);
        c.set_short("Age", it.age_ticks as i16);
        c.set_short("Health", i16::from(it.health as i8));
        c.set_short("PickupDelay", it.pickup_delay as i16);
        c.set_compound("Item", item_stack_to_nbt(&it.stack));
        out.entry(chunk_pos).or_default().push(c);
    }

    for orb in &world.xp_orbs {
        if orb.dimension != dim_i32 {
            continue;
        }
        let chunk_pos = ChunkPos::new((orb.x.floor() as i32) >> 4, (orb.z.floor() as i32) >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        let mut c = NbtCompound::new();
        c.set_string("id", "XPOrb");
        c.set_list(
            "Pos",
            vec![
                NbtTag::Double(orb.x),
                NbtTag::Double(orb.y),
                NbtTag::Double(orb.z),
            ],
        );
        c.set_list(
            "Motion",
            vec![
                NbtTag::Double(orb.vx),
                NbtTag::Double(orb.vy),
                NbtTag::Double(orb.vz),
            ],
        );
        c.set_short("Age", orb.age_ticks as i16);
        c.set_short("Value", orb.value);
        out.entry(chunk_pos).or_default().push(c);
    }

    for ec in &world.ender_crystals {
        if ec.dimension != dim_i32 {
            continue;
        }
        let chunk_pos = ChunkPos::new((ec.x.floor() as i32) >> 4, (ec.z.floor() as i32) >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        let mut c = NbtCompound::new();
        c.set_string("id", "EnderCrystal");
        c.set_list(
            "Pos",
            vec![NbtTag::Double(ec.x), NbtTag::Double(ec.y), NbtTag::Double(ec.z)],
        );
        out.entry(chunk_pos).or_default().push(c);
    }

    for ast in &world.armor_stands {
        if ast.dimension != dim_i32 {
            continue;
        }
        let chunk_pos = ChunkPos::new((ast.x.floor() as i32) >> 4, (ast.z.floor() as i32) >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        let mut c = NbtCompound::new();
        c.set_string("id", "ArmorStand");
        c.set_list(
            "Pos",
            vec![
                NbtTag::Double(ast.x),
                NbtTag::Double(ast.y),
                NbtTag::Double(ast.z),
            ],
        );
        c.set_list("Rotation", vec![NbtTag::Float(ast.yaw), NbtTag::Float(0.0)]);
        let mut eq_list = Vec::with_capacity(5);
        for slot in &ast.equipment {
            if let Some(st) = slot {
                eq_list.push(NbtTag::Compound(item_stack_to_nbt(st)));
            } else {
                eq_list.push(NbtTag::Compound(NbtCompound::new()));
            }
        }
        c.set_list("Equipment", eq_list);
        let mut pose = NbtCompound::new();
        pose.set_list("Head", serialize_pose_vec3(ast.head_pose));
        pose.set_list("Body", serialize_pose_vec3(ast.body_pose));
        pose.set_list("LeftArm", serialize_pose_vec3(ast.left_arm_pose));
        pose.set_list("RightArm", serialize_pose_vec3(ast.right_arm_pose));
        pose.set_list("LeftLeg", serialize_pose_vec3(ast.left_leg_pose));
        pose.set_list("RightLeg", serialize_pose_vec3(ast.right_leg_pose));
        c.set_compound("Pose", pose);
        c.set_bool("Small", ast.small);
        c.set_bool("ShowArms", ast.show_arms);
        c.set_bool("NoBasePlate", ast.no_base_plate);
        c.set_bool("Marker", ast.marker);
        c.set_bool("Invisible", ast.invisible);
        c.set_bool("NoGravity", ast.no_gravity);
        c.set_int("DisabledSlots", ast.disabled_slots);
        out.entry(chunk_pos).or_default().push(c);
    }

    for frame in &world.item_frames {
        if frame.dimension != dim_i32 {
            continue;
        }
        let chunk_pos = ChunkPos::new(frame.hanging_pos.x >> 4, frame.hanging_pos.z >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        let center = frame.center_pos();
        let mut c = NbtCompound::new();
        c.set_string("id", "ItemFrame");
        c.set_list(
            "Pos",
            vec![
                NbtTag::Double(center[0]),
                NbtTag::Double(center[1]),
                NbtTag::Double(center[2]),
            ],
        );
        c.set_list(
            "Motion",
            vec![NbtTag::Double(0.0), NbtTag::Double(0.0), NbtTag::Double(0.0)],
        );
        c.set_list(
            "Rotation",
            vec![
                NbtTag::Float(f32::from(frame.facing & 3) * 90.0),
                NbtTag::Float(0.0),
            ],
        );
        c.set_byte("Facing", (frame.facing & 3) as i8);
        c.set_int("TileX", frame.hanging_pos.x);
        c.set_int("TileY", frame.hanging_pos.y);
        c.set_int("TileZ", frame.hanging_pos.z);
        if let Some(ref st) = frame.item {
            c.set_compound("Item", item_stack_to_nbt(st));
            c.set_byte("ItemRotation", (frame.rotation % 8) as i8);
            c.set_float("ItemDropChance", frame.item_drop_chance);
        }
        out.entry(chunk_pos).or_default().push(c);
    }

    for painting in &world.paintings {
        if painting.dimension != dim_i32 {
            continue;
        }
        let chunk_pos = ChunkPos::new(painting.hanging_pos.x >> 4, painting.hanging_pos.z >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        let center = painting.center_pos();
        let mut c = NbtCompound::new();
        c.set_string("id", "Painting");
        c.set_list(
            "Pos",
            vec![
                NbtTag::Double(center[0]),
                NbtTag::Double(center[1]),
                NbtTag::Double(center[2]),
            ],
        );
        c.set_list(
            "Motion",
            vec![NbtTag::Double(0.0), NbtTag::Double(0.0), NbtTag::Double(0.0)],
        );
        c.set_list(
            "Rotation",
            vec![
                NbtTag::Float(f32::from(painting.facing & 3) * 90.0),
                NbtTag::Float(0.0),
            ],
        );
        c.set_byte("Facing", (painting.facing & 3) as i8);
        c.set_int("TileX", painting.hanging_pos.x);
        c.set_int("TileY", painting.hanging_pos.y);
        c.set_int("TileZ", painting.hanging_pos.z);
        c.set_string("Motive", &painting.motive);
        out.entry(chunk_pos).or_default().push(c);
    }

    for v in &world.vehicles {
        if v.dimension != dim_i32 || ridden_vehicle_ids.contains(&v.entity_id) {
            continue;
        }
        let chunk_pos = ChunkPos::new((v.x.floor() as i32) >> 4, (v.z.floor() as i32) >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        out.entry(chunk_pos)
            .or_default()
            .push(serialize_vehicle_nbt(v, world));
    }

    for t in &world.primed_tnts {
        if t.dimension != dim_i32 {
            continue;
        }
        let chunk_pos = ChunkPos::new((t.x.floor() as i32) >> 4, (t.z.floor() as i32) >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        let mut c = NbtCompound::new();
        c.set_string("id", "PrimedTnt");
        c.set_list(
            "Pos",
            vec![NbtTag::Double(t.x), NbtTag::Double(t.y), NbtTag::Double(t.z)],
        );
        c.set_list(
            "Motion",
            vec![
                NbtTag::Double(t.vx),
                NbtTag::Double(t.vy),
                NbtTag::Double(t.vz),
            ],
        );
        c.set_list("Rotation", vec![NbtTag::Float(0.0), NbtTag::Float(0.0)]);
        if t.fuse <= 127 {
            c.set_byte("Fuse", t.fuse.max(0) as i8);
        } else {
            c.set_short("Fuse", t.fuse);
        }
        out.entry(chunk_pos).or_default().push(c);
    }

    for proj in &world.projectiles {
        if proj.dimension != dim_i32 {
            continue;
        }
        let chunk_pos = ChunkPos::new((proj.x.floor() as i32) >> 4, (proj.z.floor() as i32) >> 4);
        if !chunk_set.contains(&chunk_pos) {
            continue;
        }
        let id = match proj.kind {
            ProjectileKind::Arrow => "Arrow",
            ProjectileKind::Snowball => "Snowball",
            ProjectileKind::Egg => "ThrownEgg",
            ProjectileKind::EnderPearl => "ThrownEnderpearl",
            ProjectileKind::SplashPotion => "ThrownPotion",
            ProjectileKind::ExpBottle => "ThrownExpBottle",
            ProjectileKind::EyeOfEnder => "EyeOfEnderSignal",
            ProjectileKind::Fireball => "Fireball",
            ProjectileKind::WitherSkull => "WitherSkull",
            ProjectileKind::Firework => "FireworksRocketEntity",
        };
        let mut c = NbtCompound::new();
        c.set_string("id", id);
        c.set_list(
            "Pos",
            vec![
                NbtTag::Double(proj.x),
                NbtTag::Double(proj.y),
                NbtTag::Double(proj.z),
            ],
        );
        c.set_list(
            "Motion",
            vec![
                NbtTag::Double(proj.vx),
                NbtTag::Double(proj.vy),
                NbtTag::Double(proj.vz),
            ],
        );
        c.set_list(
            "Rotation",
            vec![NbtTag::Float(proj.yaw), NbtTag::Float(proj.pitch)],
        );
        if proj.kind == ProjectileKind::Arrow {
            c.set_bool("inGround", proj.in_ground);
            if let Some(sb) = proj.stuck_block {
                c.set_short("xTile", sb.x as i16);
                c.set_short("yTile", sb.y as i16);
                c.set_short("zTile", sb.z as i16);
            } else {
                c.set_short("xTile", -1);
                c.set_short("yTile", -1);
                c.set_short("zTile", -1);
            }
            c.set_byte("pickup", if proj.can_pickup { 1 } else { 0 });
            c.set_short("life", proj.ticks_in_ground.min(i16::MAX as u16) as i16);
            let arrow_dmg = if proj.bow_power > 0 {
                2.0 + f64::from(proj.bow_power) * 0.5 + 0.5
            } else {
                2.0
            };
            c.set_double("damage", arrow_dmg);
            c.set_byte("punch", proj.bow_punch as i8);
            c.set_short("Fire", if proj.bow_flame { 100 } else { -1 });
            c.set_bool("crit", world.projectile_critical.contains(&proj.entity_id));
        } else if proj.kind == ProjectileKind::SplashPotion {
            c.set_int("potionValue", i32::from(proj.potion_damage));
            c.set_compound(
                "Potion",
                item_stack_to_nbt(&ItemStack::new(373, 1, proj.potion_damage)),
            );
        }
        out.entry(chunk_pos).or_default().push(c);
    }

    out
}

pub(crate) fn save_world_state(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    extra_player: Option<&ConnectedPlayer>,
) {
    let Some(dir) = world.save_dir.clone() else {
        return;
    };
    // Vanilla `WorldServer.checkSessionLock()` (`SaveHandler.java:63-78`): abort saving if another
    // process overwrote `<save_dir>/session.lock` since this world was opened.
    if let Some(expected_ts) = world.session_lock_ts
        && matches!(check_session_lock(&dir, expected_ts), Ok(false))
    {
        return;
    }

    // 1. Save all dirty chunks UNION every chunk currently containing any entity, TileEntity,
    //    or updated InhabitedTime across Overworld (0), Nether (-1), and End (1) (A-P0-1 & A-P1-1),
    //    preserving `has_sky = (dim == 0)` (`AnvilChunkLoader.java`).
    let mut chunks_to_save: HashSet<(i8, i32, i32)> = world.dirty_chunks.clone();
    chunks_to_save.extend(world.dirty_inhabited_chunks.iter().copied());
    chunks_to_save.extend(collect_entity_and_te_chunks(world));
    if !chunks_to_save.is_empty() {
        for &(d, cx, cz) in &chunks_to_save {
            let _ = world.get_or_generate_chunk_in_dim(i32::from(d), cx, cz);
        }
        let mut all_ok = true;
        for dim_i8 in [0i8, -1, 1] {
            let mut to_save: Vec<(ChunkPos, ChunkColumn)> = Vec::new();
            let mut tile_entities_map: HashMap<ChunkPos, Vec<NbtCompound>> = HashMap::new();
            let mut inhabited_map: HashMap<ChunkPos, i64> = HashMap::new();
            let mut chunk_set: HashSet<ChunkPos> = HashSet::new();
            for &(d, cx, cz) in &chunks_to_save {
                if d != dim_i8 {
                    continue;
                }
                if let Some(chunk) = dim_chunks(world, i32::from(dim_i8)).get(&(cx, cz)) {
                    let chunk_pos = ChunkPos::new(cx, cz);
                    chunk_set.insert(chunk_pos);
                    let tes = collect_chunk_tile_entities(dim_i8, chunk_pos, chunk, world);
                    if !tes.is_empty() {
                        tile_entities_map.insert(chunk_pos, tes);
                    }
                    if let Some(&inhab) = world.chunk_inhabited_time.get(&(dim_i8, cx, cz)) {
                        inhabited_map.insert(chunk_pos, inhab);
                    }
                    to_save.push((chunk_pos, chunk_data_to_world_column_with_sky(chunk, dim_i8 == 0)));
                }
            }
            if !to_save.is_empty() {
                let entities_map = collect_chunk_entities(dim_i8, &chunk_set, world);
                let refs: Vec<(ChunkPos, &ChunkColumn)> =
                    to_save.iter().map(|(chunk_pos, chunk)| (*chunk_pos, chunk)).collect();
                if save_world_chunks_in_dim_with_metadata(
                    &dir,
                    dim_i8,
                    refs,
                    Some(world.world_age),
                    Some(&tile_entities_map),
                    Some(&entities_map),
                    Some(&inhabited_map),
                )
                .is_err()
                {
                    all_ok = false;
                }
            }
        }
        if all_ok {
            world.dirty_chunks.clear();
            world.dirty_inhabited_chunks.clear();
        }
    }

    // 2. Save playerdata/<uuid>.dat (+ EnderItems + full PlayerSaveData + stats/<uuid>.json)
    //    for every active/disconnecting player.
    let mut primary_player_data: Option<PlayerSaveData> = None;
    let mut primary_ender_slots: Option<Vec<PlayerInventorySlot>> = None;
    let collect_ender_slots = |ec: &[Option<ItemStack>]| -> Vec<PlayerInventorySlot> {
        let mut slots = Vec::new();
        for (idx, slot) in ec.iter().enumerate().take(27) {
            if let Some(st) = slot {
                slots.push(PlayerInventorySlot::new(idx as u8, st.clone()));
            }
        }
        slots
    };
    if let Some(p) = extra_player {
        let pdata = player_to_save_data_with_extra(p, world.player_extra.get(&p.conn_id));
        if save_player_dat(&dir, &p.uuid_str, &pdata).is_ok() {
            save_player_ender_items(&dir, &p.uuid_str, &p.ender_chest);
        }
        save_player_stats_json(&dir, p);
        primary_player_data = Some(pdata);
        primary_ender_slots = Some(collect_ender_slots(&p.ender_chest));
    }
    for p in players.values() {
        let pdata = player_to_save_data_with_extra(p, world.player_extra.get(&p.conn_id));
        if save_player_dat(&dir, &p.uuid_str, &pdata).is_ok() {
            save_player_ender_items(&dir, &p.uuid_str, &p.ender_chest);
        }
        save_player_stats_json(&dir, p);
        if primary_player_data.is_none() {
            primary_player_data = Some(pdata);
            primary_ender_slots = Some(collect_ender_slots(&p.ender_chest));
        }
    }
    if let Some(ref pdata) = primary_player_data {
        world.level_dat_player = Some(pdata.clone());
    }

    // 3. Save `<save_dir>/level.dat` via `save_level_dat_with_extras_and_ender` so WorldBorder,
    //    weather timers, MapFeatures, Difficulty/DifficultyLocked, and `Data.Player.EnderItems`
    //    are preserved atomically even when saving after disconnect/shutdown!
    let level = LevelDat {
        level_name: world.config.world_name.clone(),
        seed: world.config.seed,
        spawn_x: world.spawn_pos.x,
        spawn_y: world.spawn_pos.y,
        spawn_z: world.spawn_pos.z,
        game_type: i32::from(world.config.gamemode & 0x03),
        day_time: world.time_of_day,
    };
    let extras = LevelDatExtras {
        border_center_x: world.world_border.center_x,
        border_center_z: world.world_border.center_z,
        border_size: world.world_border.current_diameter(),
        border_size_lerp_time: world.world_border.lerp_remaining_ms,
        border_size_lerp_target: world.world_border.target_diameter(),
        border_safe_zone: world.world_border.damage_buffer,
        border_damage_per_block: world.world_border.damage_per_block,
        border_warning_blocks: world.world_border.warning_blocks,
        border_warning_time: world.world_border.warning_time,
        clear_weather_time: world.clear_weather_time,
        raining: world.weather != WeatherKind::Clear,
        rain_time: world.rain_time,
        thundering: world.weather == WeatherKind::Thunder,
        thunder_time: world.thunder_time,
        map_features: world.map_features,
        difficulty: world.config.difficulty & 0x03,
        difficulty_locked: world.difficulty_locked,
    };
    let level_path = dir.join("level.dat");
    let effective_player = primary_player_data
        .as_ref()
        .or(world.level_dat_player.as_ref());
    let gen_name = world.level_type().to_string();
    let gen_version = generator_version_for_name(&gen_name);
    if let Err(error) = save_level_dat_with_patch(
        &level_path,
        &level,
        Some(&extras),
        effective_player,
        primary_ender_slots.as_deref(),
        |data| {
            data.set_long("Time", world.world_age.max(0));
            data.set_string("generatorName", &gen_name);
            data.set_int("generatorVersion", gen_version);
            if !world.generator_options.is_empty() {
                data.set_string("generatorOptions", &world.generator_options);
            }
            data.set_bool("hardcore", world.hardcore);
            data.set_bool("BonusChest", world.bonus_chest);
            data.set_bool("allowCommands", world.config.allow_cheats);
            let mut gr_nbt = NbtCompound::new();
            for name in world.gamerules.all_names() {
                if let Some(val) = world.gamerules.get(&name) {
                    gr_nbt.set_string(&name, &val);
                }
            }
            data.set_compound("GameRules", gr_nbt);
        },
    ) {
        eprintln!("Failed to save {}: {error}", level_path.display());
    }

    // 4. Save `<save_dir>/world_state.dat` atomically with `(dim, BlockPos)` TileEntity keys.
    save_world_extra_state(&dir, world);

    // 5. Save vanilla `<save_dir>/data/map_<id>.dat` (gzipped NBT) & `idcounts.dat` (uncompressed NBT).
    save_world_maps(&dir, world);
}

/// Persist all maps to `<save_dir>/data/map_<id>.dat` (gzipped NBT) and `<save_dir>/data/idcounts.dat`
/// (uncompressed NBT), matching vanilla 1.8.9 `MapStorage.java` & `MapData.java:74-82`.
pub(crate) fn save_world_maps(dir: &Path, world: &ServerWorld) {
    if world.maps.is_empty() && world.next_map_id <= 0 {
        return;
    }
    let data_dir = dir.join("data");
    let _ = std::fs::create_dir_all(&data_dir);

    for (&map_id, map) in &world.maps {
        if map_id < 0 {
            continue;
        }
        let mut data = NbtCompound::new();
        data.set_byte("dimension", map.dimension);
        data.set_int("xCenter", map.x_center);
        data.set_int("zCenter", map.z_center);
        data.set_byte("scale", map.scale.min(4) as i8);
        data.set_short("width", 128);
        data.set_short("height", 128);
        let mut colors_i8 = vec![0i8; 16_384];
        for (dst, &src) in colors_i8.iter_mut().zip(map.colors.iter()) {
            *dst = src as i8;
        }
        data.set_byte_array("colors", colors_i8);

        let mut root = NbtCompound::new();
        root.set_compound("data", data);

        let mut gz_bytes = Vec::new();
        if write_gzip_nbt(&mut gz_bytes, &root).is_ok() {
            let _ = atomic_write_file(&data_dir.join(format!("map_{map_id}.dat")), &gz_bytes);
        }
    }

    let highest_id = world
        .maps
        .keys()
        .copied()
        .filter(|&id| id >= 0)
        .max()
        .map(|m| m.max(world.next_map_id.saturating_sub(1)))
        .or_else(|| (world.next_map_id > 0).then_some(world.next_map_id - 1));
    if let Some(last_id) = highest_id {
        let idcounts_path = data_dir.join("idcounts.dat");
        // Preserve any existing non-"map" short keys in `idcounts.dat` (`MapStorage.java:101-160`).
        let mut idcounts = File::open(&idcounts_path)
            .ok()
            .and_then(|f| read_root_nbt(&mut BufReader::new(f)).ok())
            .unwrap_or_default();
        idcounts.set_short("map", last_id);
        let mut raw_bytes = Vec::new();
        if write_root_nbt(&mut raw_bytes, &idcounts).is_ok() {
            let _ = atomic_write_file(&idcounts_path, &raw_bytes);
        }
    }
}
