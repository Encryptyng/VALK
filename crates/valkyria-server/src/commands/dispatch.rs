use std::collections::HashMap;

use valkyria_core::BlockPos;

use super::player_commands::handle_player_command;
use super::scoreboard_stats::{
    apply_command_stats_for_prefix, entity_score_entry, handle_scoreboard_command,
};
use super::summon_entity::handle_entity_command;
use super::world_commands::handle_world_command;
use crate::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_command_at(
    conn_id: u64,
    cmd_line: &str,
    origin_override: Option<(f64, f64, f64)>,
    exec_dim: i32,
    bypass_cheats: bool,
    depth: u8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &SharedServerState,
    lan_ctx: &LanPublishCtx,
) {
    let sender_entity = players
        .contains_key(&conn_id)
        .then_some(ResolvedEntity::Player(conn_id));
    execute_command_at_with_sender(
        conn_id,
        sender_entity,
        cmd_line,
        origin_override,
        exec_dim,
        bypass_cheats,
        depth,
        world,
        players,
        next_entity_id,
        shared,
        lan_ctx,
    );
}

#[allow(clippy::too_many_arguments)]
fn execute_command_at_with_sender(
    conn_id: u64,
    sender_entity: Option<ResolvedEntity>,
    cmd_line: &str,
    origin_override: Option<(f64, f64, f64)>,
    exec_dim: i32,
    bypass_cheats: bool,
    depth: u8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &SharedServerState,
    lan_ctx: &LanPublishCtx,
) {
    if depth >= 8 {
        return;
    }
    // Vanilla `CommandHandler.executeCommand` splits on single space `' '` so message-preserving
    // commands (`/say`, `/me`, `/tell`, `/tellraw`, `/title`) keep consecutive spaces intact!
    let raw_trimmed = cmd_line.trim_start_matches('/').trim_start();
    if raw_trimmed.is_empty() {
        return;
    }
    let raw_cmd_tok = raw_trimmed.split(' ').next().unwrap_or("");
    let cmd = raw_cmd_tok.to_ascii_lowercase();
    let raw_space_parts: Vec<&str> = raw_trimmed.split(' ').collect();
    let preserve_spaces = matches!(
        cmd.as_str(),
        "say" | "me" | "tell" | "msg" | "w" | "tellraw" | "title"
    );
    let parts: Vec<&str> = if preserve_spaces {
        raw_space_parts
    } else {
        cmd_line.split_whitespace().collect()
    };
    if parts.is_empty() {
        return;
    }
    let args = &parts[1..];

    let (sender_name, base_x, base_y, base_z) = players
        .get(&conn_id)
        .map(|p| (p.username.clone(), p.x, p.y, p.z))
        .unwrap_or_else(|| ("@".to_string(), 0.0, 64.0, 0.0));
    let (sender_x, sender_y, sender_z) = origin_override.unwrap_or((base_x, base_y, base_z));
    let exec_origin = (sender_x, sender_y, sender_z);
    world.last_command_success_count = 0;
    world.last_command_affected_blocks = 0;
    world.last_command_affected_entities = 0;
    world.last_command_affected_items = 0;
    world.last_command_query_result = 0;

    dispatch_command_body(
        conn_id,
        sender_entity,
        &cmd,
        args,
        &sender_name,
        exec_origin,
        exec_dim,
        bypass_cheats,
        depth,
        world,
        players,
        next_entity_id,
        shared,
        lan_ctx,
    );

    // Exact vanilla `CommandResultStats`: write command stats back to bound scoreboard objectives
    // for entity senders (command blocks write back in `apply_command_block_stats`).
    if let Some(se) = sender_entity
        && let Some(entry) = entity_score_entry(se, players)
    {
        let prefix = format!("entity:{entry}");
        apply_command_stats_for_prefix(&prefix, exec_origin, exec_dim, sender_entity, world, players);
    }
}


