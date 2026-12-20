use std::collections::HashMap;

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_nbt::combat_and_enchants::{EnchantmentId, extract_enchantments};
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};

use crate::*;

pub(crate) fn teleport_player_to(
    target_conn: u64,
    tx: f64,
    ty: f64,
    tz: f64,
    yaw: Option<f32>,
    pitch: Option<f32>,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) -> Option<String> {
    // Vanilla `CommandTeleport.java:63, 121`: always dismount player (`mountEntity(null)`) before teleport!
    if let Some(vid) = players.get(&target_conn).and_then(|p| p.riding_entity_id) {
        dismount_player_from_entity(target_conn, vid, world, players);
    }
    let (eid, dimension, px, py, pz, pyaw, ppitch, on_ground, uname) = {
        let p = players.get_mut(&target_conn)?;
        p.x = tx;
        p.y = ty;
        p.z = tz;
        p.fall_distance = 0.0;
        if let Some(y) = yaw {
            p.yaw = y;
        }
        if let Some(pi) = pitch {
            p.pitch = pi;
        }
        let dest_chunk = ChunkPos::new((tx.floor() as i32) >> 4, (tz.floor() as i32) >> 4);
        p.last_chunk = dest_chunk;
        let unloads = p.enqueue_chunks_around(dest_chunk);
        for (cx, cz) in unloads {
            p.send(pkt_chunk_unload(cx, cz));
        }
        let dimension = p.dimension;
        send_pending_chunk_batch(p, world, dimension, 9, true, false);
        p.send(pkt_player_pos_look(p.x, p.y, p.z, p.yaw, p.pitch, 0));
        (
            p.entity_id,
            p.dimension,
            p.x,
            p.y,
            p.z,
            p.yaw,
            p.pitch,
            p.on_ground,
            p.username.clone(),
        )
    };
    broadcast_dim_except(
        players,
        dimension,
        target_conn,
        &pkt_entity_teleport(eid, px, py, pz, pyaw, ppitch, on_ground),
    );
    broadcast_dim_except(players, dimension, target_conn, &pkt_entity_head_look(eid, pyaw));
    Some(uname)
}


pub(crate) fn parse_replaceitem_player_slot(slot_name: &str) -> Option<usize> {
    let lower = slot_name.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("slot.hotbar.") {
        let n = rest.parse::<usize>().ok()?;
        return (n < 9).then_some(36 + n);
    }
    if let Some(rest) = lower.strip_prefix("slot.inventory.") {
        let n = rest.parse::<usize>().ok()?;
        return (n < 27).then_some(9 + n);
    }
    match lower.as_str() {
        "slot.armor.head" => Some(5),
        "slot.armor.chest" => Some(6),
        "slot.armor.legs" => Some(7),
        "slot.armor.feet" => Some(8),
        _ => None,
    }
}

/// Vanilla `CommandReplaceItem.java` equipment slot index (`0`=weapon, `1`=feet, `2`=legs, `3`=chest, `4`=head).
fn parse_replaceitem_equip_slot(slot_name: &str) -> Option<usize> {
    match slot_name.to_ascii_lowercase().as_str() {
        "slot.weapon" => Some(0),
        "slot.armor.feet" => Some(1),
        "slot.armor.legs" => Some(2),
        "slot.armor.chest" => Some(3),
        "slot.armor.head" => Some(4),
        _ => None,
    }
}


