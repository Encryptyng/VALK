use std::collections::{HashMap, HashSet};

use valkyria_nbt::{ItemStack, NbtTag};

use crate::*;

/// Exact vanilla 1.8.9 `MapColor` dye index (`EnumDyeColor.byDyeDamage(meta & 15)`).
#[inline]
const fn map_color_for_dye(meta: u16) -> u8 {
    match meta & 0x0F {
        0 => 8,   // snow (white)
        1 => 15,  // adobe (orange)
        2 => 16,  // magenta
        3 => 17,  // lightBlue
        4 => 18,  // yellow
        5 => 19,  // lime
        6 => 20,  // pink
        7 => 21,  // gray
        8 => 22,  // silver
        9 => 23,  // cyan
        10 => 24, // purple
        11 => 25, // blue
        12 => 26, // brown
        13 => 27, // green
        14 => 28, // red
        _ => 29,  // black
    }
}

/// Exact vanilla 1.8.9 `Block.getMapColor(IBlockState).colorIndex` (`0..=35`, `MapColor.java`).
#[inline]
pub(crate) fn map_color_index_for_block(state: u16) -> u8 {
    let block_id = state >> 4;
    let meta = state & 0x0F;
    match block_id {
        // Air & non-rendering / MapColor.airColor blocks (ItemMap skips these when scanning down!)
        0 | 20 | 27 | 28 | 36 | 50 | 51 | 55 | 65 | 66 | 69 | 75 | 76 | 77 | 90 | 92 | 93 | 94
        | 102 | 119 | 123 | 124 | 131 | 132 | 140 | 143 | 144 | 149 | 150 | 157 | 166 => 0,
        // Stone variants (`BlockStone.java`): granite=dirt(10), diorite=quartz(14), stone/andesite=stone(11)
        1 => match meta {
            1 | 2 => 10,
            3 | 4 => 14,
            _ => 11,
        },
        // Grass & Slime
        2 | 165 => 1,
        // Dirt (`BlockDirt.java`): podzol(2)=obsidian(34), dirt/coarse=dirt(10)
        3 => if meta == 2 { 34 } else { 10 },
        60 => 10, // Farmland
        // Planks & Wood Slabs (`BlockPlanks.java`)
        5 | 125 | 126 => match meta & 7 {
            0 => 13, // Oak -> wood
            1 => 34, // Spruce -> obsidian (brown)
            2 => 2,  // Birch -> sand
            3 => 10, // Jungle -> dirt
            4 => 15, // Acacia -> adobe
            _ => 26, // Dark Oak -> brown
        },
        // Logs (`BlockOldLog` / `BlockNewLog`)
        17 => match meta & 3 {
            0 => 13, // Oak
            1 => 34, // Spruce
            2 => 2,  // Birch
            _ => 10, // Jungle
        },
        162 => match meta & 3 {
            0 => 15, // Acacia
            _ => 26, // Dark Oak
        },
        // Foliage / plants / leaves / crops / vines / cactus / lilypad
        6 | 18 | 31 | 32 | 37..=40 | 59 | 81 | 83 | 86 | 91 | 103..=106 | 111 | 127 | 141 | 142
        | 161 | 175 => 7,
        // Water
        8 | 9 => 12,
        // Lava / TNT / Redstone Block
        10 | 11 | 46 | 152 => 4,
        // Sand (`BlockSand.java`: 0=sand, 1=red sand)
        12 => if meta == 1 { 15 } else { 2 },
        // Sandstone, End Stone, Glowstone
        24 | 89 | 121 | 128 => 2,
        // Sponge & Hay
        19 | 170 => 18,
        // Lapis Block
        22 => 32,
        // Cloth / Bed / Web
        26 | 30 => 3,
        // Dye-colored blocks: Wool (35), Stained Glass (95), Stained Clay (159), Stained Pane (160), Carpet (171)
        35 | 95 | 159 | 160 | 171 => map_color_for_dye(meta),
        // Gold Block / Light Weighted Plate
        41 | 147 => 30,
        // Iron Block, Iron Door, Iron Bars, Anvil, Heavy Plate, Iron Trapdoor
        42 | 71 | 101 | 145 | 148 | 167 => 6,
        // Brick / Brick Stairs
        45 | 108 => 28,
        // Obsidian, Enchanting Table, Ender Chest, Coal Block
        49 | 116 | 130 | 173 => 29,
        // Diamond Block, Beacon
        57 | 138 => 31,
        // Snow Layer & Snow Block
        78 | 80 => 8,
        // Ice & Packed Ice
        79 | 174 => 5,
        // Clay
        82 => 9,
        // Netherrack, Nether Brick, Nether Brick Fence/Stairs, Quartz Ore
        87 | 112..=114 | 153 => 35,
        // Soul Sand
        88 => 26,
        // Mycelium
        110 => 24,
        // Emerald Block
        133 => 33,
        // Quartz & Sea Lantern
        155 | 156 | 169 => 14,
        // Prismarine (`0` = cyan, `1`/`2` = diamond)
        168 => if meta == 0 { 23 } else { 31 },
        // Hardened Clay & Red Sandstone
        172 | 179..=182 => 15,
        // Wooden utility/furniture blocks
        25 | 47 | 53 | 54 | 58 | 63 | 64 | 68 | 72 | 84 | 85 | 96 | 107 | 134..=136 | 146 | 151
        | 163 | 164 | 176..=178 | 183..=197 => 13,
        // Stone / Cobblestone / Bedrock / Gravel / Ores / Furnaces / Dispensers / Hoppers / etc.
        _ => 11,
    }
}

