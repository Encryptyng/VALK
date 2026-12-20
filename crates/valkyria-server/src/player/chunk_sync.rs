use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_nbt::{ItemStack, NbtCompound};

use crate::*;

// ============================================================================
// Chat & Vanilla Commands + Tab Completion
// ============================================================================

pub(crate) fn handle_chat_message(
    conn_id: u64,
    raw_msg: &str,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &SharedServerState,
    lan_ctx: &LanPublishCtx,
) {
    // Vanilla `NetHandlerPlayServer.processChatMessage` (`NetHandlerPlayServer.java:650-664`):
    // 1. Reject chat when `chat_mode == HIDDEN (2)`.
    if let Some(p) = players.get(&conn_id)
        && p.chat_mode == 2
    {
        p.send(pkt_chat(
            r#"{"translate":"chat.cannotSend","color":"red"}"#,
            1,
        ));
        return;
    }

    // 2. Exact vanilla `NetHandlerPlayServer.processChatMessage` (`NetHandlerPlayServer.java:657-664`):
    // normalize runs of whitespace (`StringUtils.normalizeSpace`) then validate `ChatAllowedCharacters`.
    let normalized: String = raw_msg.split_whitespace().collect::<Vec<_>>().join(" ");
    if !normalized.chars().all(is_chat_allowed_char) {
        if let Some(p) = players.get(&conn_id) {
            let _ = p.tx.send(WriterCmd::DisconnectAndClose(pkt_disconnect(
                r#"{"text":"Illegal characters in chat"}"#,
            )));
        }
        disconnect_player_cleanup(conn_id, world, players, Some(shared));
        return;
    }

    let msg = normalized.as_str();
    if msg.is_empty() {
        return;
    }

    if let Some(cmd_line) = msg.strip_prefix('/') {
        let sender_dim = players.get(&conn_id).map(|p| p.dimension).unwrap_or(0);
        execute_command_at(
            conn_id,
            cmd_line.trim(),
            None,
            sender_dim,
            false,
            0,
            world,
            players,
            next_entity_id,
            shared,
            lan_ctx,
        );
    } else if let Some(sender) = players.get(&conn_id) {
        // Only deliver player chat (`position == 0`) to recipients with `chat_mode == FULL (0)`!
        let pkt = pkt_chat_player(&sender.username, &sender.uuid_str, msg);
        for recipient in players.values() {
            if recipient.chat_mode == 0 {
                recipient.send(pkt.clone());
            }
        }
    }
}


/// Natural Overworld weather timer progression matching vanilla 1.8.9 `World.updateWeather()`.
pub(crate) fn tick_weather(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let prev_weather = world.weather;
    let mut is_raining = world.weather != WeatherKind::Clear;
    let mut is_thundering = world.weather == WeatherKind::Thunder;

    if world.clear_weather_time > 0 {
        world.clear_weather_time -= 1;
        world.thunder_time = if is_thundering { 1 } else { 2 };
        world.rain_time = if is_raining { 1 } else { 2 };
    }

    if world.thunder_time <= 0 {
        world.thunder_time = if is_thundering {
            world.rng.next_int(12_000) as i32 + 3_600
        } else {
            world.rng.next_int(168_000) as i32 + 12_000
        };
    } else {
        world.thunder_time -= 1;
        if world.thunder_time <= 0 {
            is_thundering = !is_thundering;
        }
    }

    if world.rain_time <= 0 {
        world.rain_time = if is_raining {
            world.rng.next_int(12_000) as i32 + 12_000
        } else {
            world.rng.next_int(168_000) as i32 + 12_000
        };
    } else {
        world.rain_time -= 1;
        if world.rain_time <= 0 {
            is_raining = !is_raining;
        }
    }

    let next_weather = if is_raining && is_thundering {
        WeatherKind::Thunder
    } else if is_raining {
        WeatherKind::Rain
    } else {
        WeatherKind::Clear
    };

    if next_weather != prev_weather {
        world.weather = next_weather;
        for p in players.values() {
            if p.dimension == 0 {
                send_weather_to_player(p, next_weather);
            }
        }
        tick_daylight_detectors(world, players, next_entity_id);
    }
}

/// Exact vanilla 1.8.9 `Achievement.getSpecial()` (`AchievementList.java:24-69`):
/// special (spiked-frame, `dark_purple`) achievements vs standard (`green`) achievements.
#[inline]
pub(crate) fn is_special_achievement(ach: &str) -> bool {
    matches!(
        ach,
        "achievement.onARail"
            | "achievement.flyPig"
            | "achievement.snipeSkeleton"
            | "achievement.ghast"
            | "achievement.theEnd"
            | "achievement.theEnd2"
            | "achievement.overkill"
            | "achievement.fullBeacon"
            | "achievement.exploreAllBiomes"
            | "achievement.overpowered"
    )
}