#[allow(clippy::too_many_arguments)]
pub(super) fn handle_player_command(
    conn_id: u64,
    sender_entity: Option<ResolvedEntity>,
    cmd: &str,
    args: &[&str],
    sender_name: &str,
    exec_origin: (f64, f64, f64),
    exec_dim: i32,
    bypass_cheats: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &SharedServerState,
) {
    let (sender_x, sender_y, sender_z) = exec_origin;
    let check_cheats = |world: &ServerWorld, players: &HashMap<u64, ConnectedPlayer>| -> bool {
        bypass_cheats || require_cheats(conn_id, world, players)
    };
    match cmd {
        "help" | "?" => {
            let all_lines = [
                "/gamemode <mode> [player] - Sets a player's game mode",
                "/defaultgamemode <mode> - Sets the default game mode",
                "/time <set|add|query> <value> - Changes or queries world time",
                "/weather <clear|rain|thunder> [sec] - Sets the weather",
                "/toggledownfall - Toggles the weather",
                "/tp [target] <x y z | destination> - Teleports entities",
                "/give [target] <item> [count] [data] - Gives an item",
                "/clear [target] [item] [data] [max] - Clears inventory items",
                "/kill [target] - Kills entities (@p, @a, @r, @e)",
                "/summon <EntityName> [x] [y] [z] - Summons an entity",
                "/setblock <x> <y> <z> <block> [data] [mode] - Changes a block",
                "/fill <x1 y1 z1> <x2 y2 z2> <block> [data] [mode] - Fills region",
                "/clone <x1 y1 z1> <x2 y2 z2> <dx dy dz> - Clones a block region",
                "/execute <entity> <x y z> <command...> - Executes command at entity",
                "/scoreboard <objectives|players|teams> ... - Manages scoreboards",
                "/worldborder <set|add|center|damage|warning|get> - Configures world border",
                "/tellraw <player> <json> - Sends raw JSON chat message",
                "/replaceitem <block|entity> ... - Replaces container/entity items",
                "/blockdata <x> <y> <z> <dataTag> - Modifies TileEntity NBT data",
                "/entitydata <entity> <dataTag> - Modifies entity NBT data",
                "/testfor <target> - Tests for matching entities",
                "/testforblock <x> <y> <z> <block> [data] - Tests a single block",
                "/testforblocks <x1 y1 z1> <x2 y2 z2> <dx dy dz> - Compares regions",
                "/spreadplayers <x> <z> <dist> <range> <teams> <targets> - Spreads entities",
                "/trigger <objective> <add|set> <value> - Modifies a trigger score",
                "/stats <block|entity> ... - Tracks command result stats",
                "/achievement <give|take> <stat|*> [player] - Grants or removes achievements",
                "/publish - Opens the singleplayer world to LAN",
                "/effect <target> <effect|clear> [sec] [amp] [hide] - Potion effects",
                "/enchant <target> <enchantment> [level] - Enchants held item",
                "/xp <amount>[L] [target] - Adds experience points or levels",
                "/difficulty <peaceful|easy|normal|hard> - Sets difficulty",
                "/gamerule [rule] [value] - Queries or sets a game rule",
                "/spawnpoint [target] [x y z] - Sets player spawn point",
                "/setworldspawn [x y z] - Sets the world spawn point",
                "/seed - Displays the world seed",
                "/say <message> - Broadcasts a message to all players",
                "/me <action> - Displays an action message",
                "/tell <player> <message> (/msg, /w) - Private message",
                "/title <target> <title|subtitle|times|clear|reset> - Screen titles",
                "/particle <name> <x y z> <xd yd zd> <speed> [count] - Particles",
                "/playsound <sound> <target> [x y z] [vol] [pitch] - Plays sound",
                "/list - Lists connected players",
                "/help [page] - Shows this command list",
            ];
            let per_page = 7;
            let total_pages = all_lines.len().div_ceil(per_page);
            let page = args
                .first()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, total_pages);
            if let Some(p) = players.get(&conn_id) {
                p.send(pkt_chat_text(
                    &format!("--- Showing help page {page} of {total_pages} (/help <page>) ---"),
                    Some("dark_green"),
                    0,
                ));
                let start = (page - 1) * per_page;
                let end = (start + per_page).min(all_lines.len());
                for line in &all_lines[start..end] {
                    p.send(pkt_chat_text(line, None, 0));
                }
            }
        }
        "seed" => {
            if let Some(p) = players.get(&conn_id) {
                p.send(pkt_chat_text(
                    &format!("Seed: {}", world.config.seed),
                    None,
                    0,
                ));
            }
        }
        "list" => {
            // Exact vanilla `CommandListPlayers.java:25-33`: `/list uuids` includes `(uuid)` per player!
            let show_uuids = args.first().is_some_and(|a| a.eq_ignore_ascii_case("uuids"));
            let mut entries: Vec<String> = players
                .values()
                .map(|p| {
                    if show_uuids {
                        format!("{} ({})", p.username, p.uuid_str)
                    } else {
                        p.username.clone()
                    }
                })
                .collect();
            entries.sort();
            if let Some(p) = players.get(&conn_id) {
                p.send(pkt_chat_text(
                    &format!(
                        "There are {}/{} players online:",
                        entries.len(),
                        shared.max_players.load(Ordering::Acquire)
                    ),
                    None,
                    0,
                ));
                if !entries.is_empty() {
                    p.send(pkt_chat_text(&entries.join(", "), None, 0));
                }
            }
        }
        "op" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(&target_name) = args.first() else {
                send_error(conn_id, players, "Usage: /op <player>");
                return;
            };
            if let Ok(mut ac) = world.access_control.lock() {
                ac.ops.insert(target_name.to_ascii_lowercase());
            }
            if let Some(tp) = players
                .values()
                .find(|p| p.username.eq_ignore_ascii_case(target_name))
            {
                tp.send(pkt_entity_status(tp.entity_id, 28)); // OP permission level 4
            }
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text(
                    &format!("Opped {target_name}"),
                    None,
                    0,
                ));
            }
        }
        "deop" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(&target_name) = args.first() else {
                send_error(conn_id, players, "Usage: /deop <player>");
                return;
            };
            if let Ok(mut ac) = world.access_control.lock() {
                ac.ops.remove(&target_name.to_ascii_lowercase());
            }
            if let Some(tp) = players
                .values()
                .find(|p| p.username.eq_ignore_ascii_case(target_name))
            {
                tp.send(pkt_entity_status(tp.entity_id, 24)); // OP permission level 0
            }
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text(
                    &format!("De-opped {target_name}"),
                    None,
                    0,
                ));
            }
        }
        "ban" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(&target_name) = args.first() else {
                send_error(conn_id, players, "Usage: /ban <name> [reason ...]");
                return;
            };
            let reason = if args.len() > 1 {
                args[1..].join(" ")
            } else {
                "Banned by an operator.".to_string()
            };
            if let Ok(mut ac) = world.access_control.lock() {
                ac.banned_players
                    .insert(target_name.to_ascii_lowercase(), reason.clone());
            }
            if let Some(tp) = players
                .values()
                .find(|p| p.username.eq_ignore_ascii_case(target_name))
            {
                let kick_json = format!(
                    r#"{{"text":"{}"}}"#,
                    escape_json_str(&format!("You have been banned from this server.\nReason: {reason}"))
                );
                let _ = tp
                    .tx
                    .send(WriterCmd::DisconnectAndClose(pkt_disconnect(&kick_json)));
            }
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text(
                    &format!("Banned player {target_name}"),
                    None,
                    0,
                ));
            }
        }
        "pardon" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(&target_name) = args.first() else {
                send_error(conn_id, players, "Usage: /pardon <name>");
                return;
            };
            let removed = world
                .access_control
                .lock()
                .map(|mut ac| ac.banned_players.remove(&target_name.to_ascii_lowercase()).is_some())
                .unwrap_or(false);
            if removed {
                if let Some(sp) = players.get(&conn_id) {
                    sp.send(pkt_chat_text(
                        &format!("Unbanned player {target_name}"),
                        None,
                        0,
                    ));
                }
            } else {
                send_error(conn_id, players, &format!("Could not unban {target_name}"));
            }
        }
        "whitelist" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(&sub) = args.first() else {
                send_error(conn_id, players, "Usage: /whitelist <on|off|list|add|remove>");
                return;
            };
            match sub.to_ascii_lowercase().as_str() {
                "on" => {
                    if let Ok(mut ac) = world.access_control.lock() {
                        ac.whitelist_enabled = true;
                    }
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text("Turned on the whitelist", None, 0));
                    }
                }
                "off" => {
                    if let Ok(mut ac) = world.access_control.lock() {
                        ac.whitelist_enabled = false;
                    }
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text("Turned off the whitelist", None, 0));
                    }
                }
                "list" => {
                    let mut list: Vec<String> = world
                        .access_control
                        .lock()
                        .map(|ac| ac.whitelist.iter().cloned().collect())
                        .unwrap_or_default();
                    list.sort();
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("There are {} whitelisted players: {}", list.len(), list.join(", ")),
                            None,
                            0,
                        ));
                    }
                }
                "add" => {
                    let Some(&target) = args.get(1) else {
                        send_error(conn_id, players, "Usage: /whitelist add <player>");
                        return;
                    };
                    if let Ok(mut ac) = world.access_control.lock() {
                        ac.whitelist.insert(target.to_ascii_lowercase());
                    }
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("Added {target} to the whitelist"),
                            None,
                            0,
                        ));
                    }
                }
                "remove" => {
                    let Some(&target) = args.get(1) else {
                        send_error(conn_id, players, "Usage: /whitelist remove <player>");
                        return;
                    };
                    if let Ok(mut ac) = world.access_control.lock() {
                        ac.whitelist.remove(&target.to_ascii_lowercase());
                    }
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("Removed {target} from the whitelist"),
                            None,
                            0,
                        ));
                    }
                }
                _ => send_error(conn_id, players, "Usage: /whitelist <on|off|list|add|remove>"),
            }
        }
        "kick" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(&target_name) = args.first() else {
                send_error(conn_id, players, "Usage: /kick <player> [reason ...]");
                return;
            };
            let reason = if args.len() > 1 {
                args[1..].join(" ")
            } else {
                "Kicked by an operator.".to_string()
            };
            if let Some(tp) = players
                .values()
                .find(|p| p.username.eq_ignore_ascii_case(target_name))
            {
                let kick_json = format!(r#"{{"text":"{}"}}"#, escape_json_str(&reason));
                let _ = tp
                    .tx
                    .send(WriterCmd::DisconnectAndClose(pkt_disconnect(&kick_json)));
                if let Some(sp) = players.get(&conn_id) {
                    sp.send(pkt_chat_text(
                        &format!("Kicked {target_name} from the game: '{reason}'"),
                        None,
                        0,
                    ));
                }
            } else {
                send_error(conn_id, players, &format!("Player '{target_name}' cannot be found"));
            }
        }
        "say" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.is_empty() {
                send_error(conn_id, players, "Usage: /say <message ...>");
                return;
            }
            let text = format!("[{sender_name}] {}", args.join(" "));
            broadcast_all(players, &pkt_chat_text(&text, None, 0));
        }
        "me" => {
            if args.is_empty() {
                send_error(conn_id, players, "Usage: /me <action ...>");
                return;
            }
            let text = format!("* {sender_name} {}", args.join(" "));
            broadcast_all(players, &pkt_chat_text(&text, None, 0));
        }
        "tell" | "msg" | "w" => {
            if args.len() < 2 {
                send_error(conn_id, players, "Usage: /tell <player> <private message ...>");
                return;
            }
            let targets = match resolve_target_players(args[0], exec_origin, exec_dim, sender_entity, world, players) {
                Ok(t) => t,
                Err(e) => {
                    send_error(conn_id, players, &e);
                    return;
                }
            };
            let msg_body = args[1..].join(" ");
            // Exact vanilla `CommandMessage.java:45-46`: reject private message to self!
            if targets.len() == 1 && targets[0] == conn_id {
                send_error(
                    conn_id,
                    players,
                    "You can't send a private message to yourself!",
                );
                return;
            }
            for tcid in targets {
                if tcid == conn_id {
                    continue;
                }
                if let Some(tp) = players.get(&tcid) {
                    let tname = tp.username.clone();
                    tp.send(pkt_chat_text(
                        &format!("{sender_name} whispers to you: {msg_body}"),
                        Some("gray"),
                        0,
                    ));
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("You whisper to {tname}: {msg_body}"),
                            Some("gray"),
                            0,
                        ));
                    }
                }
            }
        }
        "gamemode" | "gm" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(raw_mode) = args.first() else {
                send_error(
                    conn_id,
                    players,
                    "Usage: /gamemode <0|1|2|3|survival|creative|adventure|spectator> [player]",
                );
                return;
            };
            let Some(new_gm) = parse_gamemode(raw_mode) else {
                send_error(conn_id, players, &format!("Invalid game mode: {raw_mode}"));
                return;
            };
            let targets = if let Some(&tok) = args.get(1) {
                match resolve_target_players(tok, exec_origin, exec_dim, sender_entity, world, players) {
                    Ok(t) => t,
                    Err(e) => {
                        send_error(conn_id, players, &e);
                        return;
                    }
                }
            } else {
                vec![conn_id]
            };
            for tcid in targets {
                // Exact vanilla `EntityPlayerMP.setGameType` (`EntityPlayerMP.java:817-828`):
                // - Switching TO Spectator dismounts any ridden mount (`mountEntity(null)`).
                // - Switching FROM Spectator detaches any spectated camera (`S43(self_eid)`).
                // - Syncs `S2B(3)`, `S39`, `DW 0` (Spectator invisibility), and `S38 UPDATE_GAME_MODE`!
                if new_gm == 3
                    && let Some(vid) = players.get(&tcid).and_then(|p| p.riding_entity_id)
                {
                    dismount_player_from_entity(tcid, vid, world, players);
                }
                let mut uuid_opt = None;
                if let Some(p) = players.get_mut(&tcid) {
                    p.gamemode = new_gm;
                    if new_gm == 3 {
                        p.is_flying = true;
                    } else {
                        if new_gm != 1 {
                            p.is_flying = false;
                        }
                        let had_spec_cam = world
                            .player_extra
                            .get_mut(&tcid)
                            .and_then(|ex| ex.spectating_entity_id.take())
                            .is_some();
                        if had_spec_cam {
                            p.send(pkt_camera(p.entity_id));
                        }
                    }
                    p.send(pkt_change_game_state(3, f32::from(new_gm)));
                    p.send(pkt_player_abilities(p.gamemode, p.is_flying));
                    p.send(pkt_chat_text(
                        &format!(
                            "Your game mode has been updated to {}",
                            gamemode_name(new_gm)
                        ),
                        None,
                        0,
                    ));
                    uuid_opt = Some(p.uuid_bytes);
                }
                sync_player_flags_now(tcid, world, players);
                if let Some(uuid) = uuid_opt {
                    broadcast_all(players, &pkt_player_list_gamemode(&uuid, new_gm));
                }
            }
        }
        "defaultgamemode" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(raw_mode) = args.first() else {
                send_error(conn_id, players, "Usage: /defaultgamemode <mode>");
                return;
            };
            let Some(new_gm) = parse_gamemode(raw_mode) else {
                send_error(conn_id, players, &format!("Invalid game mode: {raw_mode}"));
                return;
            };
            world.default_gamemode = new_gm;
            world.config.gamemode = new_gm;
            if let Some(p) = players.get(&conn_id) {
                p.send(pkt_chat_text(
                    &format!("The world's default game mode is now {}", gamemode_name(new_gm)),
                    None,
                    0,
                ));
            }
        }
        "give" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.is_empty() {
                send_error(
                    conn_id,
                    players,
                    "Usage: /give [player] <item> [count] [damage]",
                );
                return;
            }
            // Support both `/give <id> [count] [damage]` and `/give <target> <item> [count] [damage]`.
            let (targets, give_args) = if args.len() >= 2
                && (args[0].starts_with('@')
                    || (parse_item_id(args[0]).is_none() && parse_item_id(args[1]).is_some()))
            {
                let t = match resolve_target_players(args[0], exec_origin, exec_dim, sender_entity, world, players) {
                    Ok(t) => t,
                    Err(e) => {
                        send_error(conn_id, players, &e);
                        return;
                    }
                };
                (t, &args[1..])
            } else {
                (vec![conn_id], args)
            };
            let Some(item_id) = parse_item_id(give_args[0]) else {
                send_error(
                    conn_id,
                    players,
                    &format!("Unknown item ID: {}", give_args[0]),
                );
                return;
            };
            let count = give_args
                .get(1)
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(1)
                .clamp(1, 64);
            let damage = give_args
                .get(2)
                .and_then(|s| s.parse::<i16>().ok())
                .unwrap_or(0);
            let parsed_nbt = if give_args.len() >= 4 {
                let raw_snbt = give_args[3..].join(" ");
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

            for tcid in targets {
                let mut overflow_drop: Option<(i32, f64, f64, f64, ItemStack)> = None;
                let mut pop_sound: Option<(i32, f64, f64, f64)> = None;
                let mut tname = String::new();
                if let Some(p) = players.get_mut(&tcid) {
                    tname = p.username.clone();
                    let mut stack = ItemStack::new(item_id, count, damage);
                    if let Some(ref tag) = parsed_nbt {
                        stack.nbt = Some(tag.clone());
                    }
                    let changed = try_insert_into_player_inventory(p, &mut stack);
                    for si in changed {
                        let st = p.inventory[si].clone();
                        p.send(pkt_set_slot(0, si as i16, st.as_ref()));
                    }
                    if stack.count < count {
                        pop_sound = Some((p.dimension, p.x, p.y, p.z));
                    }
                    if stack.count > 0 {
                        overflow_drop = Some((p.dimension, p.x, p.y + 0.5, p.z, stack));
                    }
                }
                if let Some((pdim, px, py, pz)) = pop_sound {
                    let pitch = (((world.rng.next_double() - world.rng.next_double()) * 0.7 + 1.0)
                        * 2.0) as f32;
                    broadcast_sound_near(players, pdim, "random.pop", px, py, pz, 0.2, pitch);
                }
                if let Some((pdim, px, py, pz, rem_stack)) = overflow_drop {
                    spawn_dropped_item_at_in_dim(
                        pdim,
                        px,
                        py,
                        pz,
                        rem_stack,
                        0,
                        world,
                        players,
                        next_entity_id,
                    );
                }
                if !tname.is_empty()
                    && let Some(sp) = players.get(&conn_id)
                {
                    sp.send(pkt_chat_text(
                        &format!("Given [{item_id}] * {count} to {tname}"),
                        None,
                        0,
                    ));
                }
            }
        }
        "clear" => {
            if !check_cheats(world, players) {
                return;
            }
            let targets = if let Some(&tok) = args.first() {
                match resolve_target_players(tok, exec_origin, exec_dim, sender_entity, world, players) {
                    Ok(t) => t,
                    Err(e) => {
                        send_error(conn_id, players, &e);
                        return;
                    }
                }
            } else {
                vec![conn_id]
            };
            // Exact vanilla `CommandClearInventory`: an unknown item name MUST error instead of wiping the whole inventory!
            let filter_item = if let Some(&raw_item) = args.get(1) {
                match parse_item_id(raw_item) {
                    Some(id) => Some(id),
                    None => {
                        send_error(
                            conn_id,
                            players,
                            &format!("There is no such item with name {raw_item}"),
                        );
                        return;
                    }
                }
            } else {
                None
            };
            let filter_data = args
                .get(2)
                .and_then(|s| s.parse::<i16>().ok())
                .filter(|&d| d >= 0);
            let max_remove = args
                .get(3)
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(-1);

            for tcid in targets {
                let mut removed_total = 0i32;
                let mut uname = String::new();
                if let Some(p) = players.get_mut(&tcid) {
                    uname = p.username.clone();
                    let matches_stack = |st: &ItemStack| -> bool {
                        filter_item.is_none_or(|fid| st.item_id == fid)
                            && filter_data.is_none_or(|fd| st.damage == fd)
                    };
                    if max_remove == 0 {
                        // Dry-run count (`maxCount == 0`): count matching items without removing!
                        for slot in p.inventory.iter().skip(1) {
                            if let Some(st) = slot.as_ref()
                                && matches_stack(st)
                            {
                                removed_total += i32::from(st.count);
                            }
                        }
                        if let Some(st) = p.cursor.as_ref()
                            && matches_stack(st)
                        {
                            removed_total += i32::from(st.count);
                        }
                    } else {
                        // Skip virtual 2x2 crafting output slot 0!
                        for slot in p.inventory.iter_mut().skip(1) {
                            if max_remove > 0 && removed_total >= max_remove {
                                break;
                            }
                            let matches = slot.as_ref().is_some_and(matches_stack);
                            if matches && let Some(st) = slot.as_mut() {
                                if max_remove < 0 {
                                    removed_total += i32::from(st.count);
                                    *slot = None;
                                } else {
                                    let rem = (max_remove - removed_total).min(i32::from(st.count));
                                    removed_total += rem;
                                    if rem as u8 >= st.count {
                                        *slot = None;
                                    } else {
                                        st.count -= rem as u8;
                                    }
                                }
                            }
                        }
                        // Also clear matching cursor stack!
                        if (max_remove < 0 || removed_total < max_remove)
                            && p.cursor.as_ref().is_some_and(matches_stack)
                            && let Some(st) = p.cursor.as_mut()
                        {
                            if max_remove < 0 {
                                removed_total += i32::from(st.count);
                                p.cursor = None;
                            } else {
                                let rem = (max_remove - removed_total).min(i32::from(st.count));
                                removed_total += rem;
                                if rem as u8 >= st.count {
                                    p.cursor = None;
                                } else {
                                    st.count -= rem as u8;
                                }
                            }
                            p.send(pkt_set_slot(-1, -1, p.cursor.as_ref()));
                        }
                        p.send(pkt_window_items(0, &p.inventory));
                    }
                }
                if let Some(sp) = players.get(&conn_id) {
                    sp.send(pkt_chat_text(
                        &format!("Cleared the inventory of {uname}, removing {removed_total} items"),
                        None,
                        0,
                    ));
                }
            }
        }
        "effect" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 2 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /effect <player> <effect|clear> [seconds] [amplifier] [hideParticles]",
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
            if args[1].eq_ignore_ascii_case("clear") {
                for ent in targets {
                    match ent {
                        ResolvedEntity::Player(tcid) => {
                            let mut to_remove = Vec::new();
                            let mut tdim = 0i32;
                            let mut peid_for_abs = None;
                            let mut peid_for_hb = None;
                            let mut speed_sync_pkt: Option<WirePacket> = None;
                            if let Some(p) = players.get_mut(&tcid) {
                                tdim = p.dimension;
                                for &eid in p.effects.keys() {
                                    to_remove.push((p.entity_id, eid as i8));
                                }
                                if p.effects.contains_key(&22) {
                                    peid_for_abs = Some(p.entity_id);
                                }
                                if p.effects.contains_key(&21) {
                                    peid_for_hb = Some(p.entity_id);
                                }
                                let had_move_eff =
                                    p.effects.contains_key(&1) || p.effects.contains_key(&2);
                                p.effects.clear();
                                if had_move_eff {
                                    speed_sync_pkt = Some(pkt_player_movement_speed(p));
                                }
                                if peid_for_hb.is_some() && p.health > 20.0 {
                                    p.health = 20.0;
                                    p.send(pkt_update_health(p.health, p.food, p.saturation));
                                }
                            }
                            for (peid, eff) in to_remove {
                                broadcast_dim(players, tdim, &pkt_remove_entity_effect(peid, eff));
                            }
                            if let Some(peid) = peid_for_abs {
                                world.player_extra.entry(tcid).or_default().absorption_amount = 0.0;
                                broadcast_dim(players, tdim, &pkt_entity_metadata_absorption(peid, 0.0));
                            }
                            if let Some(peid) = peid_for_hb {
                                broadcast_dim(players, tdim, &pkt_entity_max_health(peid, 20.0));
                            }
                            if let Some(spkt) = speed_sync_pkt {
                                broadcast_dim(players, tdim, &spkt);
                            }
                            sync_player_flags_now(tcid, world, players);
                        }
                        ResolvedEntity::Mob(meid) => {
                            if let Some(mdim) = world
                                .mobs
                                .iter()
                                .find(|m| m.entity_id == meid)
                                .map(|m| m.dimension)
                                && let Some(ex) = world.mob_extra.get_mut(&meid)
                            {
                                let had_invis = ex.effects.contains_key(&14);
                                let had_hb = ex.effects.contains_key(&21);
                                let had_abs = ex.effects.contains_key(&22);
                                let effs: Vec<i8> = ex.effects.keys().map(|&k| k as i8).collect();
                                ex.effects.clear();
                                if had_abs {
                                    ex.absorption_amount = 0.0;
                                }
                                for eff in effs {
                                    broadcast_dim(players, mdim, &pkt_remove_entity_effect(meid, eff));
                                }
                                if had_hb
                                    && let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == meid)
                                {
                                    let max_hp = effective_mob_max_hp(m, world.mob_extra.get(&meid));
                                    if m.hp > max_hp {
                                        m.hp = max_hp;
                                        broadcast_dim(players, mdim, &pkt_entity_metadata_health(meid, m.hp));
                                    }
                                }
                                if had_invis {
                                    sync_mob_entity_flags(meid, world, players);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(sp) = players.get(&conn_id) {
                    sp.send(pkt_chat_text("Took all effects from target(s)", None, 0));
                }
                return;
            }
            let Some(effect_id) = parse_effect_id(args[1]) else {
                send_error(conn_id, players, &format!("Unknown effect: {}", args[1]));
                return;
            };
            // Vanilla `CommandEffect.java:53-67`: instant potions (`6`, `7`, `23`) use `seconds` directly
            // in ticks (default `1` if omitted), NEVER multiplied by `20`, and do NOT double-apply Saturation!
            let is_instant = matches!(effect_id, 6 | 7 | 23);
            let seconds = args
                .get(2)
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(if is_instant { 1 } else { 30 })
                .clamp(0, 1_000_000);
            let duration_ticks = if is_instant {
                seconds
            } else {
                seconds.saturating_mul(20)
            };
            let amplifier = args
                .get(3)
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0);
            let hide_particles = args
                .get(4)
                .is_some_and(|s| s.eq_ignore_ascii_case("true"));

            for ent in targets {
                match ent {
                    ResolvedEntity::Player(tcid) => {
                        let mut peid_dim: Option<(
                            i32,
                            i32,
                            f32,
                            Option<WirePacket>,
                            Option<ActivePotionEffect>,
                        )> = None;
                        if let Some(p) = players.get_mut(&tcid) {
                            if seconds == 0 {
                                let had_move_eff = matches!(effect_id, 1 | 2)
                                    && p.effects.contains_key(&effect_id);
                                p.effects.remove(&effect_id);
                                let new_max = player_max_health(p);
                                if effect_id == 21 && p.health > new_max {
                                    p.health = new_max;
                                    p.send(pkt_update_health(p.health, p.food, p.saturation));
                                }
                                let spkt = had_move_eff.then(|| pkt_player_movement_speed(p));
                                peid_dim = Some((p.entity_id, p.dimension, new_max, spkt, None));
                            } else {
                                // Vanilla `CommandEffect.java:78-81` calls `addPotionEffect`, merging via `PotionEffect.combine`!
                                let res = combine_potion_effect_ex(
                                    &mut p.effects,
                                    effect_id,
                                    amplifier,
                                    duration_ticks,
                                    false,
                                    !hide_particles,
                                );
                                let spkt = matches!(effect_id, 1 | 2)
                                    .then(|| pkt_player_movement_speed(p));
                                peid_dim = Some((
                                    p.entity_id,
                                    p.dimension,
                                    player_max_health(p),
                                    spkt,
                                    Some(res),
                                ));
                            }
                        }
                        if let Some((peid, pdim, new_max, spkt, eff_res)) = peid_dim {
                            if seconds == 0 {
                                broadcast_dim(players, pdim, &pkt_remove_entity_effect(peid, effect_id as i8));
                                if effect_id == 22 {
                                    world.player_extra.entry(tcid).or_default().absorption_amount = 0.0;
                                    broadcast_dim(players, pdim, &pkt_entity_metadata_absorption(peid, 0.0));
                                } else if effect_id == 21 {
                                    broadcast_dim(players, pdim, &pkt_entity_max_health(peid, f64::from(new_max)));
                                } else if effect_id == 14 {
                                    sync_player_flags_now(tcid, world, players);
                                }
                                if let Some(pkt) = spkt {
                                    broadcast_dim(players, pdim, &pkt);
                                }
                            } else if let Some(res) = eff_res {
                                broadcast_dim(
                                    players,
                                    pdim,
                                    &pkt_entity_effect(
                                        peid,
                                        effect_id as i8,
                                        res.amplifier as i8,
                                        res.duration,
                                        !res.show_particles,
                                    ),
                                );
                                if effect_id == 22 {
                                    let abs = 4.0 * f32::from(res.amplifier.saturating_add(1));
                                    let extra = world.player_extra.entry(tcid).or_default();
                                    if abs > extra.absorption_amount {
                                        extra.absorption_amount = abs;
                                    }
                                    let sync_abs = extra.absorption_amount;
                                    broadcast_dim(players, pdim, &pkt_entity_metadata_absorption(peid, sync_abs));
                                } else if effect_id == 21 {
                                    broadcast_dim(players, pdim, &pkt_entity_max_health(peid, f64::from(new_max)));
                                } else if effect_id == 14 {
                                    sync_player_flags_now(tcid, world, players);
                                }
                                if let Some(pkt) = spkt {
                                    broadcast_dim(players, pdim, &pkt);
                                }
                            }
                        }
                    }
                    ResolvedEntity::Mob(meid) => {
                        let Some((mdim, mtype)) = world
                            .mobs
                            .iter()
                            .find(|m| m.entity_id == meid)
                            .map(|m| (m.dimension, m.mob_type))
                        else {
                            continue;
                        };
                        // Vanilla `EntityDragon` (63) & `EntityWither` (64): immune to all status effects (`EntityWither.java:536`)!
                        if mtype == 63 || (seconds > 0 && mtype == 64) {
                            continue;
                        }
                        if seconds == 0 {
                            if let Some(ex) = world.mob_extra.get_mut(&meid) {
                                ex.effects.remove(&effect_id);
                                if effect_id == 22 {
                                    ex.absorption_amount = 0.0;
                                }
                            }
                            broadcast_dim(players, mdim, &pkt_remove_entity_effect(meid, effect_id as i8));
                            if effect_id == 21
                                && let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == meid)
                            {
                                let max_hp = effective_mob_max_hp(m, world.mob_extra.get(&meid));
                                if m.hp > max_hp {
                                    m.hp = max_hp;
                                    broadcast_dim(players, mdim, &pkt_entity_metadata_health(meid, m.hp));
                                }
                            } else if effect_id == 14 {
                                sync_mob_entity_flags(meid, world, players);
                            }
                        } else {
                            let is_undead = matches!(mtype, 51 | 54 | 57 | 64);
                            // Vanilla `EntitySpider.isPotionApplicable`: Spiders & Cave Spiders immune to Poison (19).
                            if effect_id == 19 && matches!(mtype, 52 | 59) {
                                continue;
                            }
                            // Vanilla `EntityLivingBase.isPotionApplicable`: Undead immune to Regeneration (10) & Poison (19).
                            if is_undead && matches!(effect_id, 10 | 19) {
                                continue;
                            }
                            let ex = world.mob_extra.entry(meid).or_default();
                            // Vanilla `CommandEffect.java:78-81` calls `addPotionEffect`, merging via `PotionEffect.combine`!
                            let res = combine_potion_effect_ex(
                                &mut ex.effects,
                                effect_id,
                                amplifier,
                                duration_ticks,
                                false,
                                !hide_particles,
                            );
                            if effect_id == 22 {
                                let abs = 4.0 * f32::from(res.amplifier.saturating_add(1));
                                ex.absorption_amount = ex.absorption_amount.max(abs);
                            }
                            broadcast_dim(
                                players,
                                mdim,
                                &pkt_entity_effect(
                                    meid,
                                    effect_id as i8,
                                    res.amplifier as i8,
                                    res.duration,
                                    !res.show_particles,
                                ),
                            );
                            if effect_id == 14 {
                                sync_mob_entity_flags(meid, world, players);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text(
                    &format!("Given effect {effect_id} (level {amplifier}) for {seconds} seconds"),
                    None,
                    0,
                ));
            }
        }
        "enchant" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 2 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /enchant <player> <enchantment> [level]",
                );
                return;
            }
            let targets = match resolve_target_players(args[0], exec_origin, exec_dim, sender_entity, world, players) {
                Ok(t) => t,
                Err(e) => {
                    send_error(conn_id, players, &e);
                    return;
                }
            };
            let Some(ench_id) = parse_enchantment_id(args[1]) else {
                send_error(
                    conn_id,
                    players,
                    &format!("Unknown enchantment: {}", args[1]),
                );
                return;
            };
            let Some(ench_enum) = EnchantmentId::from_id(ench_id) else {
                send_error(
                    conn_id,
                    players,
                    &format!("Unknown enchantment ID: {ench_id}"),
                );
                return;
            };
            let level = match args.get(2) {
                None => 1i16,
                Some(s) => match s.parse::<i16>() {
                    Ok(v) if v >= 1 && v <= ench_enum.max_level() => v,
                    Ok(v) => {
                        send_error(
                            conn_id,
                            players,
                            &format!(
                                "Level {v} is out of range (1..={}) for {}",
                                ench_enum.max_level(),
                                ench_enum.display_name()
                            ),
                        );
                        return;
                    }
                    Err(_) => {
                        send_error(conn_id, players, &format!("Invalid enchantment level: {s}"));
                        return;
                    }
                },
            };

            let mut enchanted = 0usize;
            let mut last_err: Option<String> = None;
            for tcid in targets {
                if let Some(p) = players.get_mut(&tcid) {
                    let slot_idx = 36 + (p.held_slot as usize).min(8);
                    if let Some(stack) = p.inventory[slot_idx].as_mut() {
                        if !enchantment_can_apply(ench_enum, stack.item_id) {
                            last_err = Some(format!(
                                "{} cannot be applied to that item",
                                ench_enum.display_name()
                            ));
                            continue;
                        }
                        let existing = extract_enchantments(stack);
                        // Vanilla `CommandEnchant.java:65-77`: reject both incompatible AND duplicate enchantments.
                        if existing
                            .iter()
                            .any(|e| !enchantments_compatible(ench_enum, e.id))
                        {
                            last_err = Some(format!(
                                "{} cannot be combined with existing enchantments on that item",
                                ench_enum.display_name()
                            ));
                            continue;
                        }
                        let nbt = stack.nbt.get_or_insert_with(NbtCompound::new);
                        let mut ench_list = nbt
                            .get_list("ench")
                            .map(|l| l.to_vec())
                            .unwrap_or_default();
                        let mut entry = NbtCompound::new();
                        entry.set_short("id", ench_id);
                        entry.set_short("lvl", level);
                        ench_list.push(NbtTag::Compound(entry));
                        nbt.set_list("ench", ench_list);
                        let clone = stack.clone();
                        p.send(pkt_set_slot(0, slot_idx as i16, Some(&clone)));
                        enchanted += 1;
                    } else {
                        last_err = Some("Target is not holding any item".to_string());
                    }
                }
            }
            if enchanted > 0 {
                if let Some(sp) = players.get(&conn_id) {
                    sp.send(pkt_chat_text("Enchanting succeeded", None, 0));
                }
            } else {
                send_error(
                    conn_id,
                    players,
                    last_err.as_deref().unwrap_or("Target is not holding any item"),
                );
            }
        }
        "xp" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(&raw_amt) = args.first() else {
                send_error(conn_id, players, "Usage: /xp <amount>[L] [player]");
                return;
            };
            let (is_levels, num_str) = if let Some(s) = raw_amt.strip_suffix(['L', 'l']) {
                (true, s)
            } else {
                (false, raw_amt)
            };
            let Ok(amt) = num_str.parse::<i32>() else {
                send_error(conn_id, players, &format!("Invalid XP amount: {raw_amt}"));
                return;
            };
            if !is_levels && amt < 0 {
                send_error(
                    conn_id,
                    players,
                    "Cannot give player negative experience points",
                );
                return;
            }
            let targets = if let Some(&tok) = args.get(1) {
                match resolve_target_players(tok, exec_origin, exec_dim, sender_entity, world, players) {
                    Ok(t) => t,
                    Err(e) => {
                        send_error(conn_id, players, &e);
                        return;
                    }
                }
            } else {
                vec![conn_id]
            };
            for tcid in targets {
                let mut levelup_snd = None;
                let mut given_uname = None;
                if let Some(p) = players.get_mut(&tcid) {
                    if is_levels {
                        levelup_snd = add_player_xp_levels(p, amt);
                    } else if amt > 0 {
                        levelup_snd = add_player_xp_points(p, amt);
                    }
                    given_uname = Some(p.username.clone());
                }
                if let Some((ldim, lx, ly, lz, lvol)) = levelup_snd {
                    broadcast_sound_near(players, ldim, "random.levelup", lx, ly, lz, lvol, 1.0);
                }
                if let Some(uname) = given_uname
                    && let Some(sp) = players.get(&conn_id)
                {
                    let unit = if is_levels { "levels" } else { "experience" };
                    sp.send(pkt_chat_text(
                        &format!("Given {amt} {unit} to {uname}"),
                        None,
                        0,
                    ));
                }
            }
        }
        "spawnpoint" => {
            if !check_cheats(world, players) {
                return;
            }
            let targets = if let Some(&tok) = args.first() {
                match resolve_target_players(tok, exec_origin, exec_dim, sender_entity, world, players) {
                    Ok(t) => t,
                    Err(e) => {
                        send_error(conn_id, players, &e);
                        return;
                    }
                }
            } else {
                vec![conn_id]
            };
            let custom_pos = if args.len() >= 4 {
                match (
                    parse_coord(args[1], sender_x),
                    parse_coord(args[2], sender_y),
                    parse_coord(args[3], sender_z),
                ) {
                    (Some(x), Some(y), Some(z)) => Some(BlockPos::new(
                        x.floor() as i32,
                        (y.floor() as i32).clamp(1, 255),
                        z.floor() as i32,
                    )),
                    _ => {
                        send_error(conn_id, players, "Invalid coordinates for /spawnpoint");
                        return;
                    }
                }
            } else {
                None
            };

            for tcid in targets {
                if let Some(p) = players.get_mut(&tcid) {
                    let sp_pos = custom_pos.unwrap_or_else(|| {
                        BlockPos::new(
                            p.x.floor() as i32,
                            (p.y.floor() as i32).clamp(1, 255),
                            p.z.floor() as i32,
                        )
                    });
                    p.spawn_point = Some(sp_pos);
                    p.spawn_forced = true;
                    let uname = p.username.clone();
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!(
                                "Set {uname}'s spawn point to ({}, {}, {})",
                                sp_pos.x, sp_pos.y, sp_pos.z
                            ),
                            None,
                            0,
                        ));
                    }
                }
            }
        }
        "title" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 2 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /title <player> <title|subtitle|times|clear|reset> ...",
                );
                return;
            }
            let targets = match resolve_target_players(args[0], exec_origin, exec_dim, sender_entity, world, players) {
                Ok(t) => t,
                Err(e) => {
                    send_error(conn_id, players, &e);
                    return;
                }
            };
            let sub_mode = args[1].to_ascii_lowercase();
            match sub_mode.as_str() {
                "title" | "subtitle" if args.len() >= 3 => {
                    let raw = args[2..].join(" ");
                    let action_id = if sub_mode == "title" { 0i32 } else { 1i32 };
                    let mut per_target: Vec<(u64, String)> = Vec::with_capacity(targets.len());
                    for &tcid in &targets {
                        let recip_name = players.get(&tcid).map(|p| p.username.clone());
                        match process_chat_component_json(
                            &raw,
                            exec_origin,
                            exec_dim,
                            sender_entity,
                            recip_name.as_deref(),
                            world,
                            players,
                        ) {
                            Ok(resolved_json) => per_target.push((tcid, resolved_json)),
                            Err(e) => {
                                send_error(conn_id, players, &e);
                                return;
                            }
                        }
                    }
                    for (tcid, resolved_json) in per_target {
                        if let Some(p) = players.get(&tcid) {
                            p.send(pkt_title_text(action_id, &resolved_json));
                        }
                    }
                }
                "times" if args.len() >= 5 => {
                    let (Ok(fi), Ok(st), Ok(fo)) = (
                        args[2].parse::<i32>(),
                        args[3].parse::<i32>(),
                        args[4].parse::<i32>(),
                    ) else {
                        send_error(conn_id, players, "Invalid times for /title");
                        return;
                    };
                    let pkt = pkt_title_times(fi, st, fo);
                    for tcid in targets {
                        if let Some(p) = players.get(&tcid) {
                            p.send(pkt.clone());
                        }
                    }
                }
                "clear" => {
                    let pkt = pkt_title_action(3);
                    for tcid in targets {
                        if let Some(p) = players.get(&tcid) {
                            p.send(pkt.clone());
                        }
                    }
                }
                "reset" => {
                    let pkt = pkt_title_action(4);
                    for tcid in targets {
                        if let Some(p) = players.get(&tcid) {
                            p.send(pkt.clone());
                        }
                    }
                }
                _ => {
                    send_error(
                        conn_id,
                        players,
                        "Usage: /title <player> <title|subtitle|times|clear|reset> ...",
                    );
                    return;
                }
            }
            if let Some(sp) = players.get(&conn_id) {
                sp.send(pkt_chat_text("Title command successfully executed", None, 0));
            }
        }
        "tellraw" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 2 {
                send_error(conn_id, players, "Usage: /tellraw <player> <raw json message>");
                return;
            }
            let targets = match resolve_target_players(args[0], exec_origin, exec_dim, sender_entity, world, players) {
                Ok(t) => t,
                Err(e) => {
                    send_error(conn_id, players, &e);
                    return;
                }
            };
            let json = args[1..].join(" ");
            let mut per_target: Vec<(u64, String)> = Vec::with_capacity(targets.len());
            for &tcid in &targets {
                let recip_name = players.get(&tcid).map(|p| p.username.clone());
                match process_chat_component_json(
                    &json,
                    exec_origin,
                    exec_dim,
                    sender_entity,
                    recip_name.as_deref(),
                    world,
                    players,
                ) {
                    Ok(resolved_json) => per_target.push((tcid, resolved_json)),
                    Err(e) => {
                        send_error(conn_id, players, &e);
                        return;
                    }
                }
            }
            for (tcid, resolved_json) in per_target {
                if let Some(tp) = players.get(&tcid) {
                    tp.send(pkt_chat(&resolved_json, 0));
                }
            }
        }
        "replaceitem" => {
            if !check_cheats(world, players) {
                return;
            }
            let Some(&kind) = args.first() else {
                send_error(conn_id, players, "Usage: /replaceitem <block|entity> ...");
                return;
            };
            let parse_replaceitem_stack =
                |item_tok: &str, amount_tok: Option<&str>, data_tok: Option<&str>, nbt_slice: &[&str]| -> Result<Option<ItemStack>, String> {
                    let clean_item = item_tok
                        .strip_prefix("minecraft:")
                        .unwrap_or(item_tok)
                        .to_ascii_lowercase();
                    if clean_item == "air" || clean_item == "0" {
                        return Ok(None);
                    }
                    let Some(item_id) = parse_item_id(item_tok) else {
                        return Err(format!("Unknown item: {item_tok}"));
                    };
                    let amount = if let Some(s) = amount_tok {
                        let v = s
                            .parse::<i32>()
                            .map_err(|_| format!("Invalid item amount: {s}"))?;
                        if !(1..=64).contains(&v) {
                            return Err("Item amount must be between 1 and 64".to_string());
                        }
                        v as u8
                    } else {
                        1
                    };
                    let data = if let Some(s) = data_tok {
                        s.parse::<i16>()
                            .map_err(|_| format!("Invalid item data: {s}"))?
                    } else {
                        0
                    };
                    let mut stack = ItemStack::new(item_id, amount, data);
                    if !nbt_slice.is_empty() {
                        let raw_snbt = nbt_slice.join(" ");
                        let tag = parse_snbt_compound(&raw_snbt)
                            .map_err(|e| format!("Data tag parsing failed: {e}"))?;
                        stack.nbt = Some(tag);
                    }
                    Ok(Some(stack))
                };
            match kind.to_ascii_lowercase().as_str() {
                "block" if args.len() >= 6 => {
                    let (Some(bx), Some(by), Some(bz)) = (
                        parse_coord(args[1], sender_x),
                        parse_coord(args[2], sender_y),
                        parse_coord(args[3], sender_z),
                    ) else {
                        send_error(conn_id, players, "Invalid coordinates for /replaceitem block");
                        return;
                    };
                    let slot_idx = args[4]
                        .to_ascii_lowercase()
                        .strip_prefix("slot.container.")
                        .unwrap_or(args[4])
                        .parse::<usize>();
                    let Ok(slot_idx) = slot_idx else {
                        send_error(conn_id, players, &format!("Invalid container slot: {}", args[4]));
                        return;
                    };
                    let stack_opt = match parse_replaceitem_stack(
                        args[5],
                        args.get(6).copied(),
                        args.get(7).copied(),
                        args.get(8..).unwrap_or(&[]),
                    ) {
                        Ok(s) => s,
                        Err(e) => {
                            send_error(conn_id, players, &e);
                            return;
                        }
                    };
                    let bpos = BlockPos::new(bx.floor() as i32, by.floor() as i32, bz.floor() as i32);
                    let block_id = world.get_block_in_dim(exec_dim, bpos) >> 4;
                    // Exact vanilla `CommandReplaceItem.java:104-110`: reject non-container blocks!
                    let max_slots: usize = match block_id {
                        54 | 146 => 27,
                        61 | 62 => 3,
                        117 => 4,
                        154 => 5,
                        23 | 158 => 9,
                        _ => {
                            send_error(
                                conn_id,
                                players,
                                &format!("Block at {}, {}, {} is not a container", bpos.x, bpos.y, bpos.z),
                            );
                            return;
                        }
                    };
                    if slot_idx >= max_slots {
                        send_error(
                            conn_id,
                            players,
                            &format!("Slot {slot_idx} is out of range for container (0..{max_slots})"),
                        );
                        return;
                    }
                    let inventory = world.get_or_init_tile_inventory_in_dim(exec_dim, bpos, max_slots);
                    let item_count = stack_opt.as_ref().map(|s| i32::from(s.count)).unwrap_or(0);
                    let item_id = stack_opt.as_ref().map(|s| s.item_id).unwrap_or(0);
                    inventory[slot_idx] = stack_opt;
                    propagate_redstone_in_dim(exec_dim, bpos, world, players, next_entity_id);
                    world.last_command_affected_items = item_count;
                    world.last_command_success_count = 1;
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("Replaced slot {slot_idx} with {item_count} * item {item_id}"),
                            None,
                            0,
                        ));
                    }
                }
                "entity" if args.len() >= 4 => {
                    // Exact vanilla `CommandReplaceItem.java:114-141`: supports players, ArmorStands, and Mobs!
                    let targets = match resolve_target_entities(
                        args[1],
                        exec_origin,
                        exec_dim,
                        sender_entity,
                        world,
                        players,
                    ) {
                        Ok(t) => t,
                        Err(e) => {
                            send_error(conn_id, players, &e);
                            return;
                        }
                    };
                    let slot_str = args[2];
                    let slot_lower = slot_str.to_ascii_lowercase();
                    let stack_opt = match parse_replaceitem_stack(
                        args[3],
                        args.get(4).copied(),
                        args.get(5).copied(),
                        args.get(6..).unwrap_or(&[]),
                    ) {
                        Ok(s) => s,
                        Err(e) => {
                            send_error(conn_id, players, &e);
                            return;
                        }
                    };
                    let item_count = stack_opt.as_ref().map(|s| i32::from(s.count)).unwrap_or(0);
                    let item_id = stack_opt.as_ref().map(|s| s.item_id).unwrap_or(0);
                    let mut replaced = 0usize;
                    for ent in targets {
                        match ent {
                            ResolvedEntity::Player(tcid) => {
                                if let Some(rest) = slot_lower.strip_prefix("slot.enderchest.") {
                                    let Ok(ec_idx) = rest.parse::<usize>() else {
                                        send_error(conn_id, players, &format!("Invalid entity slot: {slot_str}"));
                                        return;
                                    };
                                    if ec_idx >= 27 {
                                        send_error(conn_id, players, &format!("Invalid entity slot: {slot_str}"));
                                        return;
                                    }
                                    if let Some(tp) = players.get_mut(&tcid) {
                                        if tp.ender_chest.len() < 27 {
                                            tp.ender_chest.resize(27, None);
                                        }
                                        tp.ender_chest[ec_idx] = stack_opt.clone();
                                        replaced += 1;
                                    }
                                    continue;
                                }
                                let mut sync_equip = false;
                                if let Some(tp) = players.get_mut(&tcid) {
                                    let idx = if slot_lower == "slot.weapon" {
                                        sync_equip = true;
                                        36 + (tp.held_slot as usize).min(8)
                                    } else if let Some(s) = parse_replaceitem_player_slot(slot_str) {
                                        if (5..=8).contains(&s) || s == 36 + (tp.held_slot as usize).min(8) {
                                            sync_equip = true;
                                        }
                                        s
                                    } else {
                                        send_error(
                                            conn_id,
                                            players,
                                            &format!("Invalid entity slot: {slot_str}"),
                                        );
                                        return;
                                    };
                                    if idx < tp.inventory.len() {
                                        tp.inventory[idx] = stack_opt.clone();
                                        tp.send(pkt_set_slot(0, idx as i16, stack_opt.as_ref()));
                                        replaced += 1;
                                    }
                                }
                                if sync_equip {
                                    sync_player_equipment(tcid, world, players);
                                }
                            }
                            ResolvedEntity::ArmorStand(aeid) => {
                                let Some(eq_idx) = parse_replaceitem_equip_slot(slot_str) else {
                                    send_error(conn_id, players, &format!("Invalid entity slot: {slot_str}"));
                                    return;
                                };
                                if let Some(a) = world.armor_stands.iter_mut().find(|a| a.entity_id == aeid) {
                                    a.equipment[eq_idx] = stack_opt.clone();
                                    let adim = a.dimension;
                                    broadcast_dim(
                                        players,
                                        adim,
                                        &pkt_entity_equipment(aeid, eq_idx as i16, stack_opt.as_ref()),
                                    );
                                    replaced += 1;
                                }
                            }
                            ResolvedEntity::Mob(meid) => {
                                let Some(eq_idx) = parse_replaceitem_equip_slot(slot_str) else {
                                    send_error(conn_id, players, &format!("Invalid entity slot: {slot_str}"));
                                    return;
                                };
                                if let Some(mdim) = world
                                    .mobs
                                    .iter()
                                    .find(|m| m.entity_id == meid)
                                    .map(|m| m.dimension)
                                {
                                    let ex = world.mob_extra.entry(meid).or_default();
                                    ex.equipment[eq_idx] = stack_opt.clone();
                                    broadcast_dim(
                                        players,
                                        mdim,
                                        &pkt_entity_equipment(meid, eq_idx as i16, stack_opt.as_ref()),
                                    );
                                    replaced += 1;
                                }
                            }
                            _ => {}
                        }
                    }
                    if replaced == 0 {
                        send_error(
                            conn_id,
                            players,
                            &format!("Could not replace slot {slot_str} on target(s)"),
                        );
                        return;
                    }
                    world.last_command_affected_items = item_count;
                    world.last_command_success_count = replaced as i32;
                    if let Some(sp) = players.get(&conn_id) {
                        sp.send(pkt_chat_text(
                            &format!("Replaced slot {slot_str} with {item_count} * item {item_id}"),
                            None,
                            0,
                        ));
                    }
                }
                _ => send_error(conn_id, players, "Usage: /replaceitem <block|entity> ..."),
            }
        }
        "achievement" => {
            if !check_cheats(world, players) {
                return;
            }
            if args.len() < 2 {
                send_error(
                    conn_id,
                    players,
                    "Usage: /achievement <give|take> <stat_name|*> [player]",
                );
                return;
            }
            let give = match args[0].to_ascii_lowercase().as_str() {
                "give" => true,
                "take" => false,
                _ => {
                    send_error(
                        conn_id,
                        players,
                        "Usage: /achievement <give|take> <stat_name|*> [player]",
                    );
                    return;
                }
            };
            let stat_arg = args[1];
            let targets = if let Some(&tok) = args.get(2) {
                match resolve_target_players(tok, exec_origin, exec_dim, sender_entity, world, players) {
                    Ok(t) => t,
                    Err(e) => {
                        send_error(conn_id, players, &e);
                        return;
                    }
                }
            } else {
                vec![conn_id]
            };
            // Exact vanilla 1.8.9 `AchievementList.java:16-69` (all 34 achievements + parent graph)!
            const VANILLA_ACHIEVEMENTS: [(&str, Option<&str>); 34] = [
                ("achievement.openInventory", None),
                ("achievement.mineWood", Some("achievement.openInventory")),
                ("achievement.buildWorkBench", Some("achievement.mineWood")),
                ("achievement.buildPickaxe", Some("achievement.buildWorkBench")),
                ("achievement.buildFurnace", Some("achievement.buildPickaxe")),
                ("achievement.acquireIron", Some("achievement.buildFurnace")),
                ("achievement.buildHoe", Some("achievement.buildWorkBench")),
                ("achievement.makeBread", Some("achievement.buildHoe")),
                ("achievement.bakeCake", Some("achievement.buildHoe")),
                ("achievement.buildBetterPickaxe", Some("achievement.buildPickaxe")),
                ("achievement.cookFish", Some("achievement.buildFurnace")),
                ("achievement.onARail", Some("achievement.acquireIron")),
                ("achievement.buildSword", Some("achievement.buildWorkBench")),
                ("achievement.killEnemy", Some("achievement.buildSword")),
                ("achievement.killCow", Some("achievement.buildSword")),
                ("achievement.flyPig", Some("achievement.killCow")),
                ("achievement.snipeSkeleton", Some("achievement.killEnemy")),
                ("achievement.diamonds", Some("achievement.acquireIron")),
                ("achievement.diamondsToYou", Some("achievement.diamonds")),
                ("achievement.portal", Some("achievement.diamonds")),
                ("achievement.ghast", Some("achievement.portal")),
                ("achievement.blazeRod", Some("achievement.portal")),
                ("achievement.potion", Some("achievement.blazeRod")),
                ("achievement.theEnd", Some("achievement.blazeRod")),
                ("achievement.theEnd2", Some("achievement.theEnd")),
                ("achievement.enchantments", Some("achievement.diamonds")),
                ("achievement.overkill", Some("achievement.enchantments")),
                ("achievement.bookcase", Some("achievement.enchantments")),
                ("achievement.breedCow", Some("achievement.killCow")),
                ("achievement.spawnWither", Some("achievement.theEnd2")),
                ("achievement.killWither", Some("achievement.spawnWither")),
                ("achievement.fullBeacon", Some("achievement.killWither")),
                ("achievement.exploreAllBiomes", Some("achievement.theEnd")),
                ("achievement.overpowered", Some("achievement.buildBetterPickaxe")),
            ];
            let stat_names: Vec<String> = if stat_arg == "*" {
                VANILLA_ACHIEVEMENTS
                    .iter()
                    .map(|(name, _)| (*name).to_string())
                    .collect()
            } else {
                let canonical = if stat_arg.contains('.') {
                    stat_arg.to_string()
                } else {
                    format!("achievement.{stat_arg}")
                };
                let mut chain = Vec::new();
                if give {
                    // Exact vanilla `CommandAchievement.java:74-86`: also grant prerequisite parent chain!
                    let mut cur = Some(canonical.as_str());
                    while let Some(c) = cur {
                        chain.push(c.to_string());
                        cur = VANILLA_ACHIEVEMENTS
                            .iter()
                            .find(|(n, _)| *n == c)
                            .and_then(|(_, parent)| *parent);
                    }
                    chain.reverse();
                } else {
                    // Exact vanilla `CommandAchievement.java:93-112`: also revoke dependent children!
                    chain.push(canonical.clone());
                    let mut expanded = true;
                    while expanded {
                        expanded = false;
                        for (name, parent) in VANILLA_ACHIEVEMENTS {
                            if let Some(p) = parent
                                && chain.iter().any(|c| c == p)
                                && !chain.iter().any(|c| c == name)
                            {
                                chain.push(name.to_string());
                                expanded = true;
                            }
                        }
                    }
                }
                chain
            };
            let val = if give { 1 } else { 0 };
            for tcid in targets {
                let mut announcements: Vec<(String, String, bool)> = Vec::new();
                let mut target_name = None;
                if let Some(tp) = players.get_mut(&tcid) {
                    let tname = tp.username.clone();
                    for sname in &stat_names {
                        let prev = tp.achievements.get(sname).copied().unwrap_or(0);
                        tp.achievements.insert(sname.clone(), val);
                        if prev == 0 && val > 0 {
                            announcements.push((tname.clone(), sname.clone(), false));
                        } else if prev > 0 && val == 0 {
                            announcements.push((tname.clone(), sname.clone(), true));
                        }
                    }
                    let pairs: Vec<(&str, i32)> =
                        stat_names.iter().map(|s| (s.as_str(), val)).collect();
                    tp.send(pkt_statistics(&pairs));
                    target_name = Some(tname);
                }
                // Exact vanilla `StatisticsFile.unlockAchievement` (`StatisticsFile.java:67-83`):
                // announce unlocked/taken achievements to all connected players!
                for (uname, ach, taken) in announcements {
                    broadcast_all(players, &achievement_announcement_pkt(&uname, &ach, taken));
                }
                if let Some(tname) = target_name
                    && let Some(sp) = players.get(&conn_id)
                {
                    let verb = if give { "Successfully given" } else { "Successfully taken" };
                    sp.send(pkt_chat_text(
                        &format!("{verb} {stat_arg} to {tname}"),
                        None,
                        0,
                    ));
                }
            }
            world.last_command_success_count = 1;
        }
        _ => {}
    }
}