/// Vanilla 1.8.9 `MapColor` byte (`color_index * 4 + 2`) for a surface block ID.
#[inline]
#[allow(dead_code)]
pub(crate) fn map_color_for_block(block_id: u16) -> u8 {
    let cidx = map_color_index_for_block(block_id << 4);
    if cidx == 0 { 0 } else { cidx * 4 + 2 }
}

/// Vanilla 1.8.9 `ItemMap.updateMapData()` (`ItemMap.java:44-160`):
/// explores terrain around `(px, pz)` in `dim` with height-delta & water-depth shading (`colorIndex * 4 + shade`).
/// When `full_scan == true`, scans all columns within radius (used on initial Empty Map creation);
/// otherwise scans 1/16th of columns per tick matching `(mx & 15) == (scan_step & 15) || prev_changed`.
pub(crate) fn scan_map_terrain(
    map_id: i16,
    dimension: i32,
    px: f64,
    pz: f64,
    full_scan: bool,
    scan_step: u32,
    world: &mut ServerWorld,
) {
    let (cmap, maps) = match dimension {
        -1 => (&world.nether_chunks, &mut world.maps),
        1 => (&world.end_chunks, &mut world.maps),
        _ => (&world.chunks, &mut world.maps),
    };
    let Some(map) = maps.get_mut(&map_id) else {
        return;
    };
    if map.dimension != dimension as i8 {
        return;
    }

    let scale_step = 1i32 << map.scale.min(4);
    let x_center = map.x_center;
    let z_center = map.z_center;
    let p_mx = (px - f64::from(x_center)).floor() as i32 / scale_step + 64;
    let p_mz = (pz - f64::from(z_center)).floor() as i32 / scale_step + 64;
    let no_sky = dimension != 0; // WorldProviderHell & WorldProviderEnd have `hasNoSky == true`
    let mut radius = 128 / scale_step;
    if no_sky {
        radius /= 2;
    }
    if radius <= 0 {
        return;
    }

    let mut prev_col_changed = false;
    let area = f64::from(scale_step * scale_step);
    let area_i = scale_step * scale_step;

    for mx in (p_mx - radius + 1)..(p_mx + radius) {
        if !(0..128).contains(&mx) {
            continue;
        }
        if !full_scan && (mx & 15) != (scan_step as i32 & 15) && !prev_col_changed {
            continue;
        }
        prev_col_changed = false;
        let mut prev_height = 0.0f64;

        for mz in (p_mz - radius - 1)..(p_mz + radius) {
            if !(-1..128).contains(&mz) {
                continue;
            }
            let dx = mx - p_mx;
            let dz = mz - p_mz;
            let dither_edge = dx * dx + dz * dz > (radius - 2) * (radius - 2);
            let wx0 = (x_center / scale_step + mx - 64) * scale_step;
            let wz0 = (z_center / scale_step + mz - 64) * scale_step;
            let base_cx = wx0 >> 4;
            let base_cz = wz0 >> 4;
            let Some(base_chunk) = cmap.get(&(base_cx, base_cz)) else {
                continue;
            };

            let mut counts = [0u32; 36];
            let mut water_depth = 0i32;
            let mut avg_height = 0.0f64;

            if no_sky {
                let mut h = wx0.wrapping_add(wz0.wrapping_mul(231_871));
                h = h
                    .wrapping_mul(h)
                    .wrapping_mul(31_287_121)
                    .wrapping_add(h.wrapping_mul(11));
                if ((h >> 20) & 1) == 0 {
                    counts[10] += 10; // dirtColor
                } else {
                    counts[11] += 100; // stoneColor
                }
                avg_height = 100.0;
            } else {
                for ox in 0..scale_step {
                    let wx = wx0 + ox;
                    let cx = wx >> 4;
                    let lx = wx.rem_euclid(16) as usize;
                    for oz in 0..scale_step {
                        let wz = wz0 + oz;
                        let cz = wz >> 4;
                        let chunk = if cx == base_cx && cz == base_cz {
                            base_chunk
                        } else if let Some(c) = cmap.get(&(cx, cz)) {
                            c
                        } else {
                            continue;
                        };
                        let lz = wz.rem_euclid(16) as usize;
                        let top_y = chunk.highest_non_air_y(lx, lz);
                        let has_any_block = top_y > 0 || (chunk.get_block(lx, 0, lz) >> 4) != 0;
                        let mut y = if has_any_block { top_y + 1 } else { 0 };
                        let mut st = 0u16;
                        if y > 0 {
                            loop {
                                y -= 1;
                                st = chunk.get_block(lx, y as usize, lz);
                                if map_color_index_for_block(st) != 0 || y <= 0 {
                                    break;
                                }
                            }
                            if y > 0 && matches!(st >> 4, 8..=11) {
                                let mut wy = y - 1;
                                loop {
                                    let lb = chunk.get_block(lx, wy as usize, lz) >> 4;
                                    wy -= 1;
                                    water_depth += 1;
                                    if wy <= 0 || !matches!(lb, 8..=11) {
                                        break;
                                    }
                                }
                            }
                        }
                        avg_height += f64::from(y) / area;
                        let cidx = map_color_index_for_block(st) as usize;
                        if cidx < counts.len() {
                            counts[cidx] += 1;
                        }
                    }
                }
            }

            water_depth /= area_i;
            let mut d1 = (avg_height - prev_height) * 4.0 / f64::from(scale_step + 4)
                + (f64::from((mx + mz) & 1) - 0.5) * 0.4;
            let mut shade = 1u8;
            if d1 > 0.6 {
                shade = 2;
            }
            if d1 < -0.6 {
                shade = 0;
            }

            let mut best_color = 0u8;
            let mut best_count = 0u32;
            for (ci, &cnt) in counts.iter().enumerate() {
                if cnt > best_count {
                    best_count = cnt;
                    best_color = ci as u8;
                }
            }
            if best_color == 12 {
                // Water depth shading (`ItemMap.java:132-142`)
                d1 = f64::from(water_depth) * 0.1 + f64::from((mx + mz) & 1) * 0.2;
                shade = 1;
                if d1 < 0.5 {
                    shade = 2;
                }
                if d1 > 0.9 {
                    shade = 0;
                }
            }

            prev_height = avg_height;
            if mz >= 0
                && dx * dx + dz * dz < radius * radius
                && (!dither_edge || ((mx + mz) & 1) != 0)
            {
                let idx = (mx as usize) + (mz as usize) * 128;
                let new_byte = best_color * 4 + shade;
                if map.colors[idx] != new_byte {
                    map.colors[idx] = new_byte;
                    map.mark_pixel_dirty(mx as u8, mz as u8);
                    prev_col_changed = true;
                }
            }
        }
    }
}