/// Build the exact vanilla 1.8.9 `StatisticsFile.unlockAchievement` (`StatisticsFile.java:67-83`)
/// chat broadcast component (`chat.type.achievement` / `chat.type.achievement.taken`) with
/// `show_achievement` hoverEvent and `green` / `dark_purple` styling.
pub(crate) fn achievement_announcement_pkt(username: &str, ach: &str, taken: bool) -> WirePacket {
    let key = if taken {
        "chat.type.achievement.taken"
    } else {
        "chat.type.achievement"
    };
    let color = if is_special_achievement(ach) {
        "dark_purple"
    } else {
        "green"
    };
    let json = format!(
        r#"{{"translate":"{key}","with":["{}",{{"color":"{color}","hoverEvent":{{"action":"show_achievement","value":"{}"}},"text":"[","extra":[{{"translate":"{}"}},"]"]}}]}}"#,
        escape_json_str(username),
        escape_json_str(ach),
        escape_json_str(ach),
    );
    pkt_chat(&json, 0)
}

/// Grant a vanilla 1.8.9 achievement once, emit `S37PacketStatistics` for it, and send
/// the vanilla `chat.type.achievement` announcement (`StatisticsFile.java:67-83`).
pub(crate) fn grant_achievement(player: &mut ConnectedPlayer, ach: &str) {
    if player.achievements.get(ach).copied().unwrap_or(0) >= 1 {
        return;
    }
    player.achievements.insert(ach.to_string(), 1);
    player.send(pkt_statistics(&[(ach, 1)]));
    player.send(achievement_announcement_pkt(&player.username, ach, false));
}

fn parse_json_string_at(s: &str, start_quote: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    if start_quote >= bytes.len() || bytes[start_quote] != b'"' {
        return None;
    }
    let mut out = String::new();
    let mut i = start_quote + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            match bytes[i] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' if i + 4 < bytes.len() => {
                    if let Ok(code) = u32::from_str_radix(&s[i + 1..i + 5], 16)
                        && let Some(ch) = char::from_u32(code)
                    {
                        out.push(ch);
                        i += 4;
                    }
                }
                other => out.push(other as char),
            }
            i += 1;
        } else if b == b'"' {
            return Some((out, i + 1));
        } else {
            let ch = s[i..].chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

/// Normalize a `C12PacketUpdateSign` line into vanilla 1.8.9 `IChatComponent.Serializer`
/// JSON string-literal format (`"\"Valkyria\""`, `"\"\""`), matching
/// `NetHandlerPlayServer.processUpdateSign` (`NetHandlerPlayServer.java:1089-1114`).
pub(crate) fn sign_line_to_vanilla_json(raw: &str) -> String {
    let trimmed = raw.trim();
    let plain = if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        parse_json_string_at(trimmed, 0)
            .map(|(s, _)| s)
            .unwrap_or_else(|| trimmed[1..trimmed.len() - 1].to_string())
    } else if trimmed.starts_with('{') && trimmed.ends_with('}') {
        let mut extracted = String::new();
        let mut search_from = 0usize;
        while let Some(rel) = trimmed[search_from..].find("\"text\"") {
            let key_end = search_from + rel + 6;
            let rest = &trimmed[key_end..];
            if let Some(colon) = rest.find(':') {
                let after_colon = &rest[colon + 1..];
                let ws_len = after_colon.len() - after_colon.trim_start().len();
                let val_start = key_end + colon + 1 + ws_len;
                if let Some((part, end_idx)) = parse_json_string_at(trimmed, val_start) {
                    extracted.push_str(&part);
                    search_from = end_idx;
                    continue;
                }
            }
            search_from = key_end;
        }
        extracted
    } else {
        raw.to_string()
    };
    let clean = strip_section_codes(&plain);
    format!("\"{}\"", escape_json_str(&clean))
}


// ============================================================================
// Streaming & Broadcast Helpers
// ============================================================================

pub(super) struct McaEntitySnapshot {
    pub(super) mobs: usize,
    pub(super) crystals: usize,
    pub(super) items: usize,
    pub(super) orbs: usize,
    pub(super) vehicles: usize,
    pub(super) stands: usize,
    pub(super) item_frames: usize,
    pub(super) paintings: usize,
    pub(super) primed_tnts: usize,
    pub(super) projectiles: usize,
}

impl McaEntitySnapshot {
    pub(super) fn capture(world: &ServerWorld) -> Self {
        Self {
            mobs: world.mobs.len(),
            crystals: world.ender_crystals.len(),
            items: world.dropped_items.len(),
            orbs: world.xp_orbs.len(),
            vehicles: world.vehicles.len(),
            stands: world.armor_stands.len(),
            item_frames: world.item_frames.len(),
            paintings: world.paintings.len(),
            primed_tnts: world.primed_tnts.len(),
            projectiles: world.projectiles.len(),
        }
    }
}

