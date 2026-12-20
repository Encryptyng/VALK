use std::io::{Cursor, Read};
use std::sync::atomic::AtomicU64;
use std::sync::mpsc;

use valkyria_core::BlockPos;
use valkyria_nbt::{
    ItemStack, NbtCompound, read_item_stack, write_item_stack, write_optional_nbt,
};
use valkyria_protocol::{
    ProtoError, read_varint, write_string, write_varint,
};

use crate::*;

#[derive(Debug, Clone)]
pub(crate) struct WirePacket {
    pub(crate) id: i32,
    pub(crate) payload: Vec<u8>,
}

pub(crate) enum ServerEvent {
    PlayerJoined {
        conn_id: u64,
        username: String,
        uuid_str: String,
        uuid_bytes: [u8; 16],
        tx: mpsc::Sender<WriterCmd>,
    },
    PacketReceived {
        conn_id: u64,
        packet: DecodedClientPacket,
    },
    PlayerDisconnected {
        conn_id: u64,
    },
    UpdateLanSettings {
        gamemode: u8,
        allow_cheats: bool,
    },
    SetDifficulty(u8),
    SaveWorld,
    Shutdown,
}

pub(crate) enum WriterCmd {
    Send(WirePacket),
    DisconnectAndClose(WirePacket),
}

// ============================================================================
// Acceptor & Handshake / Status / Login Handlers
// ============================================================================

pub(crate) static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);


// ============================================================================
// Serverbound Play Packet Decoder (Client -> Server, Protocol 47)
// ============================================================================

#[derive(Debug)]
pub(crate) enum DecodedClientPacket {
    KeepAlive(i32),
    ChatMessage(String),
    UseEntity {
        target_id: i32,
        action: i32,
        hit_vec: Option<[f32; 3]>,
    },
    PlayerOnGround(bool),
    PlayerPosition {
        x: f64,
        y: f64,
        z: f64,
        on_ground: bool,
    },
    PlayerLook {
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    PlayerPosLook {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    PlayerDigging {
        status: i32,
        pos: BlockPos,
        #[allow(dead_code)]
        face: i8,
    },
    PlayerBlockPlacement {
        pos: BlockPos,
        face: i8,
        held_item: Option<ItemStack>,
        cursor_x: u8,
        cursor_y: u8,
        cursor_z: u8,
    },
    HeldItemChange(i16),
    Animation,
    EntityAction {
        action_id: i32,
        action_param: i32,
    },
    SteerVehicle {
        sideways: f32,
        forward: f32,
        flags: u8,
    },
    CloseWindow(u8),
    ClickWindow {
        window_id: u8,
        slot: i16,
        button: i8,
        action_number: i16,
        mode: i8,
        #[allow(dead_code)]
        clicked_item: Option<ItemStack>,
    },
    ConfirmTransaction {
        window_id: i8,
        action_number: i16,
        accepted: bool,
    },
    CreativeInventoryAction {
        slot: i16,
        item: Option<ItemStack>,
    },
    EnchantItem {
        window_id: u8,
        enchantment: i8,
    },
    UpdateSign {
        pos: BlockPos,
        lines_json: [String; 4],
    },
    PlayerAbilities {
        flags: u8,
    },
    TabComplete {
        text: String,
        #[allow(dead_code)]
        looked_at_block: Option<BlockPos>,
    },
    ClientSettings {
        view_distance: i8,
        #[allow(dead_code)]
        chat_mode: i8,
        skin_parts: u8,
    },
    ClientStatus(i32),
    CustomPayload {
        channel: String,
        data: Vec<u8>,
    },
    Spectate {
        target_uuid: [u8; 16],
    },
    ResourcePackStatus {
        hash: String,
        status: i32,
    },
}

/// Vanilla 1.8.9 `ChatAllowedCharacters.isAllowedCharacter` (delegated to `valkyria-core`).
#[inline]
pub(crate) const fn is_chat_allowed_char(c: char) -> bool {
    valkyria_core::is_chat_allowed_char(c)
}

/// Vanilla 1.8.9 `ChatAllowedCharacters.filterAllowedCharacters` (delegated to `valkyria-core`).
#[inline]
pub(crate) fn filter_chat_allowed_chars(s: &str) -> String {
    valkyria_core::filter_chat_allowed_chars(s)
}

/// Read a Protocol 47 string and enforce exact vanilla `PacketBuffer.readStringFromBuffer(maxLen)`
/// (`PacketBuffer.java:191-205`): reject `byte_len < 0` or `byte_len > max_chars * 4` BEFORE
/// allocating, check `byte_len <= remaining`, lossy UTF-8 decode, and enforce Java UTF-16
/// `String.length() <= max_chars`.
pub(crate) fn read_string_max(
    cur: &mut Cursor<&[u8]>,
    max_chars: usize,
) -> Result<String, ProtoError> {
    let byte_len = read_varint(cur)?;
    let max_bytes = (max_chars as i64).saturating_mul(4).min(i32::MAX as i64) as i32;
    if byte_len < 0 || byte_len > max_bytes {
        return Err(ProtoError::InvalidLength(byte_len));
    }
    let byte_len_usize = byte_len as usize;
    let remaining = cur.get_ref().len().saturating_sub(cur.position() as usize);
    if byte_len_usize > remaining {
        return Err(ProtoError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "unexpected EOF while reading string",
        )));
    }
    let mut buf = vec![0u8; byte_len_usize];
    cur.read_exact(&mut buf)?;
    let s = String::from_utf8_lossy(&buf).into_owned();
    let utf16_len = s.encode_utf16().count();
    if utf16_len > max_chars {
        return Err(ProtoError::InvalidPacket(format!(
            "string length {utf16_len} exceeds max {max_chars}",
        )));
    }
    Ok(s)
}

pub(crate) fn decode_client_packet(id: i32, payload: &[u8]) -> Result<DecodedClientPacket, ProtoError> {
    let mut cur = Cursor::new(payload);
    match id {
        0x00 => Ok(DecodedClientPacket::KeepAlive(read_varint(&mut cur)?)),
        0x01 => Ok(DecodedClientPacket::ChatMessage(read_string_max(&mut cur, 100)?)),
        0x02 => {
            let target_id = read_varint(&mut cur)?;
            let action = read_varint(&mut cur)?;
            let hit_vec = if action == 2 {
                Some([
                    read_f32(&mut cur)?,
                    read_f32(&mut cur)?,
                    read_f32(&mut cur)?,
                ])
            } else {
                None
            };
            Ok(DecodedClientPacket::UseEntity {
                target_id,
                action,
                hit_vec,
            })
        }
        0x03 => Ok(DecodedClientPacket::PlayerOnGround(read_bool(&mut cur)?)),
        0x04 => {
            let x = read_f64(&mut cur)?;
            let y = read_f64(&mut cur)?;
            let z = read_f64(&mut cur)?;
            let on_ground = read_bool(&mut cur)?;
            Ok(DecodedClientPacket::PlayerPosition { x, y, z, on_ground })
        }
        0x05 => {
            let yaw = read_f32(&mut cur)?;
            let pitch = read_f32(&mut cur)?;
            let on_ground = read_bool(&mut cur)?;
            Ok(DecodedClientPacket::PlayerLook {
                yaw,
                pitch,
                on_ground,
            })
        }
        0x06 => {
            let x = read_f64(&mut cur)?;
            let y = read_f64(&mut cur)?;
            let z = read_f64(&mut cur)?;
            let yaw = read_f32(&mut cur)?;
            let pitch = read_f32(&mut cur)?;
            let on_ground = read_bool(&mut cur)?;
            Ok(DecodedClientPacket::PlayerPosLook {
                x,
                y,
                z,
                yaw,
                pitch,
                on_ground,
            })
        }
        0x07 => {
            let status = read_varint(&mut cur)?;
            let pos = BlockPos::from_long_189(read_i64(&mut cur)?);
            let face = read_i8(&mut cur)?;
            Ok(DecodedClientPacket::PlayerDigging { status, pos, face })
        }
        0x08 => {
            let pos = BlockPos::from_long_189(read_i64(&mut cur)?);
            let face = read_i8(&mut cur)?;
            let held_item = read_item_stack(&mut cur)?;
            let cursor_x = read_u8(&mut cur)?;
            let cursor_y = read_u8(&mut cur)?;
            let cursor_z = read_u8(&mut cur)?;
            Ok(DecodedClientPacket::PlayerBlockPlacement {
                pos,
                face,
                held_item,
                cursor_x,
                cursor_y,
                cursor_z,
            })
        }
        0x09 => Ok(DecodedClientPacket::HeldItemChange(read_i16(&mut cur)?)),
        0x0A => Ok(DecodedClientPacket::Animation),
        0x0B => {
            let _entity_id = read_varint(&mut cur)?;
            let action_id = read_varint(&mut cur)?;
            let action_param = read_varint(&mut cur)?;
            Ok(DecodedClientPacket::EntityAction {
                action_id,
                action_param,
            })
        }
        0x0C => {
            let sideways = read_f32(&mut cur)?;
            let forward = read_f32(&mut cur)?;
            let flags = read_u8(&mut cur)?;
            Ok(DecodedClientPacket::SteerVehicle {
                sideways,
                forward,
                flags,
            })
        }
        0x0D => Ok(DecodedClientPacket::CloseWindow(read_u8(&mut cur)?)),
        0x0E => {
            let window_id = read_u8(&mut cur)?;
            let slot = read_i16(&mut cur)?;
            let button = read_i8(&mut cur)?;
            let action_number = read_i16(&mut cur)?;
            let mode = read_i8(&mut cur)?;
            let clicked_item = read_item_stack(&mut cur)?;
            Ok(DecodedClientPacket::ClickWindow {
                window_id,
                slot,
                button,
                action_number,
                mode,
                clicked_item,
            })
        }
        0x0F => {
            let window_id = read_i8(&mut cur)?;
            let action_number = read_i16(&mut cur)?;
            let accepted = read_bool(&mut cur)?;
            Ok(DecodedClientPacket::ConfirmTransaction {
                window_id,
                action_number,
                accepted,
            })
        }
        0x10 => {
            let slot = read_i16(&mut cur)?;
            let item = read_item_stack(&mut cur)?;
            Ok(DecodedClientPacket::CreativeInventoryAction { slot, item })
        }
        0x11 => {
            let window_id = read_u8(&mut cur)?;
            let enchantment = read_i8(&mut cur)?;
            Ok(DecodedClientPacket::EnchantItem {
                window_id,
                enchantment,
            })
        }
        0x12 => {
            let pos = BlockPos::from_long_189(read_i64(&mut cur)?);
            let lines_json = [
                read_string_max(&mut cur, 384)?,
                read_string_max(&mut cur, 384)?,
                read_string_max(&mut cur, 384)?,
                read_string_max(&mut cur, 384)?,
            ];
            Ok(DecodedClientPacket::UpdateSign { pos, lines_json })
        }
        0x13 => {
            let flags = read_u8(&mut cur)?;
            let _fly_speed = read_f32(&mut cur)?;
            let _walk_speed = read_f32(&mut cur)?;
            Ok(DecodedClientPacket::PlayerAbilities { flags })
        }
        0x14 => {
            let text = read_string_max(&mut cur, 32767)?;
            let has_pos = read_bool(&mut cur)?;
            let looked_at_block = if has_pos {
                Some(BlockPos::from_long_189(read_i64(&mut cur)?))
            } else {
                None
            };
            Ok(DecodedClientPacket::TabComplete {
                text,
                looked_at_block,
            })
        }
        0x15 => {
            let _locale = read_string_max(&mut cur, 7)?;
            let view_distance = read_i8(&mut cur)?;
            let chat_mode = read_i8(&mut cur)?;
            let _chat_colors = read_bool(&mut cur)?;
            let skin_parts = read_u8(&mut cur)?;
            Ok(DecodedClientPacket::ClientSettings {
                view_distance,
                chat_mode,
                skin_parts,
            })
        }
        0x16 => Ok(DecodedClientPacket::ClientStatus(read_varint(&mut cur)?)),
        0x17 => {
            let channel = read_string_max(&mut cur, 20)?;
            let pos = cur.position() as usize;
            let data = payload.get(pos..).unwrap_or(&[]).to_vec();
            if data.len() > 32767 {
                return Err(ProtoError::InvalidPacket(format!(
                    "custom payload length {} exceeds max 32767",
                    data.len()
                )));
            }
            Ok(DecodedClientPacket::CustomPayload { channel, data })
        }
        0x18 => {
            let mut target_uuid = [0u8; 16];
            cur.read_exact(&mut target_uuid)?;
            Ok(DecodedClientPacket::Spectate { target_uuid })
        }
        0x19 => {
            let hash = read_string_max(&mut cur, 40)?;
            let status = read_varint(&mut cur)?;
            Ok(DecodedClientPacket::ResourcePackStatus { hash, status })
        }
        _ => Err(ProtoError::UnexpectedPacket(id)),
    }
}