/// Sync full `S34PacketMaps` for every map currently mounted on an ItemFrame in `dim` to `player`.
pub(crate) fn sync_framed_maps_to_player(
    player: &ConnectedPlayer,
    dimension: i32,
    world: &mut ServerWorld,
) {
    let mut framed_maps: Vec<(i16, i32, BlockPos, u8)> = Vec::new();
    for frame in &world.item_frames {
        if frame.dimension == dimension
            && let Some(ref st) = frame.item
            && st.item_id == 358
        {
            framed_maps.push((st.damage, frame.entity_id, frame.hanging_pos, frame.facing));
        }
    }
    let time_of_day = world.time_of_day;
    let mut sent: HashSet<i16> = HashSet::new();
    for (map_id, feid, fpos, fdir) in framed_maps {
        let map = world.ensure_map_exists(map_id, dimension);
        if map.dimension == dimension as i8 {
            map.update_decoration(
                1,
                time_of_day,
                &format!("frame-{feid}"),
                f64::from(fpos.x),
                f64::from(fpos.z),
                f64::from(fdir & 3) * 90.0,
            );
        }
        if sent.insert(map_id) {
            map.ensure_viewer(player.conn_id);
            if let Some(pkt) = map.build_update_packet(map_id, player.conn_id, true) {
                player.send(pkt);
            }
        }
    }
}