pub(crate) fn send_mob_spawn_to_player(
    player: &ConnectedPlayer,
    mob: &ServerMob,
    world: &ServerWorld,
) {
    let sheep_col = if mob.mob_type == 91 {
        Some((mob.sheep_color & 0x0F) | if mob.sheared { 0x10 } else { 0 })
    } else {
        None
    };
    player.send(pkt_spawn_mob(
        mob.entity_id,
        mob.mob_type,
        mob.x,
        mob.y,
        mob.z,
        mob.yaw,
        mob.pitch,
        mob.head_yaw,
        mob.vx,
        mob.vy,
        mob.vz,
        mob.hp,
        sheep_col,
    ));
    let extra = world.mob_extra.get(&mob.entity_id);
    if mob.dragon.as_ref().is_some_and(|dragon| dragon.no_ai) {
        player.send(pkt_entity_metadata_byte(mob.entity_id, 15, 1));
    }
    if mob.mob_type == 91 && mob.sheared {
        player.send(pkt_entity_metadata_sheep(
            mob.entity_id,
            mob.sheep_color,
            true,
        ));
    }
    if mob.mob_type == 90 && mob.saddled {
        player.send(pkt_entity_metadata_pig_saddled(mob.entity_id, true));
    }
    let has_custom_hand = extra.is_some_and(|e| e.equipment[0].is_some());
    if mob.mob_type == 51 {
        let is_wither_skel = extra.is_some_and(|e| e.is_wither_skeleton);
        if is_wither_skel {
            player.send(pkt_entity_metadata_byte(mob.entity_id, 13, 1));
            if !has_custom_hand {
                player.send(pkt_entity_equipment(
                    mob.entity_id,
                    0,
                    Some(&ItemStack::new(272, 1, 0)),
                ));
            }
        } else if !has_custom_hand {
            player.send(pkt_entity_equipment(
                mob.entity_id,
                0,
                Some(&ItemStack::new(261, 1, 0)),
            ));
        }
    }
    if mob.mob_type == 50 && extra.is_some_and(|e| e.creeper_charged) {
        player.send(pkt_entity_metadata_byte(mob.entity_id, 17, 1));
    }
    if mob.mob_type == 54 {
        if extra.is_some_and(|e| e.is_zombie_villager) {
            player.send(pkt_entity_metadata_byte(mob.entity_id, 13, 1));
        }
        if extra.is_some_and(|e| e.conversion_ticks > 0) {
            player.send(pkt_entity_metadata_byte(mob.entity_id, 14, 1));
        }
    }
    if mob.mob_type == 64
        && let Some(ex) = extra
        && ex.wither_invuln > 0
    {
        player.send(pkt_md_int(mob.entity_id, 20, ex.wither_invuln));
    }
    if mob.mob_type == 68 && extra.is_some_and(|e| e.is_elder) {
        player.send(pkt_md_int(mob.entity_id, 16, 4));
    }
    if mob.mob_type == 99 && extra.is_some_and(|e| e.player_created) {
        player.send(pkt_entity_metadata_byte(mob.entity_id, 16, 1));
    }
    if matches!(mob.mob_type, 55 | 62)
        && let Some(ex) = extra
        && ex.slime_size > 0
    {
        player.send(pkt_entity_metadata_byte(mob.entity_id, 16, ex.slime_size));
    }
    if matches!(mob.mob_type, 52 | 59)
        && extra.is_some_and(|e| e.spider_climbing)
    {
        player.send(pkt_entity_metadata_byte(mob.entity_id, 16, 1));
    }
    let entity_flags = compute_mob_entity_flags(mob, extra);
    if entity_flags != 0 {
        player.send(pkt_entity_metadata_flags(mob.entity_id, entity_flags));
    }
    if mob.mob_type == 58 {
        if let Some((block_id, meta)) = extra.and_then(|e| e.enderman_carried_block) {
            let state_raw = ((u16::from(meta & 0x0F) << 12) | (block_id & 0x0FFF)) as i16;
            player.send(pkt_md_short(mob.entity_id, 16, state_raw));
            player.send(pkt_entity_metadata_byte(mob.entity_id, 17, meta & 0x0F));
        }
        if mob.enderman_screaming {
            player.send(pkt_entity_metadata_byte(mob.entity_id, 18, 1));
        }
    }
    if mob.mob_type == 98 && mob.cat_type > 0 {
        player.send(pkt_entity_metadata_byte(mob.entity_id, 18, mob.cat_type));
    }
    if mob.mob_type == 101 {
        player.send(pkt_entity_metadata_byte(mob.entity_id, 18, mob.rabbit_type));
    }
    if mob.is_baby {
        // Vanilla `EntityZombie.java:124` uses byte `1` for baby Zombie/PigZombie (54/57);
        // `EntityAgeable` uses `< 0` (`-1`).
        let age_byte = if mob.mob_type == 54 || mob.mob_type == 57 {
            1
        } else {
            -1
        };
        player.send(pkt_entity_metadata_age(mob.entity_id, age_byte));
    }
    if mob.mob_type == 95 {
        // Sync Wolf tail-angle health (`DW 18`, Float) for both wild & tamed wolves!
        player.send(pkt_md_float(mob.entity_id, 18, mob.hp));
        if !mob.tamed && (mob.last_attacker.is_some() || extra.is_some_and(|e| e.wolf_angry)) {
            player.send(pkt_entity_metadata_byte(mob.entity_id, 16, 0x02));
        }
    }
    if mob.mob_type == 100 {
        // Horse uses Int index 16 + Byte 19 + Int 20 + String 21 + Int 22 (never Byte index 16!).
        let hflags = horse_dw16_flags(mob, world);
        let (hvar, harmor) = extra
            .map(|ex| (ex.horse_variant, ex.horse_armor))
            .unwrap_or((0, 0));
        let horse_type = mob.cat_type.min(4);
        if let Some(stats) = extra.and_then(|ex| ex.horse_attributes.as_deref()) {
            player.send(pkt_horse_attributes(mob.entity_id, stats));
        }
        player.send(pkt_entity_metadata_horse(
            mob.entity_id,
            hflags,
            horse_type,
            hvar,
            mob.owner_uuid.as_deref().unwrap_or(""),
            harmor,
        ));
    } else if mob.tamed && (mob.mob_type == 95 || mob.mob_type == 98) {
        player.send(pkt_entity_metadata_tameable(
            mob.entity_id,
            mob.tamed,
            mob.sitting,
            mob.owner_uuid.as_deref(),
        ));
        if mob.mob_type == 95 {
            player.send(pkt_entity_metadata_wolf_collar(
                mob.entity_id,
                mob.collar_color,
            ));
        }
    } else if mob.mob_type == 120 {
        let prof = extra
            .map(|e| e.horse_variant.rem_euclid(5))
            .unwrap_or_else(|| mob.entity_id.rem_euclid(5));
        player.send(pkt_md_int(mob.entity_id, 16, prof));
    }
    if let Some(ref cname) = mob.custom_name {
        player.send(pkt_entity_metadata_custom_name_visible(
            mob.entity_id,
            cname,
            mob.custom_name_visible,
        ));
    }
    if let Some(ex) = extra {
        for (slot_idx, item_opt) in ex.equipment.iter().enumerate() {
            if let Some(st) = item_opt {
                player.send(pkt_entity_equipment(
                    mob.entity_id,
                    slot_idx as i16,
                    Some(st),
                ));
            }
        }
        if ex.arrow_count > 0 {
            player.send(pkt_entity_metadata_byte(mob.entity_id, 9, ex.arrow_count));
        }
        for (&eff_id, eff) in &ex.effects {
            player.send(pkt_entity_effect(
                mob.entity_id,
                eff_id as i8,
                eff.amplifier as i8,
                eff.duration,
                !eff.show_particles,
            ));
        }
    }
    if let Some((_, knot_eid)) = mob.leashed_to_fence {
        player.send(pkt_entity_attach(mob.entity_id, knot_eid, true));
    }
}