#[allow(clippy::too_many_arguments)]
fn dispatch_command_body(
    conn_id: u64,
    sender_entity: Option<ResolvedEntity>,
    cmd: &str,
    args: &[&str],
    sender_name: &str,
    exec_origin: (f64, f64, f64),
    exec_dim: i32,
    bypass_cheats: bool,
    depth: u8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &SharedServerState,
    lan_ctx: &LanPublishCtx,
) {
    let check_cheats = |world: &ServerWorld, players: &HashMap<u64, ConnectedPlayer>| -> bool {
        bypass_cheats || require_cheats(conn_id, world, players)
    };

    match cmd {
        "help" | "?" | "seed" | "list" | "op" | "deop" | "ban" | "pardon" | "whitelist"
        | "kick" | "say" | "me" | "tell" | "msg" | "w" | "gamemode" | "gm" | "defaultgamemode"
        | "give" | "clear" | "effect" | "enchant" | "xp" | "spawnpoint" | "title" | "tellraw"
        | "replaceitem" | "achievement" => {
            handle_player_command(conn_id, sender_entity, cmd, args, sender_name, exec_origin, exec_dim, bypass_cheats, world, players, next_entity_id, shared);
        }
        "difficulty" | "gamerule" | "time" | "weather" | "toggledownfall" | "setblock" | "fill"
        | "setworldspawn" | "particle" | "playsound" | "clone" | "worldborder" | "blockdata"
        | "testforblock" | "testforblocks" | "publish" => {
            handle_world_command(conn_id, sender_entity, cmd, args, exec_origin, exec_dim, bypass_cheats, world, players, next_entity_id, shared, lan_ctx);
        }
        "tp" | "kill" | "summon" | "entitydata" | "testfor" | "spreadplayers" => {
            handle_entity_command(conn_id, sender_entity, cmd, args, exec_origin, exec_dim, bypass_cheats, world, players, next_entity_id);
        }
        "scoreboard" | "trigger" | "stats" => {
            handle_scoreboard_command(conn_id, sender_entity, cmd, args, sender_name, exec_origin, exec_dim, bypass_cheats, world, players);
        }
        "execute" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 5 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /execute <entity> <x> <y> <z> [detect <dx> <dy> <dz> <block> <data>] <command...>",
                );
                return;
            }
            let targets = match resolve_target_entities(args[0], exec_origin, exec_dim, sender_entity, world, players) {
                Ok(t) => t,
                Err(e) => {
                    send_error(conn_id, players, &e);
                    return;
                }
            };
            for ent in targets {
                let Some((ex, ey, ez)) = entity_position(ent, world, players) else {
                    continue;
                };
                let ent_dim = match ent {
                    ResolvedEntity::Player(cid) => players.get(&cid).map(|p| p.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::Mob(eid) => world.mobs.iter().find(|m| m.entity_id == eid).map(|m| m.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::Item(eid) => world.dropped_items.iter().find(|i| i.entity_id == eid).map(|i| i.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::XpOrb(eid) => world.xp_orbs.iter().find(|o| o.entity_id == eid).map(|o| o.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::Vehicle(eid) => world.vehicles.iter().find(|v| v.entity_id == eid).map(|v| v.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::Projectile(eid) => world.projectiles.iter().find(|p| p.entity_id == eid).map(|p| p.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::PrimedTnt(eid) => world.primed_tnts.iter().find(|t| t.entity_id == eid).map(|t| t.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::FallingBlock(eid) => world.falling_blocks.iter().find(|f| f.entity_id == eid).map(|f| f.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::EnderCrystal(eid) => world.ender_crystals.iter().find(|c| c.entity_id == eid).map(|c| c.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::ArmorStand(eid) => world.armor_stands.iter().find(|a| a.entity_id == eid).map(|a| a.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::ItemFrame(eid) => world.item_frames.iter().find(|f| f.entity_id == eid).map(|f| f.dimension).unwrap_or(exec_dim),
                    ResolvedEntity::Painting(eid) => world.paintings.iter().find(|p| p.entity_id == eid).map(|p| p.dimension).unwrap_or(exec_dim),
                };
                let (Some(nx), Some(ny), Some(nz)) = (
                    parse_coord(args[1], ex),
                    parse_coord(args[2], ey),
                    parse_coord(args[3], ez),
                ) else {
                    send_error(conn_id, players, "Invalid coordinates for /execute");
                    return;
                };
                let nested_slice = if args[4].eq_ignore_ascii_case("detect") {
                    if args.len() < 11 {
                        send_error(
                            conn_id,
                            players,
                            "Usage: /execute <entity> <x> <y> <z> detect <dx> <dy> <dz> <block> <data> <command...>",
                        );
                        return;
                    }
                    let (Some(dx), Some(dy), Some(dz)) = (
                        parse_coord(args[5], nx),
                        parse_coord(args[6], ny),
                        parse_coord(args[7], nz),
                    ) else {
                        continue;
                    };
                    let Some(want_bid) = parse_block_id(args[8]) else {
                        continue;
                    };
                    let want_data = args[9].parse::<i32>().unwrap_or(-1);
                    let dp = BlockPos::new(dx.floor() as i32, dy.floor() as i32, dz.floor() as i32);
                    let block_state = world.get_block_in_dim(ent_dim, dp);
                    if (block_state >> 4) != want_bid
                        || (want_data >= 0 && i32::from(block_state & 0x0F) != (want_data & 0x0F))
                    {
                        continue;
                    }
                    &args[10..]
                } else {
                    &args[4..]
                };
                let nested_cmd = nested_slice.join(" ");
                let nested_conn = match ent {
                    ResolvedEntity::Player(cid) => cid,
                    _ => conn_id,
                };
                execute_command_at_with_sender(
                    nested_conn,
                    Some(ent),
                    nested_cmd.trim_start_matches('/'),
                    Some((nx, ny, nz)),
                    ent_dim,
                    bypass_cheats || world.config.allow_cheats,
                    depth + 1,
                    world,
                    players,
                    next_entity_id,
                    shared,
                    lan_ctx,
                );
                world.last_command_success_count += 1;
            }
        }
        _ => {
            send_error(
                conn_id,
                players,
                "Unknown command. Try /help for a list of commands",
            );
        }
    }
}


pub(crate) fn handle_tab_complete(
    conn_id: u64,
    text: &str,
    looked_at_block: Option<BlockPos>,
    world: &ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let Some(player) = players.get(&conn_id) else {
        return;
    };

    let can_use_op = conn_id == 0 || world.config.allow_cheats;
    let is_public_cmd = |c: &str| {
        matches!(
            c,
            "/help" | "/?" | "/list" | "/me" | "/msg" | "/seed" | "/tell" | "/trigger" | "/w"
        )
    };

    let mut matches: Vec<String> = Vec::new();
    if text.starts_with('/') {
        let trailing_space = text.ends_with(' ');
        let tokens: Vec<&str> = text.split_whitespace().collect();
        if tokens.len() <= 1 && !trailing_space {
            let prefix = text.to_ascii_lowercase();
            for &cmd in COMMAND_NAMES {
                if (can_use_op || is_public_cmd(cmd)) && cmd.starts_with(&prefix) {
                    matches.push(cmd.to_string());
                }
            }
        } else {
            let cmd = tokens[0].to_ascii_lowercase();
            if !can_use_op && !is_public_cmd(&cmd) {
                player.send(pkt_tab_complete(&[]));
                return;
            }
            let arg_index = if trailing_space {
                tokens.len()
            } else {
                tokens.len().saturating_sub(1)
            };
            let prefix = if trailing_space {
                ""
            } else {
                tokens.last().copied().unwrap_or("")
            }
            .to_ascii_lowercase();

            // Vanilla `CommandBase.func_175771_a`: offer looked-at block coordinates (`C14.looked_at_block`)
            // for coordinate arguments of `/setblock`, `/fill`, `/tp`, `/spawnpoint`, `/clone`, `/testforblock`, `/blockdata`, `/setworldspawn`.
            if let Some(block_pos) = looked_at_block {
                let coord_val: Option<i32> = match (cmd.as_str(), arg_index) {
                    ("/setblock" | "/testforblock" | "/blockdata" | "/setworldspawn", 1) => Some(block_pos.x),
                    ("/setblock" | "/testforblock" | "/blockdata" | "/setworldspawn", 2) => Some(block_pos.y),
                    ("/setblock" | "/testforblock" | "/blockdata" | "/setworldspawn", 3) => Some(block_pos.z),
                    ("/fill", 1 | 4) | ("/clone", 1 | 4 | 7) => Some(block_pos.x),
                    ("/fill", 2 | 5) | ("/clone", 2 | 5 | 8) => Some(block_pos.y),
                    ("/fill", 3 | 6) | ("/clone", 3 | 6 | 9) => Some(block_pos.z),
                    ("/spawnpoint", 2) => Some(block_pos.x),
                    ("/spawnpoint", 3) => Some(block_pos.y),
                    ("/spawnpoint", 4) => Some(block_pos.z),
                    ("/tp", 2) if tokens.get(1).is_some_and(|t| t.parse::<f64>().is_err() && !t.starts_with('~')) => Some(block_pos.x),
                    ("/tp", 3) if tokens.get(1).is_some_and(|t| t.parse::<f64>().is_err() && !t.starts_with('~')) => Some(block_pos.y),
                    ("/tp", 4) if tokens.get(1).is_some_and(|t| t.parse::<f64>().is_err() && !t.starts_with('~')) => Some(block_pos.z),
                    ("/tp", 2) => Some(block_pos.y),
                    ("/tp", 3) => Some(block_pos.z),
                    _ => None,
                };
                if let Some(cv) = coord_val {
                    let s = cv.to_string();
                    if s.starts_with(&prefix) {
                        matches.push(s);
                    }
                }
            }

            let candidates: &[&str] = match (cmd.as_str(), arg_index) {
                ("/gamemode", 1) => &[
                    "0",
                    "1",
                    "2",
                    "3",
                    "adventure",
                    "creative",
                    "spectator",
                    "survival",
                ],
                ("/time", 1) => &["add", "query", "set"],
                ("/time", 2)
                    if tokens.get(1).is_some_and(|s| s.eq_ignore_ascii_case("set")) =>
                {
                    &["day", "midnight", "night", "noon"]
                }
                ("/time", 2)
                    if tokens
                        .get(1)
                        .is_some_and(|s| s.eq_ignore_ascii_case("query")) =>
                {
                    &["daytime", "gametime"]
                }
                ("/weather", 1) => &["clear", "rain", "thunder"],
                ("/difficulty", 1) => &["easy", "hard", "normal", "peaceful"],
                ("/defaultgamemode", 1) => &["adventure", "creative", "spectator", "survival"],
                ("/gamerule", 1) => &[
                    "commandBlockOutput",
                    "doDaylightCycle",
                    "doEntityDrops",
                    "doFireTick",
                    "doMobLoot",
                    "doMobSpawning",
                    "doTileDrops",
                    "keepInventory",
                    "logAdminCommands",
                    "mobGriefing",
                    "naturalRegeneration",
                    "randomTickSpeed",
                    "reducedDebugInfo",
                    "sendCommandFeedback",
                    "showDeathMessages",
                ],
                ("/summon", 1) => &[
                    "Boat",
                    "Chicken",
                    "Cow",
                    "Creeper",
                    "EnderCrystal",
                    "EnderDragon",
                    "Enderman",
                    "Giant",
                    "LightningBolt",
                    "MinecartChest",
                    "MinecartFurnace",
                    "MinecartHopper",
                    "MinecartRideable",
                    "MinecartTNT",
                    "Ozelot",
                    "Pig",
                    "PrimedTnt",
                    "Sheep",
                    "Skeleton",
                    "Slime",
                    "Spider",
                    "Villager",
                    "Witch",
                    "WitherBoss",
                    "Wolf",
                    "Zombie",
                ],
                ("/scoreboard", 1) => &["objectives", "players", "teams"],
                ("/worldborder", 1) => &["add", "center", "damage", "get", "set", "warning"],
                ("/replaceitem", 1) => &["block", "entity"],
                ("/achievement", 1) => &["give", "take"],
                ("/give", 2) => &[
                    "brick",
                    "cobblestone",
                    "diamond_pickaxe",
                    "diamond_sword",
                    "dirt",
                    "glass",
                    "glowstone",
                    "grass",
                    "oak_log",
                    "oak_planks",
                    "sand",
                    "stone",
                    "torch",
                ],
                _ => &[],
            };

            for &cand in candidates {
                if cand.to_ascii_lowercase().starts_with(&prefix) {
                    matches.push(cand.to_string());
                }
            }
            let wants_player_arg = matches!(
                (cmd.as_str(), arg_index),
                ("/tp", 1 | 2)
                    | ("/give", 1)
                    | ("/clear", 1)
                    | ("/effect", 1)
                    | ("/gamemode", 2)
                    | ("/kill", 1)
                    | ("/xp", 2)
                    | ("/tell" | "/msg" | "/w", 1)
                    | ("/title", 1)
                    | ("/spawnpoint", 1)
                    | ("/playsound", 2)
            );
            if matches.is_empty() && wants_player_arg {
                for p in players.values() {
                    if p.username.to_ascii_lowercase().starts_with(&prefix) {
                        matches.push(p.username.clone());
                    }
                }
            }
        }
    } else {
        // Use `split(' ')` so trailing spaces produce an empty prefix `""` (completing all players)!
        let prefix = text
            .split(' ')
            .next_back()
            .unwrap_or("")
            .to_ascii_lowercase();
        for p in players.values() {
            if p.username.to_ascii_lowercase().starts_with(&prefix) {
                matches.push(p.username.clone());
            }
        }
    }

    matches.sort();
    matches.dedup();
    player.send(pkt_tab_complete(&matches));
}


pub(crate) fn require_cheats(
    conn_id: u64,
    world: &ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    if conn_id == 0 || world.config.allow_cheats {
        true
    } else {
        send_error(
            conn_id,
            players,
            "You do not have permission to use this command",
        );
        false
    }
}

pub(crate) fn send_error(conn_id: u64, players: &HashMap<u64, ConnectedPlayer>, text: &str) {
    if let Some(p) = players.get(&conn_id) {
        p.send(pkt_chat_text(text, Some("red"), 0));
    }
}