/// Replace 1 Empty Map (`395`) with Filled Map (`358`, unique `damage = map_id`),
/// create a persistent `ServerMapData` (`scale = 0`, snapped center), scan initial terrain,
/// and immediately flush the full 128×128 `S34PacketMaps` (`0x34`).
pub(crate) fn handle_use_empty_map(
    conn_id: u64,
    held_slot_idx: usize,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let Some((dim, px, pz, yaw, username)) = players
        .get(&conn_id)
        .map(|p| (p.dimension, p.x, p.z, p.yaw, p.username.clone()))
    else {
        return;
    };
    let map_id = world.allocate_map_id();
    let filled_map = ItemStack::new(358, 1, map_id);

    let mut overflow_map: Option<ItemStack> = None;
    if let Some(p) = players.get_mut(&conn_id) {
        *p.stats_use_item.entry(395).or_insert(0) += 1;
        let single_stack = p.inventory[held_slot_idx]
            .as_ref()
            .is_none_or(|s| s.count <= 1);
        if single_stack {
            p.inventory[held_slot_idx] = Some(filled_map.clone());
            p.send(pkt_set_slot(0, held_slot_idx as i16, Some(&filled_map)));
        } else {
            if p.gamemode != 1
                && let Some(stack) = p.inventory[held_slot_idx].as_mut()
            {
                stack.count -= 1;
                let updated = stack.clone();
                p.send(pkt_set_slot(0, held_slot_idx as i16, Some(&updated)));
            }
            let mut to_give = filled_map;
            let changed = try_insert_into_player_inventory(p, &mut to_give);
            for si in changed {
                let st = p.inventory[si].clone();
                p.send(pkt_set_slot(0, si as i16, st.as_ref()));
            }
            // Exact vanilla `ItemEmptyMap.onItemRightClick` (`ItemEmptyMap.java:29-31`):
            // drop overflow Filled Map on the ground when inventory is full!
            if to_give.count > 0 {
                overflow_map = Some(to_give);
            }
        }
    }
    if let Some(drop_map) = overflow_map {
        spawn_dropped_item_from_player(conn_id, drop_map, world, players, next_entity_id);
    }

    // Create persistent `ServerMapData` (`scale = 0`, snapped center), scan initial surface colors,
    // record viewer with full dirty rect (0..=127 x 0..=127), and flush immediate 128x128 `S34`.
    let mut map_data = ServerMapData::new_centered(px, pz, dim as i8, 0);
    map_data.update_decoration(0, world.time_of_day, &username, px, pz, f64::from(yaw));
    map_data.ensure_viewer(conn_id);
    world.maps.insert(map_id, map_data);

    scan_map_terrain(map_id, dim, px, pz, true, 0, world);

    if let Some(map) = world.maps.get_mut(&map_id)
        && let Some(pkt) = map.build_update_packet(map_id, conn_id, true)
        && let Some(p) = players.get(&conn_id)
    {
        p.send(pkt);
    }
}