pub(super) fn sync_newly_imported_mca_entities(
    player: &ConnectedPlayer,
    world: &ServerWorld,
    dimension: i32,
    snap: McaEntitySnapshot,
) {
    if world.mobs.len() > snap.mobs {
        for mob in &world.mobs[snap.mobs..] {
            if mob.dimension == dimension {
                send_mob_spawn_to_player(player, mob, world);
            }
        }
        for mob in &world.mobs[snap.mobs..] {
            if mob.dimension == dimension
                && let Some(mount_eid) = world
                    .mob_extra
                    .get(&mob.entity_id)
                    .and_then(|e| e.riding_mob_id)
            {
                player.send(pkt_entity_attach(mob.entity_id, mount_eid, false));
            }
        }
    }
    if world.ender_crystals.len() > snap.crystals {
        for c in &world.ender_crystals[snap.crystals..] {
            if c.dimension == dimension {
                let yaw = if dimension == 1 {
                    world.end_gen.pillars().iter()
                        .position(|&[x,z,_,y]| c.x == f64::from(x)+0.5 && c.y == f64::from(y) && c.z == f64::from(z)+0.5)
                        .map_or(0.0, |i| world.end_gen.crystal_yaws()[i])
                } else {
                    0.0
                };
                player.send(pkt_spawn_object(
                    c.entity_id,
                    51,
                    c.x,
                    c.y,
                    c.z,
                    0.0,
                    yaw,
                    0,
                    0.0,
                    0.0,
                    0.0,
                ));
            }
        }
    }
    if world.dropped_items.len() > snap.items {
        for it in &world.dropped_items[snap.items..] {
            if it.dimension == dimension {
                player.send(pkt_spawn_object(
                    it.entity_id,
                    2,
                    it.x,
                    it.y,
                    it.z,
                    0.0,
                    0.0,
                    1,
                    it.vx,
                    it.vy,
                    it.vz,
                ));
                player.send(pkt_entity_metadata_item(it.entity_id, &it.stack));
            }
        }
    }
    if world.xp_orbs.len() > snap.orbs {
        for orb in &world.xp_orbs[snap.orbs..] {
            if orb.dimension == dimension {
                player.send(pkt_spawn_xp_orb(
                    orb.entity_id,
                    orb.x,
                    orb.y,
                    orb.z,
                    orb.value,
                ));
            }
        }
    }
    if world.vehicles.len() > snap.vehicles {
        for v in &world.vehicles[snap.vehicles..] {
            if v.dimension == dimension {
                let (obj_type, obj_data) = match v.kind {
                    VehicleKind::Boat => (1u8, 0i32),
                    VehicleKind::Minecart => (10u8, 0i32),
                    VehicleKind::ChestMinecart => (10u8, 1i32),
                    VehicleKind::FurnaceMinecart => (10u8, 2i32),
                    VehicleKind::TntMinecart => (10u8, 3i32),
                    VehicleKind::HopperMinecart => (10u8, 5i32),
                    VehicleKind::CommandBlockMinecart => (10u8, 6i32),
                };
                player.send(pkt_spawn_object(
                    v.entity_id,
                    obj_type,
                    v.x,
                    v.y,
                    v.z,
                    0.0,
                    v.yaw,
                    obj_data,
                    v.vx,
                    v.vy,
                    v.vz,
                ));
                if v.kind == VehicleKind::FurnaceMinecart && v.fuel_ticks > 0 {
                    player.send(pkt_entity_metadata_byte(v.entity_id, 16, 1));
                }
                if let Some(vex) = world.vehicle_extra.get(&v.entity_id) {
                    if vex.custom_display_tile {
                        player.send(pkt_entity_metadata_minecart_display(
                            v.entity_id,
                            vex.display_tile,
                            vex.display_data,
                            vex.display_offset,
                        ));
                    }
                    if let Some(ref cname) = vex.custom_name
                        && !cname.is_empty()
                    {
                        player.send(pkt_entity_metadata_custom_name(v.entity_id, cname));
                    }
                }
                if let Some(meid) = v.rider_mob_id {
                    player.send(pkt_entity_attach(meid, v.entity_id, false));
                }
            }
        }
    }
    if world.armor_stands.len() > snap.stands {
        for ast in &world.armor_stands[snap.stands..] {
            if ast.dimension == dimension {
                player.send(pkt_spawn_object(
                    ast.entity_id,
                    78,
                    ast.x,
                    ast.y,
                    ast.z,
                    0.0,
                    ast.yaw,
                    0,
                    0.0,
                    0.0,
                    0.0,
                ));
                player.send(pkt_entity_metadata_armor_stand(ast));
                for (slot_idx, item_opt) in ast.equipment.iter().enumerate() {
                    if let Some(st) = item_opt {
                        player.send(pkt_entity_equipment(
                            ast.entity_id,
                            slot_idx as i16,
                            Some(st),
                        ));
                    }
                }
            }
        }
    }
    if world.item_frames.len() > snap.item_frames {
        for frame in &world.item_frames[snap.item_frames..] {
            if frame.dimension == dimension {
                send_item_frame_spawn_to_player(player, frame);
            }
        }
    }
    if world.paintings.len() > snap.paintings {
        for painting in &world.paintings[snap.paintings..] {
            if painting.dimension == dimension {
                player.send(pkt_spawn_painting(
                    painting.entity_id,
                    &painting.motive,
                    painting.hanging_pos,
                    painting.facing,
                ));
            }
        }
    }
    if world.primed_tnts.len() > snap.primed_tnts {
        for t in &world.primed_tnts[snap.primed_tnts..] {
            if t.dimension == dimension {
                player.send(pkt_spawn_object(
                    t.entity_id,
                    50,
                    t.x,
                    t.y,
                    t.z,
                    0.0,
                    0.0,
                    0,
                    t.vx,
                    t.vy,
                    t.vz,
                ));
            }
        }
    }
    if world.projectiles.len() > snap.projectiles {
        for proj in &world.projectiles[snap.projectiles..] {
            if proj.dimension == dimension {
                let (obj_type, obj_data) = match proj.kind {
                    ProjectileKind::Arrow => (60u8, 1i32),
                    ProjectileKind::Snowball => (61u8, 0i32),
                    ProjectileKind::Egg => (62u8, 0i32),
                    ProjectileKind::Fireball => (63u8, 0i32),
                    ProjectileKind::EnderPearl => (65u8, 0i32),
                    ProjectileKind::WitherSkull => (66u8, 0i32),
                    ProjectileKind::EyeOfEnder => (72u8, 0i32),
                    ProjectileKind::SplashPotion => (73u8, i32::from(proj.potion_damage)),
                    ProjectileKind::ExpBottle => (75u8, 0i32),
                    ProjectileKind::Firework => (76u8, 0i32),
                };
                player.send(pkt_spawn_object(
                    proj.entity_id,
                    obj_type,
                    proj.x,
                    proj.y,
                    proj.z,
                    proj.pitch,
                    proj.yaw,
                    obj_data,
                    proj.vx,
                    proj.vy,
                    proj.vz,
                ));
            }
        }
    }
}