// ============================================================================
// Clientbound Play Packet Encoders (Server -> Client, Protocol 47)
// ============================================================================

pub(crate) fn pkt_keep_alive(id: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(5);
    let _ = write_varint(&mut buf, id);
    WirePacket {
        id: 0x00,
        payload: buf,
    }
}

pub(crate) fn pkt_join_game(
    entity_id: i32,
    gamemode: u8,
    dimension: i8,
    difficulty: u8,
    max_players: u8,
    level_type: &str,
    reduced_debug_info: bool,
) -> WirePacket {
    let mut buf = Vec::with_capacity(32);
    buf.extend_from_slice(&entity_id.to_be_bytes());
    buf.push(gamemode & 0x0B); // Preserve gamemode (0x03) + hardcore flag (0x08) (S01PacketJoinGame.java:56-59)
    buf.push(dimension as u8);
    buf.push(difficulty & 0x03);
    buf.push(max_players);
    let _ = write_string(&mut buf, level_type);
    buf.push(u8::from(reduced_debug_info));
    WirePacket {
        id: 0x01,
        payload: buf,
    }
}

pub(crate) fn pkt_chat(json: &str, position: i8) -> WirePacket {
    let mut buf = Vec::with_capacity(json.len() + 6);
    let _ = write_string(&mut buf, json);
    buf.push(position as u8);
    WirePacket {
        id: 0x02,
        payload: buf,
    }
}