/// Per-tick live map simulation (`ItemMap.onUpdate` + `MapData.updateVisiblePlayers` +
/// `EntityTrackerEntry` 10-tick ItemFrame pin sync):
/// - Updates player cursor decorations whenever `358:map_id` is in inventory.
/// - Runs incremental terrain exploration when `358:map_id` is held in the active hotbar slot.
/// - Flushes dirty-rect `S34` updates immediately and icon-only `S34` updates every 5 ticks.
/// - Every 10 ticks updates `"frame-<eid>"` pins for ItemFrames holding `358:map_id` and syncs framed maps.
pub(crate) fn tick_maps(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let time_of_day = world.time_of_day;
    let is_frame_tick = world.world_age % 10 == 0;

    // 1. Snapshot framed maps across all dimensions.
    let framed_entries: Vec<(i16, i32, i32, BlockPos, u8)> = world
        .item_frames
        .iter()
        .filter_map(|f| {
            f.item.as_ref().and_then(|st| {
                (st.item_id == 358).then_some((
                    st.damage,
                    f.entity_id,
                    f.dimension,
                    f.hanging_pos,
                    f.facing,
                ))
            })
        })
        .collect();
    let mut framed_maps_by_dim: HashMap<i32, HashSet<i16>> = HashMap::new();
    let mut active_frame_keys: HashMap<i16, HashSet<String>> = HashMap::new();
    for &(map_id, feid, fdim, _, _) in &framed_entries {
        framed_maps_by_dim.entry(fdim).or_default().insert(map_id);
        active_frame_keys
            .entry(map_id)
            .or_default()
            .insert(format!("frame-{feid}"));
    }

    if is_frame_tick {
        for &(map_id, feid, fdim, fpos, fdir) in &framed_entries {
            let map = world.ensure_map_exists(map_id, fdim);
            if map.dimension == fdim as i8 {
                map.update_decoration(
                    1,
                    time_of_day,
                    &format!("frame-{feid}"),
                    f64::from(fpos.x),
                    f64::from(fpos.z),
                    f64::from(fdir & 3) * 90.0,
                );
            }
        }
        // Prune stale `"frame-<eid>"` markers whose frame was removed or replaced.
        for (&map_id, map) in &mut world.maps {
            let valid = active_frame_keys.get(&map_id);
            map.decorations.retain(|(k, _)| {
                if k.starts_with("frame-") {
                    valid.is_some_and(|set| set.contains(k))
                } else {
                    true
                }
            });
        }
    }

    // 2. Snapshot player inventories for Filled Maps (`358`).
    struct PlayerMapSnap {
        conn_id: u64,
        username: String,
        dim: i32,
        x: f64,
        z: f64,
        yaw: f32,
        carried_maps: Vec<i16>,
        active_held_map: Option<i16>,
        nbt_decorations: Vec<(i16, String, u8, f64, f64, f64)>,
    }

    let mut player_snaps: Vec<PlayerMapSnap> = Vec::with_capacity(players.len());
    let mut carriers_per_map: HashMap<i16, HashSet<u64>> = HashMap::new();
    let mut active_usernames_per_map: HashMap<i16, HashSet<String>> = HashMap::new();
    let mut all_known_usernames: HashSet<String> = HashSet::new();

    for (&conn_id, p) in players {
        all_known_usernames.insert(p.username.clone());
        if p.is_dead {
            continue;
        }
        let mut carried: Vec<i16> = Vec::new();
        let mut nbt_decs: Vec<(i16, String, u8, f64, f64, f64)> = Vec::new();
        let held_slot_idx = 36 + (p.held_slot as usize).min(8);
        let mut active_held_map = None;

        for (slot_i, slot) in p.inventory.iter().enumerate() {
            let Some(st) = slot.as_ref() else { continue };
            if st.item_id != 358 {
                continue;
            }
            let mid = st.damage;
            if !carried.contains(&mid) {
                carried.push(mid);
            }
            if slot_i == held_slot_idx {
                active_held_map = Some(mid);
            }
            if let Some(ref nbt) = st.nbt
                && let Some(dec_list) = nbt.get_list("Decorations")
            {
                for tag in dec_list {
                    let NbtTag::Compound(dc) = tag else { continue };
                    let Some(id) = dc.get_string("id") else { continue };
                    let dtype = dc.get_byte("type").unwrap_or(0) as u8;
                    let dx = dc.get_double("x").unwrap_or(0.0);
                    let dz = dc.get_double("z").unwrap_or(0.0);
                    let drot = dc.get_double("rot").unwrap_or(0.0);
                    nbt_decs.push((mid, id.to_string(), dtype, dx, dz, drot));
                }
            }
        }
        if let Some(ref st) = p.cursor
            && st.item_id == 358
            && !carried.contains(&st.damage)
        {
            carried.push(st.damage);
        }

        for &mid in &carried {
            carriers_per_map.entry(mid).or_default().insert(conn_id);
            active_usernames_per_map
                .entry(mid)
                .or_default()
                .insert(p.username.clone());
        }

        player_snaps.push(PlayerMapSnap {
            conn_id,
            username: p.username.clone(),
            dim: p.dimension,
            x: p.x,
            z: p.z,
            yaw: p.yaw,
            carried_maps: carried,
            active_held_map,
            nbt_decorations: nbt_decs,
        });
    }

    // 3. Update player cursors, custom NBT decorations, and active hotbar terrain exploration.
    for snap in &player_snaps {
        for &mid in &snap.carried_maps {
            let map = world.ensure_map_exists(mid, snap.dim);
            map.ensure_viewer(snap.conn_id);
            if map.dimension == snap.dim as i8 {
                map.update_decoration(
                    0,
                    time_of_day,
                    &snap.username,
                    snap.x,
                    snap.z,
                    f64::from(snap.yaw),
                );
            } else {
                map.remove_decoration(&snap.username);
            }
        }
        for (mid, id, dtype, dx, dz, drot) in &snap.nbt_decorations {
            if let Some(map) = world.maps.get_mut(mid)
                && !map.decorations.iter().any(|(k, _)| k == id)
            {
                map.update_decoration(*dtype, time_of_day, id, *dx, *dz, *drot);
            }
        }
        if let Some(held_mid) = snap.active_held_map {
            let scan_step = {
                let map = world.ensure_map_exists(held_mid, snap.dim);
                let v = map.ensure_viewer(snap.conn_id);
                v.scan_step = v.scan_step.wrapping_add(1);
                v.scan_step
            };
            scan_map_terrain(held_mid, snap.dim, snap.x, snap.z, false, scan_step, world);
        }
    }

    // 4. Prune viewers and player cursors for players who dropped/moved away from a map or disconnected.
    for (&mid, map) in &mut world.maps {
        let carriers = carriers_per_map.get(&mid);
        let active_names = active_usernames_per_map.get(&mid);
        map.viewers.retain(|cid, _| {
            let Some(p) = players.get(cid) else {
                return false;
            };
            let is_carrier = carriers.is_some_and(|set| set.contains(cid));
            let sees_frame = framed_maps_by_dim
                .get(&p.dimension)
                .is_some_and(|set| set.contains(&mid));
            is_carrier || sees_frame
        });
        map.decorations.retain(|(k, d)| {
            if k.starts_with("frame-") {
                return true;
            }
            if all_known_usernames.contains(k) || d.icon_type == 0 || d.icon_type == 6 {
                // Keep player cursor only if that player is online, alive, and still carries this map.
                active_names.is_some_and(|set| set.contains(k))
            } else {
                true
            }
        });
    }

    // 5. Flush `S34PacketMaps` to map carriers (dirty rect immediately, else icon-only every 5 ticks)
    //    and every 10 ticks to viewers of ItemFrames holding maps.
    let mut flushed_pairs: HashSet<(u64, i16)> = HashSet::new();
    for snap in &player_snaps {
        let Some(p) = players.get(&snap.conn_id) else {
            continue;
        };
        for &mid in &snap.carried_maps {
            if flushed_pairs.insert((snap.conn_id, mid))
                && let Some(map) = world.maps.get_mut(&mid)
                && let Some(pkt) = map.build_update_packet(mid, snap.conn_id, false)
            {
                p.send(pkt);
            }
        }
    }
    if is_frame_tick {
        for (&fdim, map_ids) in &framed_maps_by_dim {
            for (&cid, p) in players {
                if p.dimension != fdim {
                    continue;
                }
                for &mid in map_ids {
                    if flushed_pairs.insert((cid, mid))
                        && let Some(map) = world.maps.get_mut(&mid)
                    {
                        map.ensure_viewer(cid);
                        if let Some(pkt) = map.build_update_packet(mid, cid, false) {
                            p.send(pkt);
                        }
                    }
                }
            }
        }
    }
}