/// Sync MobSpawners (`S35` action 1), Skulls (`S35` action 4), FlowerPots (`S35` action 5),
/// and Banners (`S35` action 6) residing in chunk `(cx, cz)` of `dim`
/// (`EntityPlayerMP.java:244-262`, `NetHandlerPlayClient.java:960-974`).
fn send_chunk_visual_tile_entities(
    player: &ConnectedPlayer,
    world: &ServerWorld,
    dimension: i32,
    cx: i32,
    cz: i32,
) {
    for (&(sdim, pos), sp) in &world.mob_spawners {
        if i32::from(sdim) == dimension && (pos.x >> 4) == cx && (pos.z >> 4) == cz {
            let mut nbt = NbtCompound::new();
            nbt.set_string("id", "MobSpawner");
            nbt.set_int("x", pos.x);
            nbt.set_int("y", pos.y);
            nbt.set_int("z", pos.z);
            nbt.set_string("EntityId", &sp.entity_id);
            nbt.set_short("Delay", sp.delay);
            nbt.set_short("MinSpawnDelay", sp.min_spawn_delay);
            nbt.set_short("MaxSpawnDelay", sp.max_spawn_delay);
            nbt.set_short("SpawnCount", sp.spawn_count);
            nbt.set_short("MaxNearbyEntities", sp.max_nearby_entities);
            nbt.set_short("RequiredPlayerRange", sp.required_player_range);
            nbt.set_short("SpawnRange", sp.spawn_range);
            if let Some(ref sd) = sp.spawn_data {
                nbt.set_compound("SpawnData", sd.clone());
            }
            // Vanilla `TileEntityMobSpawner.getDescriptionPacket` strips `SpawnPotentials` (action 1).
            player.send(pkt_update_tile_entity(pos, 1, Some(&nbt)));
        }
    }
    for (&(sdim, pos), skull) in &world.skulls {
        if i32::from(sdim) == dimension && (pos.x >> 4) == cx && (pos.z >> 4) == cz {
            let mut nbt = NbtCompound::new();
            nbt.set_string("id", "Skull");
            nbt.set_int("x", pos.x);
            nbt.set_int("y", pos.y);
            nbt.set_int("z", pos.z);
            nbt.set_byte("SkullType", skull.skull_type);
            nbt.set_byte("Rot", skull.rot);
            if let Some(ref owner) = skull.owner {
                nbt.set_compound("Owner", owner.clone());
            } else if let Some(ref et) = skull.extra_type {
                nbt.set_string("ExtraType", et);
            }
            player.send(pkt_update_tile_entity(pos, 4, Some(&nbt)));
        }
    }
    for (&(fdim, pos), &(item_id, data)) in &world.flower_pots {
        if i32::from(fdim) == dimension && (pos.x >> 4) == cx && (pos.z >> 4) == cz && item_id > 0 {
            let mut nbt = NbtCompound::new();
            nbt.set_string("id", "FlowerPot");
            nbt.set_int("x", pos.x);
            nbt.set_int("y", pos.y);
            nbt.set_int("z", pos.z);
            // Vanilla `TileEntityFlowerPot.getDescriptionPacket` sends integer `Item` (action 5).
            nbt.set_int("Item", i32::from(item_id));
            nbt.set_int("Data", i32::from(data));
            player.send(pkt_update_tile_entity(pos, 5, Some(&nbt)));
        }
    }
    for (&(bdim, pos), banner) in &world.banners {
        if i32::from(bdim) == dimension && (pos.x >> 4) == cx && (pos.z >> 4) == cz {
            let mut nbt = NbtCompound::new();
            nbt.set_string("id", "Banner");
            nbt.set_int("x", pos.x);
            nbt.set_int("y", pos.y);
            nbt.set_int("z", pos.z);
            nbt.set_int("Base", banner.base_color);
            nbt.set_list("Patterns", banner.patterns.clone());
            player.send(pkt_update_tile_entity(pos, 6, Some(&nbt)));
        }
    }
}

