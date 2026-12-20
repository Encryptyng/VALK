use std::collections::HashMap;
use std::sync::atomic::Ordering;

use valkyria_core::BlockPos;
use valkyria_nbt::commands_and_loot::{BlockLootContext, compute_block_drops};
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};

use super::nbt_helpers::{apply_tile_entity_nbt, snapshot_tile_entity_nbt};
use crate::*;

pub(crate) fn send_weather_to_player(player: &ConnectedPlayer, weather: WeatherKind) {
    // Exact vanilla 1.8.9 `NetHandlerPlayClient.handleChangeGameState` (`NetHandlerPlayClient.java:1041-1046`):
    // reason `1` = BEGIN raining (`setRaining(true); setRainStrength(0.0F)`),
    // reason `2` = END raining (`setRaining(false); setRainStrength(1.0F)`).
    match weather {
        WeatherKind::Clear => {
            player.send(pkt_change_game_state(2, 0.0)); // End raining
            player.send(pkt_change_game_state(7, 0.0)); // Rain strength = 0
            player.send(pkt_change_game_state(8, 0.0)); // Thunder strength = 0
        }
        WeatherKind::Rain => {
            player.send(pkt_change_game_state(1, 0.0)); // Begin raining
            player.send(pkt_change_game_state(7, 1.0)); // Rain strength = 1
            player.send(pkt_change_game_state(8, 0.0)); // Thunder strength = 0
        }
        WeatherKind::Thunder => {
            player.send(pkt_change_game_state(1, 0.0)); // Begin raining
            player.send(pkt_change_game_state(7, 1.0)); // Rain strength = 1
            player.send(pkt_change_game_state(8, 1.0)); // Thunder strength = 1
        }
    }
}