pub(crate) fn pkt_chat_text(text: &str, color: Option<&str>, position: i8) -> WirePacket {
    let json = match color {
        Some(c) => format!(
            r#"{{"text":"{}","color":"{}"}}"#,
            escape_json_str(text),
            escape_json_str(c)
        ),
        None => format!(r#"{{"text":"{}"}}"#, escape_json_str(text)),
    };
    pkt_chat(&json, position)
}

/// Encode vanilla 1.8.9 player chat `S02PacketChat` (`NetHandlerPlayServer.java:669` +
/// `EntityPlayer.getDisplayName()` + `Entity.getHoverEvent()`):
/// `{"translate":"chat.type.text","with":[{"insertion":"<name>","clickEvent":{"action":"suggest_command","value":"/msg <name> "},"hoverEvent":{"action":"show_entity","value":"{id:\"<uuid>\",name:\"<name>\"}"},"text":"<name>"},"<message>"]}`
pub(crate) fn pkt_chat_player(username: &str, uuid_str: &str, message: &str) -> WirePacket {
    let name_json = escape_json_str(username);
    let msg_json = escape_json_str(message);
    let nbt_uuid = uuid_str.replace('"', r#"\""#);
    let nbt_name = username.replace('"', r#"\""#);
    let hover_val = format!(r#"{{id:"{nbt_uuid}",name:"{nbt_name}"}}"#);
    let hover_val_json = escape_json_str(&hover_val);
    let json = format!(
        r#"{{"translate":"chat.type.text","with":[{{"insertion":"{name_json}","clickEvent":{{"action":"suggest_command","value":"/msg {name_json} "}},"hoverEvent":{{"action":"show_entity","value":"{hover_val_json}"}},"text":"{name_json}"}},"{msg_json}"]}}"#,
    );
    pkt_chat(&json, 0)
}

pub(crate) fn pkt_time_update(world_age: i64, time_of_day: i64) -> WirePacket {
    let mut buf = Vec::with_capacity(16);
    buf.extend_from_slice(&world_age.to_be_bytes());
    buf.extend_from_slice(&time_of_day.to_be_bytes());
    WirePacket {
        id: 0x03,
        payload: buf,
    }
}

/// Encode `S03PacketTimeUpdate` (`0x03`) honoring `doDaylightCycle` (`S03PacketTimeUpdate.java:15-24`):
/// when `do_daylight_cycle == false`, `time_of_day` is negated (with `0 -> -1`) so the client freezes sun/moon.
pub(crate) fn pkt_time_update_with_cycle(
    world_age: i64,
    time_of_day: i64,
    do_daylight_cycle: bool,
) -> WirePacket {
    let encoded_time = if do_daylight_cycle {
        time_of_day
    } else {
        let neg = -time_of_day;
        if neg == 0 { -1 } else { neg }
    };
    pkt_time_update(world_age, encoded_time)
}

pub(crate) fn pkt_spawn_position(pos: BlockPos) -> WirePacket {
    WirePacket {
        id: 0x05,
        payload: pos.to_long_189().to_be_bytes().to_vec(),
    }
}

pub(crate) fn pkt_update_health(health: f32, food: i32, saturation: f32) -> WirePacket {
    let mut buf = Vec::with_capacity(13);
    buf.extend_from_slice(&health.to_be_bytes());
    let _ = write_varint(&mut buf, food);
    buf.extend_from_slice(&saturation.to_be_bytes());
    WirePacket {
        id: 0x06,
        payload: buf,
    }
}

pub(crate) fn pkt_respawn(dimension: i32, difficulty: u8, gamemode: u8, level_type: &str) -> WirePacket {
    let mut buf = Vec::with_capacity(24);
    buf.extend_from_slice(&dimension.to_be_bytes());
    buf.push(difficulty & 0x03);
    buf.push(gamemode & 0x03);
    let _ = write_string(&mut buf, level_type);
    WirePacket {
        id: 0x07,
        payload: buf,
    }
}

pub(crate) fn pkt_player_pos_look(x: f64, y: f64, z: f64, yaw: f32, pitch: f32, flags: u8) -> WirePacket {
    let mut buf = Vec::with_capacity(33);
    buf.extend_from_slice(&x.to_be_bytes());
    buf.extend_from_slice(&y.to_be_bytes());
    buf.extend_from_slice(&z.to_be_bytes());
    buf.extend_from_slice(&yaw.to_be_bytes());
    buf.extend_from_slice(&pitch.to_be_bytes());
    buf.push(flags);
    WirePacket {
        id: 0x08,
        payload: buf,
    }
}

pub(crate) fn pkt_held_item_change(slot: i8) -> WirePacket {
    WirePacket {
        id: 0x09,
        payload: vec![slot as u8],
    }
}

pub(crate) fn pkt_entity_animation(entity_id: i32, animation: u8) -> WirePacket {
    let mut buf = Vec::with_capacity(6);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(animation);
    WirePacket {
        id: 0x0B,
        payload: buf,
    }
}

#[inline]
pub(crate) fn encode_fixed_vel(v: f64) -> i16 {
    (v.clamp(-3.9, 3.9) * 8000.0) as i16
}

#[inline]
pub(crate) fn encode_fixed_pos(v: f64) -> i32 {
    (v * 32.0).floor() as i32
}

#[inline]
pub(crate) fn encode_angle_byte(deg: f32) -> i8 {
    ((deg * 256.0 / 360.0).floor() as i32) as i8
}

pub(crate) fn pkt_collect_item(collected_eid: i32, collector_eid: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(10);
    let _ = write_varint(&mut buf, collected_eid);
    let _ = write_varint(&mut buf, collector_eid);
    WirePacket {
        id: 0x0D,
        payload: buf,
    }
}

#[allow(clippy::too_many_arguments)]
/// Encode `S0CPacketSpawnPlayer` (`0x0C`) for LAN multiplayer visibility!
pub(crate) fn pkt_spawn_player(
    entity_id: i32,
    uuid_bytes: &[u8; 16],
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    current_item: i16,
    health: f32,
) -> WirePacket {
    let mut buf = Vec::with_capacity(42);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(uuid_bytes);
    buf.extend_from_slice(&encode_fixed_pos(x).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(y).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(z).to_be_bytes());
    buf.push(encode_angle_byte(yaw) as u8);
    buf.push(encode_angle_byte(pitch) as u8);
    buf.extend_from_slice(&current_item.to_be_bytes());
    // DataWatcher index 6 (float): Health, then 0x7F terminator
    buf.push((3u8 << 5) | 6u8);
    buf.extend_from_slice(&health.to_be_bytes());
    buf.push(0x7F);
    WirePacket {
        id: 0x0C,
        payload: buf,
    }
}

pub(crate) fn pkt_spawn_object(
    entity_id: i32,
    obj_type: u8,
    x: f64,
    y: f64,
    z: f64,
    pitch: f32,
    yaw: f32,
    data: i32,
    vx: f64,
    vy: f64,
    vz: f64,
) -> WirePacket {
    let mut buf = Vec::with_capacity(32);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(obj_type);
    buf.extend_from_slice(&encode_fixed_pos(x).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(y).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(z).to_be_bytes());
    buf.push(encode_angle_byte(pitch) as u8);
    buf.push(encode_angle_byte(yaw) as u8);
    buf.extend_from_slice(&data.to_be_bytes());
    if data > 0 {
        buf.extend_from_slice(&encode_fixed_vel(vx).to_be_bytes());
        buf.extend_from_slice(&encode_fixed_vel(vy).to_be_bytes());
        buf.extend_from_slice(&encode_fixed_vel(vz).to_be_bytes());
    }
    WirePacket {
        id: 0x0E,
        payload: buf,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pkt_spawn_mob(
    entity_id: i32,
    mob_type: u8,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    head_yaw: f32,
    vx: f64,
    vy: f64,
    vz: f64,
    health: f32,
    sheep_color: Option<u8>,
) -> WirePacket {
    let mut buf = Vec::with_capacity(48);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(mob_type);
    buf.extend_from_slice(&encode_fixed_pos(x).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(y).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(z).to_be_bytes());
    buf.push(encode_angle_byte(yaw) as u8);
    buf.push(encode_angle_byte(pitch) as u8);
    buf.push(encode_angle_byte(head_yaw) as u8);
    buf.extend_from_slice(&encode_fixed_vel(vx).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_vel(vy).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_vel(vz).to_be_bytes());
    // DataWatcher: index 0 (Byte entity flags = 0), index 6 (Float health)
    buf.push((0u8 << 5) | 0u8);
    buf.push(0u8);
    buf.push((3u8 << 5) | 6u8);
    buf.extend_from_slice(&health.to_be_bytes());
    if let Some(color) = sheep_color {
        buf.push((0u8 << 5) | 16u8);
        buf.push(color & 0x1F);
    }
    buf.push(127u8); // DataWatcher end marker
    WirePacket {
        id: 0x0F,
        payload: buf,
    }
}

/// Encode `S10PacketSpawnPainting` (`0x10`) with VarInt EID, Motive title, packed `BlockPos`, and horizontal facing `0..=3`.
pub(crate) fn pkt_spawn_painting(
    entity_id: i32,
    title: &str,
    pos: BlockPos,
    direction: u8,
) -> WirePacket {
    let mut buf = Vec::with_capacity(16 + title.len());
    let _ = write_varint(&mut buf, entity_id);
    let _ = write_string(&mut buf, title);
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push(direction & 3);
    WirePacket {
        id: 0x10,
        payload: buf,
    }
}

pub(crate) fn pkt_spawn_xp_orb(entity_id: i32, x: f64, y: f64, z: f64, count: i16) -> WirePacket {
    let mut buf = Vec::with_capacity(20);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(&encode_fixed_pos(x).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(y).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(z).to_be_bytes());
    buf.extend_from_slice(&count.to_be_bytes());
    WirePacket {
        id: 0x11,
        payload: buf,
    }
}

pub(crate) fn pkt_entity_head_look(entity_id: i32, head_yaw: f32) -> WirePacket {
    let mut buf = Vec::with_capacity(6);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(encode_angle_byte(head_yaw) as u8);
    WirePacket {
        id: 0x19,
        payload: buf,
    }
}

/// Encode `S19PacketEntityStatus` (Protocol 47 wire ID `0x1A`).
pub(crate) fn pkt_entity_status(entity_id: i32, status: i8) -> WirePacket {
    let mut buf = Vec::with_capacity(5);
    buf.extend_from_slice(&entity_id.to_be_bytes());
    buf.push(status as u8);
    WirePacket {
        id: 0x1A,
        payload: buf,
    }
}

pub(crate) fn pkt_entity_effect(
    entity_id: i32,
    effect_id: i8,
    amplifier: i8,
    duration: i32,
    hide_particles: bool,
) -> WirePacket {
    let mut buf = Vec::with_capacity(14);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(effect_id as u8);
    buf.push(amplifier as u8);
    let _ = write_varint(&mut buf, duration.min(32767));
    // Vanilla `S1DPacketEntityEffect.java:29`: wire byte `1` = show particles, `0` = hide particles.
    buf.push(u8::from(!hide_particles));
    WirePacket {
        id: 0x1D,
        payload: buf,
    }
}

pub(crate) fn pkt_remove_entity_effect(entity_id: i32, effect_id: i8) -> WirePacket {
    let mut buf = Vec::with_capacity(6);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(effect_id as u8);
    WirePacket {
        id: 0x1E,
        payload: buf,
    }
}

pub(crate) fn pkt_set_experience(bar: f32, level: i32, total_exp: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(14);
    buf.extend_from_slice(&bar.to_be_bytes());
    let _ = write_varint(&mut buf, level);
    let _ = write_varint(&mut buf, total_exp);
    WirePacket {
        id: 0x1F,
        payload: buf,
    }
}

pub(crate) fn pkt_explosion(
    x: f32,
    y: f32,
    z: f32,
    radius: f32,
    affected_blocks: &[(i8, i8, i8)],
    player_motion: [f32; 3],
) -> WirePacket {
    let mut buf = Vec::with_capacity(32 + affected_blocks.len() * 3);
    buf.extend_from_slice(&x.to_be_bytes());
    buf.extend_from_slice(&y.to_be_bytes());
    buf.extend_from_slice(&z.to_be_bytes());
    buf.extend_from_slice(&radius.to_be_bytes());
    buf.extend_from_slice(&(affected_blocks.len() as i32).to_be_bytes());
    for &(dx, dy, dz) in affected_blocks {
        buf.push(dx as u8);
        buf.push(dy as u8);
        buf.push(dz as u8);
    }
    for m in player_motion {
        buf.extend_from_slice(&m.to_be_bytes());
    }
    WirePacket {
        id: 0x27,
        payload: buf,
    }
}

pub(crate) fn pkt_window_property(window_id: u8, property: i16, value: i16) -> WirePacket {
    let mut buf = Vec::with_capacity(5);
    buf.push(window_id);
    buf.extend_from_slice(&property.to_be_bytes());
    buf.extend_from_slice(&value.to_be_bytes());
    WirePacket {
        id: 0x31,
        payload: buf,
    }
}

pub(crate) fn pkt_title_text(action: i32, text_json: &str) -> WirePacket {
    let mut buf = Vec::with_capacity(text_json.len() + 8);
    let _ = write_varint(&mut buf, action);
    let _ = write_string(&mut buf, text_json);
    WirePacket {
        id: 0x45,
        payload: buf,
    }
}

pub(crate) fn pkt_title_times(fade_in: i32, stay: i32, fade_out: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(14);
    let _ = write_varint(&mut buf, 2);
    buf.extend_from_slice(&fade_in.to_be_bytes());
    buf.extend_from_slice(&stay.to_be_bytes());
    buf.extend_from_slice(&fade_out.to_be_bytes());
    WirePacket {
        id: 0x45,
        payload: buf,
    }
}

pub(crate) fn pkt_title_action(action: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(4);
    let _ = write_varint(&mut buf, action);
    WirePacket {
        id: 0x45,
        payload: buf,
    }
}

/// Encode `S43PacketCamera` (`0x43`) setting the spectator's camera target entity ID.
pub(crate) fn pkt_camera(camera_entity_id: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(5);
    let _ = write_varint(&mut buf, camera_entity_id);
    WirePacket {
        id: 0x43,
        payload: buf,
    }
}

pub(crate) fn pkt_entity_velocity(entity_id: i32, vx: f64, vy: f64, vz: f64) -> WirePacket {
    let mut buf = Vec::with_capacity(11);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(&encode_fixed_vel(vx).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_vel(vy).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_vel(vz).to_be_bytes());
    WirePacket {
        id: 0x12,
        payload: buf,
    }
}

/// Encode `S20PacketEntityProperties` (`0x20`) updating `generic.maxHealth` (e.g. Health Boost effect 21).
pub(crate) fn pkt_entity_max_health(entity_id: i32, max_health: f64) -> WirePacket {
    let mut buf = Vec::with_capacity(40);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(&1i32.to_be_bytes()); // property count = 1
    let _ = write_string(&mut buf, "generic.maxHealth");
    buf.extend_from_slice(&max_health.to_be_bytes());
    let _ = write_varint(&mut buf, 0); // 0 modifiers (base value already includes Health Boost)
    WirePacket {
        id: 0x20,
        payload: buf,
    }
}

/// Vanilla 1.8.9 `Potion.moveSpeed` (`1`) attribute modifier UUID (`91AEAA56-376B-4498-935B-2F7F68070635`).
pub(crate) const SPEED_MODIFIER_UUID: [u8; 16] = [
    0x91, 0xAE, 0xAA, 0x56, 0x37, 0x6B, 0x44, 0x98,
    0x93, 0x5B, 0x2F, 0x7F, 0x68, 0x07, 0x06, 0x35,
];

/// Vanilla 1.8.9 `Potion.moveSlowdown` (`2`) attribute modifier UUID (`7107DE5E-7CE8-4030-940E-514C1F160890`).
pub(crate) const SLOWNESS_MODIFIER_UUID: [u8; 16] = [
    0x71, 0x07, 0xDE, 0x5E, 0x7C, 0xE8, 0x40, 0x30,
    0x94, 0x0E, 0x51, 0x4C, 0x1F, 0x16, 0x08, 0x90,
];

/// Encode `S20PacketEntityProperties` (`0x20`) updating `generic.movementSpeed`
/// with exact vanilla 1.8.9 Speed (`1`) and Slowness (`2`) modifiers (`Potion.java:26,30`).
pub(crate) fn pkt_entity_movement_speed(
    entity_id: i32,
    base_speed: f64,
    speed_amp_opt: Option<u8>,
    slow_amp_opt: Option<u8>,
    sprinting: bool,
) -> WirePacket {
    let mod_count = i32::from(speed_amp_opt.is_some()) + i32::from(slow_amp_opt.is_some()) + i32::from(sprinting);
    let mut buf = Vec::with_capacity(48 + (mod_count as usize) * 25);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(&1i32.to_be_bytes()); // property count = 1
    let _ = write_string(&mut buf, "generic.movementSpeed");
    buf.extend_from_slice(&base_speed.to_be_bytes());
    let _ = write_varint(&mut buf, mod_count);
    if sprinting {
        buf.extend_from_slice(&valkyria_physics::PlayerPhysicsState::SPRINT_SPEED_UUID);
        buf.extend_from_slice(&f64::from(0.3_f32).to_be_bytes());
        buf.push(2u8);
    }
    if let Some(amp) = speed_amp_opt {
        let amount = f64::from(0.2_f32) * (f64::from(amp) + 1.0);
        buf.extend_from_slice(&SPEED_MODIFIER_UUID);
        buf.extend_from_slice(&amount.to_be_bytes());
        buf.push(2u8); // operation 2: multiply total
    }
    if let Some(amp) = slow_amp_opt {
        let amount = f64::from(-0.15_f32) * (f64::from(amp) + 1.0);
        buf.extend_from_slice(&SLOWNESS_MODIFIER_UUID);
        buf.extend_from_slice(&amount.to_be_bytes());
        buf.push(2u8); // operation 2: multiply total
    }
    WirePacket {
        id: 0x20,
        payload: buf,
    }
}

pub(crate) fn pkt_destroy_entities(ids: &[i32]) -> WirePacket {
    let mut buf = Vec::with_capacity(5 + ids.len() * 5);
    let _ = write_varint(&mut buf, ids.len() as i32);
    for &id in ids {
        let _ = write_varint(&mut buf, id);
    }
    WirePacket {
        id: 0x13,
        payload: buf,
    }
}

pub(crate) fn pkt_entity_rel_move(
    entity_id: i32,
    dx: i8,
    dy: i8,
    dz: i8,
    on_ground: bool,
) -> WirePacket {
    let mut buf = Vec::with_capacity(9);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(dx as u8);
    buf.push(dy as u8);
    buf.push(dz as u8);
    buf.push(u8::from(on_ground));
    WirePacket {
        id: 0x15,
        payload: buf,
    }
}

pub(crate) fn pkt_entity_look(
    entity_id: i32,
    yaw: f32,
    pitch: f32,
    on_ground: bool,
) -> WirePacket {
    let mut buf = Vec::with_capacity(8);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(encode_angle_byte(yaw) as u8);
    buf.push(encode_angle_byte(pitch) as u8);
    buf.push(u8::from(on_ground));
    WirePacket {
        id: 0x16,
        payload: buf,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pkt_entity_look_move(
    entity_id: i32,
    dx: i8,
    dy: i8,
    dz: i8,
    yaw: f32,
    pitch: f32,
    on_ground: bool,
) -> WirePacket {
    let mut buf = Vec::with_capacity(11);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(dx as u8);
    buf.push(dy as u8);
    buf.push(dz as u8);
    buf.push(encode_angle_byte(yaw) as u8);
    buf.push(encode_angle_byte(pitch) as u8);
    buf.push(u8::from(on_ground));
    WirePacket {
        id: 0x17,
        payload: buf,
    }
}

pub(crate) fn pkt_entity_teleport(
    entity_id: i32,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    on_ground: bool,
) -> WirePacket {
    let mut buf = Vec::with_capacity(20);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(&encode_fixed_pos(x).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(y).to_be_bytes());
    buf.extend_from_slice(&encode_fixed_pos(z).to_be_bytes());
    buf.push(encode_angle_byte(yaw) as u8);
    buf.push(encode_angle_byte(pitch) as u8);
    buf.push(u8::from(on_ground));
    WirePacket {
        id: 0x18,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` setting DataWatcher index 10 (`EntityItem` ItemStack, type 5).
pub(crate) fn pkt_entity_metadata_item(entity_id: i32, item: &ItemStack) -> WirePacket {
    let mut buf = Vec::with_capacity(20);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((5u8 << 5) | 10u8); // type 5 (ItemStack), index 10
    let _ = write_item_stack(&mut buf, Some(item));
    buf.push(127u8); // DataWatcher end marker
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` setting DataWatcher index 8 (`EntityFireworkRocket` ItemStack, type 5).
pub(crate) fn pkt_entity_metadata_firework(entity_id: i32, item: &ItemStack) -> WirePacket {
    let mut buf = Vec::with_capacity(24);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((5u8 << 5) | 8u8); // type 5 (ItemStack), index 8
    let _ = write_item_stack(&mut buf, Some(item));
    buf.push(127u8); // DataWatcher end marker
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` for `EntityItemFrame` (`Object(71)`):
/// DW index 8 = ItemStack (`(5 << 5) | 8 = 0xA8`, `-1i16` if `None`),
/// DW index 9 = Byte rotation (`(0 << 5) | 9 = 0x09`, `rotation % 8`), terminator `127`.
pub(crate) fn pkt_entity_metadata_item_frame(
    entity_id: i32,
    item: Option<&ItemStack>,
    rotation: u8,
) -> WirePacket {
    let mut buf = Vec::with_capacity(24);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((5u8 << 5) | 8u8); // type 5 (ItemStack), index 8 (0xA8)
    let _ = write_item_stack(&mut buf, item);
    buf.push((0u8 << 5) | 9u8); // type 0 (Byte), index 9 (0x09)
    buf.push(rotation % 8);
    buf.push(127u8); // DataWatcher end marker
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating living entity HP (index 6, Float type 3).
pub(crate) fn pkt_entity_metadata_health(entity_id: i32, health: f32) -> WirePacket {
    let mut buf = Vec::with_capacity(12);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((3u8 << 5) | 6u8); // type 3 (Float), index 6
    buf.extend_from_slice(&health.to_be_bytes());
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating sheep wool/sheared byte (index 16, Byte type 0).
pub(crate) fn pkt_entity_metadata_sheep(entity_id: i32, color: u8, sheared: bool) -> WirePacket {
    let mut buf = Vec::with_capacity(8);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((0u8 << 5) | 16u8); // type 0 (Byte), index 16
    buf.push((color & 0x0F) | if sheared { 0x10 } else { 0 });
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating ageable mob age byte (index 12, Byte type 0: `< 0` = baby).
pub(crate) fn pkt_entity_metadata_age(entity_id: i32, age_byte: i8) -> WirePacket {
    let mut buf = Vec::with_capacity(8);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((0u8 << 5) | 12u8); // type 0 (Byte), index 12
    buf.push(age_byte as u8);
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating tameable flags (index 16, Byte: 0x01 sitting | 0x04 tamed)
/// and optional owner UUID string (index 17, String type 4).
pub(crate) fn pkt_entity_metadata_tameable(
    entity_id: i32,
    tamed: bool,
    sitting: bool,
    owner_uuid: Option<&str>,
) -> WirePacket {
    let mut buf = Vec::with_capacity(48);
    let _ = write_varint(&mut buf, entity_id);
    let flags = (if tamed { 0x04 } else { 0 }) | (if sitting { 0x01 } else { 0 });
    buf.push((0u8 << 5) | 16u8); // type 0 (Byte), index 16
    buf.push(flags);
    if let Some(uuid) = owner_uuid {
        buf.push((4u8 << 5) | 17u8); // type 4 (String), index 17
        let _ = write_string(&mut buf, uuid);
    }
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating Wolf collar color (index 20, Byte type 0).
pub(crate) fn pkt_entity_metadata_wolf_collar(entity_id: i32, collar_color: u8) -> WirePacket {
    let mut buf = Vec::with_capacity(8);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((0u8 << 5) | 20u8); // type 0 (Byte), index 20
    buf.push(collar_color & 0x0F);
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating CustomName (index 2, String type 4) & AlwaysShow (index 3, Byte).
pub(crate) fn pkt_entity_metadata_custom_name(entity_id: i32, name: &str) -> WirePacket {
    pkt_entity_metadata_custom_name_visible(entity_id, name, false)
}

/// Encode `S1CPacketEntityMetadata` updating CustomName (index 2, String type 4) & explicit AlwaysShow (index 3, Byte).
pub(crate) fn pkt_entity_metadata_custom_name_visible(
    entity_id: i32,
    name: &str,
    always_show: bool,
) -> WirePacket {
    let mut buf = Vec::with_capacity(name.len() + 16);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((4u8 << 5) | 2u8); // type 4 (String), index 2
    let _ = write_string(&mut buf, name);
    buf.push((0u8 << 5) | 3u8); // type 0 (Byte), index 3
    buf.push(u8::from(always_show));
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` for `EntityHorse` (`EntityHorse.java:118-123`):
/// index 16 = Int flags (`0x02` tamed | `0x04` saddled | `0x08` chested),
/// index 19 = Byte horse_type, index 20 = Int variant, index 21 = String owner_uuid, index 22 = Int armor.
pub(crate) fn pkt_entity_metadata_horse(
    entity_id: i32,
    flags: i32,
    horse_type: u8,
    variant: i32,
    owner_uuid: &str,
    armor: i32,
) -> WirePacket {
    let mut buf = Vec::with_capacity(32 + owner_uuid.len());
    let _ = write_varint(&mut buf, entity_id);
    buf.push((2u8 << 5) | 16u8); // type 2 (Int), index 16
    buf.extend_from_slice(&flags.to_be_bytes());
    buf.push((0u8 << 5) | 19u8); // type 0 (Byte), index 19
    buf.push(horse_type);
    buf.push((2u8 << 5) | 20u8); // type 2 (Int), index 20
    buf.extend_from_slice(&variant.to_be_bytes());
    buf.push((4u8 << 5) | 21u8); // type 4 (String), index 21
    let _ = write_string(&mut buf, owner_uuid);
    buf.push((2u8 << 5) | 22u8); // type 2 (Int), index 22
    buf.extend_from_slice(&armor.to_be_bytes());
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating entity air supply (index 1, Short type 1).
pub(crate) fn pkt_entity_metadata_air(entity_id: i32, air: i16) -> WirePacket {
    let mut buf = Vec::with_capacity(10);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((1u8 << 5) | 1u8); // type 1 (Short), index 1
    buf.extend_from_slice(&air.to_be_bytes());
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating player absorption hearts (index 17, Float type 3).
pub(crate) fn pkt_entity_metadata_absorption(entity_id: i32, absorption: f32) -> WirePacket {
    let mut buf = Vec::with_capacity(12);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((3u8 << 5) | 17u8); // type 3 (Float), index 17
    buf.extend_from_slice(&absorption.to_be_bytes());
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating Pig saddled flag (index 16, Byte type 0).
pub(crate) fn pkt_entity_metadata_pig_saddled(entity_id: i32, saddled: bool) -> WirePacket {
    let mut buf = Vec::with_capacity(8);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((0u8 << 5) | 16u8); // type 0 (Byte), index 16
    buf.push(u8::from(saddled));
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S25PacketBlockBreakAnim` (`0x25`): broadcast block break crack stage (`0..=9`, or `-1` to clear).
pub(crate) fn pkt_block_break_anim(entity_id: i32, pos: BlockPos, stage: i8) -> WirePacket {
    let mut buf = Vec::with_capacity(14);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push(stage as u8);
    WirePacket {
        id: 0x25,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating entity status flags (index 0, Byte: `0x01` = on_fire, `0x20` = invisible).
pub(crate) fn pkt_entity_metadata_flags(entity_id: i32, flags: u8) -> WirePacket {
    let mut buf = Vec::with_capacity(8);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(0u8); // type 0 (Byte), index 0
    buf.push(flags);
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` setting a single Byte DataWatcher entry (e.g. Enderman screaming / Ocelot cat_type index 18).
pub(crate) fn pkt_entity_metadata_byte(entity_id: i32, index: u8, value: u8) -> WirePacket {
    let mut buf = Vec::with_capacity(8);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(index & 0x1F); // type 0 (Byte), index
    buf.push(value);
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` for `EntityArmorStand` (`EntityArmorStand.java:74-81`):
/// index 0 = Byte flags (`0x20` invisible),
/// index 10 = Byte armor stand flags (`0x01` small | `0x02` no_gravity | `0x04` show_arms | `0x08` no_base_plate | `0x10` marker),
/// indices 11..=16 = Rotation (type 7, 3 big-endian f32s) for Head/Body/LeftArm/RightArm/LeftLeg/RightLeg.
pub(crate) fn pkt_entity_metadata_armor_stand(ast: &ServerArmorStand) -> WirePacket {
    let mut buf = Vec::with_capacity(96);
    let _ = write_varint(&mut buf, ast.entity_id);
    // Always emit DataWatcher index 0 (Byte entity flags) so toggling Invisible:0b restores visibility
    // on clients (`EntityArmorStand.java:547-550`).
    buf.push(0u8); // type 0 (Byte), index 0
    buf.push(if ast.invisible { 0x20u8 } else { 0u8 });
    let flags = u8::from(ast.small)
        | (u8::from(ast.no_gravity) << 1)
        | (u8::from(ast.show_arms) << 2)
        | (u8::from(ast.no_base_plate) << 3)
        | (u8::from(ast.marker) << 4);
    buf.push(10u8); // type 0 (Byte), index 10
    buf.push(flags);
    for (idx, rot) in [
        (11u8, ast.head_pose),
        (12u8, ast.body_pose),
        (13u8, ast.left_arm_pose),
        (14u8, ast.right_arm_pose),
        (15u8, ast.left_leg_pose),
        (16u8, ast.right_leg_pose),
    ] {
        buf.push((7u8 << 5) | idx); // type 7 (Rotations), index 11..=16
        buf.extend_from_slice(&rot[0].to_be_bytes());
        buf.extend_from_slice(&rot[1].to_be_bytes());
        buf.extend_from_slice(&rot[2].to_be_bytes());
    }
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` for Minecart custom display tile (`EntityMinecart.java:101-103`):
/// index 20 = Int `(block_id & 0xFFFF) | ((meta & 0xFFFF) << 16)`,
/// index 21 = Int `display_offset`, index 22 = Byte `1` (`CustomDisplayTile`).
pub(crate) fn pkt_entity_metadata_minecart_display(
    entity_id: i32,
    display_tile: i32,
    display_data: i32,
    display_offset: i32,
) -> WirePacket {
    let mut buf = Vec::with_capacity(24);
    let _ = write_varint(&mut buf, entity_id);
    let packed = (display_tile & 0xFFFF) | ((display_data & 0xFFFF) << 16);
    buf.push((2u8 << 5) | 20u8); // type 2 (Int), index 20
    buf.extend_from_slice(&packed.to_be_bytes());
    buf.push((2u8 << 5) | 21u8); // type 2 (Int), index 21
    buf.extend_from_slice(&display_offset.to_be_bytes());
    buf.push(22u8); // type 0 (Byte), index 22
    buf.push(1u8);
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` updating Boat / Minecart hit wobble & damage accumulator
/// (`EntityMinecart.java:690-715`, `EntityBoat.java:365-387`):
/// index 17 = Int (`shaking_power` / `timeSinceHit`), index 18 = Int (`shaking_dir` / `forwardDirection`),
/// index 19 = Float (`damage_taken`).
pub(crate) fn pkt_entity_metadata_vehicle_wobble(
    entity_id: i32,
    shaking_power: i32,
    shaking_dir: i32,
    damage_taken: f32,
) -> WirePacket {
    let mut buf = Vec::with_capacity(24);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((2u8 << 5) | 17u8); // type 2 (Int), index 17
    buf.extend_from_slice(&shaking_power.to_be_bytes());
    buf.push((2u8 << 5) | 18u8); // type 2 (Int), index 18
    buf.extend_from_slice(&shaking_dir.to_be_bytes());
    buf.push((3u8 << 5) | 19u8); // type 3 (Float), index 19
    buf.extend_from_slice(&damage_taken.to_be_bytes());
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S04PacketEntityEquipment` (`0x04`): slot 0 = held item, 1..=4 = boots..helmet.
pub(crate) fn pkt_entity_equipment(entity_id: i32, slot: i16, item: Option<&ItemStack>) -> WirePacket {
    let mut buf = Vec::with_capacity(16);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(&slot.to_be_bytes());
    let _ = write_item_stack(&mut buf, item);
    WirePacket {
        id: 0x04,
        payload: buf,
    }
}

/// Encode `S0APacketUseBed` (`0x0A`).
pub(crate) fn pkt_use_bed(entity_id: i32, pos: BlockPos) -> WirePacket {
    let mut buf = Vec::with_capacity(13);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    WirePacket {
        id: 0x0A,
        payload: buf,
    }
}

/// Encode `S1BPacketEntityAttach` (`0x1B`): `vehicle_id == -1` dismounts.
pub(crate) fn pkt_entity_attach(entity_id: i32, vehicle_id: i32, leash: bool) -> WirePacket {
    let mut buf = Vec::with_capacity(9);
    buf.extend_from_slice(&entity_id.to_be_bytes());
    buf.extend_from_slice(&vehicle_id.to_be_bytes());
    buf.push(u8::from(leash));
    WirePacket {
        id: 0x1B,
        payload: buf,
    }
}

/// Encode `S3FPacketCustomPayload` (`0x3F`).
pub(crate) fn pkt_custom_payload(channel: &str, data: &[u8]) -> WirePacket {
    let mut buf = Vec::with_capacity(channel.len() + 5 + data.len());
    let _ = write_string(&mut buf, channel);
    buf.extend_from_slice(data);
    WirePacket {
        id: 0x3F,
        payload: buf,
    }
}

/// Encode `S3FPacketCustomPayload` (`MC|TrList`) matching `decode_s3f_trade_list` in `packets.rs`.
pub(crate) fn pkt_trade_list(window_id: i32, offers: &[MerchantTrade]) -> WirePacket {
    let mut data = Vec::with_capacity(16 + offers.len() * 32);
    data.extend_from_slice(&window_id.to_be_bytes());
    data.push(offers.len().min(255) as u8);
    for offer in offers.iter().take(255) {
        let _ = write_item_stack(&mut data, Some(&offer.buy_a));
        let _ = write_item_stack(&mut data, Some(&offer.sell));
        if let Some(ref buy_b) = offer.buy_b {
            data.push(1u8);
            let _ = write_item_stack(&mut data, Some(buy_b));
        } else {
            data.push(0u8);
        }
        data.push(u8::from(offer.uses >= offer.max_uses));
        data.extend_from_slice(&offer.uses.to_be_bytes());
        data.extend_from_slice(&offer.max_uses.to_be_bytes());
    }
    pkt_custom_payload("MC|TrList", &data)
}

pub(crate) fn pkt_chunk_data(chunk: &ChunkColumnData, has_sky: bool) -> WirePacket {
    let (bitmask, data_len) = chunk.s21_bitmask_and_len(has_sky);
    let mut buf = Vec::with_capacity(16 + data_len);
    buf.extend_from_slice(&chunk.chunk_x.to_be_bytes());
    buf.extend_from_slice(&chunk.chunk_z.to_be_bytes());
    buf.push(1u8); // ground_up = true
    buf.extend_from_slice(&bitmask.to_be_bytes());
    let _ = write_varint(&mut buf, data_len as i32);
    let encoded_mask = chunk.encode_s21_into(has_sky, &mut buf);
    debug_assert_eq!(encoded_mask, bitmask);
    WirePacket {
        id: 0x21,
        payload: buf,
    }
}

/// Encode vanilla 1.8.9 `S26PacketMapChunkBulk` (`0x26`, `S26PacketMapChunkBulk.java:57-70`)
/// directly from loaded chunks into a single pre-sized payload buffer (zero per-chunk `Vec<u8>`
/// allocations and zero redundant copy).
pub(crate) fn pkt_map_chunk_bulk_chunks(chunks: &[&ChunkColumnData], has_sky: bool) -> WirePacket {
    let mut data_bytes = 0usize;
    let mut meta: Vec<(i32, i32, u16)> = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let (bitmask, len) = chunk.s21_bitmask_and_len(has_sky);
        meta.push((chunk.chunk_x, chunk.chunk_z, bitmask));
        data_bytes += len;
    }
    let mut buf = Vec::with_capacity(6 + chunks.len() * 10 + data_bytes);
    buf.push(u8::from(has_sky));
    let _ = write_varint(&mut buf, chunks.len() as i32);
    for &(cx, cz, bitmask) in &meta {
        buf.extend_from_slice(&cx.to_be_bytes());
        buf.extend_from_slice(&cz.to_be_bytes());
        buf.extend_from_slice(&bitmask.to_be_bytes());
    }
    for chunk in chunks {
        let _ = chunk.encode_s21_into(has_sky, &mut buf);
    }
    WirePacket {
        id: 0x26,
        payload: buf,
    }
}

/// Encode vanilla 1.8.9 `S26PacketMapChunkBulk` (`0x26`, `S26PacketMapChunkBulk.java:57-70`):
/// `skyLightSent: bool`, `count: VarInt`, per-column `(cx: i32, cz: i32, bitmask: u16)`,
/// followed by raw concatenated `S21` chunk column payloads (`ground_up = true`).
#[cfg(test)]
pub(crate) fn pkt_map_chunk_bulk(chunks: &[(i32, i32, u16, Vec<u8>)], has_sky: bool) -> WirePacket {
    let data_bytes: usize = chunks.iter().map(|(_, _, _, d)| d.len()).sum();
    let mut buf = Vec::with_capacity(6 + chunks.len() * 10 + data_bytes);
    buf.push(u8::from(has_sky));
    let _ = write_varint(&mut buf, chunks.len() as i32);
    for &(cx, cz, bitmask, _) in chunks {
        buf.extend_from_slice(&cx.to_be_bytes());
        buf.extend_from_slice(&cz.to_be_bytes());
        buf.extend_from_slice(&bitmask.to_be_bytes());
    }
    for (_, _, _, data) in chunks {
        buf.extend_from_slice(data);
    }
    WirePacket {
        id: 0x26,
        payload: buf,
    }
}

pub(crate) fn pkt_chunk_unload(chunk_x: i32, chunk_z: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(12);
    buf.extend_from_slice(&chunk_x.to_be_bytes());
    buf.extend_from_slice(&chunk_z.to_be_bytes());
    buf.push(1u8); // ground_up = true
    buf.extend_from_slice(&0u16.to_be_bytes()); // bitmask = 0 signals unload in 1.8.9
    let _ = write_varint(&mut buf, 0);
    WirePacket {
        id: 0x21,
        payload: buf,
    }
}

pub(crate) fn pkt_block_change(pos: BlockPos, state_id: u16) -> WirePacket {
    let mut buf = Vec::with_capacity(13);
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    let _ = write_varint(&mut buf, i32::from(state_id));
    WirePacket {
        id: 0x23,
        payload: buf,
    }
}

pub(crate) fn pkt_block_action(pos: BlockPos, byte1: u8, byte2: u8, block_id: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(14);
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push(byte1);
    buf.push(byte2);
    let _ = write_varint(&mut buf, block_id & 4095);
    WirePacket {
        id: 0x24,
        payload: buf,
    }
}

pub(crate) fn pkt_effect(effect_id: i32, pos: BlockPos, data: i32, disable_relative_volume: bool) -> WirePacket {
    let mut buf = Vec::with_capacity(17);
    buf.extend_from_slice(&effect_id.to_be_bytes());
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.extend_from_slice(&data.to_be_bytes());
    buf.push(u8::from(disable_relative_volume));
    WirePacket {
        id: 0x28,
        payload: buf,
    }
}

pub(crate) fn pkt_sound_effect(
    sound_name: &str,
    x: f64,
    y: f64,
    z: f64,
    volume: f32,
    pitch: f32,
) -> WirePacket {
    let mut buf = Vec::with_capacity(sound_name.len() + 24);
    let _ = write_string(&mut buf, sound_name);
    buf.extend_from_slice(&((x * 8.0) as i32).to_be_bytes());
    buf.extend_from_slice(&((y * 8.0) as i32).to_be_bytes());
    buf.extend_from_slice(&((z * 8.0) as i32).to_be_bytes());
    buf.extend_from_slice(&volume.to_be_bytes());
    buf.push((pitch * 63.0).clamp(0.0, 255.0) as u8);
    WirePacket {
        id: 0x29,
        payload: buf,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pkt_particles(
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
    extra_args: &[i32],
) -> WirePacket {
    let mut buf = Vec::with_capacity(40 + extra_args.len() * 5);
    buf.extend_from_slice(&particle_id.to_be_bytes());
    buf.push(u8::from(long_distance));
    buf.extend_from_slice(&x.to_be_bytes());
    buf.extend_from_slice(&y.to_be_bytes());
    buf.extend_from_slice(&z.to_be_bytes());
    buf.extend_from_slice(&offset_x.to_be_bytes());
    buf.extend_from_slice(&offset_y.to_be_bytes());
    buf.extend_from_slice(&offset_z.to_be_bytes());
    buf.extend_from_slice(&particle_data.to_be_bytes());
    buf.extend_from_slice(&count.to_be_bytes());
    for &arg in extra_args {
        let _ = write_varint(&mut buf, arg);
    }
    WirePacket {
        id: 0x2A,
        payload: buf,
    }
}

pub(crate) fn pkt_change_game_state(reason: u8, value: f32) -> WirePacket {
    let mut buf = Vec::with_capacity(5);
    buf.push(reason);
    buf.extend_from_slice(&value.to_be_bytes());
    WirePacket {
        id: 0x2B,
        payload: buf,
    }
}

pub(crate) fn pkt_open_window(
    window_id: u8,
    window_type: &str,
    title_json: &str,
    slot_count: u8,
) -> WirePacket {
    let mut buf = Vec::with_capacity(window_type.len() + title_json.len() + 8);
    buf.push(window_id);
    let _ = write_string(&mut buf, window_type);
    let _ = write_string(&mut buf, title_json);
    buf.push(slot_count);
    WirePacket {
        id: 0x2D,
        payload: buf,
    }
}

/// Encode `S2DPacketOpenWindow` (`0x2D`) for `"EntityHorse"` with trailing `entity_id: i32` (C-P0-3).
pub(crate) fn pkt_open_window_horse(
    window_id: u8,
    title_json: &str,
    slot_count: u8,
    entity_id: i32,
) -> WirePacket {
    let mut pkt = pkt_open_window(window_id, "EntityHorse", title_json, slot_count);
    pkt.payload.extend_from_slice(&entity_id.to_be_bytes());
    pkt
}

/// Encode `S2EPacketCloseWindow` (`0x2E`).
pub(crate) fn pkt_close_window(window_id: u8) -> WirePacket {
    WirePacket {
        id: 0x2E,
        payload: vec![window_id],
    }
}

pub(crate) fn pkt_set_slot(window_id: i8, slot: i16, item: Option<&ItemStack>) -> WirePacket {
    let mut buf = Vec::with_capacity(16);
    buf.push(window_id as u8);
    buf.extend_from_slice(&slot.to_be_bytes());
    let _ = write_item_stack(&mut buf, item);
    WirePacket {
        id: 0x2F,
        payload: buf,
    }
}

pub(crate) fn pkt_window_items(window_id: u8, items: &[Option<ItemStack>]) -> WirePacket {
    let mut buf = Vec::with_capacity(3 + items.len() * 4);
    buf.push(window_id);
    buf.extend_from_slice(&(items.len() as i16).to_be_bytes());
    for slot in items {
        let _ = write_item_stack(&mut buf, slot.as_ref());
    }
    WirePacket {
        id: 0x30,
        payload: buf,
    }
}

pub(crate) fn pkt_confirm_transaction(window_id: u8, action_number: i16, accepted: bool) -> WirePacket {
    let mut buf = Vec::with_capacity(4);
    buf.push(window_id);
    buf.extend_from_slice(&action_number.to_be_bytes());
    buf.push(u8::from(accepted));
    WirePacket {
        id: 0x32,
        payload: buf,
    }
}

pub(crate) fn pkt_update_sign(pos: BlockPos, lines_json: &[String; 4]) -> WirePacket {
    let mut buf = Vec::with_capacity(64);
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    for line in lines_json {
        let _ = write_string(&mut buf, line);
    }
    WirePacket {
        id: 0x33,
        payload: buf,
    }
}

/// Encode `S34PacketMaps` (`0x34`) with a full 128×128 sampled surface color grid.
pub(crate) fn pkt_map_data(
    map_id: i32,
    scale: i8,
    icons: &[(u8, i8, i8)],
    columns: u8,
    rows: u8,
    x: u8,
    z: u8,
    colors: &[u8],
) -> WirePacket {
    let mut buf = Vec::with_capacity(16 + icons.len() * 3 + colors.len());
    let _ = write_varint(&mut buf, map_id);
    buf.push(scale as u8);
    let _ = write_varint(&mut buf, icons.len() as i32);
    for &(dir_type, ix, iz) in icons {
        buf.push(dir_type);
        buf.push(ix as u8);
        buf.push(iz as u8);
    }
    buf.push(columns);
    if columns > 0 {
        buf.push(rows);
        buf.push(x);
        buf.push(z);
        let _ = write_varint(&mut buf, colors.len() as i32);
        buf.extend_from_slice(colors);
    }
    WirePacket {
        id: 0x34,
        payload: buf,
    }
}

pub(crate) fn pkt_update_tile_entity(pos: BlockPos, action: u8, nbt: Option<&NbtCompound>) -> WirePacket {
    let mut buf = Vec::with_capacity(32);
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push(action);
    let _ = write_optional_nbt(&mut buf, nbt);
    WirePacket {
        id: 0x35,
        payload: buf,
    }
}

pub(crate) fn pkt_sign_editor_open(pos: BlockPos) -> WirePacket {
    WirePacket {
        id: 0x36,
        payload: pos.to_long_189().to_be_bytes().to_vec(),
    }
}

pub(crate) fn pkt_statistics(stats: &[(&str, i32)]) -> WirePacket {
    let mut buf = Vec::with_capacity(32);
    let _ = write_varint(&mut buf, stats.len() as i32);
    for &(name, value) in stats {
        let _ = write_string(&mut buf, name);
        let _ = write_varint(&mut buf, value);
    }
    WirePacket {
        id: 0x37,
        payload: buf,
    }
}

pub(crate) fn pkt_player_list_add(players: &[(&[u8; 16], &str, u8, i32)]) -> WirePacket {
    let mut buf = Vec::with_capacity(32 * players.len() + 8);
    let _ = write_varint(&mut buf, 0); // ADD_PLAYER
    let _ = write_varint(&mut buf, players.len() as i32);
    for &(uuid, name, gamemode, ping) in players {
        buf.extend_from_slice(uuid);
        let _ = write_string(&mut buf, name);
        let _ = write_varint(&mut buf, 0); // 0 profile properties
        let _ = write_varint(&mut buf, i32::from(gamemode & 0x03));
        let _ = write_varint(&mut buf, ping);
        buf.push(0); // no custom display name
    }
    WirePacket {
        id: 0x38,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` (`0x1C`) setting a single String DataWatcher entry (type 4).
pub(crate) fn pkt_entity_metadata_string(entity_id: i32, index: u8, val: &str) -> WirePacket {
    let mut buf = Vec::with_capacity(12 + val.len());
    let _ = write_varint(&mut buf, entity_id);
    buf.push((4u8 << 5) | (index & 0x1F)); // type 4 = String
    let _ = write_string(&mut buf, val);
    buf.push(0x7F);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

pub(crate) fn pkt_player_list_gamemode(uuid: &[u8; 16], gamemode: u8) -> WirePacket {
    let mut buf = Vec::with_capacity(24);
    let _ = write_varint(&mut buf, 1); // UPDATE_GAMEMODE
    let _ = write_varint(&mut buf, 1);
    buf.extend_from_slice(uuid);
    let _ = write_varint(&mut buf, i32::from(gamemode & 0x03));
    WirePacket {
        id: 0x38,
        payload: buf,
    }
}

/// Encode `S38PacketPlayerListItem` (`0x38`) action `2` (`UPDATE_LATENCY`, `ServerConfigurationManager.java:499`).
pub(crate) fn pkt_player_list_latency(players: &[(&[u8; 16], i32)]) -> WirePacket {
    let mut buf = Vec::with_capacity(24 * players.len() + 8);
    let _ = write_varint(&mut buf, 2); // UPDATE_LATENCY
    let _ = write_varint(&mut buf, players.len() as i32);
    for &(uuid, ping) in players {
        buf.extend_from_slice(uuid);
        let _ = write_varint(&mut buf, ping.max(0));
    }
    WirePacket {
        id: 0x38,
        payload: buf,
    }
}

pub(crate) fn pkt_player_list_remove(uuid: &[u8; 16]) -> WirePacket {
    let mut buf = Vec::with_capacity(20);
    let _ = write_varint(&mut buf, 4); // REMOVE_PLAYER
    let _ = write_varint(&mut buf, 1);
    buf.extend_from_slice(uuid);
    WirePacket {
        id: 0x38,
        payload: buf,
    }
}

pub(crate) fn pkt_player_abilities(gamemode: u8, is_flying: bool) -> WirePacket {
    pkt_player_abilities_full(gamemode, is_flying, 0.05, 0.1)
}

pub(crate) fn pkt_player_abilities_full(
    gamemode: u8,
    is_flying: bool,
    fly_speed: f32,
    walk_speed: f32,
) -> WirePacket {
    let flags = abilities_flags_for_gamemode(gamemode, is_flying);
    let mut buf = Vec::with_capacity(9);
    buf.push(flags);
    buf.extend_from_slice(&fly_speed.to_be_bytes());
    buf.extend_from_slice(&walk_speed.to_be_bytes());
    WirePacket {
        id: 0x39,
        payload: buf,
    }
}

pub(crate) fn pkt_tab_complete(matches: &[String]) -> WirePacket {
    let mut buf = Vec::with_capacity(16 + matches.len() * 12);
    let _ = write_varint(&mut buf, matches.len() as i32);
    for m in matches {
        let _ = write_string(&mut buf, m);
    }
    WirePacket {
        id: 0x3A,
        payload: buf,
    }
}

pub(crate) fn pkt_brand(brand: &str) -> WirePacket {
    let mut buf = Vec::with_capacity(32);
    let _ = write_string(&mut buf, "MC|Brand");
    let _ = write_string(&mut buf, brand);
    WirePacket {
        id: 0x3F,
        payload: buf,
    }
}

pub(crate) fn pkt_disconnect(reason_json: &str) -> WirePacket {
    let mut buf = Vec::with_capacity(reason_json.len() + 5);
    let _ = write_string(&mut buf, reason_json);
    WirePacket {
        id: 0x40,
        payload: buf,
    }
}

pub(crate) fn pkt_server_difficulty(difficulty: u8) -> WirePacket {
    WirePacket {
        id: 0x41,
        payload: vec![difficulty & 0x03],
    }
}

/// Encode `S42PacketCombatEvent` (`0x42`) `ENTITY_DIED` (`S42PacketCombatEvent.java:54-58`).
pub(crate) fn pkt_combat_event_died(
    player_entity_id: i32,
    killer_entity_id: i32,
    message: &str,
) -> WirePacket {
    let mut buf = Vec::with_capacity(16 + message.len());
    let _ = write_varint(&mut buf, 2); // Event.ENTITY_DIED
    let _ = write_varint(&mut buf, player_entity_id);
    buf.extend_from_slice(&killer_entity_id.to_be_bytes());
    let _ = write_string(&mut buf, message);
    WirePacket {
        id: 0x42,
        payload: buf,
    }
}

/// Encode `S3BPacketScoreboardObjective` (`0x3B`): mode `0`=create, `1`=remove, `2`=update.
pub(crate) fn pkt_scoreboard_objective(
    name: &str,
    mode: i8,
    display_name: Option<&str>,
    render_type: Option<&str>,
) -> WirePacket {
    let mut buf = Vec::with_capacity(name.len() + 32);
    let _ = write_string(&mut buf, name);
    buf.push(mode as u8);
    if mode == 0 || mode == 2 {
        let _ = write_string(&mut buf, display_name.unwrap_or(name));
        let _ = write_string(&mut buf, render_type.unwrap_or("integer"));
    }
    WirePacket {
        id: 0x3B,
        payload: buf,
    }
}

/// Encode `S3CPacketUpdateScore` (`0x3C`): action `0`=create/update, `1`=remove.
pub(crate) fn pkt_update_score(
    item_name: &str,
    action: i8,
    objective_name: &str,
    value: i32,
) -> WirePacket {
    let mut buf = Vec::with_capacity(item_name.len() + objective_name.len() + 12);
    let _ = write_string(&mut buf, item_name);
    let _ = write_varint(&mut buf, i32::from(action));
    let _ = write_string(&mut buf, objective_name);
    if action != 1 {
        let _ = write_varint(&mut buf, value);
    }
    WirePacket {
        id: 0x3C,
        payload: buf,
    }
}

/// Encode `S3DPacketDisplayScoreboard` (`0x3D`): position `0`=list, `1`=sidebar, `2`=belowName.
pub(crate) fn pkt_display_scoreboard(position: i8, score_name: &str) -> WirePacket {
    let mut buf = Vec::with_capacity(score_name.len() + 5);
    buf.push(position as u8);
    let _ = write_string(&mut buf, score_name);
    WirePacket {
        id: 0x3D,
        payload: buf,
    }
}

/// Encode `S3EPacketTeams` (`0x3E`): mode `0`=create, `1`=remove, `2`=update, `3`=add players, `4`=remove players.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pkt_teams(
    name: &str,
    mode: i8,
    team_info: Option<(&str, &str, &str, u8, &str, i8)>,
    members: &[String],
) -> WirePacket {
    let mut buf = Vec::with_capacity(name.len() + 64);
    let _ = write_string(&mut buf, name);
    buf.push(mode as u8);
    if (mode == 0 || mode == 2)
        && let Some((disp, prefix, suffix, friendly_flags, vis, color)) = team_info
    {
        let _ = write_string(&mut buf, disp);
        let _ = write_string(&mut buf, prefix);
        let _ = write_string(&mut buf, suffix);
        buf.push(friendly_flags);
        let _ = write_string(&mut buf, vis);
        buf.push(color as u8);
    }
    if mode == 0 || mode == 3 || mode == 4 {
        let _ = write_varint(&mut buf, members.len() as i32);
        for m in members {
            let _ = write_string(&mut buf, m);
        }
    }
    WirePacket {
        id: 0x3E,
        payload: buf,
    }
}

pub(crate) fn write_varlong(buf: &mut Vec<u8>, mut value: i64) {
    loop {
        let mut temp = (value & 0x7F) as u8;
        value = ((value as u64) >> 7) as i64;
        if value != 0 {
            temp |= 0x80;
        }
        buf.push(temp);
        if value == 0 {
            break;
        }
    }
}

/// Encode `S44PacketWorldBorder` (`0x44`) SET_SIZE (action 0).
pub(crate) fn pkt_world_border_set_size(diameter: f64) -> WirePacket {
    let mut buf = Vec::with_capacity(10);
    let _ = write_varint(&mut buf, 0);
    buf.extend_from_slice(&diameter.to_be_bytes());
    WirePacket {
        id: 0x44,
        payload: buf,
    }
}

/// Encode `S44PacketWorldBorder` (`0x44`) LERP_SIZE (action 1).
pub(crate) fn pkt_world_border_lerp_size(old_diameter: f64, new_diameter: f64, speed_ms: i64) -> WirePacket {
    let mut buf = Vec::with_capacity(28);
    let _ = write_varint(&mut buf, 1);
    buf.extend_from_slice(&old_diameter.to_be_bytes());
    buf.extend_from_slice(&new_diameter.to_be_bytes());
    write_varlong(&mut buf, speed_ms.max(0));
    WirePacket {
        id: 0x44,
        payload: buf,
    }
}

/// Encode `S44PacketWorldBorder` (`0x44`) SET_CENTER (action 2).
pub(crate) fn pkt_world_border_set_center(x: f64, z: f64) -> WirePacket {
    let mut buf = Vec::with_capacity(18);
    let _ = write_varint(&mut buf, 2);
    buf.extend_from_slice(&x.to_be_bytes());
    buf.extend_from_slice(&z.to_be_bytes());
    WirePacket {
        id: 0x44,
        payload: buf,
    }
}

/// Encode `S44PacketWorldBorder` (`0x44`) INITIALIZE (action 3) for dimension `dim`
/// (dividing center X/Z by `8.0` in Nether `dim == -1` and reporting live interpolated `(current, target, remaining_ms)`).
pub(crate) fn pkt_world_border_initialize_for_dim(wb: &WorldBorderState, dimension: i32) -> WirePacket {
    let (cx, cz) = wb.center_for_dim(dimension);
    let cur = wb.current_diameter();
    let target = wb.target_diameter();
    let rem_ms = wb.lerp_remaining_ms.max(0);
    let mut buf = Vec::with_capacity(48);
    let _ = write_varint(&mut buf, 3);
    buf.extend_from_slice(&cx.to_be_bytes());
    buf.extend_from_slice(&cz.to_be_bytes());
    buf.extend_from_slice(&cur.to_be_bytes());
    buf.extend_from_slice(&target.to_be_bytes());
    write_varlong(&mut buf, rem_ms);
    let _ = write_varint(&mut buf, 29_999_984);
    let _ = write_varint(&mut buf, wb.warning_blocks);
    let _ = write_varint(&mut buf, wb.warning_time);
    WirePacket {
        id: 0x44,
        payload: buf,
    }
}

/// Encode `S44PacketWorldBorder` (`0x44`) INITIALIZE (action 3) in Overworld coordinates.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn pkt_world_border_initialize(wb: &WorldBorderState) -> WirePacket {
    pkt_world_border_initialize_for_dim(wb, 0)
}

/// Encode `S44PacketWorldBorder` (`0x44`) SET_WARNING_TIME (action 4).
pub(crate) fn pkt_world_border_warning_time(seconds: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(8);
    let _ = write_varint(&mut buf, 4);
    let _ = write_varint(&mut buf, seconds);
    WirePacket {
        id: 0x44,
        payload: buf,
    }
}

/// Encode `S44PacketWorldBorder` (`0x44`) SET_WARNING_BLOCKS (action 5).
pub(crate) fn pkt_world_border_warning_blocks(blocks: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(8);
    let _ = write_varint(&mut buf, 5);
    let _ = write_varint(&mut buf, blocks);
    WirePacket {
        id: 0x44,
        payload: buf,
    }
}

#[inline]
pub(crate) fn abilities_flags_for_gamemode(gamemode: u8, is_flying: bool) -> u8 {
    match gamemode & 0x03 {
        // Creative: invulnerable (0x01) | allow_flying (0x04) | creative (0x08) [+ flying (0x02)]
        1 => 0x01 | 0x04 | 0x08 | if is_flying { 0x02 } else { 0 },
        // Spectator: invulnerable (0x01) | flying (0x02) | allow_flying (0x04)
        3 => 0x01 | 0x02 | 0x04,
        // Survival / Adventure
        _ => 0x00,
    }
}


// ============================================================================
// Low-level Binary & JSON Helpers
// ============================================================================

pub(crate) fn read_u8<R: Read>(r: &mut R) -> Result<u8, ProtoError> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

pub(crate) fn read_i8<R: Read>(r: &mut R) -> Result<i8, ProtoError> {
    Ok(read_u8(r)? as i8)
}

pub(crate) fn read_bool<R: Read>(r: &mut R) -> Result<bool, ProtoError> {
    Ok(read_u8(r)? != 0)
}

pub(crate) fn read_i16<R: Read>(r: &mut R) -> Result<i16, ProtoError> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(i16::from_be_bytes(b))
}

pub(crate) fn read_i32<R: Read>(r: &mut R) -> Result<i32, ProtoError> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(i32::from_be_bytes(b))
}

pub(crate) fn read_i64<R: Read>(r: &mut R) -> Result<i64, ProtoError> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(i64::from_be_bytes(b))
}

pub(crate) fn read_f32<R: Read>(r: &mut R) -> Result<f32, ProtoError> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(f32::from_be_bytes(b))
}

pub(crate) fn read_f64<R: Read>(r: &mut R) -> Result<f64, ProtoError> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(f64::from_be_bytes(b))
}

pub(crate) fn parse_uuid_bytes(uuid: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    let hex: Vec<u8> = uuid.bytes().filter(|&b| b != b'-').collect();
    if hex.len() != 32 {
        return out;
    }
    for i in 0..16 {
        let hi = hex_nibble(hex[i * 2]);
        let lo = hex_nibble(hex[i * 2 + 1]);
        out[i] = (hi << 4) | lo;
    }
    out
}

#[inline]
pub(crate) fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

pub(crate) fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r#"\\"#),
            '\n' => out.push_str(r#"\n"#),
            '\r' => out.push_str(r#"\r"#),
            '\t' => out.push_str(r#"\t"#),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!(r#"\u{:04x}"#, c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod packet_decode_tests {
    use super::*;

    #[test]
    fn decode_c0f_c18_and_c19_play_packets_exact_protocol_47() {
        // 0x0F C0FPacketConfirmTransaction: (window_id: i8, action_number: i16, accepted: bool)
        let mut p_tx = Vec::new();
        p_tx.push(2u8);
        p_tx.extend_from_slice(&42i16.to_be_bytes());
        p_tx.push(1u8);
        match decode_client_packet(0x0F, &p_tx).unwrap() {
            DecodedClientPacket::ConfirmTransaction {
                window_id,
                action_number,
                accepted,
            } => {
                assert_eq!(window_id, 2);
                assert_eq!(action_number, 42);
                assert!(accepted);
            }
            other => panic!("expected ConfirmTransaction, got {:?}", other),
        }

        // 0x18 C18PacketSpectate: 16-byte UUID
        let uuid = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        match decode_client_packet(0x18, &uuid).unwrap() {
            DecodedClientPacket::Spectate { target_uuid } => assert_eq!(target_uuid, uuid),
            other => panic!("expected Spectate, got {:?}", other),
        }

        // 0x19 C19PacketResourcePackStatus: (hash: String, status: VarInt)
        let mut p_rp = Vec::new();
        write_string(&mut p_rp, "deadbeef").unwrap();
        write_varint(&mut p_rp, 3).unwrap();
        match decode_client_packet(0x19, &p_rp).unwrap() {
            DecodedClientPacket::ResourcePackStatus { hash, status } => {
                assert_eq!(hash, "deadbeef");
                assert_eq!(status, 3);
            }
            other => panic!("expected ResourcePackStatus, got {:?}", other),
        }
    }

    #[test]
    fn encode_vanilla_chat_player_and_map_chunk_bulk_roundtrip() {
        use valkyria_protocol::ServerPacket;

        // 1. Vanilla `chat.type.text` player chat component
        let pkt = pkt_chat_player(
            "Steve",
            "8667ba71-b85a-4004-af54-457a9734eed7",
            "hello \"world\"",
        );
        assert_eq!(pkt.id, 0x02);
        match ServerPacket::decode(pkt.id, &pkt.payload).unwrap() {
            ServerPacket::Chat { json, position } => {
                assert_eq!(position, 0);
                let expected = r#"{"translate":"chat.type.text","with":[{"insertion":"Steve","clickEvent":{"action":"suggest_command","value":"/msg Steve "},"hoverEvent":{"action":"show_entity","value":"{id:\"8667ba71-b85a-4004-af54-457a9734eed7\",name:\"Steve\"}"},"text":"Steve"},"hello \"world\""]}"#;
                assert_eq!(json, expected);
            }
            other => panic!("expected Chat packet, got {:?}", other),
        }

        // 2. Vanilla `0x26 MapChunkBulk` roundtrip (Overworld has_sky=true & Nether has_sky=false)
        for has_sky in [true, false] {
            let mut c0 = ChunkColumnData::new(-2, 3);
            c0.set_block(0, 0, 0, block_states::BEDROCK);
            let mut c1 = ChunkColumnData::new(-1, 3);
            c1.set_block(1, 20, 2, block_states::STONE);
            let (m0, d0) = c0.encode_s21(has_sky);
            let (m1, d1) = c1.encode_s21(has_sky);
            let bulk = pkt_map_chunk_bulk(&[(-2, 3, m0, d0.clone()), (-1, 3, m1, d1.clone())], has_sky);
            assert_eq!(bulk.id, 0x26);
            match ServerPacket::decode(bulk.id, &bulk.payload).unwrap() {
                ServerPacket::MapChunkBulk {
                    has_sky: dec_sky,
                    chunks,
                } => {
                    assert_eq!(dec_sky, has_sky);
                    assert_eq!(chunks.len(), 2);
                    assert_eq!(chunks[0].chunk_x, -2);
                    assert_eq!(chunks[0].chunk_z, 3);
                    assert_eq!(chunks[0].bitmask, m0);
                    assert_eq!(chunks[0].data, d0);
                    assert_eq!(chunks[1].chunk_x, -1);
                    assert_eq!(chunks[1].chunk_z, 3);
                    assert_eq!(chunks[1].bitmask, m1);
                    assert_eq!(chunks[1].data, d1);
                }
                other => panic!("expected MapChunkBulk, got {:?}", other),
            }
        }
    }
}