/// Sync all client-visible TileEntities (`S33UpdateSign` and `S35UpdateTileEntity` actions 1..=6)
/// inside chunk `(cx, cz)` of `dim` immediately after `S21ChunkData` (`EntityPlayerMP.java:244-262`).
pub(crate) fn send_chunk_tile_entities(
    player: &ConnectedPlayer,
    world: &ServerWorld,
    dimension: i32,
    cx: i32,
    cz: i32,
) {
    for (&(sdim, spos), lines) in &world.sign_lines {
        if i32::from(sdim) == dimension && (spos.x >> 4) == cx && (spos.z >> 4) == cz {
            player.send(pkt_update_sign(spos, lines));
        }
    }
    for (&(cdim, cpos), (cmd, track)) in &world.command_blocks {
        if i32::from(cdim) == dimension && (cpos.x >> 4) == cx && (cpos.z >> 4) == cz {
            let mut nbt = NbtCompound::new();
            nbt.set_string("id", "Control");
            nbt.set_int("x", cpos.x);
            nbt.set_int("y", cpos.y);
            nbt.set_int("z", cpos.z);
            nbt.set_string("Command", cmd);
            nbt.set_bool("TrackOutput", *track);
            player.send(pkt_update_tile_entity(cpos, 2, Some(&nbt)));
        }
    }
    for (&(bdim, bpos), bst) in &world.beacons {
        if i32::from(bdim) == dimension && (bpos.x >> 4) == cx && (bpos.z >> 4) == cz {
            let mut nbt = NbtCompound::new();
            nbt.set_string("id", "Beacon");
            nbt.set_int("x", bpos.x);
            nbt.set_int("y", bpos.y);
            nbt.set_int("z", bpos.z);
            nbt.set_int("Levels", i32::from(bst.levels));
            nbt.set_int("Primary", bst.primary);
            nbt.set_int("Secondary", bst.secondary);
            player.send(pkt_update_tile_entity(bpos, 3, Some(&nbt)));
        }
    }
    send_chunk_visual_tile_entities(player, world, dimension, cx, cz);
}