#[allow(clippy::too_many_arguments)]
pub(super) fn handle_world_command(
    conn_id: u64,
    sender_entity: Option<ResolvedEntity>,
    cmd: &str,
    args: &[&str],
    exec_origin: (f64, f64, f64),
    exec_dim: i32,
    bypass_cheats: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &SharedServerState,
    lan_ctx: &LanPublishCtx,
) {
    let (sender_x, sender_y, sender_z) = exec_origin;
    let check_cheats = |world: &ServerWorld, players: &HashMap<u64, ConnectedPlayer>| -> bool {
        bypass_cheats || require_cheats(conn_id, world, players)
    };
    match cmd {
        "difficulty" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(raw_diff) = args.first() else {
                send_error(
                    conn_id,
                    players,
                    "Usage: /difficulty <peaceful|easy|normal|hard>",
                );
                return;
            };
            let Some(new_diff) = parse_difficulty(raw_diff) else {
                send_error(conn_id, players, &format!("Invalid difficulty: {raw_diff}"));
                return;
            };
            world.config.difficulty = new_diff;
            broadcast_all(players, &pkt_server_difficulty(new_diff));
            if let Some(p) = players.get(&conn_id) {
                p.send(pkt_chat_text(
                    &format!("Set game difficulty to {}", difficulty_name(new_diff)),
                    None,
                    0,
                ));
            }
        }
        "gamerule" => {
            if !check_cheats(world, players) {
                return;
            }
            match args {
                [] => {
                    let list = world.gamerules.all_names().join(", ");
                    if let Some(p) = players.get(&conn_id) {
                        p.send(pkt_chat_text(&list, None, 0));
                    }
                }
                [rule] => {
                    if let Some(val) = world.gamerules.get(rule) {
                        let qres = if val == "true" {
                            1
                        } else if val == "false" {
                            0
                        } else {
                            val.parse::<i32>().unwrap_or(0)
                        };
                        world.last_command_query_result = qres;
                        world.last_command_success_count = 1;
                        if let Some(p) = players.get(&conn_id) {
                            p.send(pkt_chat_text(&format!("{rule} = {val}"), None, 0));
                        }
                    } else {
                        send_error(
                            conn_id,
                            players,
                            &format!("No game rule called '{rule}' is available"),
                        );
                    }
                }
                [rule, val, ..] => {
                    if let Err(err) = GameRules::is_valid_command_value(rule, val) {
                        send_error(conn_id, players, &err);
                        return;
                    }
                    world.gamerules.set(rule, val);
                    world.last_command_success_count = 1;
                    if rule.eq_ignore_ascii_case("doDaylightCycle") {
                        let pkt = pkt_time_update_with_cycle(
                            world.world_age,
                            world.time_of_day,
                            world.gamerules.do_daylight_cycle,
                        );
                        broadcast_all(players, &pkt);
                    } else if rule.eq_ignore_ascii_case("reducedDebugInfo") {
                        // Vanilla `CommandGameRule.java:56-64`: S19 status 22 = enable, 23 = disable.
                        let status = if world.gamerules.reduced_debug_info { 22 } else { 23 };
                        for target in players.values() {
                            target.send(pkt_entity_status(target.entity_id, status));
                        }
                    }
                    if let Some(p) = players.get(&conn_id) {
                        p.send(pkt_chat_text(
                            &format!("Game rule {rule} has been updated to {val}"),
                            None,
                            0,
                        ));
                    }
                }
            }
        }
        "time" => {
            if !check_cheats(world, players) {
                return;
            }
            match args {
                [sub, val] if sub.eq_ignore_ascii_case("set") => {
                    let Some(ticks) = parse_time_value(val) else {
                        send_error(conn_id, players, &format!("Invalid time value: {val}"));
                        return;
                    };
                    world.time_of_day = ticks;
                    shared
                        .world_time
                        .store(world.time_of_day, Ordering::Release);
                    let pkt = pkt_time_update_with_cycle(
                        world.world_age,
                        world.time_of_day,
                        world.gamerules.do_daylight_cycle,
                    );
                    broadcast_all(players, &pkt);
                    tick_daylight_detectors(world, players, next_entity_id);
                    world.last_command_success_count = 1;
                    if let Some(p) = players.get(&conn_id) {
                        p.send(pkt_chat_text(&format!("Set the time to {ticks}"), None, 0));
                    }
                }
                [sub, val] if sub.eq_ignore_ascii_case("add") => {
                    // Exact vanilla `CommandTime.java:43`: `parseInt(args[1], 0)` rejects negative deltas!
                    let Ok(delta) = val.parse::<i64>() else {
                        send_error(conn_id, players, &format!("Invalid time delta: {val}"));
                        return;
                    };
                    if delta < 0 {
                        send_error(
                            conn_id,
                            players,
                            &format!("The number you have entered ({delta}) is too small, it must be at least 0"),
                        );
                        return;
                    }
                    world.time_of_day = world.time_of_day.saturating_add(delta);
                    shared
                        .world_time
                        .store(world.time_of_day, Ordering::Release);
                    let pkt = pkt_time_update_with_cycle(
                        world.world_age,
                        world.time_of_day,
                        world.gamerules.do_daylight_cycle,
                    );
                    broadcast_all(players, &pkt);
                    tick_daylight_detectors(world, players, next_entity_id);
                    world.last_command_success_count = 1;
                    if let Some(p) = players.get(&conn_id) {
                        p.send(pkt_chat_text(
                            &format!("Added {delta} to the time"),
                            None,
                            0,
                        ));
                    }
                }
                [sub, kind] if sub.eq_ignore_ascii_case("query") => {
                    // Exact vanilla `CommandTime.java:49-64`: only `daytime` and `gametime` are valid!
                    let val = if kind.eq_ignore_ascii_case("gametime") {
                        world.world_age % i64::from(i32::MAX)
                    } else if kind.eq_ignore_ascii_case("daytime") {
                        world.time_of_day % i64::from(i32::MAX)
                    } else {
                        send_error(
                            conn_id,
                            players,
                            "Usage: /time query <daytime|gametime>",
                        );
                        return;
                    };
                    world.last_command_query_result = val as i32;
                    world.last_command_success_count = 1;
                    if let Some(p) = players.get(&conn_id) {
                        p.send(pkt_chat_text(&format!("The time is {val}"), None, 0));
                    }
                }
                _ => send_error(
                    conn_id,
                    players,
                    "Usage: /time <set|add|query> <day|night|noon|midnight|ticks>",
                ),
            }
        }
        "weather" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(kind_str) = args.first() else {
                send_error(
                    conn_id,
                    players,
                    "Usage: /weather <clear|rain|thunder> [duration]",
                );
                return;
            };
            let (new_weather, feedback) = match kind_str.to_ascii_lowercase().as_str() {
                "clear" => (WeatherKind::Clear, "Changing to clear weather"),
                "rain" => (WeatherKind::Rain, "Changing to rainy weather"),
                "thunder" => (WeatherKind::Thunder, "Changing to rain and thunder"),
                other => {
                    send_error(conn_id, players, &format!("Unknown weather: {other}"));
                    return;
                }
            };
            let dur_ticks = if let Some(&dur_str) = args.get(1) {
                match dur_str.parse::<i32>() {
                    Ok(secs) if (1..=1_000_000).contains(&secs) => secs.saturating_mul(20),
                    _ => {
                        send_error(
                            conn_id,
                            players,
                            &format!("Invalid weather duration (must be 1..=1000000): {dur_str}"),
                        );
                        return;
                    }
                }
            } else {
                (300 + world.rng.next_int(600) as i32) * 20
            };
            world.weather = new_weather;
            match new_weather {
                WeatherKind::Clear => {
                    world.clear_weather_time = dur_ticks;
                    world.rain_time = 0;
                    world.thunder_time = 0;
                }
                WeatherKind::Rain => {
                    world.clear_weather_time = 0;
                    world.rain_time = dur_ticks;
                    world.thunder_time = dur_ticks;
                }
                WeatherKind::Thunder => {
                    world.clear_weather_time = 0;
                    world.rain_time = dur_ticks;
                    world.thunder_time = dur_ticks;
                }
            }
            for p in players.values() {
                send_weather_to_player(p, new_weather);
            }
            tick_daylight_detectors(world, players, next_entity_id);
            if let Some(p) = players.get(&conn_id) {
                p.send(pkt_chat_text(feedback, None, 0));
            }
        }
        "toggledownfall" => {
            if !check_cheats(world, players) {
                return;
            }
            let new_weather = match world.weather {
                WeatherKind::Clear => WeatherKind::Rain,
                WeatherKind::Rain | WeatherKind::Thunder => WeatherKind::Clear,
            };
            let explicit_ticks = if let Some(&dur_str) = args.get(1) {
                match dur_str.parse::<i32>() {
                    Ok(secs) if (1..=1_000_000).contains(&secs) => Some(secs.saturating_mul(20)),
                    _ => {
                        send_error(
                            conn_id,
                            players,
                            &format!("Invalid weather duration (must be 1..=1000000): {dur_str}"),
                        );
                        return;
                    }
                }
            } else {
                None
            };
            world.weather = new_weather;
            world.clear_weather_time = 0;
            world.rain_time = explicit_ticks.unwrap_or_else(|| {
                if new_weather == WeatherKind::Clear {
                    world.rng.next_int(168_000) as i32 + 12_000
                } else {
                    world.rng.next_int(12_000) as i32 + 12_000
                }
            });
            for p in players.values() {
                send_weather_to_player(p, new_weather);
            }
            tick_daylight_detectors(world, players, next_entity_id);
            if let Some(p) = players.get(&conn_id) {
                p.send(pkt_chat_text("Toggled downfall", None, 0));
            }
        }
        "setblock" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 4 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /setblock <x> <y> <z> <block> [data] [replace|destroy|keep]",
                );
                return;
            }
            let (Some(bx), Some(by), Some(bz)) = (
                parse_coord(args[0], sender_x),
                parse_coord(args[1], sender_y),
                parse_coord(args[2], sender_z),
            ) else {
                send_error(conn_id, players, "Invalid coordinates for /setblock");
                return;
            };
            let pos = BlockPos::new(bx.floor() as i32, by.floor() as i32, bz.floor() as i32);
            if !(0..256).contains(&pos.y) {
                send_error(conn_id, players, "Cannot place blocks outside of the world");
                return;
            }
            let Some(block_id) = parse_block_id(args[3]) else {
                send_error(conn_id, players, &format!("Unknown block: {}", args[3]));
                return;
            };
            let data = args
                .get(4)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0)
                & 0x0F;
            let mode = args.get(5).copied().unwrap_or("replace");
            let parsed_nbt = if args.len() >= 7 {
                let raw_snbt = args[6..].join(" ");
                match parse_snbt_compound(&raw_snbt) {
                    Ok(tag) => Some(tag),
                    Err(e) => {
                        send_error(conn_id, players, &format!("Data tag parsing failed: {e}"));
                        return;
                    }
                }
            } else {
                None
            };

            let old = world.get_block_in_dim(exec_dim, pos);
            if mode.eq_ignore_ascii_case("keep") && (old >> 4) != 0 {
                send_error(conn_id, players, "The block couldn't be placed");
                return;
            }
            if mode.eq_ignore_ascii_case("destroy") && (old >> 4) != 0 {
                broadcast_effect_near(
                    players,
                    exec_dim,
                    EFFECT_BLOCK_BREAK,
                    pos,
                    i32::from(old >> 4) | (i32::from(old & 0x0F) << 12),
                );
                if world.gamerules.do_tile_drops {
                    let ctx = BlockLootContext::new(old >> 4, (old & 0x0F) as u8).with_tool(278);
                    let drops = compute_block_drops(&ctx, &mut world.rng);
                    for d in drops.items {
                        spawn_dropped_item_at_in_dim(
                            exec_dim,
                            f64::from(pos.x) + 0.5,
                            f64::from(pos.y) + 0.5,
                            f64::from(pos.z) + 0.5,
                            ItemStack::new(d.item_id, d.count, d.metadata),
                            10,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                }
            }
            let state = if block_id == 151 || block_id == 178 {
                let pwr = compute_daylight_power(world.time_of_day, world.weather, block_id == 178);
                (block_id << 4) | u16::from(pwr & 0x0F)
            } else {
                (block_id << 4) | data
            };
            if (world.get_block_in_dim(exec_dim, pos) >> 4) == 84 && block_id != 84 {
                world.jukeboxes.remove(&(exec_dim as i8, pos));
                broadcast_effect_near(players, exec_dim, 1005, pos, 0);
            }
            world.set_block_in_dim(exec_dim, pos, state);
            if block_id == 54 {
                world.tile_inventories.insert((exec_dim as i8, pos), vec![None; 27]);
            }
            if let Some(ref tag) = parsed_nbt {
                let _ = apply_tile_entity_nbt(
                    exec_dim,
                    pos,
                    block_id,
                    tag,
                    world,
                    players,
                    next_entity_id,
                );
            }
            if is_rail_block_id(block_id) && args.get(4).is_none() {
                update_rail_placement_in_dim(exec_dim, pos, world, players);
            }
            if matches!(block_id, 8 | 9) {
                enqueue_fluid_pos_in_dim(exec_dim, pos, 5, world);
            } else if matches!(block_id, 10 | 11) {
                enqueue_fluid_pos_in_dim(exec_dim, pos, 30, world);
            }
            if matches!(block_id, 70 | 72 | 131 | 132 | 147 | 148) {
                tick_redstone_sensors(world, players, next_entity_id);
            }
            on_block_changed_in_dim(exec_dim, pos, world, players, next_entity_id);
            // Match vanilla 1.8.9 `PlayerManager` same-tick coalescing: if `on_block_changed_in_dim`
            // (e.g. adjacent Dry Sponge absorption) or rail auto-shape already mutated & broadcast
            // `pos`, skip sending the stale intermediate `state`.
            if world.get_block_in_dim(exec_dim, pos) == state {
                broadcast_dim(players, exec_dim, &pkt_block_change(pos, state));
            }
            world.last_command_success_count = 1;
            world.last_command_affected_blocks = 1;
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text("Block placed", None, 0));
            }
        }
        "fill" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 7 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /fill <x1> <y1> <z1> <x2> <y2> <z2> <block> [data] [replace|destroy|keep|hollow|outline]",
                );
                return;
            }
            let (Some(x1), Some(y1), Some(z1), Some(x2), Some(y2), Some(z2)) = (
                parse_coord(args[0], sender_x),
                parse_coord(args[1], sender_y),
                parse_coord(args[2], sender_z),
                parse_coord(args[3], sender_x),
                parse_coord(args[4], sender_y),
                parse_coord(args[5], sender_z),
            ) else {
                send_error(conn_id, players, "Invalid coordinates for /fill");
                return;
            };
            let Some(block_id) = parse_block_id(args[6]) else {
                send_error(conn_id, players, &format!("Unknown block: {}", args[6]));
                return;
            };
            let data = args
                .get(7)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0)
                & 0x0F;
            let mode = args.get(8).copied().unwrap_or("replace").to_ascii_lowercase();

            let min_x = (x1.floor() as i32).min(x2.floor() as i32);
            let max_x = (x1.floor() as i32).max(x2.floor() as i32);
            let min_y = (y1.floor() as i32).min(y2.floor() as i32);
            let max_y = (y1.floor() as i32).max(y2.floor() as i32);
            let min_z = (z1.floor() as i32).min(z2.floor() as i32);
            let max_z = (z1.floor() as i32).max(z2.floor() as i32);
            // Exact vanilla `CommandFill.java:63`: reject out-of-world Y bounds!
            if min_y < 0 || max_y >= 256 {
                send_error(conn_id, players, "Cannot place blocks outside of the world");
                return;
            }

            let volume = i64::from(max_x - min_x + 1)
                * i64::from(max_y - min_y + 1)
                * i64::from(max_z - min_z + 1);
            if volume > 32_768 {
                send_error(
                    conn_id,
                    players,
                    &format!("Too many blocks in the specified area ({volume} > 32768)"),
                );
                return;
            }

            let (replace_filter, fill_nbt): (Option<(u16, Option<u16>)>, Option<NbtCompound>) =
                if args.len() >= 10 && args[9].starts_with('{') {
                    let raw_snbt = args[9..].join(" ");
                    match parse_snbt_compound(&raw_snbt) {
                        Ok(tag) => (None, Some(tag)),
                        Err(e) => {
                            send_error(conn_id, players, &format!("Data tag parsing failed: {e}"));
                            return;
                        }
                    }
                } else if mode == "replace"
                    && let Some(&fblk) = args.get(9)
                {
                    let Some(fbid) = parse_block_id(fblk) else {
                        send_error(conn_id, players, &format!("Unknown filter block: {fblk}"));
                        return;
                    };
                    let fdata = args
                        .get(10)
                        .and_then(|s| s.parse::<i16>().ok())
                        .filter(|&d| d >= 0)
                        .map(|d| (d as u16) & 0x0F);
                    (Some((fbid, fdata)), None)
                } else {
                    (None, None)
                };
            let target_state = (block_id << 4) | data;
            let mut filled = 0usize;
            for y in min_y..=max_y {
                for z in min_z..=max_z {
                    for x in min_x..=max_x {
                        let block_pos = BlockPos::new(x, y, z);
                        let old_st = world.get_block_in_dim(exec_dim, block_pos);
                        let old_block_id = old_st >> 4;
                        let is_shell = x == min_x
                            || x == max_x
                            || y == min_y
                            || y == max_y
                            || z == min_z
                            || z == max_z;
                        let st = match mode.as_str() {
                            "keep" => {
                                if old_block_id != 0 {
                                    continue;
                                }
                                target_state
                            }
                            "outline" => {
                                if !is_shell {
                                    continue;
                                }
                                target_state
                            }
                            "hollow" => {
                                if is_shell {
                                    target_state
                                } else {
                                    block_states::AIR
                                }
                            }
                            "replace" => {
                                if let Some((fbid, fdata)) = replace_filter {
                                    if old_block_id != fbid
                                        || fdata.is_some_and(|fd| (old_st & 0x0F) != fd)
                                    {
                                        continue;
                                    }
                                }
                                target_state
                            }
                            "destroy" => {
                                if old_block_id != 0 {
                                    broadcast_effect_near(
                                        players,
                                        exec_dim,
                                        EFFECT_BLOCK_BREAK,
                                        block_pos,
                                        i32::from(old_block_id) | (i32::from(old_st & 0x0F) << 12),
                                    );
                                    if world.gamerules.do_tile_drops {
                                        let ctx = BlockLootContext::new(old_block_id, (old_st & 0x0F) as u8)
                                            .with_tool(278);
                                        let drops = compute_block_drops(&ctx, &mut world.rng);
                                        for d in drops.items {
                                            spawn_dropped_item_at_in_dim(
                                                exec_dim,
                                                f64::from(block_pos.x) + 0.5,
                                                f64::from(block_pos.y) + 0.5,
                                                f64::from(block_pos.z) + 0.5,
                                                ItemStack::new(d.item_id, d.count, d.metadata),
                                                10,
                                                world,
                                                players,
                                                next_entity_id,
                                            );
                                        }
                                    }
                                }
                                target_state
                            }
                            _ => target_state,
                        };
                        if old_block_id == 84 && (st >> 4) != 84 {
                            world.jukeboxes.remove(&(exec_dim as i8, block_pos));
                            broadcast_effect_near(players, exec_dim, 1005, block_pos, 0);
                        }
                        world.set_block_in_dim(exec_dim, block_pos, st);
                        if (st >> 4) == 54 {
                            world.tile_inventories.insert((exec_dim as i8, block_pos), vec![None; 27]);
                        }
                        if let Some(ref tag) = fill_nbt {
                            let _ = apply_tile_entity_nbt(
                                exec_dim,
                                block_pos,
                                st >> 4,
                                tag,
                                world,
                                players,
                                next_entity_id,
                            );
                        }
                        broadcast_dim(players, exec_dim, &pkt_block_change(block_pos, st));
                        filled += 1;
                    }
                }
            }
            if filled == 0 {
                send_error(conn_id, players, "No blocks filled");
                return;
            }
            world.last_command_affected_blocks = filled as i32;
            world.last_command_success_count = filled as i32;
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text(&format!("{filled} blocks filled"), None, 0));
            }
        }
        "setworldspawn" => {
            if !check_cheats(world, players) {
                return;
            }
            let new_spawn = if args.len() >= 3 {
                match (
                    parse_coord(args[0], sender_x),
                    parse_coord(args[1], sender_y),
                    parse_coord(args[2], sender_z),
                ) {
                    (Some(x), Some(y), Some(z)) => BlockPos::new(
                        x.floor() as i32,
                        (y.floor() as i32).clamp(1, 255),
                        z.floor() as i32,
                    ),
                    _ => {
                        send_error(conn_id, players, "Invalid coordinates for /setworldspawn");
                        return;
                    }
                }
            } else {
                BlockPos::new(
                    sender_x.floor() as i32,
                    (sender_y.floor() as i32).clamp(1, 255),
                    sender_z.floor() as i32,
                )
            };
            world.spawn_pos = new_spawn;
            broadcast_all(players, &pkt_spawn_position(new_spawn));
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text(
                    &format!(
                        "Set the world spawn point to ({}, {}, {})",
                        new_spawn.x, new_spawn.y, new_spawn.z
                    ),
                    None,
                    0,
                ));
            }
        }
        "particle" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 8 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /particle <name> <x> <y> <z> <xd> <yd> <zd> <speed> [count] [mode]",
                );
                return;
            }
            // Exact vanilla `CommandParticle.java:36-48, 70-83`: support parameterized
            // `iconcrack_<id>[_<data>]`, `blockcrack_<state>`, and `blockdust_<state>`.
            let raw_name = args[0];
            let lower_name = raw_name.to_ascii_lowercase();
            let (pid, mut extra_vec): (i32, Vec<i32>) = if let Some(rest) =
                lower_name.strip_prefix("iconcrack_")
            {
                let parts: Vec<&str> = rest.split('_').collect();
                let Ok(item_id) = parts[0].parse::<i32>() else {
                    send_error(conn_id, players, &format!("Unknown particle: {raw_name}"));
                    return;
                };
                let item_meta = parts.get(1).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
                (36, vec![item_id, item_meta])
            } else if let Some(rest) = lower_name.strip_prefix("blockcrack_") {
                let Ok(state_id) = rest.parse::<i32>() else {
                    send_error(conn_id, players, &format!("Unknown particle: {raw_name}"));
                    return;
                };
                (37, vec![state_id])
            } else if let Some(rest) = lower_name.strip_prefix("blockdust_") {
                let Ok(state_id) = rest.parse::<i32>() else {
                    send_error(conn_id, players, &format!("Unknown particle: {raw_name}"));
                    return;
                };
                (38, vec![state_id])
            } else {
                let Some(id) = parse_particle_id(raw_name) else {
                    send_error(conn_id, players, &format!("Unknown particle: {raw_name}"));
                    return;
                };
                let default_extra = match id {
                    36 => vec![1, 0],
                    37 | 38 => vec![1],
                    _ => Vec::new(),
                };
                (id, default_extra)
            };
            // Exact vanilla `CommandParticle.java:53-55`: `parseDouble(..., true)` centers integer coords by `+0.5`.
            let (Some(x), Some(y), Some(z)) = (
                parse_tp_coord(args[1], sender_x, true),
                parse_tp_coord(args[2], sender_y, true),
                parse_tp_coord(args[3], sender_z, true),
            ) else {
                send_error(conn_id, players, "Invalid coordinates for /particle");
                return;
            };
            let (Ok(xd), Ok(yd), Ok(zd), Ok(speed)) = (
                args[4].parse::<f32>(),
                args[5].parse::<f32>(),
                args[6].parse::<f32>(),
                args[7].parse::<f32>(),
            ) else {
                send_error(conn_id, players, "Invalid particle delta or speed");
                return;
            };
            if speed < 0.0 {
                send_error(conn_id, players, "Particle speed must be at least 0");
                return;
            }
            // Exact vanilla `CommandParticle.java:60`: `count` defaults to `0` when omitted, and must be `>= 0`.
            let count = if let Some(&c_tok) = args.get(8) {
                let Ok(c) = c_tok.parse::<i32>() else {
                    send_error(conn_id, players, &format!("Invalid particle count: {c_tok}"));
                    return;
                };
                if c < 0 {
                    send_error(conn_id, players, "Particle count must be at least 0");
                    return;
                }
                c.min(1000)
            } else {
                0
            };
            // Exact vanilla `CommandParticle.java:53-55` + `EnumParticleTypes.java:9-11, 50`:
            // `longDistance = force || particle.getShouldIgnoreRange()` (`EXPLOSION_*` 0..=2 and `MOB_APPEARANCE` 41).
            let long_dist = args.get(9).is_some_and(|s| s.eq_ignore_ascii_case("force"))
                || matches!(pid, 0 | 1 | 2 | 41);
            // Also allow trailing numeric params (`args[10..]`) when not already encoded in the name (`CommandParticle.java:70-83`).
            if args.len() > 10 && !extra_vec.is_empty() {
                for (i, &tok) in args[10..].iter().take(extra_vec.len()).enumerate() {
                    if let Ok(v) = tok.parse::<i32>() {
                        extra_vec[i] = v;
                    }
                }
            }

            broadcast_dim(
                players,
                exec_dim,
                &pkt_particles(
                    pid,
                    long_dist,
                    x as f32,
                    y as f32,
                    z as f32,
                    xd,
                    yd,
                    zd,
                    speed,
                    count,
                    &extra_vec,
                ),
            );
            world.last_command_success_count = 1;
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text(
                    &format!("Playing effect {} for {count} times", args[0]),
                    None,
                    0,
                ));
            }
        }
        "playsound" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 2 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /playsound <sound> <player> [x] [y] [z] [volume] [pitch] [minimumVolume]",
                );
                return;
            }
            let sound_name = args[0];
            let targets = match resolve_target_players(args[1], exec_origin, exec_dim, sender_entity, world, players) {
                Ok(t) => t,
                Err(e) => {
                    send_error(conn_id, players, &e);
                    return;
                }
            };
            // Exact vanilla `CommandPlaySound.java:43-59`: validate explicit coordinates against COMMAND SENDER
            // (`+0.5` on X/Z, `false` on Y), and strictly validate volume >= 0, pitch in [0, 2], minVolume in [0, 1].
            let explicit_x = if let Some(&s) = args.get(2) {
                let Some(v) = parse_tp_coord(s, sender_x, true) else {
                    send_error(conn_id, players, "Invalid X coordinate for /playsound");
                    return;
                };
                Some(v)
            } else {
                None
            };
            let explicit_y = if let Some(&s) = args.get(3) {
                let Some(v) = parse_tp_coord(s, sender_y, false) else {
                    send_error(conn_id, players, "Invalid Y coordinate for /playsound");
                    return;
                };
                Some(v)
            } else {
                None
            };
            let explicit_z = if let Some(&s) = args.get(4) {
                let Some(v) = parse_tp_coord(s, sender_z, true) else {
                    send_error(conn_id, players, "Invalid Z coordinate for /playsound");
                    return;
                };
                Some(v)
            } else {
                None
            };
            let volume = if let Some(&s) = args.get(5) {
                let Ok(v) = s.parse::<f32>() else {
                    send_error(conn_id, players, &format!("Invalid volume: {s}"));
                    return;
                };
                if v < 0.0 || !v.is_finite() {
                    send_error(conn_id, players, "Volume must be at least 0.0");
                    return;
                }
                v
            } else {
                1.0
            };
            let pitch = if let Some(&s) = args.get(6) {
                let Ok(v) = s.parse::<f32>() else {
                    send_error(conn_id, players, &format!("Invalid pitch: {s}"));
                    return;
                };
                if !(0.0..=2.0).contains(&v) {
                    send_error(conn_id, players, "Pitch must be between 0.0 and 2.0");
                    return;
                }
                v
            } else {
                1.0
            };
            let min_volume = if let Some(&s) = args.get(7) {
                let Ok(v) = s.parse::<f32>() else {
                    send_error(conn_id, players, &format!("Invalid minimumVolume: {s}"));
                    return;
                };
                if !(0.0..=1.0).contains(&v) {
                    send_error(conn_id, players, "Minimum volume must be between 0.0 and 1.0");
                    return;
                }
                v
            } else {
                0.0
            };
            let max_dist = if volume > 1.0 {
                f64::from(volume) * 16.0
            } else {
                16.0
            };

            let mut played_any = false;
            let mut too_far: Vec<String> = Vec::new();
            for tcid in targets {
                if let Some(p) = players.get(&tcid) {
                    let mut sx = explicit_x.unwrap_or(p.x);
                    let mut sy = explicit_y.unwrap_or(p.y);
                    let mut sz = explicit_z.unwrap_or(p.z);
                    let mut eff_vol = volume;
                    let dx = sx - p.x;
                    let dy = sy - p.y;
                    let dz = sz - p.z;
                    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                    if dist > max_dist {
                        if min_volume <= 0.0 {
                            too_far.push(p.username.clone());
                            continue;
                        }
                        if dist > 0.0 {
                            sx = p.x + dx / dist * 2.0;
                            sy = p.y + dy / dist * 2.0;
                            sz = p.z + dz / dist * 2.0;
                        }
                        eff_vol = min_volume;
                    }
                    p.send(pkt_sound_effect(sound_name, sx, sy, sz, eff_vol, pitch));
                    played_any = true;
                }
            }
            if !too_far.is_empty() && !played_any {
                send_error(
                    conn_id,
                    players,
                    &format!("Player {} is too far away to hear the sound", too_far[0]),
                );
            } else {
                world.last_command_success_count = 1;
                if let Some(sp) = players.get(&conn_id) {
                    sp.send(pkt_chat_text(
                        &format!("Played sound '{sound_name}'"),
                        None,
                        0,
                    ));
                }
            }
        }
        "clone" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 9 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /clone <x1> <y1> <z1> <x2> <y2> <z2> <dx> <dy> <dz> [maskMode] [cloneMode]",
                );
                return;
            }
            let (
                Some(x1),
                Some(y1),
                Some(z1),
                Some(x2),
                Some(y2),
                Some(z2),
                Some(dx),
                Some(dy),
                Some(dz),
            ) = (
                parse_coord(args[0], sender_x),
                parse_coord(args[1], sender_y),
                parse_coord(args[2], sender_z),
                parse_coord(args[3], sender_x),
                parse_coord(args[4], sender_y),
                parse_coord(args[5], sender_z),
                parse_coord(args[6], sender_x),
                parse_coord(args[7], sender_y),
                parse_coord(args[8], sender_z),
            )
            else {
                send_error(conn_id, players, "Invalid coordinates for /clone");
                return;
            };
            let min_x = (x1.floor() as i32).min(x2.floor() as i32);
            let max_x = (x1.floor() as i32).max(x2.floor() as i32);
            let min_y = (y1.floor() as i32).min(y2.floor() as i32);
            let max_y = (y1.floor() as i32).max(y2.floor() as i32);
            let min_z = (z1.floor() as i32).min(z2.floor() as i32);
            let max_z = (z1.floor() as i32).max(z2.floor() as i32);
            let vol = (max_x - min_x + 1) as i64
                * (max_y - min_y + 1) as i64
                * (max_z - min_z + 1) as i64;
            if vol > 32_768 {
                send_error(conn_id, players, "Too many blocks in the specified area (> 32768)");
                return;
            }
            let dest_x = dx.floor() as i32;
            let dest_y = dy.floor() as i32;
            let dest_z = dz.floor() as i32;
            let dest_max_x = dest_x + (max_x - min_x);
            let dest_max_y = dest_y + (max_y - min_y);
            let dest_max_z = dest_z + (max_z - min_z);
            // Exact vanilla `CommandClone.java:81`: reject out-of-world source OR destination Y bounds!
            if min_y < 0 || max_y >= 256 || dest_y < 0 || dest_max_y >= 256 {
                send_error(conn_id, players, "Cannot access blocks outside of the world");
                return;
            }
            let force_mode = args.get(10).is_some_and(|s| s.eq_ignore_ascii_case("force"));
            let move_mode = args.get(10).is_some_and(|s| s.eq_ignore_ascii_case("move"));
            // Vanilla `CommandClone.java:52-53`: reject overlapping source/dest AABBs unless `force` or `move`.
            let overlaps = max_x >= dest_x
                && min_x <= dest_max_x
                && max_y >= dest_y
                && min_y <= dest_max_y
                && max_z >= dest_z
                && min_z <= dest_max_z;
            if !force_mode && !move_mode && overlaps {
                send_error(conn_id, players, "Source and destination can not overlap");
                return;
            }
            let masked = args.get(9).is_some_and(|s| s.eq_ignore_ascii_case("masked"));
            let filtered = args.get(9).is_some_and(|s| s.eq_ignore_ascii_case("filtered"));
            // Vanilla `CommandClone.java:66-76`: `filtered <cloneMode> <tileName> [dataValue]`.
            let (filter_block, filter_meta): (Option<u16>, Option<u16>) = if filtered {
                let Some(tile_name) = args.get(11) else {
                    send_error(
                        conn_id,
                        players,
                        "Usage: /clone <x1> <y1> <z1> <x2> <y2> <z2> <x> <y> <z> filtered <cloneMode> <tileName> [dataValue]",
                    );
                    return;
                };
                let Some(fbid) = parse_block_id(tile_name) else {
                    send_error(conn_id, players, &format!("Unknown block '{tile_name}'"));
                    return;
                };
                let fmeta = if let Some(ds) = args.get(12) {
                    match ds.parse::<i32>() {
                        Ok(m) if (0..=15).contains(&m) => Some(m as u16),
                        _ => {
                            send_error(
                                conn_id,
                                players,
                                &format!("Invalid data value '{ds}' (must be 0..15)"),
                            );
                            return;
                        }
                    }
                } else {
                    None
                };
                (Some(fbid), fmeta)
            } else {
                (None, None)
            };
            let dim_i8 = exec_dim as i8;

            // Snapshot BOTH blocks AND all TileEntities BEFORE clearing source region so overlapping `/clone ... move`
            // never corrupts chests, furnaces, signs, or command blocks (K-P0-19)!
            struct CloneEntry {
                sp: BlockPos,
                dp: BlockPos,
                st: u16,
                inv: Option<Vec<Option<ItemStack>>>,
                furnace: Option<FurnaceState>,
                brewing: Option<BrewingStandState>,
                beacon: Option<BeaconState>,
                jukebox: Option<i16>,
                sign: Option<[String; 4]>,
                cmd_block: Option<(String, bool)>,
                note_pitch: Option<u8>,
            }
            let mut snapshot: Vec<CloneEntry> = Vec::with_capacity(vol as usize);
            for bx in min_x..=max_x {
                for by in min_y..=max_y {
                    for bz in min_z..=max_z {
                        let sp = BlockPos::new(bx, by, bz);
                        let st = world.get_block_in_dim(exec_dim, sp);
                        if masked && (st >> 4) == 0 {
                            continue;
                        }
                        if let Some(fbid) = filter_block {
                            if (st >> 4) != fbid {
                                continue;
                            }
                            if let Some(fmeta) = filter_meta
                                && (st & 0x0F) != fmeta
                            {
                                continue;
                            }
                        }
                        let dp = BlockPos::new(
                            dest_x + (bx - min_x),
                            dest_y + (by - min_y),
                            dest_z + (bz - min_z),
                        );
                        if (0..256).contains(&dp.y) {
                            let sk = (dim_i8, sp);
                            snapshot.push(CloneEntry {
                                sp,
                                dp,
                                st,
                                inv: world.tile_inventories.get(&sk).cloned(),
                                furnace: world.furnaces.get(&sk).cloned(),
                                brewing: world.brewing_stands.get(&sk).cloned(),
                                beacon: world.beacons.get(&sk).cloned(),
                                jukebox: world.jukeboxes.get(&sk).copied(),
                                sign: world.sign_lines.get(&sk).cloned(),
                                cmd_block: world.command_blocks.get(&sk).cloned(),
                                note_pitch: world.note_pitches.get(&sk).copied(),
                            });
                        }
                    }
                }
            }
            if move_mode {
                for e in &snapshot {
                    let sk = (dim_i8, e.sp);
                    if world.jukeboxes.remove(&sk).is_some() {
                        broadcast_effect_near(players, exec_dim, 1005, e.sp, 0);
                    }
                    world.set_block_in_dim(exec_dim, e.sp, block_states::AIR);
                    world.tile_inventories.remove(&sk);
                    world.furnaces.remove(&sk);
                    world.brewing_stands.remove(&sk);
                    world.beacons.remove(&sk);
                    world.sign_lines.remove(&sk);
                    world.command_blocks.remove(&sk);
                    world.note_pitches.remove(&sk);
                    broadcast_dim(players, exec_dim, &pkt_block_change(e.sp, block_states::AIR));
                }
            }
            let count = snapshot.len();
            if count == 0 {
                send_error(conn_id, players, "No blocks cloned");
                return;
            }
            for e in snapshot {
                let dk = (dim_i8, e.dp);
                if (world.get_block_in_dim(exec_dim, e.dp) >> 4) == 84 && (e.st >> 4) != 84 {
                    world.jukeboxes.remove(&dk);
                    broadcast_effect_near(players, exec_dim, 1005, e.dp, 0);
                }
                world.set_block_in_dim(exec_dim, e.dp, e.st);
                if let Some(inv) = e.inv {
                    world.tile_inventories.insert(dk, inv);
                }
                if let Some(f) = e.furnace {
                    world.furnaces.insert(dk, f);
                }
                if let Some(b) = e.brewing {
                    world.brewing_stands.insert(dk, b);
                }
                if let Some(b) = e.beacon {
                    world.beacons.insert(dk, b);
                }
                if let Some(j) = e.jukebox {
                    world.jukeboxes.insert(dk, j);
                }
                if let Some(lines) = e.sign {
                    world.sign_lines.insert(dk, lines.clone());
                    broadcast_dim(players, exec_dim, &pkt_update_sign(e.dp, &lines));
                }
                if let Some(cb) = e.cmd_block {
                    world.command_blocks.insert(dk, cb);
                }
                if let Some(np) = e.note_pitch {
                    world.note_pitches.insert(dk, np);
                }
                broadcast_dim(players, exec_dim, &pkt_block_change(e.dp, e.st));
            }
            world.last_command_affected_blocks = count as i32;
            world.last_command_success_count = count as i32;
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text(&format!("{count} blocks cloned"), None, 0));
            }
        }
        "worldborder" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(&sub) = args.first() else {
                send_error(
                    conn_id,
                    players,
                    "Usage: /worldborder <set|add|center|damage|warning|get> ...",
                );
                return;
            };
            match sub.to_ascii_lowercase().as_str() {
                "set" if args.len() >= 2 => {
                    // Exact vanilla `CommandWorldBorder.java:43-59`: reject size outside [1.0, 60_000_000.0] and negative time!
                    let Ok(size) = args[1].parse::<f64>() else {
                        send_error(conn_id, players, "Invalid world border size");
                        return;
                    };
                    if !(1.0..=60_000_000.0).contains(&size) {
                        send_error(
                            conn_id,
                            players,
                            "World border size must be between 1.0 and 60000000.0 blocks",
                        );
                        return;
                    }
                    let secs = if let Some(&t_tok) = args.get(2) {
                        let Ok(s) = t_tok.parse::<i64>() else {
                            send_error(conn_id, players, "Invalid world border transition time");
                            return;
                        };
                        if !(0..=9_223_372_036_854_775).contains(&s) {
                            send_error(conn_id, players, "World border transition time must be >= 0");
                            return;
                        }
                        s
                    } else {
                        0
                    };
                    let new_size = size;
                    let old_size = world.world_border.current_diameter();
                    let duration_ms = secs.saturating_mul(1000);
                    world.world_border.set_transition(old_size, new_size, duration_ms);
                    let pkt = if duration_ms > 0 {
                        pkt_world_border_lerp_size(old_size, new_size, duration_ms)
                    } else {
                        pkt_world_border_set_size(new_size)
                    };
                    broadcast_all(players, &pkt);
                    world.last_command_success_count = 1;
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("Set world border to {new_size:.1} blocks wide"),
                            None,
                            0,
                        ));
                    }
                }
                "add" if args.len() >= 2 => {
                    let Ok(delta) = args[1].parse::<f64>() else {
                        send_error(conn_id, players, "Invalid world border delta");
                        return;
                    };
                    if !(-60_000_000.0..=60_000_000.0).contains(&delta) {
                        send_error(conn_id, players, "World border delta out of range");
                        return;
                    }
                    let secs = if let Some(&t_tok) = args.get(2) {
                        let Ok(s) = t_tok.parse::<i64>() else {
                            send_error(conn_id, players, "Invalid world border transition time");
                            return;
                        };
                        if s < 0 {
                            send_error(conn_id, players, "World border transition time must be >= 0");
                            return;
                        }
                        s
                    } else {
                        0
                    };
                    let old_size = world.world_border.current_diameter();
                    let new_size = (old_size + delta).clamp(1.0, 60_000_000.0);
                    let extra_ms = secs.saturating_mul(1000);
                    // Vanilla `CommandWorldBorder.java:72`: add to existing `getTimeUntilTarget()`.
                    let total_ms = world.world_border.lerp_remaining_ms.max(0).saturating_add(extra_ms);
                    world.world_border.set_transition(old_size, new_size, total_ms);
                    let pkt = if total_ms > 0 {
                        pkt_world_border_lerp_size(old_size, new_size, total_ms)
                    } else {
                        pkt_world_border_set_size(new_size)
                    };
                    broadcast_all(players, &pkt);
                    world.last_command_success_count = 1;
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("Set world border to {new_size:.1} blocks wide"),
                            None,
                            0,
                        ));
                    }
                }
                "center" if args.len() >= 3 => {
                    // Vanilla `CommandWorldBorder.java:104-105`: `parseDouble(pos + 0.5, arg, true)` centers integer block coords by `+0.5`.
                    let (Some(cx), Some(cz)) = (
                        parse_tp_coord(args[1], sender_x.floor() + 0.5, true),
                        parse_tp_coord(args[2], sender_z.floor() + 0.5, true),
                    ) else {
                        send_error(conn_id, players, "Invalid coordinates for /worldborder center");
                        return;
                    };
                    world.world_border.center_x = cx;
                    world.world_border.center_z = cz;
                    // Send dimension-scaled center (1:8 in Nether `dim == -1`) per player!
                    for p in players.values() {
                        let (dcx, dcz) = world.world_border.center_for_dim(p.dimension);
                        p.send(pkt_world_border_set_center(dcx, dcz));
                    }
                    world.last_command_success_count = 1;
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("Set world border center to {cx:.1},{cz:.1}"),
                            None,
                            0,
                        ));
                    }
                }
                "damage" if args.len() >= 3 => {
                    let Ok(val) = args[2].parse::<f64>() else {
                        send_error(conn_id, players, "Invalid damage value");
                        return;
                    };
                    if val < 0.0 || !val.is_finite() {
                        send_error(conn_id, players, "World border damage value must be at least 0.0");
                        return;
                    }
                    match args[1].to_ascii_lowercase().as_str() {
                        "buffer" => {
                            world.world_border.damage_buffer = val;
                            world.last_command_success_count = 1;
                            if let Some(sp) = players.get(&conn_id) {
                                sp.send(pkt_chat_text(
                                    &format!("Set world border damage buffer to {val:.1} blocks"),
                                    None,
                                    0,
                                ));
                            }
                        }
                        "amount" => {
                            world.world_border.damage_per_block = val;
                            world.last_command_success_count = 1;
                            if let Some(sp) = players.get(&conn_id) {
                                sp.send(pkt_chat_text(
                                    &format!("Set world border damage to {val:.2} per block"),
                                    None,
                                    0,
                                ));
                            }
                        }
                        _ => send_error(
                            conn_id,
                            players,
                            "Usage: /worldborder damage <buffer|amount> <value>",
                        ),
                    }
                }
                "warning" if args.len() >= 3 => {
                    let Ok(val) = args[2].parse::<i32>() else {
                        send_error(conn_id, players, "Invalid warning value");
                        return;
                    };
                    if val < 0 {
                        send_error(conn_id, players, "World border warning value must be at least 0");
                        return;
                    }
                    match args[1].to_ascii_lowercase().as_str() {
                        "time" => {
                            world.world_border.warning_time = val;
                            broadcast_all(
                                players,
                                &pkt_world_border_warning_time(world.world_border.warning_time),
                            );
                            world.last_command_success_count = 1;
                            if let Some(sp) = players.get(&conn_id) {
                                sp.send(pkt_chat_text(
                                    &format!("Set world border warning to {val} seconds"),
                                    None,
                                    0,
                                ));
                            }
                        }
                        "distance" => {
                            world.world_border.warning_blocks = val;
                            broadcast_all(
                                players,
                                &pkt_world_border_warning_blocks(world.world_border.warning_blocks),
                            );
                            world.last_command_success_count = 1;
                            if let Some(sp) = players.get(&conn_id) {
                                sp.send(pkt_chat_text(
                                    &format!("Set world border warning to {val} blocks"),
                                    None,
                                    0,
                                ));
                            }
                        }
                        _ => send_error(
                            conn_id,
                            players,
                            "Usage: /worldborder warning <time|distance> <value>",
                        ),
                    }
                }
                "get" => {
                    let cur = world.world_border.current_diameter();
                    let d = (cur + 0.5).floor() as i64;
                    world.last_command_query_result = d as i32;
                    world.last_command_success_count = d as i32;
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("World border is currently {d} blocks wide"),
                            None,
                            0,
                        ));
                    }
                }
                _ => send_error(
                    conn_id,
                    players,
                    "Usage: /worldborder <set|add|center|damage|warning|get> ...",
                ),
            }
        }
        "blockdata" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 4 {
                send_error(conn_id, players, "Usage: /blockdata <x> <y> <z> <dataTag>");
                return;
            }
            let (Some(bx), Some(by), Some(bz)) = (
                parse_coord(args[0], sender_x),
                parse_coord(args[1], sender_y),
                parse_coord(args[2], sender_z),
            ) else {
                send_error(conn_id, players, "Invalid coordinates for /blockdata");
                return;
            };
            let pos = BlockPos::new(bx.floor() as i32, by.floor() as i32, bz.floor() as i32);
            let snbt = args[3..].join(" ");
            let tag = match parse_snbt_compound(&snbt) {
                Ok(t) => t,
                Err(e) => {
                    send_error(conn_id, players, &format!("Data tag parsing failed: {e}"));
                    return;
                }
            };
            let bid = world.get_block_in_dim(exec_dim, pos) >> 4;
            if !apply_tile_entity_nbt(exec_dim, pos, bid, &tag, world, players, next_entity_id) {
                send_error(
                    conn_id,
                    players,
                    "The target block is not a data holder block",
                );
                return;
            }
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text(
                    &format!("The data tag did update: {snbt}"),
                    None,
                    0,
                ));
            }
        }
        "testforblock" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 4 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /testforblock <x> <y> <z> <TileName> [dataValue] [dataTag]",
                );
                return;
            }
            let (Some(bx), Some(by), Some(bz)) = (
                parse_coord(args[0], sender_x),
                parse_coord(args[1], sender_y),
                parse_coord(args[2], sender_z),
            ) else {
                send_error(conn_id, players, "Invalid coordinates for /testforblock");
                return;
            };
            let Some(want_id) = parse_block_id(args[3]) else {
                send_error(conn_id, players, &format!("Unknown block: {}", args[3]));
                return;
            };
            let want_meta = args.get(4).and_then(|s| s.parse::<i32>().ok()).unwrap_or(-1);
            let nbt_filter = if args.len() >= 6 {
                let raw_snbt = args[5..].join(" ");
                match parse_snbt_compound(&raw_snbt) {
                    Ok(tag) => Some(tag),
                    Err(e) => {
                        send_error(conn_id, players, &format!("Data tag parsing failed: {e}"));
                        return;
                    }
                }
            } else {
                None
            };
            let pos = BlockPos::new(bx.floor() as i32, by.floor() as i32, bz.floor() as i32);
            if !(0..256).contains(&pos.y) {
                send_error(conn_id, players, "Cannot test blocks outside of the world");
                return;
            }
            let st = world.get_block_in_dim(exec_dim, pos);
            let actual_id = st >> 4;
            let actual_meta = i32::from(st & 0x0F);
            if actual_id == want_id && (want_meta < 0 || actual_meta == (want_meta & 0x0F)) {
                if let Some(ref want_tag) = nbt_filter {
                    let actual_tag = snapshot_tile_entity_nbt(exec_dim, pos, actual_id, world);
                    if !nbt_tag_matches_subset(
                        &NbtTag::Compound(want_tag.clone()),
                        &NbtTag::Compound(actual_tag),
                        true,
                    ) {
                        send_error(
                            conn_id,
                            players,
                            &format!(
                                "The block at {},{},{} did not have the required NBT keys.",
                                pos.x, pos.y, pos.z
                            ),
                        );
                        return;
                    }
                }
                world.last_command_success_count = 1;
                if let Some(sp) = players.get(&conn_id) {
                    sp.send(pkt_chat_text(
                        &format!(
                            "Successfully found the block at {},{},{}.",
                            pos.x, pos.y, pos.z
                        ),
                        None,
                        0,
                    ));
                }
            } else {
                send_error(
                    conn_id,
                    players,
                    &format!(
                        "The block at {},{},{} is {actual_id}:{actual_meta} (expected: {want_id}).",
                        pos.x, pos.y, pos.z
                    ),
                );
            }
        }
        "testforblocks" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 9 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /testforblocks <x1> <y1> <z1> <x2> <y2> <z2> <dx> <dy> <dz> [mode]",
                );
                return;
            }
            let (
                Some(x1),
                Some(y1),
                Some(z1),
                Some(x2),
                Some(y2),
                Some(z2),
                Some(dx),
                Some(dy),
                Some(dz),
            ) = (
                parse_coord(args[0], sender_x),
                parse_coord(args[1], sender_y),
                parse_coord(args[2], sender_z),
                parse_coord(args[3], sender_x),
                parse_coord(args[4], sender_y),
                parse_coord(args[5], sender_z),
                parse_coord(args[6], sender_x),
                parse_coord(args[7], sender_y),
                parse_coord(args[8], sender_z),
            )
            else {
                send_error(conn_id, players, "Invalid coordinates for /testforblocks");
                return;
            };
            let min_x = (x1.floor() as i32).min(x2.floor() as i32);
            let max_x = (x1.floor() as i32).max(x2.floor() as i32);
            let min_y = (y1.floor() as i32).min(y2.floor() as i32);
            let max_y = (y1.floor() as i32).max(y2.floor() as i32);
            let min_z = (z1.floor() as i32).min(z2.floor() as i32);
            let max_z = (z1.floor() as i32).max(z2.floor() as i32);
            let dest_x = dx.floor() as i32;
            let dest_y = dy.floor() as i32;
            let dest_z = dz.floor() as i32;
            let dest_max_y = dest_y + (max_y - min_y);
            // Exact vanilla `CommandCompare.java:40-44`: cap is `524_288`, and reject out-of-world Y!
            let dx_len = i64::from(max_x) - i64::from(min_x) + 1;
            let dy_len = i64::from(max_y) - i64::from(min_y) + 1;
            let dz_len = i64::from(max_z) - i64::from(min_z) + 1;
            let vol = dx_len.saturating_mul(dy_len).saturating_mul(dz_len);
            if vol > 524_288 {
                send_error(
                    conn_id,
                    players,
                    &format!("Too many blocks in the specified area ({vol} > 524288)"),
                );
                return;
            }
            if min_y < 0 || max_y >= 256 || dest_y < 0 || dest_max_y >= 256 {
                send_error(conn_id, players, "Cannot access blocks outside of the world");
                return;
            }
            let masked = args.get(9).is_some_and(|s| s.eq_ignore_ascii_case("masked"));
            let dim = exec_dim;

            let mut compared = 0i32;
            let mut identical = true;
            'cmp: for bx in min_x..=max_x {
                for by in min_y..=max_y {
                    for bz in min_z..=max_z {
                        let s = world.get_block_in_dim(dim, BlockPos::new(bx, by, bz));
                        if masked && (s >> 4) == 0 {
                            continue;
                        }
                        let d = world.get_block_in_dim(
                            dim,
                            BlockPos::new(
                                dest_x + (bx - min_x),
                                dest_y + (by - min_y),
                                dest_z + (bz - min_z),
                            ),
                        );
                        if s != d {
                            identical = false;
                            break 'cmp;
                        }
                        compared += 1;
                    }
                }
            }
            if identical {
                world.last_command_affected_blocks = compared;
                world.last_command_success_count = compared;
                if let Some(sp) = players.get(&conn_id) {
                    sp.send(pkt_chat_text(
                        &format!("{compared} blocks compared"),
                        None,
                        0,
                    ));
                }
            } else {
                send_error(conn_id, players, "Source and destination are not identical");
            }
        }
        "publish" => {
            match start_lan_publish(
                None,
                world.config.gamemode,
                world.config.allow_cheats,
                &lan_ctx.shared,
                &lan_ctx.event_tx,
                &lan_ctx.accept_handles,
            ) {
                Ok(port) => {
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("Local game hosted on port {port}"),
                            None,
                            0,
                        ));
                    }
                }
                Err(e) => {
                    send_error(conn_id, players, &format!("Could not host local game: {e}"));
                }
            }
        }
        _ => {}
    }
}