/// Vanilla `EntityPlayerMP.onUpdate()` (`EntityPlayerMP.java:235-259`):
/// Batches up to 10 chunk columns per `S26PacketMapChunkBulk` (`0x26`) when `>= 2` columns are
/// queued, falling back to single-column `S21PacketChunkData` (`0x21`) when only 1 column is
/// sent in a batch. Optionally relights chunk borders and emits chunk TileEntities + newly
/// imported `.mca` entities immediately after each chunk batch.
pub(crate) fn send_pending_chunk_batch(
    player: &mut ConnectedPlayer,
    world: &mut ServerWorld,
    dimension: i32,
    max_chunks: usize,
    relight_borders: bool,
    sync_te_and_entities: bool,
) {
    let has_sky = dimension == 0;
    let mut remaining = max_chunks;
    while remaining > 0 {
        let batch_cap = remaining.min(10);
        let mut coords: Vec<(i32, i32)> = Vec::with_capacity(batch_cap);
        while coords.len() < batch_cap {
            let Some((cx, cz)) = player.pending_chunks.pop_front() else {
                break;
            };
            if player.loaded_chunks.contains(&(cx, cz)) {
                continue;
            }
            player.loaded_chunks.insert((cx, cz));
            coords.push((cx, cz));
        }
        if coords.is_empty() {
            break;
        }
        remaining -= coords.len();

        let snap = McaEntitySnapshot::capture(world);
        if coords.len() >= 2 {
            world.pregenerate_chunks_parallel(dimension, &coords);
        }
        if coords.len() == 1 {
            let (cx, cz) = coords[0];
            if relight_borders {
                let _ = world.get_or_generate_chunk_in_dim(dimension, cx, cz);
                world.relight_chunk_borders(dimension, cx, cz);
            }
            let chunk = world.get_or_generate_chunk_in_dim(dimension, cx, cz);
            player.send(pkt_chunk_data(chunk, has_sky));
        } else {
            for &(cx, cz) in &coords {
                let _ = world.get_or_generate_chunk_in_dim(dimension, cx, cz);
                if relight_borders {
                    world.relight_chunk_borders(dimension, cx, cz);
                }
            }
            let mut chunk_refs: Vec<&ChunkColumnData> = Vec::with_capacity(coords.len());
            for &(cx, cz) in &coords {
                if let Some(chunk) = world.get_loaded_chunk_in_dim(dimension, cx, cz) {
                    chunk_refs.push(chunk);
                }
            }
            player.send(pkt_map_chunk_bulk_chunks(&chunk_refs, has_sky));
        }

        // Both single and bulk packets must expose the original terrain first.
        // Scheduling only touches the loaded column, including columns from MCA.
        for &(cx, cz) in &coords {
            activate_chunk_liquids(world, dimension, cx, cz);
        }
        if sync_te_and_entities {
            for &(cx, cz) in &coords {
                send_chunk_tile_entities(player, world, dimension, cx, cz);
            }
            sync_newly_imported_mca_entities(player, world, dimension, snap);
        }
    }
}

pub(crate) fn stream_pending_chunks(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    max_per_player: usize,
) {
    for player in players.values_mut() {
        let dimension = player.dimension;
        send_pending_chunk_batch(player, world, dimension, max_per_player, false, true);
    }
}

pub(crate) fn broadcast_all(players: &HashMap<u64, ConnectedPlayer>, pkt: &WirePacket) {
    for player in players.values() {
        player.send(pkt.clone());
    }
}

pub(crate) fn broadcast_dim(players: &HashMap<u64, ConnectedPlayer>, dimension: i32, pkt: &WirePacket) {
    for player in players.values() {
        if player.dimension == dimension {
            player.send(pkt.clone());
        }
    }
}

#[allow(dead_code)]
pub(crate) fn broadcast_except(players: &HashMap<u64, ConnectedPlayer>, exclude_id: u64, pkt: &WirePacket) {
    for player in players.values() {
        if player.conn_id != exclude_id {
            player.send(pkt.clone());
        }
    }
}

pub(crate) fn broadcast_dim_except(
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    exclude_id: u64,
    pkt: &WirePacket,
) {
    for player in players.values() {
        if player.dimension == dimension && player.conn_id != exclude_id {
            player.send(pkt.clone());
        }
    }
}

/// Vanilla 1.8.9 `ServerConfigurationManager.sendToAllNear` (`x, y, z, radius, dim`).
pub(crate) fn broadcast_dim_near(
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    radius: f64,
    pkt: &WirePacket,
) {
    let r2 = radius * radius;
    for player in players.values() {
        if player.dimension == dimension {
            let dx = x - player.x;
            let dy = y - player.y;
            let dz = z - player.z;
            if dx * dx + dy * dy + dz * dz < r2 {
                player.send(pkt.clone());
            }
        }
    }
}

/// Vanilla 1.8.9 `ServerConfigurationManager.sendToAllNearExcept` (`except, x, y, z, radius, dim`).
pub(crate) fn broadcast_dim_near_except(
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    exclude_id: u64,
    x: f64,
    y: f64,
    z: f64,
    radius: f64,
    pkt: &WirePacket,
) {
    let r2 = radius * radius;
    for player in players.values() {
        if player.dimension == dimension && player.conn_id != exclude_id {
            let dx = x - player.x;
            let dy = y - player.y;
            let dz = z - player.z;
            if dx * dx + dy * dy + dz * dz < r2 {
                player.send(pkt.clone());
            }
        }
    }
}

/// Distance-culled `S29 SoundEffect` (`WorldManager.playSound`: `radius = max(16.0, 16.0 * volume)`).
pub(crate) fn broadcast_sound_near(
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    name: &str,
    x: f64,
    y: f64,
    z: f64,
    volume: f32,
    pitch: f32,
) {
    let radius = (16.0 * f64::from(volume)).max(16.0);
    let pkt = pkt_sound_effect(name, x, y, z, volume, pitch);
    broadcast_dim_near(players, dimension, x, y, z, radius, &pkt);
}

/// Distance-culled `S29 SoundEffect` excluding the acting player (`WorldManager.playSoundToNearExcept`).
pub(crate) fn broadcast_sound_near_except(
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    exclude_id: u64,
    name: &str,
    x: f64,
    y: f64,
    z: f64,
    volume: f32,
    pitch: f32,
) {
    let radius = (16.0 * f64::from(volume)).max(16.0);
    let pkt = pkt_sound_effect(name, x, y, z, volume, pitch);
    broadcast_dim_near_except(players, dimension, exclude_id, x, y, z, radius, &pkt);
}

/// Distance-culled non-global `S28 Effect` (`WorldManager.playAuxSFX`: `radius = 64.0`).
pub(crate) fn broadcast_effect_near(
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    effect_id: i32,
    pos: BlockPos,
    data: i32,
) {
    let pkt = pkt_effect(effect_id, pos, data, false);
    broadcast_dim_near(
        players,
        dimension,
        f64::from(pos.x),
        f64::from(pos.y),
        f64::from(pos.z),
        64.0,
        &pkt,
    );
}

/// Distance-culled non-global `S28 Effect` excluding the acting player (`WorldManager.playAuxSFX`: `radius = 64.0`).
pub(crate) fn broadcast_effect_near_except(
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    exclude_id: u64,
    effect_id: i32,
    pos: BlockPos,
    data: i32,
) {
    let pkt = pkt_effect(effect_id, pos, data, false);
    broadcast_dim_near_except(
        players,
        dimension,
        exclude_id,
        f64::from(pos.x),
        f64::from(pos.y),
        f64::from(pos.z),
        64.0,
        &pkt,
    );
}

/// Vanilla 1.8.9 server-side cave ambience (`World.playMoodSoundAndCheckLight`, `World.java:1662-1681`):
/// decrements `cave_ambience_countdown` each tick; when 0, samples air blocks with `sky_light == 0`
/// and `combined_light <= rand.nextInt(8)` within `2 < dist <= 8` blocks of an Overworld player,
/// emitting `ambient.cave.cave` (`vol = 0.7`, `pitch = 0.8 + rand * 0.2`) and resetting countdown to `6000 + rand(12000)`.
pub(crate) fn tick_cave_ambience(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    if world.cave_ambience_countdown > 0 {
        world.cave_ambience_countdown -= 1;
        return;
    }
    let overworld_players: Vec<(f64, f64, f64)> = players
        .values()
        .filter(|p| p.dimension == 0 && !p.is_dead)
        .map(|p| (p.x, p.y, p.z))
        .collect();
    if overworld_players.is_empty() {
        return;
    }
    let idx = world.rng.next_int(overworld_players.len() as u32) as usize;
    let (px, py, pz) = overworld_players[idx];
    let bx = px.floor() as i32 + (world.rng.next_int(17) as i32) - 8;
    let by = (py.floor() as i32 + (world.rng.next_int(17) as i32) - 8).clamp(1, 254);
    let bz = pz.floor() as i32 + (world.rng.next_int(17) as i32) - 8;
    let cx = bx >> 4;
    let cz = bz >> 4;
    let Some(chunk) = world.chunks.get(&(cx, cz)) else {
        return;
    };
    let lx = bx.rem_euclid(16) as usize;
    let lz = bz.rem_euclid(16) as usize;
    if (chunk.get_block(lx, by as usize, lz) >> 4) != 0 {
        return;
    }
    let sky_light = chunk.get_sky_light(lx, by as usize, lz);
    let block_light = chunk.get_block_light(lx, by as usize, lz);
    if sky_light > 0 {
        return;
    }
    let threshold = world.rng.next_int(8) as u8;
    if block_light > threshold {
        return;
    }
    let sx = f64::from(bx) + 0.5;
    let sy = f64::from(by) + 0.5;
    let sz = f64::from(bz) + 0.5;
    let mut closest_d2 = f64::INFINITY;
    for &(ox, oy, oz) in &overworld_players {
        let distance_sq = (ox - sx).powi(2) + (oy - sy).powi(2) + (oz - sz).powi(2);
        if distance_sq < closest_d2 {
            closest_d2 = distance_sq;
        }
    }
    if closest_d2 > 4.0 && closest_d2 <= 64.0 {
        let pitch = 0.8 + world.rng.next_float() * 0.2;
        broadcast_sound_near(players, 0, "ambient.cave.cave", sx, sy, sz, 0.7, pitch);
        world.cave_ambience_countdown = world.rng.next_int(12_000) as i32 + 6_000;
    }
}

pub(crate) fn sync_player_snapshot(
    players: &HashMap<u64, ConnectedPlayer>,
    shared: &SharedServerState,
) {
    shared
        .online_players
        .store(players.len(), Ordering::Release);
    if let Ok(mut guard) = shared.player_names_snapshot.lock() {
        guard.clear();
        for p in players.values() {
            guard.push((p.username.clone(), p.uuid_str.clone()));
        }
    }
}

