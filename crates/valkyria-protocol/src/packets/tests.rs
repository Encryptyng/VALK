#![cfg(test)]

use super::*;
use crate::read_string;

#[test]
fn decode_all_server_packets() {
    // 0x00 KeepAlive
    let mut buf = Vec::new();
    write_varint(&mut buf, 123456).unwrap();
    assert_eq!(
        ServerPacket::decode(0x00, &buf).unwrap(),
        ServerPacket::KeepAlive(123456)
    );

    // 0x01 JoinGame
    buf.clear();
    buf.extend_from_slice(&42i32.to_be_bytes());
    buf.push(1); // creative
    buf.push((-1i8) as u8); // nether
    buf.push(2); // normal
    buf.push(20); // max players
    write_string(&mut buf, "default").unwrap();
    buf.push(1); // reduced_debug_info
    assert_eq!(
        ServerPacket::decode(0x01, &buf).unwrap(),
        ServerPacket::JoinGame {
            entity_id: 42,
            gamemode: 1,
            dimension: -1,
            difficulty: 2,
            max_players: 20,
            level_type: "default".into(),
            reduced_debug_info: true,
        }
    );

    // 0x02 Chat
    buf.clear();
    write_string(&mut buf, r#"{"text":"hi"}"#).unwrap();
    buf.push(1);
    assert_eq!(
        ServerPacket::decode(0x02, &buf).unwrap(),
        ServerPacket::Chat {
            json: r#"{"text":"hi"}"#.into(),
            position: 1,
        }
    );

    // 0x03 TimeUpdate
    buf.clear();
    buf.extend_from_slice(&1000i64.to_be_bytes());
    buf.extend_from_slice(&(-6000i64).to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x03, &buf).unwrap(),
        ServerPacket::TimeUpdate {
            world_age: 1000,
            time_of_day: -6000,
        }
    );

    // 0x05 SpawnPosition
    buf.clear();
    let spawn = BlockPos::new(-128, 72, 345);
    buf.extend_from_slice(&spawn.to_long_189().to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x05, &buf).unwrap(),
        ServerPacket::SpawnPosition(spawn)
    );

    // 0x06 UpdateHealth
    buf.clear();
    buf.extend_from_slice(&19.5f32.to_be_bytes());
    write_varint(&mut buf, 18).unwrap();
    buf.extend_from_slice(&5.0f32.to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x06, &buf).unwrap(),
        ServerPacket::UpdateHealth {
            health: 19.5,
            food: 18,
            saturation: 5.0,
        }
    );

    // 0x08 PlayerPosLook
    buf.clear();
    buf.extend_from_slice(&1.5f64.to_be_bytes());
    buf.extend_from_slice(&64.0f64.to_be_bytes());
    buf.extend_from_slice(&(-2.25f64).to_be_bytes());
    buf.extend_from_slice(&90.0f32.to_be_bytes());
    buf.extend_from_slice(&(-15.0f32).to_be_bytes());
    buf.push(0x1F);
    assert_eq!(
        ServerPacket::decode(0x08, &buf).unwrap(),
        ServerPacket::PlayerPosLook {
            x: 1.5,
            y: 64.0,
            z: -2.25,
            yaw: 90.0,
            pitch: -15.0,
            flags: 0x1F,
        }
    );

    // 0x21 ChunkData
    buf.clear();
    buf.extend_from_slice(&(-3i32).to_be_bytes());
    buf.extend_from_slice(&7i32.to_be_bytes());
    buf.push(1);
    buf.extend_from_slice(&0x0003u16.to_be_bytes());
    write_varint(&mut buf, 4).unwrap();
    buf.extend_from_slice(&[1, 2, 3, 4]);
    assert_eq!(
        ServerPacket::decode(0x21, &buf).unwrap(),
        ServerPacket::ChunkData {
            chunk_x: -3,
            chunk_z: 7,
            ground_up: true,
            bitmask: 0x0003,
            data: vec![1, 2, 3, 4],
        }
    );

    // 0x22 MultiBlockChange
    buf.clear();
    buf.extend_from_slice(&2i32.to_be_bytes());
    buf.extend_from_slice(&(-4i32).to_be_bytes());
    write_varint(&mut buf, 2).unwrap();
    // Record 0: local_x = 13 (0xD), local_z = 5 (0x5), y = 64 (0x40) -> 0xD540, state = 16 (stone)
    buf.extend_from_slice(&0xD540u16.to_be_bytes());
    write_varint(&mut buf, 16).unwrap();
    // Record 1: local_x = 0, local_z = 15 (0xF), y = 255 (0xFF) -> 0x0FFF, state = 35<<4 | 14
    buf.extend_from_slice(&0x0FFFu16.to_be_bytes());
    write_varint(&mut buf, (35 << 4) | 14).unwrap();
    assert_eq!(
        ServerPacket::decode(0x22, &buf).unwrap(),
        ServerPacket::MultiBlockChange {
            chunk_x: 2,
            chunk_z: -4,
            records: vec![
                BlockChangeRecord {
                    local_x: 13,
                    y: 64,
                    local_z: 5,
                    state_id: 16,
                },
                BlockChangeRecord {
                    local_x: 0,
                    y: 255,
                    local_z: 15,
                    state_id: (35 << 4) | 14,
                },
            ],
        }
    );

    // 0x23 BlockChange
    buf.clear();
    let bpos = BlockPos::new(10, 65, -20);
    buf.extend_from_slice(&bpos.to_long_189().to_be_bytes());
    write_varint(&mut buf, 0x0010).unwrap();
    assert_eq!(
        ServerPacket::decode(0x23, &buf).unwrap(),
        ServerPacket::BlockChange {
            pos: bpos,
            state_id: 0x0010,
        }
    );

    // 0x26 MapChunkBulk (has_sky = true, 2 chunks: bitmask 0x0001 and bitmask 0x0000)
    buf.clear();
    buf.push(1); // has_sky
    write_varint(&mut buf, 2).unwrap();
    // Header 0
    buf.extend_from_slice(&0i32.to_be_bytes());
    buf.extend_from_slice(&0i32.to_be_bytes());
    buf.extend_from_slice(&0x0001u16.to_be_bytes());
    // Header 1
    buf.extend_from_slice(&1i32.to_be_bytes());
    buf.extend_from_slice(&(-1i32).to_be_bytes());
    buf.extend_from_slice(&0x0000u16.to_be_bytes());
    // Data 0: 1 section + sky + biomes = 8192 + 2048 + 2048 + 256 = 12544
    let c0_data = vec![0xAAu8; chunk_data_byte_len(1, true, true)];
    let c1_data = vec![0xBBu8; chunk_data_byte_len(0, true, true)];
    assert_eq!(c0_data.len(), 12544);
    assert_eq!(c1_data.len(), 256);
    buf.extend_from_slice(&c0_data);
    buf.extend_from_slice(&c1_data);
    assert_eq!(
        ServerPacket::decode(0x26, &buf).unwrap(),
        ServerPacket::MapChunkBulk {
            has_sky: true,
            chunks: vec![
                BulkChunkData {
                    chunk_x: 0,
                    chunk_z: 0,
                    bitmask: 0x0001,
                    data: c0_data,
                },
                BulkChunkData {
                    chunk_x: 1,
                    chunk_z: -1,
                    bitmask: 0x0000,
                    data: c1_data,
                },
            ],
        }
    );

    // 0x32 ConfirmTransaction
    buf.clear();
    buf.push(0);
    buf.extend_from_slice(&(-5i16).to_be_bytes());
    buf.push(1);
    assert_eq!(
        ServerPacket::decode(0x32, &buf).unwrap(),
        ServerPacket::ConfirmTransaction {
            window_id: 0,
            action_number: -5,
            accepted: true,
        }
    );

    // 0x39 PlayerAbilities
    buf.clear();
    buf.push(0x0F);
    buf.extend_from_slice(&0.05f32.to_be_bytes());
    buf.extend_from_slice(&0.1f32.to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x39, &buf).unwrap(),
        ServerPacket::PlayerAbilities {
            flags: 0x0F,
            fly_speed: 0.05,
            walk_speed: 0.1,
        }
    );

    // 0x40 Disconnect
    buf.clear();
    write_string(&mut buf, r#"{"text":"kicked"}"#).unwrap();
    assert_eq!(
        ServerPacket::decode(0x40, &buf).unwrap(),
        ServerPacket::Disconnect(r#"{"text":"kicked"}"#.into())
    );

    // 0x46 SetCompression
    buf.clear();
    write_varint(&mut buf, 256).unwrap();
    assert_eq!(
        ServerPacket::decode(0x46, &buf).unwrap(),
        ServerPacket::SetCompression(256)
    );

    // Unknown packet outside 0x00..=0x49 safely skipped
    assert_eq!(
        ServerPacket::decode(0x4A, &[1, 2, 3, 4, 5]).unwrap(),
        ServerPacket::Unknown { id: 0x4A, len: 5 }
    );
}

#[test]
fn encode_all_client_packets() {
    // 0x00 KeepAlive
    let (id, payload) = ClientPacket::KeepAlive(999).encode().unwrap();
    assert_eq!(id, 0x00);
    assert_eq!(read_varint(&mut Cursor::new(&payload)).unwrap(), 999);

    // 0x01 ChatMessage
    let (id, payload) = ClientPacket::ChatMessage("hello".into()).encode().unwrap();
    assert_eq!(id, 0x01);
    assert_eq!(read_string(&mut Cursor::new(&payload)).unwrap(), "hello");

    // 0x03 PlayerOnGround
    let (id, payload) = ClientPacket::PlayerOnGround(true).encode().unwrap();
    assert_eq!(id, 0x03);
    assert_eq!(payload, vec![1]);

    // 0x04 PlayerPosition
    let (id, payload) = ClientPacket::PlayerPosition {
        x: 1.0,
        y: 64.0,
        z: -2.0,
        on_ground: false,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x04);
    assert_eq!(payload.len(), 25);
    assert_eq!(payload[24], 0);

    // 0x05 PlayerLook
    let (id, payload) = ClientPacket::PlayerLook {
        yaw: 45.0,
        pitch: -10.0,
        on_ground: true,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x05);
    assert_eq!(payload.len(), 9);
    assert_eq!(payload[8], 1);

    // 0x06 PlayerPosLook
    let (id, payload) = ClientPacket::PlayerPosLook {
        x: 1.0,
        y: 64.0,
        z: 2.0,
        yaw: 180.0,
        pitch: 0.0,
        on_ground: true,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x06);
    assert_eq!(payload.len(), 33);
    assert_eq!(payload[32], 1);

    // 0x0F ConfirmTransaction
    let (id, payload) = ClientPacket::ConfirmTransaction {
        window_id: 2,
        action_number: -100,
        accepted: true,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x0F);
    assert_eq!(payload, vec![2, 0xFF, 0x9C, 1]);

    // 0x15 ClientSettings
    let (id, payload) = ClientPacket::ClientSettings {
        locale: "en_US".into(),
        view_distance: 10,
        chat_mode: 0,
        chat_colors: true,
        displayed_skin_parts: 0x7F,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x15);
    let mut cur = Cursor::new(&payload);
    assert_eq!(read_string(&mut cur).unwrap(), "en_US");
    assert_eq!(read_i8(&mut cur).unwrap(), 10);
    assert_eq!(read_i8(&mut cur).unwrap(), 0);
    assert!(read_bool(&mut cur).unwrap());
    assert_eq!(read_u8(&mut cur).unwrap(), 0x7F);

    // 0x17 CustomPayload (MC|Brand)
    let mut brand = Vec::new();
    write_string(&mut brand, "vanilla").unwrap();
    let (id, payload) = ClientPacket::CustomPayload {
        channel: "MC|Brand".into(),
        data: brand,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x17);
    let mut cur = Cursor::new(&payload);
    assert_eq!(read_string(&mut cur).unwrap(), "MC|Brand");
    assert_eq!(read_string(&mut cur).unwrap(), "vanilla");
    assert_eq!(cur.position() as usize, payload.len());
}

#[test]
fn skip_entity_metadata_all_types_and_nbt() {
    let mut buf = Vec::new();

    // Type 0 (u8), index 0
    buf.push((0 << 5) | 0);
    buf.push(0x02);

    // Type 1 (i16), index 1
    buf.push((1 << 5) | 1);
    buf.extend_from_slice(&300i16.to_be_bytes());

    // Type 2 (i32), index 2
    buf.push((2 << 5) | 2);
    buf.extend_from_slice(&123456i32.to_be_bytes());

    // Type 3 (f32), index 6 (health)
    buf.push((3 << 5) | 6);
    buf.extend_from_slice(&20.0f32.to_be_bytes());

    // Type 4 (String), index 2 (custom name)
    buf.push((4 << 5) | 2);
    write_string(&mut buf, "Dinnerbone").unwrap();

    // Type 5 (ItemStack): empty (-1)
    buf.push((5 << 5) | 8);
    buf.extend_from_slice(&(-1i16).to_be_bytes());

    // Type 5 (ItemStack): item without NBT (nbt = 0)
    buf.push((5 << 5) | 9);
    buf.extend_from_slice(&276i16.to_be_bytes()); // diamond sword
    buf.push(1); // count
    buf.extend_from_slice(&0i16.to_be_bytes()); // damage
    buf.push(0); // no NBT

    // Type 5 (ItemStack): item with nested NBT compound exercising all 1.8.9 NBT tags
    buf.push((5 << 5) | 10);
    buf.extend_from_slice(&276i16.to_be_bytes());
    buf.push(1);
    buf.extend_from_slice(&5i16.to_be_bytes());
    // Root TAG_Compound (10) with empty name ""
    buf.push(10);
    buf.extend_from_slice(&0u16.to_be_bytes());
    // TAG_Byte (1) "b" = 7
    buf.push(1);
    buf.extend_from_slice(&1u16.to_be_bytes());
    buf.push(b'b');
    buf.push(7);
    // TAG_Short (2) "s" = 1234
    buf.push(2);
    buf.extend_from_slice(&1u16.to_be_bytes());
    buf.push(b's');
    buf.extend_from_slice(&1234i16.to_be_bytes());
    // TAG_Int (3) "i" = 99
    buf.push(3);
    buf.extend_from_slice(&1u16.to_be_bytes());
    buf.push(b'i');
    buf.extend_from_slice(&99i32.to_be_bytes());
    // TAG_Long (4) "l" = 42
    buf.push(4);
    buf.extend_from_slice(&1u16.to_be_bytes());
    buf.push(b'l');
    buf.extend_from_slice(&42i64.to_be_bytes());
    // TAG_Float (5) "f" = 1.5
    buf.push(5);
    buf.extend_from_slice(&1u16.to_be_bytes());
    buf.push(b'f');
    buf.extend_from_slice(&1.5f32.to_be_bytes());
    // TAG_Double (6) "d" = 2.5
    buf.push(6);
    buf.extend_from_slice(&1u16.to_be_bytes());
    buf.push(b'd');
    buf.extend_from_slice(&2.5f64.to_be_bytes());
    // TAG_Byte_Array (7) "ba" = [1, 2, 3]
    buf.push(7);
    buf.extend_from_slice(&2u16.to_be_bytes());
    buf.extend_from_slice(b"ba");
    buf.extend_from_slice(&3i32.to_be_bytes());
    buf.extend_from_slice(&[1, 2, 3]);
    // TAG_String (8) "st" = "hi"
    buf.push(8);
    buf.extend_from_slice(&2u16.to_be_bytes());
    buf.extend_from_slice(b"st");
    buf.extend_from_slice(&2u16.to_be_bytes());
    buf.extend_from_slice(b"hi");
    // TAG_List (9) "ench" of 1 TAG_Compound (10)
    buf.push(9);
    buf.extend_from_slice(&4u16.to_be_bytes());
    buf.extend_from_slice(b"ench");
    buf.push(10); // element type = Compound
    buf.extend_from_slice(&1i32.to_be_bytes()); // count = 1
    buf.push(2); // TAG_Short "id" = 16
    buf.extend_from_slice(&2u16.to_be_bytes());
    buf.extend_from_slice(b"id");
    buf.extend_from_slice(&16i16.to_be_bytes());
    buf.push(0); // end element compound
    // TAG_Int_Array (11) "ia" = [10, 20]
    buf.push(11);
    buf.extend_from_slice(&2u16.to_be_bytes());
    buf.extend_from_slice(b"ia");
    buf.extend_from_slice(&2i32.to_be_bytes());
    buf.extend_from_slice(&10i32.to_be_bytes());
    buf.extend_from_slice(&20i32.to_be_bytes());
    // End root TAG_Compound
    buf.push(0);

    // Type 6 (BlockPos: 3 * i32), index 11
    buf.push((6 << 5) | 11);
    buf.extend_from_slice(&10i32.to_be_bytes());
    buf.extend_from_slice(&64i32.to_be_bytes());
    buf.extend_from_slice(&(-5i32).to_be_bytes());

    // Type 7 (Rotations: 3 * f32), index 12
    buf.push((7 << 5) | 12);
    buf.extend_from_slice(&1.0f32.to_be_bytes());
    buf.extend_from_slice(&2.0f32.to_be_bytes());
    buf.extend_from_slice(&3.0f32.to_be_bytes());

    // Terminator 127 (0x7F)
    buf.push(127);
    let expected_end = buf.len();
    // Trailing sentinel byte that must NOT be consumed
    buf.push(0xEE);

    let mut cur = Cursor::new(buf.as_slice());
    skip_entity_metadata(&mut cur).unwrap();
    assert_eq!(cur.position() as usize, expected_end);
    assert_eq!(read_u8(&mut cur).unwrap(), 0xEE);
}

#[test]
fn decode_expanded_server_packets() {
    let mut buf = Vec::new();

    // 0x09 HeldItemChange
    buf.push(4);
    assert_eq!(
        ServerPacket::decode(0x09, &buf).unwrap(),
        ServerPacket::HeldItemChange(4)
    );

    // 0x0C SpawnPlayer
    buf.clear();
    let uuid = [
        0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE,
        0xFF, 0x00,
    ];
    write_varint(&mut buf, 101).unwrap();
    buf.extend_from_slice(&uuid);
    buf.extend_from_slice(&320i32.to_be_bytes());
    buf.extend_from_slice(&2048i32.to_be_bytes());
    buf.extend_from_slice(&(-640i32).to_be_bytes());
    buf.push(64);
    buf.push((-32i8) as u8);
    buf.extend_from_slice(&276i16.to_be_bytes());
    // Entity metadata: health f32 + terminator
    buf.push((3 << 5) | 6);
    buf.extend_from_slice(&20.0f32.to_be_bytes());
    buf.push(127);
    assert_eq!(
        ServerPacket::decode(0x0C, &buf).unwrap(),
        ServerPacket::SpawnPlayer {
            entity_id: 101,
            uuid,
            x_fixed: 320,
            y_fixed: 2048,
            z_fixed: -640,
            yaw: 64,
            pitch: -32,
            current_item: 276,
            metadata: vec![EntityMetadataEntry {
                index: 6,
                value: EntityMetadataValue::Float(20.0),
            }],
        }
    );

    // 0x0F SpawnMob (test mob_type >= 128 to verify unsigned byte + initial DataWatcher metadata)
    buf.clear();
    write_varint(&mut buf, 202).unwrap();
    buf.push(130); // > 127 unsigned
    buf.extend_from_slice(&100i32.to_be_bytes());
    buf.extend_from_slice(&200i32.to_be_bytes());
    buf.extend_from_slice(&300i32.to_be_bytes());
    buf.push(10);
    buf.push((-20i8) as u8);
    buf.push(30);
    buf.extend_from_slice(&(-400i16).to_be_bytes());
    buf.extend_from_slice(&500i16.to_be_bytes());
    buf.extend_from_slice(&600i16.to_be_bytes());
    buf.push(12); // Byte type (0 << 5) | index 12 (baby flag)
    buf.push(1);
    buf.push(127); // terminator
    assert_eq!(
        ServerPacket::decode(0x0F, &buf).unwrap(),
        ServerPacket::SpawnMob {
            entity_id: 202,
            mob_type: 130,
            x_fixed: 100,
            y_fixed: 200,
            z_fixed: 300,
            yaw: 10,
            pitch: -20,
            head_pitch: 30,
            vx: -400,
            vy: 500,
            vz: 600,
            metadata: vec![EntityMetadataEntry {
                index: 12,
                value: EntityMetadataValue::Byte(1),
            }],
        }
    );

    // 0x12 EntityVelocity
    buf.clear();
    write_varint(&mut buf, 42).unwrap();
    buf.extend_from_slice(&1200i16.to_be_bytes());
    buf.extend_from_slice(&(-800i16).to_be_bytes());
    buf.extend_from_slice(&400i16.to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x12, &buf).unwrap(),
        ServerPacket::EntityVelocity {
            entity_id: 42,
            vx: 1200,
            vy: -800,
            vz: 400,
        }
    );

    // 0x13 DestroyEntities
    buf.clear();
    write_varint(&mut buf, 3).unwrap();
    write_varint(&mut buf, 10).unwrap();
    write_varint(&mut buf, 200).unwrap();
    write_varint(&mut buf, 3000).unwrap();
    assert_eq!(
        ServerPacket::decode(0x13, &buf).unwrap(),
        ServerPacket::DestroyEntities(vec![10, 200, 3000])
    );

    // 0x15 EntityRelMove
    buf.clear();
    write_varint(&mut buf, 55).unwrap();
    buf.push(16);
    buf.push((-8i8) as u8);
    buf.push(32);
    buf.push(1);
    assert_eq!(
        ServerPacket::decode(0x15, &buf).unwrap(),
        ServerPacket::EntityRelMove {
            entity_id: 55,
            dx: 16,
            dy: -8,
            dz: 32,
            on_ground: true,
        }
    );

    // 0x16 EntityLook
    buf.clear();
    write_varint(&mut buf, 56).unwrap();
    buf.push((-64i8) as u8);
    buf.push(48);
    buf.push(0);
    assert_eq!(
        ServerPacket::decode(0x16, &buf).unwrap(),
        ServerPacket::EntityLook {
            entity_id: 56,
            yaw: -64,
            pitch: 48,
            on_ground: false,
        }
    );

    // 0x17 EntityLookMove
    buf.clear();
    write_varint(&mut buf, 57).unwrap();
    buf.push(1);
    buf.push(2);
    buf.push((-3i8) as u8);
    buf.push(64);
    buf.push((-16i8) as u8);
    buf.push(1);
    assert_eq!(
        ServerPacket::decode(0x17, &buf).unwrap(),
        ServerPacket::EntityLookMove {
            entity_id: 57,
            dx: 1,
            dy: 2,
            dz: -3,
            yaw: 64,
            pitch: -16,
            on_ground: true,
        }
    );

    // 0x18 EntityTeleport
    buf.clear();
    write_varint(&mut buf, 58).unwrap();
    buf.extend_from_slice(&1024i32.to_be_bytes());
    buf.extend_from_slice(&2048i32.to_be_bytes());
    buf.extend_from_slice(&(-512i32).to_be_bytes());
    buf.push(127);
    buf.push((-128i8) as u8);
    buf.push(1);
    assert_eq!(
        ServerPacket::decode(0x18, &buf).unwrap(),
        ServerPacket::EntityTeleport {
            entity_id: 58,
            x_fixed: 1024,
            y_fixed: 2048,
            z_fixed: -512,
            yaw: 127,
            pitch: -128,
            on_ground: true,
        }
    );

    // 0x19 EntityHeadLook
    buf.clear();
    write_varint(&mut buf, 59).unwrap();
    buf.push((-45i8) as u8);
    assert_eq!(
        ServerPacket::decode(0x19, &buf).unwrap(),
        ServerPacket::EntityHeadLook {
            entity_id: 59,
            head_yaw: -45,
        }
    );

    // 0x1F SetExperience (bar, level, total_exp)
    buf.clear();
    buf.extend_from_slice(&0.75f32.to_be_bytes());
    write_varint(&mut buf, 30).unwrap();
    write_varint(&mut buf, 1395).unwrap();
    assert_eq!(
        ServerPacket::decode(0x1F, &buf).unwrap(),
        ServerPacket::SetExperience {
            bar: 0.75,
            level: 30,
            total_exp: 1395,
        }
    );

    // 0x38 PlayerListUpdate: action=0 (AddPlayer with signed & unsigned properties + display_name)
    let uuid2 = [0xAA; 16];
    buf.clear();
    write_varint(&mut buf, 0).unwrap(); // ADD_PLAYER
    write_varint(&mut buf, 2).unwrap(); // 2 entries
    // Entry 0: signed property + display name
    buf.extend_from_slice(&uuid);
    write_string(&mut buf, "Steve").unwrap();
    write_varint(&mut buf, 2).unwrap(); // 2 properties
    write_string(&mut buf, "textures").unwrap();
    write_string(&mut buf, "base64val").unwrap();
    buf.push(1); // is_signed
    write_string(&mut buf, "sig123").unwrap();
    write_string(&mut buf, "extra").unwrap();
    write_string(&mut buf, "val").unwrap();
    buf.push(0); // not signed
    write_varint(&mut buf, 0).unwrap(); // survival
    write_varint(&mut buf, 45).unwrap(); // ping
    buf.push(1); // has_display_name
    write_string(&mut buf, r#"{"text":"[VIP] Steve"}"#).unwrap();
    // Entry 1: no properties, no display name
    buf.extend_from_slice(&uuid2);
    write_string(&mut buf, "Alex").unwrap();
    write_varint(&mut buf, 0).unwrap();
    write_varint(&mut buf, 1).unwrap(); // creative
    write_varint(&mut buf, 12).unwrap(); // ping
    buf.push(0);
    assert_eq!(
        ServerPacket::decode(0x38, &buf).unwrap(),
        ServerPacket::PlayerListUpdate {
            action: 0,
            entries: vec![
                PlayerListEntry {
                    uuid,
                    name: Some("Steve".into()),
                    properties: vec![
                        (
                            "textures".into(),
                            "base64val".into(),
                            Some("sig123".into()),
                        ),
                        ("extra".into(), "val".into(), None),
                    ],
                    gamemode: Some(0),
                    ping: Some(45),
                    display_name: Some(r#"{"text":"[VIP] Steve"}"#.into()),
                },
                PlayerListEntry {
                    uuid: uuid2,
                    name: Some("Alex".into()),
                    properties: Vec::new(),
                    gamemode: Some(1),
                    ping: Some(12),
                    display_name: None,
                },
            ],
        }
    );

    // 0x38 PlayerListUpdate: action=1 (UpdateGameMode)
    buf.clear();
    write_varint(&mut buf, 1).unwrap();
    write_varint(&mut buf, 1).unwrap();
    buf.extend_from_slice(&uuid);
    write_varint(&mut buf, 3).unwrap();
    assert_eq!(
        ServerPacket::decode(0x38, &buf).unwrap(),
        ServerPacket::PlayerListUpdate {
            action: 1,
            entries: vec![PlayerListEntry {
                uuid,
                name: None,
                properties: Vec::new(),
                gamemode: Some(3),
                ping: None,
                display_name: None,
            }],
        }
    );

    // 0x38 PlayerListUpdate: action=2 (UpdateLatency)
    buf.clear();
    write_varint(&mut buf, 2).unwrap();
    write_varint(&mut buf, 1).unwrap();
    buf.extend_from_slice(&uuid);
    write_varint(&mut buf, 88).unwrap();
    assert_eq!(
        ServerPacket::decode(0x38, &buf).unwrap(),
        ServerPacket::PlayerListUpdate {
            action: 2,
            entries: vec![PlayerListEntry {
                uuid,
                name: None,
                properties: Vec::new(),
                gamemode: None,
                ping: Some(88),
                display_name: None,
            }],
        }
    );

    // 0x38 PlayerListUpdate: action=3 (UpdateDisplayName)
    buf.clear();
    write_varint(&mut buf, 3).unwrap();
    write_varint(&mut buf, 2).unwrap();
    buf.extend_from_slice(&uuid);
    buf.push(1);
    write_string(&mut buf, r#"{"text":"Renamed"}"#).unwrap();
    buf.extend_from_slice(&uuid2);
    buf.push(0);
    assert_eq!(
        ServerPacket::decode(0x38, &buf).unwrap(),
        ServerPacket::PlayerListUpdate {
            action: 3,
            entries: vec![
                PlayerListEntry {
                    uuid,
                    name: None,
                    properties: Vec::new(),
                    gamemode: None,
                    ping: None,
                    display_name: Some(r#"{"text":"Renamed"}"#.into()),
                },
                PlayerListEntry {
                    uuid: uuid2,
                    name: None,
                    properties: Vec::new(),
                    gamemode: None,
                    ping: None,
                    display_name: None,
                },
            ],
        }
    );

    // 0x38 PlayerListUpdate: action=4 (RemovePlayer)
    buf.clear();
    write_varint(&mut buf, 4).unwrap();
    write_varint(&mut buf, 1).unwrap();
    buf.extend_from_slice(&uuid);
    assert_eq!(
        ServerPacket::decode(0x38, &buf).unwrap(),
        ServerPacket::PlayerListUpdate {
            action: 4,
            entries: vec![PlayerListEntry {
                uuid,
                name: None,
                properties: Vec::new(),
                gamemode: None,
                ping: None,
                display_name: None,
            }],
        }
    );

    // 0x3B ScoreboardObjective: mode 0 (create) and mode 1 (remove)
    buf.clear();
    write_string(&mut buf, "sidebar").unwrap();
    buf.push(0);
    write_string(&mut buf, "SkyWars").unwrap();
    write_string(&mut buf, "integer").unwrap();
    assert_eq!(
        ServerPacket::decode(0x3B, &buf).unwrap(),
        ServerPacket::ScoreboardObjective {
            name: "sidebar".into(),
            mode: 0,
            value: Some("SkyWars".into()),
            render_type: Some("integer".into()),
        }
    );

    buf.clear();
    write_string(&mut buf, "sidebar").unwrap();
    buf.push(1);
    assert_eq!(
        ServerPacket::decode(0x3B, &buf).unwrap(),
        ServerPacket::ScoreboardObjective {
            name: "sidebar".into(),
            mode: 1,
            value: None,
            render_type: None,
        }
    );

    // 0x3C UpdateScore: action 0 (CHANGE) and action 1 (REMOVE)
    buf.clear();
    write_string(&mut buf, "Kills: 5").unwrap();
    write_varint(&mut buf, 0).unwrap();
    write_string(&mut buf, "sidebar").unwrap();
    write_varint(&mut buf, 7).unwrap();
    assert_eq!(
        ServerPacket::decode(0x3C, &buf).unwrap(),
        ServerPacket::UpdateScore {
            item_name: "Kills: 5".into(),
            action: 0,
            objective_name: "sidebar".into(),
            value: 7,
        }
    );

    buf.clear();
    write_string(&mut buf, "Kills: 5").unwrap();
    write_varint(&mut buf, 1).unwrap();
    write_string(&mut buf, "sidebar").unwrap();
    assert_eq!(
        ServerPacket::decode(0x3C, &buf).unwrap(),
        ServerPacket::UpdateScore {
            item_name: "Kills: 5".into(),
            action: 1,
            objective_name: "sidebar".into(),
            value: 0,
        }
    );

    // 0x3D DisplayScoreboard
    buf.clear();
    buf.push(1); // sidebar
    write_string(&mut buf, "sidebar").unwrap();
    assert_eq!(
        ServerPacket::decode(0x3D, &buf).unwrap(),
        ServerPacket::DisplayScoreboard {
            position: 1,
            score_name: "sidebar".into(),
        }
    );

    // 0x3E Teams: mode 0 (create), mode 1 (remove), mode 2 (update), mode 3 (add players)
    buf.clear();
    write_string(&mut buf, "red").unwrap();
    buf.push(0); // create
    write_string(&mut buf, "Red Team").unwrap();
    write_string(&mut buf, "§c").unwrap();
    write_string(&mut buf, " [R]").unwrap();
    buf.push(0x03); // friendly fire + see friendly invisibles
    write_string(&mut buf, "always").unwrap();
    buf.push(12); // red color index
    write_varint(&mut buf, 2).unwrap();
    write_string(&mut buf, "Steve").unwrap();
    write_string(&mut buf, "Alex").unwrap();
    assert_eq!(
        ServerPacket::decode(0x3E, &buf).unwrap(),
        ServerPacket::Teams {
            name: "red".into(),
            mode: 0,
            display_name: Some("Red Team".into()),
            prefix: Some("§c".into()),
            suffix: Some(" [R]".into()),
            friendly_flags: 0x03,
            name_tag_visibility: Some("always".into()),
            color: 12,
            players: vec!["Steve".into(), "Alex".into()],
        }
    );

    buf.clear();
    write_string(&mut buf, "red").unwrap();
    buf.push(1); // remove
    assert_eq!(
        ServerPacket::decode(0x3E, &buf).unwrap(),
        ServerPacket::Teams {
            name: "red".into(),
            mode: 1,
            display_name: None,
            prefix: None,
            suffix: None,
            friendly_flags: 0,
            name_tag_visibility: None,
            color: -1,
            players: Vec::new(),
        }
    );

    buf.clear();
    write_string(&mut buf, "red").unwrap();
    buf.push(2); // update info
    write_string(&mut buf, "Crimson").unwrap();
    write_string(&mut buf, "§4").unwrap();
    write_string(&mut buf, "").unwrap();
    buf.push(0x01);
    write_string(&mut buf, "never").unwrap();
    buf.push((-1i8) as u8);
    assert_eq!(
        ServerPacket::decode(0x3E, &buf).unwrap(),
        ServerPacket::Teams {
            name: "red".into(),
            mode: 2,
            display_name: Some("Crimson".into()),
            prefix: Some("§4".into()),
            suffix: Some("".into()),
            friendly_flags: 0x01,
            name_tag_visibility: Some("never".into()),
            color: -1,
            players: Vec::new(),
        }
    );

    buf.clear();
    write_string(&mut buf, "red").unwrap();
    buf.push(3); // add players
    write_varint(&mut buf, 1).unwrap();
    write_string(&mut buf, "Herobrine").unwrap();
    assert_eq!(
        ServerPacket::decode(0x3E, &buf).unwrap(),
        ServerPacket::Teams {
            name: "red".into(),
            mode: 3,
            display_name: None,
            prefix: None,
            suffix: None,
            friendly_flags: 0,
            name_tag_visibility: None,
            color: -1,
            players: vec!["Herobrine".into()],
        }
    );
}

#[test]
fn encode_expanded_client_packets() {
    // 0x02 UseEntity
    let (id, payload) = ClientPacket::UseEntity {
        target_id: 420,
        action: 1,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x02);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_varint(&mut cur).unwrap(), 420);
    assert_eq!(read_varint(&mut cur).unwrap(), 1);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x07 PlayerDigging
    let pos = BlockPos::new(-12, 64, 34);
    let (id, payload) = ClientPacket::PlayerDigging {
        status: 2,
        pos,
        face: 1,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x07);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_varint(&mut cur).unwrap(), 2);
    assert_eq!(read_block_pos(&mut cur).unwrap(), pos);
    assert_eq!(read_i8(&mut cur).unwrap(), 1);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x08 PlayerBlockPlacement with held item (-1 -> empty slot)
    let (id, payload) = ClientPacket::PlayerBlockPlacement {
        pos: BlockPos::new(-1, -1, -1),
        face: -1,
        held_item_id: -1,
        cursor_x: 0,
        cursor_y: 0,
        cursor_z: 0,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x08);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_block_pos(&mut cur).unwrap(), BlockPos::new(-1, -1, -1));
    assert_eq!(read_u8(&mut cur).unwrap(), 255);
    assert_eq!(read_i16(&mut cur).unwrap(), -1);
    assert_eq!(read_u8(&mut cur).unwrap(), 0);
    assert_eq!(read_u8(&mut cur).unwrap(), 0);
    assert_eq!(read_u8(&mut cur).unwrap(), 0);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x08 PlayerBlockPlacement with held item (id >= 0 -> id, count=1, dmg=0, nbt=0)
    let (id, payload) = ClientPacket::PlayerBlockPlacement {
        pos,
        face: 1,
        held_item_id: 1,
        cursor_x: 8,
        cursor_y: 16,
        cursor_z: 4,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x08);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_block_pos(&mut cur).unwrap(), pos);
    assert_eq!(read_u8(&mut cur).unwrap(), 1);
    assert_eq!(read_i16(&mut cur).unwrap(), 1); // item_id
    assert_eq!(read_u8(&mut cur).unwrap(), 1); // count = 1
    assert_eq!(read_i16(&mut cur).unwrap(), 0); // damage = 0
    assert_eq!(read_u8(&mut cur).unwrap(), 0); // nbt = 0
    assert_eq!(read_u8(&mut cur).unwrap(), 8);
    assert_eq!(read_u8(&mut cur).unwrap(), 16);
    assert_eq!(read_u8(&mut cur).unwrap(), 4);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x09 HeldItemChange
    let (id, payload) = ClientPacket::HeldItemChange(3).encode().unwrap();
    assert_eq!(id, 0x09);
    assert_eq!(payload, vec![0x00, 0x03]);

    // 0x0A Animation
    let (id, payload) = ClientPacket::Animation.encode().unwrap();
    assert_eq!(id, 0x0A);
    assert!(payload.is_empty());

    // 0x0B EntityAction
    let (id, payload) = ClientPacket::EntityAction {
        entity_id: 77,
        action_id: 3, // START_SPRINTING
        action_param: 0,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x0B);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_varint(&mut cur).unwrap(), 77);
    assert_eq!(read_varint(&mut cur).unwrap(), 3);
    assert_eq!(read_varint(&mut cur).unwrap(), 0);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x16 ClientStatus
    let (id, payload) = ClientPacket::ClientStatus(0).encode().unwrap();
    assert_eq!(id, 0x16);
    assert_eq!(payload, vec![0x00]);
}

fn sample_enchanted_sword() -> ItemStack {
    let mut display = valkyria_nbt::NbtCompound::new();
    display.set_string("Name", "§bExcalibur");
    let mut nbt = valkyria_nbt::NbtCompound::new();
    nbt.set_compound("display", display);
    nbt.set_bool("Unbreakable", true);
    ItemStack::with_nbt(276, 1, 7, nbt)
}

#[test]
fn decode_entity_equipment_animation_and_spawn_object() {
    let mut buf = Vec::new();

    // 0x04 EntityEquipment (present item with NBT)
    let sword = sample_enchanted_sword();
    write_varint(&mut buf, 42).unwrap();
    buf.extend_from_slice(&0i16.to_be_bytes()); // held item slot
    write_item_stack(&mut buf, Some(&sword)).unwrap();
    assert_eq!(
        ServerPacket::decode(0x04, &buf).unwrap(),
        ServerPacket::EntityEquipment {
            entity_id: 42,
            slot: 0,
            item: Some(sword.clone()),
        }
    );

    // 0x04 EntityEquipment (empty slot -> None)
    buf.clear();
    write_varint(&mut buf, 99).unwrap();
    buf.extend_from_slice(&4i16.to_be_bytes()); // helmet slot
    write_item_stack(&mut buf, None).unwrap();
    assert_eq!(
        ServerPacket::decode(0x04, &buf).unwrap(),
        ServerPacket::EntityEquipment {
            entity_id: 99,
            slot: 4,
            item: None,
        }
    );

    // 0x0B EntityAnimation (0=swing, 1=hurt, 4=crit, 5=magic_crit)
    for anim in [0u8, 1, 2, 3, 4, 5] {
        buf.clear();
        write_varint(&mut buf, 314).unwrap();
        buf.push(anim);
        assert_eq!(
            ServerPacket::decode(0x0B, &buf).unwrap(),
            ServerPacket::EntityAnimation {
                entity_id: 314,
                animation: anim,
            }
        );
    }

    // 0x0E SpawnObject with data == 0 (no vx/vy/vz bytes on wire)
    buf.clear();
    write_varint(&mut buf, 500).unwrap();
    buf.push(2); // ItemStack entity (type 2)
    buf.extend_from_slice(&1024i32.to_be_bytes());
    buf.extend_from_slice(&2048i32.to_be_bytes());
    buf.extend_from_slice(&(-512i32).to_be_bytes());
    buf.push((-16i8) as u8); // pitch comes BEFORE yaw in S0E!
    buf.push(64); // yaw
    buf.extend_from_slice(&0i32.to_be_bytes()); // data = 0 -> no velocity shorts
    assert_eq!(
        ServerPacket::decode(0x0E, &buf).unwrap(),
        ServerPacket::SpawnObject {
            entity_id: 500,
            obj_type: 2,
            x_fixed: 1024,
            y_fixed: 2048,
            z_fixed: -512,
            pitch: -16,
            yaw: 64,
            data: 0,
            vx: 0,
            vy: 0,
            vz: 0,
        }
    );

    // 0x0E SpawnObject with data < 0 (still no vx/vy/vz bytes per S0EPacketSpawnObject.java)
    buf.clear();
    write_varint(&mut buf, 501).unwrap();
    buf.push(130); // unsigned obj_type > 127
    buf.extend_from_slice(&0i32.to_be_bytes());
    buf.extend_from_slice(&64i32.to_be_bytes());
    buf.extend_from_slice(&0i32.to_be_bytes());
    buf.push(0);
    buf.push(0);
    buf.extend_from_slice(&(-1i32).to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x0E, &buf).unwrap(),
        ServerPacket::SpawnObject {
            entity_id: 501,
            obj_type: 130,
            x_fixed: 0,
            y_fixed: 64,
            z_fixed: 0,
            pitch: 0,
            yaw: 0,
            data: -1,
            vx: 0,
            vy: 0,
            vz: 0,
        }
    );

    // 0x0E SpawnObject with data > 0 (reads vx, vy, vz)
    buf.clear();
    write_varint(&mut buf, 502).unwrap();
    buf.push(60); // Arrow
    buf.extend_from_slice(&320i32.to_be_bytes());
    buf.extend_from_slice(&2100i32.to_be_bytes());
    buf.extend_from_slice(&(-960i32).to_be_bytes());
    buf.push(25); // pitch
    buf.push((-90i8) as u8); // yaw
    buf.extend_from_slice(&42i32.to_be_bytes()); // shooter entity_id > 0
    buf.extend_from_slice(&4000i16.to_be_bytes());
    buf.extend_from_slice(&(-1200i16).to_be_bytes());
    buf.extend_from_slice(&2500i16.to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x0E, &buf).unwrap(),
        ServerPacket::SpawnObject {
            entity_id: 502,
            obj_type: 60,
            x_fixed: 320,
            y_fixed: 2100,
            z_fixed: -960,
            pitch: 25,
            yaw: -90,
            data: 42,
            vx: 4000,
            vy: -1200,
            vz: 2500,
        }
    );
}

#[test]
fn decode_world_effects_sound_particles_and_title() {
    let mut buf = Vec::new();

    // 0x25 BlockBreakAnim (active stage and reset stage -1)
    let pos = BlockPos::new(12, 64, -34);
    write_varint(&mut buf, 7).unwrap();
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push(5);
    assert_eq!(
        ServerPacket::decode(0x25, &buf).unwrap(),
        ServerPacket::BlockBreakAnim {
            breaker_id: 7,
            pos,
            destroy_stage: 5,
        }
    );

    buf.clear();
    write_varint(&mut buf, 7).unwrap();
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push((-1i8) as u8);
    assert_eq!(
        ServerPacket::decode(0x25, &buf).unwrap(),
        ServerPacket::BlockBreakAnim {
            breaker_id: 7,
            pos,
            destroy_stage: -1,
        }
    );

    // 0x27 Explosion
    buf.clear();
    buf.extend_from_slice(&10.5f32.to_be_bytes());
    buf.extend_from_slice(&64.0f32.to_be_bytes());
    buf.extend_from_slice(&(-20.25f32).to_be_bytes());
    buf.extend_from_slice(&4.0f32.to_be_bytes());
    buf.extend_from_slice(&2i32.to_be_bytes()); // count = 2
    buf.extend_from_slice(&[(-1i8) as u8, 0, 1]);
    buf.extend_from_slice(&[2, (-3i8) as u8, (-4i8) as u8]);
    buf.extend_from_slice(&0.5f32.to_be_bytes());
    buf.extend_from_slice(&1.25f32.to_be_bytes());
    buf.extend_from_slice(&(-0.75f32).to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x27, &buf).unwrap(),
        ServerPacket::Explosion {
            x: 10.5,
            y: 64.0,
            z: -20.25,
            radius: 4.0,
            affected_blocks: vec![(-1, 0, 1), (2, -3, -4)],
            player_motion: [0.5, 1.25, -0.75],
        }
    );

    // 0x27 Explosion with negative count rejected
    buf.clear();
    buf.extend_from_slice(&0.0f32.to_be_bytes());
    buf.extend_from_slice(&0.0f32.to_be_bytes());
    buf.extend_from_slice(&0.0f32.to_be_bytes());
    buf.extend_from_slice(&1.0f32.to_be_bytes());
    buf.extend_from_slice(&(-5i32).to_be_bytes());
    assert!(matches!(
        ServerPacket::decode(0x27, &buf),
        Err(ProtoError::InvalidLength(-5))
    ));

    // 0x29 SoundEffect
    buf.clear();
    write_string(&mut buf, "random.explode").unwrap();
    buf.extend_from_slice(&800i32.to_be_bytes());
    buf.extend_from_slice(&512i32.to_be_bytes());
    buf.extend_from_slice(&(-160i32).to_be_bytes());
    buf.extend_from_slice(&4.0f32.to_be_bytes());
    buf.push(180); // unsigned pitch > 127
    assert_eq!(
        ServerPacket::decode(0x29, &buf).unwrap(),
        ServerPacket::SoundEffect {
            sound_name: "random.explode".into(),
            x_fixed8: 800,
            y_fixed8: 512,
            z_fixed8: -160,
            volume: 4.0,
            pitch: 180,
        }
    );

    // 0x2A Particles helper
    let encode_particle = |particle_id: i32, extra: &[i32]| {
        let mut b = Vec::new();
        b.extend_from_slice(&particle_id.to_be_bytes());
        b.push(1); // long_distance = true
        b.extend_from_slice(&1.5f32.to_be_bytes());
        b.extend_from_slice(&65.0f32.to_be_bytes());
        b.extend_from_slice(&(-3.5f32).to_be_bytes());
        b.extend_from_slice(&0.1f32.to_be_bytes());
        b.extend_from_slice(&0.2f32.to_be_bytes());
        b.extend_from_slice(&0.3f32.to_be_bytes());
        b.extend_from_slice(&0.05f32.to_be_bytes());
        b.extend_from_slice(&12i32.to_be_bytes());
        for &arg in extra {
            write_varint(&mut b, arg).unwrap();
        }
        b
    };

    // 0x2A Particles: id 9 (CRIT) -> 0 extra args
    assert_eq!(
        ServerPacket::decode(0x2A, &encode_particle(9, &[])).unwrap(),
        ServerPacket::Particles {
            particle_id: 9,
            long_distance: true,
            x: 1.5,
            y: 65.0,
            z: -3.5,
            offset_x: 0.1,
            offset_y: 0.2,
            offset_z: 0.3,
            particle_data: 0.05,
            count: 12,
            extra_args: vec![],
        }
    );

    // 0x2A Particles: id 36 (ITEM_CRACK) -> 2 extra VarInt args
    assert_eq!(
        ServerPacket::decode(0x2A, &encode_particle(36, &[276, 0])).unwrap(),
        ServerPacket::Particles {
            particle_id: 36,
            long_distance: true,
            x: 1.5,
            y: 65.0,
            z: -3.5,
            offset_x: 0.1,
            offset_y: 0.2,
            offset_z: 0.3,
            particle_data: 0.05,
            count: 12,
            extra_args: vec![276, 0],
        }
    );

    // 0x2A Particles: id 37 (BLOCK_CRACK) -> 1 extra VarInt arg
    assert_eq!(
        ServerPacket::decode(0x2A, &encode_particle(37, &[4097])).unwrap(),
        ServerPacket::Particles {
            particle_id: 37,
            long_distance: true,
            x: 1.5,
            y: 65.0,
            z: -3.5,
            offset_x: 0.1,
            offset_y: 0.2,
            offset_z: 0.3,
            particle_data: 0.05,
            count: 12,
            extra_args: vec![4097],
        }
    );

    // 0x2A Particles: id 38 (BLOCK_DUST) -> 1 extra VarInt arg
    assert_eq!(
        ServerPacket::decode(0x2A, &encode_particle(38, &[12])).unwrap(),
        ServerPacket::Particles {
            particle_id: 38,
            long_distance: true,
            x: 1.5,
            y: 65.0,
            z: -3.5,
            offset_x: 0.1,
            offset_y: 0.2,
            offset_z: 0.3,
            particle_data: 0.05,
            count: 12,
            extra_args: vec![12],
        }
    );

    // 0x45 Title: all 5 vanilla actions (0=TITLE, 1=SUBTITLE, 2=TIMES, 3=CLEAR, 4=RESET)
    buf.clear();
    write_varint(&mut buf, 0).unwrap();
    write_string(&mut buf, r#"{"text":"VICTORY"}"#).unwrap();
    assert_eq!(
        ServerPacket::decode(0x45, &buf).unwrap(),
        ServerPacket::Title {
            action: 0,
            text_json: Some(r#"{"text":"VICTORY"}"#.into()),
            fade_in: 0,
            stay: 0,
            fade_out: 0,
        }
    );

    buf.clear();
    write_varint(&mut buf, 1).unwrap();
    write_string(&mut buf, r#"{"text":"GG"}"#).unwrap();
    assert_eq!(
        ServerPacket::decode(0x45, &buf).unwrap(),
        ServerPacket::Title {
            action: 1,
            text_json: Some(r#"{"text":"GG"}"#.into()),
            fade_in: 0,
            stay: 0,
            fade_out: 0,
        }
    );

    buf.clear();
    write_varint(&mut buf, 2).unwrap();
    buf.extend_from_slice(&10i32.to_be_bytes());
    buf.extend_from_slice(&70i32.to_be_bytes());
    buf.extend_from_slice(&20i32.to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x45, &buf).unwrap(),
        ServerPacket::Title {
            action: 2,
            text_json: None,
            fade_in: 10,
            stay: 70,
            fade_out: 20,
        }
    );

    for action in [3, 4] {
        buf.clear();
        write_varint(&mut buf, action).unwrap();
        assert_eq!(
            ServerPacket::decode(0x45, &buf).unwrap(),
            ServerPacket::Title {
                action,
                text_json: None,
                fade_in: 0,
                stay: 0,
                fade_out: 0,
            }
        );
    }

    buf.clear();
    write_varint(&mut buf, 9).unwrap();
    assert!(matches!(
        ServerPacket::decode(0x45, &buf),
        Err(ProtoError::InvalidPacket(_))
    ));
}

#[test]
fn decode_inventory_server_packets() {
    let mut buf = Vec::new();
    let sword = sample_enchanted_sword();
    let apples = ItemStack::new(260, 16, 0);

    // 0x2D OpenWindow (standard chest — no entity_id)
    buf.push(3);
    write_string(&mut buf, "minecraft:chest").unwrap();
    write_string(&mut buf, r#"{"text":"Large Chest"}"#).unwrap();
    buf.push(54);
    assert_eq!(
        ServerPacket::decode(0x2D, &buf).unwrap(),
        ServerPacket::OpenWindow {
            window_id: 3,
            window_type: "minecraft:chest".into(),
            title_json: r#"{"text":"Large Chest"}"#.into(),
            slot_count: 54,
            entity_id: None,
        }
    );

    // 0x2D OpenWindow ("EntityHorse" — reads entity_id: i32)
    buf.clear();
    buf.push(4);
    write_string(&mut buf, "EntityHorse").unwrap();
    write_string(&mut buf, r#"{"text":"Horse"}"#).unwrap();
    buf.push(17);
    buf.extend_from_slice(&8888i32.to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x2D, &buf).unwrap(),
        ServerPacket::OpenWindow {
            window_id: 4,
            window_type: "EntityHorse".into(),
            title_json: r#"{"text":"Horse"}"#.into(),
            slot_count: 17,
            entity_id: Some(8888),
        }
    );

    // 0x2E CloseWindow
    assert_eq!(
        ServerPacket::decode(0x2E, &[130]).unwrap(),
        ServerPacket::CloseWindow(130)
    );

    // 0x2F SetSlot (cursor slot: window_id = -1, slot = -1, item with NBT)
    buf.clear();
    buf.push((-1i8) as u8);
    buf.extend_from_slice(&(-1i16).to_be_bytes());
    write_item_stack(&mut buf, Some(&sword)).unwrap();
    assert_eq!(
        ServerPacket::decode(0x2F, &buf).unwrap(),
        ServerPacket::SetSlot {
            window_id: -1,
            slot: -1,
            item: Some(sword.clone()),
        }
    );

    // 0x2F SetSlot (empty item in player inventory)
    buf.clear();
    buf.push(0);
    buf.extend_from_slice(&36i16.to_be_bytes());
    write_item_stack(&mut buf, None).unwrap();
    assert_eq!(
        ServerPacket::decode(0x2F, &buf).unwrap(),
        ServerPacket::SetSlot {
            window_id: 0,
            slot: 36,
            item: None,
        }
    );

    // 0x30 WindowItems (mix of None, plain ItemStack, and NBT ItemStack)
    buf.clear();
    buf.push(2); // window_id
    buf.extend_from_slice(&3i16.to_be_bytes()); // count = 3
    write_item_stack(&mut buf, None).unwrap();
    write_item_stack(&mut buf, Some(&apples)).unwrap();
    write_item_stack(&mut buf, Some(&sword)).unwrap();
    assert_eq!(
        ServerPacket::decode(0x30, &buf).unwrap(),
        ServerPacket::WindowItems {
            window_id: 2,
            items: vec![None, Some(apples), Some(sword)],
        }
    );

    // 0x30 WindowItems negative count rejected
    buf.clear();
    buf.push(0);
    buf.extend_from_slice(&(-1i16).to_be_bytes());
    assert!(matches!(
        ServerPacket::decode(0x30, &buf),
        Err(ProtoError::InvalidLength(-1))
    ));
}

#[test]
fn encode_inventory_client_packets() {
    let sword = sample_enchanted_sword();

    // 0x0D CloseWindow
    let (id, payload) = ClientPacket::CloseWindow(5).encode().unwrap();
    assert_eq!(id, 0x0D);
    assert_eq!(payload, vec![5]);

    // 0x0E ClickWindow (with NBT ItemStack)
    let (id, payload) = ClientPacket::ClickWindow {
        window_id: 1,
        slot: 36,
        button: 0,
        action_number: 42,
        mode: 1,
        clicked_item: Some(sword.clone()),
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x0E);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_u8(&mut cur).unwrap(), 1);
    assert_eq!(read_i16(&mut cur).unwrap(), 36);
    assert_eq!(read_i8(&mut cur).unwrap(), 0);
    assert_eq!(read_i16(&mut cur).unwrap(), 42);
    assert_eq!(read_i8(&mut cur).unwrap(), 1);
    assert_eq!(read_item_stack(&mut cur).unwrap(), Some(sword.clone()));
    assert_eq!(cur.position() as usize, payload.len());

    // 0x0E ClickWindow (outside window drop: slot = -999, clicked_item = None)
    let (id, payload) = ClientPacket::ClickWindow {
        window_id: 0,
        slot: -999,
        button: 1,
        action_number: -3,
        mode: 0,
        clicked_item: None,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x0E);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_u8(&mut cur).unwrap(), 0);
    assert_eq!(read_i16(&mut cur).unwrap(), -999);
    assert_eq!(read_i8(&mut cur).unwrap(), 1);
    assert_eq!(read_i16(&mut cur).unwrap(), -3);
    assert_eq!(read_i8(&mut cur).unwrap(), 0);
    assert_eq!(read_item_stack(&mut cur).unwrap(), None);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x10 CreativeInventoryAction (with NBT ItemStack)
    let (id, payload) = ClientPacket::CreativeInventoryAction {
        slot: 36,
        item: Some(sword.clone()),
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x10);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_i16(&mut cur).unwrap(), 36);
    assert_eq!(read_item_stack(&mut cur).unwrap(), Some(sword));
    assert_eq!(cur.position() as usize, payload.len());

    // 0x10 CreativeInventoryAction (clear slot with None)
    let (id, payload) = ClientPacket::CreativeInventoryAction {
        slot: -1,
        item: None,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x10);
    assert_eq!(payload, vec![0xFF, 0xFF, 0xFF, 0xFF]);
}

#[test]
fn read_entity_metadata_all_eight_types() {
    let sword = sample_enchanted_sword();
    let apple = ItemStack::new(260, 4, 0);
    let mut buf = Vec::new();

    // Type 0: Byte (index 0 = entity flags)
    buf.push((0 << 5) | 0);
    buf.push((-128i8) as u8);

    // Type 1: Short (index 1 = air)
    buf.push((1 << 5) | 1);
    buf.extend_from_slice(&300i16.to_be_bytes());

    // Type 2: Int (index 12 = age)
    buf.push((2 << 5) | 12);
    buf.extend_from_slice(&(-24000i32).to_be_bytes());

    // Type 3: Float (index 6 = health)
    buf.push((3 << 5) | 6);
    buf.extend_from_slice(&19.5f32.to_be_bytes());

    // Type 4: String (index 2 = custom name)
    buf.push((4 << 5) | 2);
    write_string(&mut buf, "Dinnerbone").unwrap();

    // Type 5: ItemStack (empty, plain, and with NBT)
    buf.push((5 << 5) | 8);
    write_item_stack(&mut buf, None).unwrap();
    buf.push((5 << 5) | 9);
    write_item_stack(&mut buf, Some(&apple)).unwrap();
    buf.push((5 << 5) | 10);
    write_item_stack(&mut buf, Some(&sword)).unwrap();

    // Type 6: BlockPos (3 * i32, index 16)
    buf.push((6 << 5) | 16);
    buf.extend_from_slice(&(-15i32).to_be_bytes());
    buf.extend_from_slice(&64i32.to_be_bytes());
    buf.extend_from_slice(&256i32.to_be_bytes());

    // Type 7: Rotations (3 * f32, index 17)
    buf.push((7 << 5) | 17);
    buf.extend_from_slice(&15.0f32.to_be_bytes());
    buf.extend_from_slice(&(-30.5f32).to_be_bytes());
    buf.extend_from_slice(&45.25f32.to_be_bytes());

    // Terminator 127 + trailing sentinel byte
    buf.push(127);
    let expected_end = buf.len();
    buf.push(0xAA);

    let mut cur = Cursor::new(buf.as_slice());
    let entries = read_entity_metadata(&mut cur).unwrap();
    assert_eq!(cur.position() as usize, expected_end);
    assert_eq!(read_u8(&mut cur).unwrap(), 0xAA);

    assert_eq!(
        entries,
        vec![
            EntityMetadataEntry {
                index: 0,
                value: EntityMetadataValue::Byte(-128),
            },
            EntityMetadataEntry {
                index: 1,
                value: EntityMetadataValue::Short(300),
            },
            EntityMetadataEntry {
                index: 12,
                value: EntityMetadataValue::Int(-24000),
            },
            EntityMetadataEntry {
                index: 6,
                value: EntityMetadataValue::Float(19.5),
            },
            EntityMetadataEntry {
                index: 2,
                value: EntityMetadataValue::String("Dinnerbone".into()),
            },
            EntityMetadataEntry {
                index: 8,
                value: EntityMetadataValue::ItemStack(None),
            },
            EntityMetadataEntry {
                index: 9,
                value: EntityMetadataValue::ItemStack(Some(apple)),
            },
            EntityMetadataEntry {
                index: 10,
                value: EntityMetadataValue::ItemStack(Some(sword)),
            },
            EntityMetadataEntry {
                index: 16,
                value: EntityMetadataValue::BlockPos(BlockPos::new(-15, 64, 256)),
            },
            EntityMetadataEntry {
                index: 17,
                value: EntityMetadataValue::Rotations([15.0, -30.5, 45.25]),
            },
        ]
    );

    // Empty list (just terminator)
    let mut empty_cur = Cursor::new([127u8].as_slice());
    assert!(read_entity_metadata(&mut empty_cur).unwrap().is_empty());
}

#[test]
fn decode_all_remaining_server_packets() {
    let mut buf = Vec::new();
    let pos = BlockPos::new(-42, 70, 128);
    let mut sample_nbt = NbtCompound::new();
    sample_nbt.set_string("id", "Sign");
    sample_nbt.set_int("x", -42);

    // 0x07 Respawn
    buf.extend_from_slice(&(-1i32).to_be_bytes()); // Nether
    buf.push(3); // Hard
    buf.push(0); // Survival
    write_string(&mut buf, "default").unwrap();
    assert_eq!(
        ServerPacket::decode(0x07, &buf).unwrap(),
        ServerPacket::Respawn {
            dimension: -1,
            difficulty: 3,
            gamemode: 0,
            level_type: "default".into(),
        }
    );

    // 0x0A UseBed
    buf.clear();
    write_varint(&mut buf, 12).unwrap();
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x0A, &buf).unwrap(),
        ServerPacket::UseBed { entity_id: 12, pos }
    );

    // 0x0D CollectItem
    buf.clear();
    write_varint(&mut buf, 501).unwrap();
    write_varint(&mut buf, 42).unwrap();
    assert_eq!(
        ServerPacket::decode(0x0D, &buf).unwrap(),
        ServerPacket::CollectItem {
            collected_eid: 501,
            collector_eid: 42,
        }
    );

    // 0x10 SpawnPainting
    buf.clear();
    write_varint(&mut buf, 88).unwrap();
    write_string(&mut buf, "Kebab").unwrap();
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push(2); // North
    assert_eq!(
        ServerPacket::decode(0x10, &buf).unwrap(),
        ServerPacket::SpawnPainting {
            entity_id: 88,
            title: "Kebab".into(),
            pos,
            direction: 2,
        }
    );

    // 0x11 SpawnXpOrb
    buf.clear();
    write_varint(&mut buf, 99).unwrap();
    buf.extend_from_slice(&320i32.to_be_bytes());
    buf.extend_from_slice(&2048i32.to_be_bytes());
    buf.extend_from_slice(&(-640i32).to_be_bytes());
    buf.extend_from_slice(&17i16.to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x11, &buf).unwrap(),
        ServerPacket::SpawnXpOrb {
            entity_id: 99,
            x_fixed: 320,
            y_fixed: 2048,
            z_fixed: -640,
            count: 17,
        }
    );

    // 0x14 EntityIdle
    buf.clear();
    write_varint(&mut buf, 77).unwrap();
    assert_eq!(
        ServerPacket::decode(0x14, &buf).unwrap(),
        ServerPacket::EntityIdle { entity_id: 77 }
    );

    // 0x1A EntityStatus (fixed i32 entity_id + i8 status!)
    buf.clear();
    buf.extend_from_slice(&1024i32.to_be_bytes());
    buf.push(2); // hurt
    assert_eq!(
        ServerPacket::decode(0x1A, &buf).unwrap(),
        ServerPacket::EntityStatus {
            entity_id: 1024,
            status: 2,
        }
    );

    // 0x1B EntityAttach (fixed i32 entity_id + fixed i32 vehicle_id + bool leash)
    buf.clear();
    buf.extend_from_slice(&42i32.to_be_bytes());
    buf.extend_from_slice(&(-1i32).to_be_bytes());
    buf.push(1);
    assert_eq!(
        ServerPacket::decode(0x1B, &buf).unwrap(),
        ServerPacket::EntityAttach {
            entity_id: 42,
            vehicle_id: -1,
            leash: true,
        }
    );

    // 0x1C EntityMetadata
    buf.clear();
    write_varint(&mut buf, 303).unwrap();
    buf.push((0 << 5) | 0);
    buf.push(0x01); // on fire
    buf.push((3 << 5) | 6);
    buf.extend_from_slice(&20.0f32.to_be_bytes());
    buf.push(127);
    assert_eq!(
        ServerPacket::decode(0x1C, &buf).unwrap(),
        ServerPacket::EntityMetadata {
            entity_id: 303,
            entries: vec![
                EntityMetadataEntry {
                    index: 0,
                    value: EntityMetadataValue::Byte(0x01),
                },
                EntityMetadataEntry {
                    index: 6,
                    value: EntityMetadataValue::Float(20.0),
                },
            ],
        }
    );

    // 0x1D EntityEffect (wire byte 1 = show particles => hide_particles: false; 0 = hide => true)
    buf.clear();
    write_varint(&mut buf, 42).unwrap();
    buf.push(1); // speed
    buf.push(1); // amplifier II
    write_varint(&mut buf, 600).unwrap();
    buf.push(0); // 0 on wire = hide particles (S1DPacketEntityEffect.java:29)
    assert_eq!(
        ServerPacket::decode(0x1D, &buf).unwrap(),
        ServerPacket::EntityEffect {
            entity_id: 42,
            effect_id: 1,
            amplifier: 1,
            duration: 600,
            hide_particles: true,
        }
    );
    *buf.last_mut().unwrap() = 1; // 1 on wire = show particles
    assert_eq!(
        ServerPacket::decode(0x1D, &buf).unwrap(),
        ServerPacket::EntityEffect {
            entity_id: 42,
            effect_id: 1,
            amplifier: 1,
            duration: 600,
            hide_particles: false,
        }
    );

    // 0x1E RemoveEntityEffect
    buf.clear();
    write_varint(&mut buf, 42).unwrap();
    buf.push(1);
    assert_eq!(
        ServerPacket::decode(0x1E, &buf).unwrap(),
        ServerPacket::RemoveEntityEffect {
            entity_id: 42,
            effect_id: 1,
        }
    );

    // 0x20 EntityProperties
    let mod_uuid = [0x12u8; 16];
    buf.clear();
    write_varint(&mut buf, 42).unwrap();
    buf.extend_from_slice(&2i32.to_be_bytes()); // 2 properties
    write_string(&mut buf, "generic.movementSpeed").unwrap();
    buf.extend_from_slice(&0.1f64.to_be_bytes());
    write_varint(&mut buf, 1).unwrap(); // 1 modifier
    buf.extend_from_slice(&mod_uuid);
    buf.extend_from_slice(&0.3f64.to_be_bytes());
    buf.push(2); // multiply total
    write_string(&mut buf, "generic.maxHealth").unwrap();
    buf.extend_from_slice(&20.0f64.to_be_bytes());
    write_varint(&mut buf, 0).unwrap(); // 0 modifiers
    assert_eq!(
        ServerPacket::decode(0x20, &buf).unwrap(),
        ServerPacket::EntityProperties {
            entity_id: 42,
            properties: vec![
                EntityProperty {
                    key: "generic.movementSpeed".into(),
                    base_value: 0.1,
                    modifiers: vec![EntityAttributeModifier {
                        uuid: mod_uuid,
                        amount: 0.3,
                        operation: 2,
                    }],
                },
                EntityProperty {
                    key: "generic.maxHealth".into(),
                    base_value: 20.0,
                    modifiers: vec![],
                },
            ],
        }
    );

    // 0x24 BlockAction
    buf.clear();
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push(1); // chest players
    buf.push(2);
    write_varint(&mut buf, 54).unwrap(); // chest block id
    assert_eq!(
        ServerPacket::decode(0x24, &buf).unwrap(),
        ServerPacket::BlockAction {
            pos,
            byte1: 1,
            byte2: 2,
            block_id: 54,
        }
    );

    // 0x28 Effect
    buf.clear();
    buf.extend_from_slice(&2001i32.to_be_bytes()); // block break particles+sound
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.extend_from_slice(&1i32.to_be_bytes()); // stone
    buf.push(0);
    assert_eq!(
        ServerPacket::decode(0x28, &buf).unwrap(),
        ServerPacket::Effect {
            effect_id: 2001,
            pos,
            data: 1,
            disable_relative_volume: false,
        }
    );

    // 0x2B ChangeGameState
    buf.clear();
    buf.push(3); // change gamemode
    buf.extend_from_slice(&1.0f32.to_be_bytes()); // creative
    assert_eq!(
        ServerPacket::decode(0x2B, &buf).unwrap(),
        ServerPacket::ChangeGameState {
            reason: 3,
            value: 1.0,
        }
    );

    // 0x2C SpawnGlobalEntity
    buf.clear();
    write_varint(&mut buf, 5000).unwrap();
    buf.push(1); // lightning bolt
    buf.extend_from_slice(&640i32.to_be_bytes());
    buf.extend_from_slice(&2048i32.to_be_bytes());
    buf.extend_from_slice(&(-320i32).to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x2C, &buf).unwrap(),
        ServerPacket::SpawnGlobalEntity {
            entity_id: 5000,
            kind: 1,
            x_fixed: 640,
            y_fixed: 2048,
            z_fixed: -320,
        }
    );

    // 0x31 WindowProperty
    buf.clear();
    buf.push(2);
    buf.extend_from_slice(&0i16.to_be_bytes());
    buf.extend_from_slice(&200i16.to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x31, &buf).unwrap(),
        ServerPacket::WindowProperty {
            window_id: 2,
            property: 0,
            value: 200,
        }
    );

    // 0x33 UpdateSign
    buf.clear();
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    write_string(&mut buf, r#"{"text":"L1"}"#).unwrap();
    write_string(&mut buf, r#"{"text":"L2"}"#).unwrap();
    write_string(&mut buf, r#"{"text":"L3"}"#).unwrap();
    write_string(&mut buf, r#"{"text":"L4"}"#).unwrap();
    assert_eq!(
        ServerPacket::decode(0x33, &buf).unwrap(),
        ServerPacket::UpdateSign {
            pos,
            lines_json: [
                r#"{"text":"L1"}"#.into(),
                r#"{"text":"L2"}"#.into(),
                r#"{"text":"L3"}"#.into(),
                r#"{"text":"L4"}"#.into(),
            ],
        }
    );

    // 0x34 MapData
    buf.clear();
    write_varint(&mut buf, 7).unwrap();
    buf.push(2); // scale
    let tail = vec![0x00, 0x00]; // 0 icons, 0 columns
    buf.extend_from_slice(&tail);
    assert_eq!(
        ServerPacket::decode(0x34, &buf).unwrap(),
        ServerPacket::MapData {
            map_id: 7,
            scale: 2,
            raw_tail: tail,
        }
    );

    // 0x35 UpdateTileEntity (with NBT and without NBT)
    buf.clear();
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push(1); // mob spawner
    valkyria_nbt::write_optional_nbt(&mut buf, Some(&sample_nbt)).unwrap();
    assert_eq!(
        ServerPacket::decode(0x35, &buf).unwrap(),
        ServerPacket::UpdateTileEntity {
            pos,
            action: 1,
            nbt: Some(sample_nbt.clone()),
        }
    );
    buf.clear();
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    buf.push(5);
    buf.push(0); // TAG_End -> None
    assert_eq!(
        ServerPacket::decode(0x35, &buf).unwrap(),
        ServerPacket::UpdateTileEntity {
            pos,
            action: 5,
            nbt: None,
        }
    );

    // 0x36 SignEditorOpen
    buf.clear();
    buf.extend_from_slice(&pos.to_long_189().to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x36, &buf).unwrap(),
        ServerPacket::SignEditorOpen(pos)
    );

    // 0x37 Statistics
    buf.clear();
    write_varint(&mut buf, 2).unwrap();
    write_string(&mut buf, "stat.jump").unwrap();
    write_varint(&mut buf, 123).unwrap();
    write_string(&mut buf, "stat.walkOneCm").unwrap();
    write_varint(&mut buf, 9999).unwrap();
    assert_eq!(
        ServerPacket::decode(0x37, &buf).unwrap(),
        ServerPacket::Statistics(vec![
            ("stat.jump".into(), 123),
            ("stat.walkOneCm".into(), 9999),
        ])
    );

    // 0x3A TabComplete
    buf.clear();
    write_varint(&mut buf, 2).unwrap();
    write_string(&mut buf, "Steve").unwrap();
    write_string(&mut buf, "Alex").unwrap();
    assert_eq!(
        ServerPacket::decode(0x3A, &buf).unwrap(),
        ServerPacket::TabComplete(vec!["Steve".into(), "Alex".into()])
    );

    // 0x3F CustomPayload
    buf.clear();
    write_string(&mut buf, "MC|Brand").unwrap();
    buf.extend_from_slice(&[5, b'P', b'a', b'p', b'e', b'r']);
    assert_eq!(
        ServerPacket::decode(0x3F, &buf).unwrap(),
        ServerPacket::CustomPayload {
            channel: "MC|Brand".into(),
            data: vec![5, b'P', b'a', b'p', b'e', b'r'],
        }
    );

    // 0x41 ServerDifficulty
    assert_eq!(
        ServerPacket::decode(0x41, &[2]).unwrap(),
        ServerPacket::ServerDifficulty(2)
    );

    // 0x42 CombatEvent (ENTITY_DIED)
    buf.clear();
    write_varint(&mut buf, 2).unwrap();
    let combat_tail = vec![0x01, 0x00, 0x00, 0x00, 0x02];
    buf.extend_from_slice(&combat_tail);
    assert_eq!(
        ServerPacket::decode(0x42, &buf).unwrap(),
        ServerPacket::CombatEvent {
            event: 2,
            raw_tail: combat_tail,
        }
    );

    // 0x43 Camera
    buf.clear();
    write_varint(&mut buf, 42).unwrap();
    assert_eq!(
        ServerPacket::decode(0x43, &buf).unwrap(),
        ServerPacket::Camera(42)
    );

    // 0x44 WorldBorder (SET_SIZE)
    buf.clear();
    write_varint(&mut buf, 0).unwrap();
    let border_tail = 1000.0f64.to_be_bytes().to_vec();
    buf.extend_from_slice(&border_tail);
    assert_eq!(
        ServerPacket::decode(0x44, &buf).unwrap(),
        ServerPacket::WorldBorder {
            action: 0,
            raw_tail: border_tail,
        }
    );

    // 0x47 PlayerListHeaderFooter
    buf.clear();
    write_string(&mut buf, r#"{"text":"Welcome"}"#).unwrap();
    write_string(&mut buf, r#"{"text":"play.example.net"}"#).unwrap();
    assert_eq!(
        ServerPacket::decode(0x47, &buf).unwrap(),
        ServerPacket::PlayerListHeaderFooter {
            header_json: r#"{"text":"Welcome"}"#.into(),
            footer_json: r#"{"text":"play.example.net"}"#.into(),
        }
    );

    // 0x48 ResourcePackSend
    buf.clear();
    write_string(&mut buf, "https://example.com/pack.zip").unwrap();
    write_string(&mut buf, "deadbeef0123456789abcdef").unwrap();
    assert_eq!(
        ServerPacket::decode(0x48, &buf).unwrap(),
        ServerPacket::ResourcePackSend {
            url: "https://example.com/pack.zip".into(),
            hash: "deadbeef0123456789abcdef".into(),
        }
    );

    // 0x49 UpdateEntityNbt (with NBT and None)
    buf.clear();
    write_varint(&mut buf, 42).unwrap();
    valkyria_nbt::write_optional_nbt(&mut buf, Some(&sample_nbt)).unwrap();
    assert_eq!(
        ServerPacket::decode(0x49, &buf).unwrap(),
        ServerPacket::UpdateEntityNbt {
            entity_id: 42,
            nbt: Some(sample_nbt),
        }
    );
    buf.clear();
    write_varint(&mut buf, 42).unwrap();
    buf.push(0);
    assert_eq!(
        ServerPacket::decode(0x49, &buf).unwrap(),
        ServerPacket::UpdateEntityNbt {
            entity_id: 42,
            nbt: None,
        }
    );
}

#[test]
fn encode_all_remaining_client_packets() {
    let pos = BlockPos::new(10, 64, -20);

    // 0x0C SteerVehicle
    let (id, payload) = ClientPacket::SteerVehicle {
        sideways: 0.5,
        forward: -1.0,
        flags: 0x03,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x0C);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_f32(&mut cur).unwrap(), 0.5);
    assert_eq!(read_f32(&mut cur).unwrap(), -1.0);
    assert_eq!(read_u8(&mut cur).unwrap(), 0x03);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x11 EnchantItem
    let (id, payload) = ClientPacket::EnchantItem {
        window_id: 3,
        enchantment: 2,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x11);
    assert_eq!(payload, vec![3, 2]);

    // 0x12 UpdateSign
    let (id, payload) = ClientPacket::UpdateSign {
        pos,
        lines_json: [
            r#"{"text":"A"}"#.into(),
            r#"{"text":"B"}"#.into(),
            r#"{"text":"C"}"#.into(),
            r#"{"text":"D"}"#.into(),
        ],
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x12);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_block_pos(&mut cur).unwrap(), pos);
    assert_eq!(read_string(&mut cur).unwrap(), r#"{"text":"A"}"#);
    assert_eq!(read_string(&mut cur).unwrap(), r#"{"text":"B"}"#);
    assert_eq!(read_string(&mut cur).unwrap(), r#"{"text":"C"}"#);
    assert_eq!(read_string(&mut cur).unwrap(), r#"{"text":"D"}"#);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x13 PlayerAbilities
    let (id, payload) = ClientPacket::PlayerAbilities {
        flags: 0x0E,
        fly_speed: 0.05,
        walk_speed: 0.1,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x13);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_u8(&mut cur).unwrap(), 0x0E);
    assert_eq!(read_f32(&mut cur).unwrap(), 0.05);
    assert_eq!(read_f32(&mut cur).unwrap(), 0.1);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x14 TabComplete (without looked_at_block)
    let (id, payload) = ClientPacket::TabComplete {
        text: "/gamemode ".into(),
        looked_at_block: None,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x14);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_string(&mut cur).unwrap(), "/gamemode ");
    assert!(!read_bool(&mut cur).unwrap());
    assert_eq!(cur.position() as usize, payload.len());

    // 0x14 TabComplete (with looked_at_block)
    let (id, payload) = ClientPacket::TabComplete {
        text: "/setblock ".into(),
        looked_at_block: Some(pos),
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x14);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_string(&mut cur).unwrap(), "/setblock ");
    assert!(read_bool(&mut cur).unwrap());
    assert_eq!(read_block_pos(&mut cur).unwrap(), pos);
    assert_eq!(cur.position() as usize, payload.len());

    // 0x18 Spectate
    let uuid = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54,
        0x32, 0x10,
    ];
    let (id, payload) = ClientPacket::Spectate(uuid).encode().unwrap();
    assert_eq!(id, 0x18);
    assert_eq!(payload, uuid.to_vec());

    // 0x19 ResourcePackStatus
    let (id, payload) = ClientPacket::ResourcePackStatus {
        hash: "abc123".into(),
        result: 3, // ACCEPTED
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x19);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_string(&mut cur).unwrap(), "abc123");
    assert_eq!(read_varint(&mut cur).unwrap(), 3);
    assert_eq!(cur.position() as usize, payload.len());
}

#[test]
fn protocol47_100_percent_play_packet_coverage() {
    // Build a minimal valid payload for EVERY SINGLE ONE of the 74 Clientbound Play packets (0x00..=0x49)
    // and verify none of them falls back to ServerPacket::Unknown.
    let zero_pos = BlockPos::new(0, 0, 0).to_long_189().to_be_bytes();
    let zero_uuid = [0u8; 16];
    let empty_str = [0u8]; // varint len = 0

    let mut clientbound_payloads: Vec<(i32, Vec<u8>)> = Vec::with_capacity(74);
    clientbound_payloads.push((0x00, vec![0])); // KeepAlive
    clientbound_payloads.push((0x01, {
        let mut b = vec![0; 4]; // entity_id
        b.extend_from_slice(&[0, 0, 0, 1, 0, 0]); // gm, dim, diff, max, "", reduced
        b
    }));
    clientbound_payloads.push((0x02, vec![0, 0])); // Chat
    clientbound_payloads.push((0x03, vec![0; 16])); // TimeUpdate
    clientbound_payloads.push((0x04, vec![0, 0, 0, 0xFF, 0xFF])); // EntityEquipment
    clientbound_payloads.push((0x05, zero_pos.to_vec())); // SpawnPosition
    clientbound_payloads.push((0x06, vec![0; 9])); // UpdateHealth (f32, varint, f32)
    clientbound_payloads.push((0x07, vec![0, 0, 0, 0, 0, 0, 0])); // Respawn
    clientbound_payloads.push((0x08, vec![0; 33])); // PlayerPosLook
    clientbound_payloads.push((0x09, vec![0])); // HeldItemChange
    clientbound_payloads.push((0x0A, [&[0u8][..], &zero_pos[..]].concat())); // UseBed
    clientbound_payloads.push((0x0B, vec![0, 0])); // EntityAnimation
    clientbound_payloads.push((0x0C, {
        let mut b = vec![0];
        b.extend_from_slice(&zero_uuid);
        b.extend_from_slice(&[0; 16]); // 3*i32, yaw, pitch, item
        b.push(127); // metadata terminator
        b
    }));
    clientbound_payloads.push((0x0D, vec![0, 0])); // CollectItem
    clientbound_payloads.push((0x0E, vec![0; 20])); // SpawnObject (data=0)
    clientbound_payloads.push((0x0F, {
        let mut b = vec![0; 23];
        b.push(127); // metadata terminator
        b
    }));
    clientbound_payloads.push((0x10, [&[0u8, 0][..], &zero_pos[..], &[0u8][..]].concat())); // SpawnPainting
    clientbound_payloads.push((0x11, vec![0; 15])); // SpawnXpOrb
    clientbound_payloads.push((0x12, vec![0; 7])); // EntityVelocity
    clientbound_payloads.push((0x13, vec![0])); // DestroyEntities (count=0)
    clientbound_payloads.push((0x14, vec![0])); // EntityIdle
    clientbound_payloads.push((0x15, vec![0; 5])); // EntityRelMove
    clientbound_payloads.push((0x16, vec![0; 4])); // EntityLook
    clientbound_payloads.push((0x17, vec![0; 7])); // EntityLookMove
    clientbound_payloads.push((0x18, vec![0; 16])); // EntityTeleport
    clientbound_payloads.push((0x19, vec![0, 0])); // EntityHeadLook
    clientbound_payloads.push((0x1A, vec![0; 5])); // EntityStatus
    clientbound_payloads.push((0x1B, vec![0; 9])); // EntityAttach
    clientbound_payloads.push((0x1C, vec![0, 127])); // EntityMetadata
    clientbound_payloads.push((0x1D, vec![0; 5])); // EntityEffect
    clientbound_payloads.push((0x1E, vec![0, 0])); // RemoveEntityEffect
    clientbound_payloads.push((0x1F, vec![0; 6])); // SetExperience
    clientbound_payloads.push((0x20, vec![0; 5])); // EntityProperties (count=0)
    clientbound_payloads.push((0x21, vec![0; 12])); // ChunkData
    clientbound_payloads.push((0x22, vec![0; 9])); // MultiBlockChange
    clientbound_payloads.push((0x23, [&zero_pos[..], &[0u8][..]].concat())); // BlockChange
    clientbound_payloads.push((0x24, [&zero_pos[..], &[0u8, 0, 0][..]].concat())); // BlockAction
    clientbound_payloads.push((0x25, [&[0u8][..], &zero_pos[..], &[0u8][..]].concat())); // BlockBreakAnim
    clientbound_payloads.push((0x26, vec![0, 0])); // MapChunkBulk
    clientbound_payloads.push((0x27, vec![0; 32])); // Explosion
    clientbound_payloads.push((0x28, vec![0; 17])); // Effect
    clientbound_payloads.push((0x29, vec![0; 18])); // SoundEffect
    clientbound_payloads.push((0x2A, vec![0; 37])); // Particles
    clientbound_payloads.push((0x2B, vec![0; 5])); // ChangeGameState
    clientbound_payloads.push((0x2C, vec![0; 14])); // SpawnGlobalEntity
    clientbound_payloads.push((0x2D, vec![0, 0, 0, 0])); // OpenWindow
    clientbound_payloads.push((0x2E, vec![0])); // CloseWindow
    clientbound_payloads.push((0x2F, vec![0, 0, 0, 0xFF, 0xFF])); // SetSlot
    clientbound_payloads.push((0x30, vec![0, 0, 0])); // WindowItems
    clientbound_payloads.push((0x31, vec![0; 5])); // WindowProperty
    clientbound_payloads.push((0x32, vec![0; 4])); // ConfirmTransaction
    clientbound_payloads.push((0x33, [&zero_pos[..], &[0u8; 4][..]].concat())); // UpdateSign
    clientbound_payloads.push((0x34, vec![0, 0])); // MapData
    clientbound_payloads.push((0x35, [&zero_pos[..], &[0u8, 0][..]].concat())); // UpdateTileEntity
    clientbound_payloads.push((0x36, zero_pos.to_vec())); // SignEditorOpen
    clientbound_payloads.push((0x37, vec![0])); // Statistics
    clientbound_payloads.push((0x38, vec![4, 0])); // PlayerListUpdate
    clientbound_payloads.push((0x39, vec![0; 9])); // PlayerAbilities
    clientbound_payloads.push((0x3A, vec![0])); // TabComplete
    clientbound_payloads.push((0x3B, vec![0, 1])); // ScoreboardObjective (remove)
    clientbound_payloads.push((0x3C, vec![0, 1, 0])); // UpdateScore (remove)
    clientbound_payloads.push((0x3D, vec![0, 0])); // DisplayScoreboard
    clientbound_payloads.push((0x3E, vec![0, 1])); // Teams (remove)
    clientbound_payloads.push((0x3F, empty_str.to_vec())); // CustomPayload
    clientbound_payloads.push((0x40, empty_str.to_vec())); // Disconnect
    clientbound_payloads.push((0x41, vec![0])); // ServerDifficulty
    clientbound_payloads.push((0x42, vec![0])); // CombatEvent
    clientbound_payloads.push((0x43, vec![0])); // Camera
    clientbound_payloads.push((0x44, vec![0])); // WorldBorder
    clientbound_payloads.push((0x45, vec![3])); // Title (CLEAR)
    clientbound_payloads.push((0x46, vec![0])); // SetCompression
    clientbound_payloads.push((0x47, vec![0, 0])); // PlayerListHeaderFooter
    clientbound_payloads.push((0x48, vec![0, 0])); // ResourcePackSend
    clientbound_payloads.push((0x49, vec![0, 0])); // UpdateEntityNbt

    assert_eq!(clientbound_payloads.len(), 74);
    for (expected_id, (id, payload)) in clientbound_payloads.into_iter().enumerate() {
        assert_eq!(id, expected_id as i32);
        let decoded = ServerPacket::decode(id, &payload)
            .unwrap_or_else(|e| panic!("failed to decode clientbound 0x{id:02X}: {e}"));
        assert!(
            !matches!(decoded, ServerPacket::Unknown { .. }),
            "clientbound 0x{id:02X} decoded as Unknown!"
        );
    }

    // Verify EVERY SINGLE ONE of the 26 Serverbound Play packets (0x00..=0x19) encodes with exact ID.
    let serverbound_packets = vec![
        ClientPacket::KeepAlive(0),
        ClientPacket::ChatMessage("".into()),
        ClientPacket::UseEntity {
            target_id: 1,
            action: 0,
        },
        ClientPacket::PlayerOnGround(true),
        ClientPacket::PlayerPosition {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            on_ground: true,
        },
        ClientPacket::PlayerLook {
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
        },
        ClientPacket::PlayerPosLook {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
        },
        ClientPacket::PlayerDigging {
            status: 0,
            pos: BlockPos::new(0, 0, 0),
            face: 1,
        },
        ClientPacket::PlayerBlockPlacement {
            pos: BlockPos::new(0, 0, 0),
            face: 1,
            held_item_id: -1,
            cursor_x: 0,
            cursor_y: 0,
            cursor_z: 0,
        },
        ClientPacket::HeldItemChange(0),
        ClientPacket::Animation,
        ClientPacket::EntityAction {
            entity_id: 1,
            action_id: 0,
            action_param: 0,
        },
        ClientPacket::SteerVehicle {
            sideways: 0.0,
            forward: 0.0,
            flags: 0,
        },
        ClientPacket::CloseWindow(0),
        ClientPacket::ClickWindow {
            window_id: 0,
            slot: 0,
            button: 0,
            action_number: 1,
            mode: 0,
            clicked_item: None,
        },
        ClientPacket::ConfirmTransaction {
            window_id: 0,
            action_number: 1,
            accepted: true,
        },
        ClientPacket::CreativeInventoryAction {
            slot: 0,
            item: None,
        },
        ClientPacket::EnchantItem {
            window_id: 1,
            enchantment: 0,
        },
        ClientPacket::UpdateSign {
            pos: BlockPos::new(0, 0, 0),
            lines_json: ["".into(), "".into(), "".into(), "".into()],
        },
        ClientPacket::PlayerAbilities {
            flags: 0,
            fly_speed: 0.05,
            walk_speed: 0.1,
        },
        ClientPacket::TabComplete {
            text: "".into(),
            looked_at_block: None,
        },
        ClientPacket::ClientSettings {
            locale: "en_US".into(),
            view_distance: 8,
            chat_mode: 0,
            chat_colors: true,
            displayed_skin_parts: 0x7F,
        },
        ClientPacket::ClientStatus(0),
        ClientPacket::CustomPayload {
            channel: "MC|Brand".into(),
            data: vec![],
        },
        ClientPacket::Spectate([0u8; 16]),
        ClientPacket::ResourcePackStatus {
            hash: "".into(),
            result: 0,
        },
    ];

    assert_eq!(serverbound_packets.len(), 26);
    for (expected_id, pkt) in serverbound_packets.iter().enumerate() {
        let (id, _payload) = pkt
            .encode()
            .unwrap_or_else(|e| panic!("failed to encode serverbound 0x{expected_id:02X}: {e}"));
        assert_eq!(id, expected_id as i32);
    }
}

#[test]
fn wire_parity_audit_fixes() {
    let pos = BlockPos::new(-12, 64, 34);

    // 1. C08PacketPlayerBlockPlacement: PlayerBlockPlacementStack with metadata (red wool 35:14, count=64)
    let red_wool = ItemStack::new(35, 64, 14);
    let (id, payload) = ClientPacket::PlayerBlockPlacementStack {
        pos,
        face: 1,
        held_item: Some(red_wool.clone()),
        cursor_x: 8,
        cursor_y: 16,
        cursor_z: 4,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x08);
    assert_eq!(
        payload,
        encode_block_placement_stack(pos, 1, Some(&red_wool), 8, 16, 4).unwrap()
    );
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_block_pos(&mut cur).unwrap(), pos);
    assert_eq!(read_u8(&mut cur).unwrap(), 1);
    assert_eq!(read_item_stack(&mut cur).unwrap(), Some(red_wool));
    assert_eq!(read_u8(&mut cur).unwrap(), 8);
    assert_eq!(read_u8(&mut cur).unwrap(), 16);
    assert_eq!(read_u8(&mut cur).unwrap(), 4);
    assert_eq!(cur.position() as usize, payload.len());

    // C08 with NBT item + use-in-air sentinel (-1, -1, -1), face = -1 (255)
    let sword = sample_enchanted_sword();
    let (id, payload) = ClientPacket::PlayerBlockPlacementStack {
        pos: BlockPos::new(-1, -1, -1),
        face: -1,
        held_item: Some(sword.clone()),
        cursor_x: 0,
        cursor_y: 0,
        cursor_z: 0,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x08);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_block_pos(&mut cur).unwrap(), BlockPos::new(-1, -1, -1));
    assert_eq!(read_u8(&mut cur).unwrap(), 255);
    assert_eq!(read_item_stack(&mut cur).unwrap(), Some(sword));
    assert_eq!(read_u8(&mut cur).unwrap(), 0);
    assert_eq!(read_u8(&mut cur).unwrap(), 0);
    assert_eq!(read_u8(&mut cur).unwrap(), 0);
    assert_eq!(cur.position() as usize, payload.len());

    // C08 with None held_item -> -1i16
    let (id, payload) = ClientPacket::PlayerBlockPlacementStack {
        pos,
        face: 2,
        held_item: None,
        cursor_x: 1,
        cursor_y: 2,
        cursor_z: 3,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x08);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_block_pos(&mut cur).unwrap(), pos);
    assert_eq!(read_u8(&mut cur).unwrap(), 2);
    assert_eq!(read_item_stack(&mut cur).unwrap(), None);
    assert_eq!(read_u8(&mut cur).unwrap(), 1);
    assert_eq!(read_u8(&mut cur).unwrap(), 2);
    assert_eq!(read_u8(&mut cur).unwrap(), 3);
    assert_eq!(cur.position() as usize, payload.len());

    // 2. C02PacketUseEntity INTERACT_AT (action = 2 + 3 * f32 hit vector)
    let (id, payload) = ClientPacket::UseEntityAt {
        target_id: 99,
        hit_x: 0.25,
        hit_y: 1.5,
        hit_z: -0.75,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x02);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_varint(&mut cur).unwrap(), 99);
    assert_eq!(read_varint(&mut cur).unwrap(), 2);
    assert_eq!(read_f32(&mut cur).unwrap(), 0.25);
    assert_eq!(read_f32(&mut cur).unwrap(), 1.5);
    assert_eq!(read_f32(&mut cur).unwrap(), -0.75);
    assert_eq!(cur.position() as usize, payload.len());

    // Legacy UseEntity with action = 2 still emits 3 zero floats rather than a truncated packet
    let (id, payload) = ClientPacket::UseEntity {
        target_id: 99,
        action: 2,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x02);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_varint(&mut cur).unwrap(), 99);
    assert_eq!(read_varint(&mut cur).unwrap(), 2);
    assert_eq!(read_f32(&mut cur).unwrap(), 0.0);
    assert_eq!(read_f32(&mut cur).unwrap(), 0.0);
    assert_eq!(read_f32(&mut cur).unwrap(), 0.0);
    assert_eq!(cur.position() as usize, payload.len());

    // 3. C01ChatMessage (100 UTF-16 units) & C19ResourcePackStatus (40 UTF-16 units) truncation
    let long_chat = "a".repeat(150);
    let (id, payload) = ClientPacket::ChatMessage(long_chat).encode().unwrap();
    assert_eq!(id, 0x01);
    assert_eq!(read_string(&mut Cursor::new(&payload)).unwrap().len(), 100);

    let long_hash = "f".repeat(64);
    let (id, payload) = ClientPacket::ResourcePackStatus {
        hash: long_hash,
        result: 0,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x19);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_string(&mut cur).unwrap().len(), 40);
    assert_eq!(read_varint(&mut cur).unwrap(), 0);

    // C17CustomPayload rejects >20-char channel and >32767-byte payload
    assert!(
        ClientPacket::CustomPayload {
            channel: "012345678901234567890".into(),
            data: vec![],
        }
        .encode()
        .is_err()
    );
    assert!(
        ClientPacket::CustomPayload {
            channel: "MC|Brand".into(),
            data: vec![0u8; 32_768],
        }
        .encode()
        .is_err()
    );

    // 4. S3CPacketUpdateScore rejects invalid action (including wrapping 256 -> 0)
    for bad_action in [2, -1, 256, 257] {
        let mut buf = Vec::new();
        write_string(&mut buf, "Steve").unwrap();
        write_varint(&mut buf, bad_action).unwrap();
        write_string(&mut buf, "obj").unwrap();
        assert!(matches!(
            ServerPacket::decode(0x3C, &buf),
            Err(ProtoError::InvalidPacket(_))
        ));
    }

    // 5. Truncated S26MapChunkBulk & S21ChunkData fail cleanly with UnexpectedEof without over-allocating
    let mut trunc_bulk = Vec::new();
    trunc_bulk.push(1); // has_sky
    write_varint(&mut trunc_bulk, 1).unwrap();
    trunc_bulk.extend_from_slice(&0i32.to_be_bytes());
    trunc_bulk.extend_from_slice(&0i32.to_be_bytes());
    trunc_bulk.extend_from_slice(&0xFFFFu16.to_be_bytes()); // claims 16 sections (~196 KiB)
    assert!(matches!(
        ServerPacket::decode(0x26, &trunc_bulk),
        Err(ProtoError::Io(ref e)) if e.kind() == io::ErrorKind::UnexpectedEof
    ));

    let mut trunc_chunk = Vec::new();
    trunc_chunk.extend_from_slice(&0i32.to_be_bytes());
    trunc_chunk.extend_from_slice(&0i32.to_be_bytes());
    trunc_chunk.push(1);
    trunc_chunk.extend_from_slice(&0x0001u16.to_be_bytes());
    write_varint(&mut trunc_chunk, 1_000_000).unwrap(); // claims 1 MB, 0 bytes follow
    assert!(matches!(
        ServerPacket::decode(0x21, &trunc_chunk),
        Err(ProtoError::Io(ref e)) if e.kind() == io::ErrorKind::UnexpectedEof
    ));
}

#[test]
fn custom_payload_c17_builders_and_s3f_trade_list_decoder() {
    // 1. MC|ItemName
    let pkt = c17_item_name("Excalibur");
    let (id, payload) = pkt.encode().unwrap();
    assert_eq!(id, 0x17);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_string(&mut cur).unwrap(), "MC|ItemName");
    assert_eq!(read_string(&mut cur).unwrap(), "Excalibur");
    assert_eq!(cur.position() as usize, payload.len());

    // 2. MC|Beacon
    let pkt = c17_beacon(1, 10);
    let (id, payload) = pkt.encode().unwrap();
    assert_eq!(id, 0x17);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_string(&mut cur).unwrap(), "MC|Beacon");
    assert_eq!(read_i32(&mut cur).unwrap(), 1);
    assert_eq!(read_i32(&mut cur).unwrap(), 10);
    assert_eq!(cur.position() as usize, payload.len());

    // 3. MC|TrSel
    let pkt = c17_trade_select(3);
    let (id, payload) = pkt.encode().unwrap();
    assert_eq!(id, 0x17);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_string(&mut cur).unwrap(), "MC|TrSel");
    assert_eq!(read_i32(&mut cur).unwrap(), 3);
    assert_eq!(cur.position() as usize, payload.len());

    // 4. MC|BEdit & MC|BSign
    let book = ItemStack::new(386, 1, 0);
    for (sign, expected_ch) in [(false, "MC|BEdit"), (true, "MC|BSign")] {
        let pkt = c17_book_edit(&book, sign);
        let (id, payload) = pkt.encode().unwrap();
        assert_eq!(id, 0x17);
        let mut cur = Cursor::new(payload.as_slice());
        assert_eq!(read_string(&mut cur).unwrap(), expected_ch);
        assert_eq!(read_item_stack(&mut cur).unwrap(), Some(book.clone()));
        assert_eq!(cur.position() as usize, payload.len());
    }

    // 5. MC|AdvCdm
    let pkt = c17_command_block(12, 64, -34, "/say hi", true);
    let (id, payload) = pkt.encode().unwrap();
    assert_eq!(id, 0x17);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_string(&mut cur).unwrap(), "MC|AdvCdm");
    assert_eq!(read_u8(&mut cur).unwrap(), 0);
    assert_eq!(read_i32(&mut cur).unwrap(), 12);
    assert_eq!(read_i32(&mut cur).unwrap(), 64);
    assert_eq!(read_i32(&mut cur).unwrap(), -34);
    assert_eq!(read_string(&mut cur).unwrap(), "/say hi");
    assert!(read_bool(&mut cur).unwrap());
    assert_eq!(cur.position() as usize, payload.len());

    // 6. S3F MC|TrList decoder
    let emerald = ItemStack::new(388, 5, 0);
    let book_item = ItemStack::new(340, 1, 0);
    let enchanted_book = ItemStack::new(403, 1, 0);
    let bread = ItemStack::new(297, 3, 0);

    let mut tr_buf = Vec::new();
    tr_buf.extend_from_slice(&7i32.to_be_bytes()); // window_id
    tr_buf.push(2u8); // 2 offers
    // Offer 0: emerald + book -> enchanted_book, active, uses=1, max_uses=7
    write_item_stack(&mut tr_buf, Some(&emerald)).unwrap();
    write_item_stack(&mut tr_buf, Some(&enchanted_book)).unwrap();
    tr_buf.push(1); // has buy_b
    write_item_stack(&mut tr_buf, Some(&book_item)).unwrap();
    tr_buf.push(0); // not disabled
    tr_buf.extend_from_slice(&1i32.to_be_bytes());
    tr_buf.extend_from_slice(&7i32.to_be_bytes());
    // Offer 1: emerald -> bread (no buy_b), disabled, uses=7, max_uses=7
    write_item_stack(&mut tr_buf, Some(&emerald)).unwrap();
    write_item_stack(&mut tr_buf, Some(&bread)).unwrap();
    tr_buf.push(0); // no buy_b
    tr_buf.push(1); // disabled
    tr_buf.extend_from_slice(&7i32.to_be_bytes());
    tr_buf.extend_from_slice(&7i32.to_be_bytes());

    let (wid, offers) = decode_s3f_trade_list(&tr_buf).unwrap();
    assert_eq!(wid, 7);
    assert_eq!(
        offers,
        vec![
            MerchantOfferWire {
                buy_a: emerald.clone(),
                sell: enchanted_book,
                buy_b: Some(book_item),
                disabled: false,
                uses: 1,
                max_uses: 7,
            },
            MerchantOfferWire {
                buy_a: emerald,
                sell: bread,
                buy_b: None,
                disabled: true,
                uses: 7,
                max_uses: 7,
            },
        ]
    );
    // Truncated buffer cleanly returns None
    assert_eq!(decode_s3f_trade_list(&tr_buf[..10]), None);
}

#[test]
fn c15_client_settings_truncates_locale_to_7_utf16_units() {
    let (id, payload) = ClientPacket::ClientSettings {
        locale: "en_US_overlong_locale".into(),
        view_distance: 12,
        chat_mode: 0,
        chat_colors: true,
        displayed_skin_parts: 0x7F,
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x15);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_string(&mut cur).unwrap(), "en_US_o");
    assert_eq!(read_i8(&mut cur).unwrap(), 12);
    assert_eq!(read_i8(&mut cur).unwrap(), 0);
    assert!(read_bool(&mut cur).unwrap());
    assert_eq!(read_u8(&mut cur).unwrap(), 0x7F);
    assert_eq!(cur.position() as usize, payload.len());

    // Surrogate pair (2 UTF-16 code units) at boundary must not exceed 7 units
    let (_, payload2) = ClientPacket::ClientSettings {
        locale: "abcdef😀z".into(),
        view_distance: 8,
        chat_mode: 1,
        chat_colors: false,
        displayed_skin_parts: 0x01,
    }
    .encode()
    .unwrap();
    let mut cur2 = Cursor::new(payload2.as_slice());
    let loc2 = read_string(&mut cur2).unwrap();
    assert_eq!(loc2, "abcdef");
    assert!(loc2.encode_utf16().count() <= 7);
}

#[test]
fn s44_world_border_decodes_all_six_actions() {
    use crate::write_varlong;

    // Action 0: SET_SIZE
    let mut tail = Vec::new();
    tail.extend_from_slice(&512.5f64.to_be_bytes());
    assert_eq!(
        decode_world_border_tail(0, &tail),
        Some(WorldBorderEvent::SetSize { diameter: 512.5 })
    );

    // Action 1: LERP_SIZE
    tail.clear();
    tail.extend_from_slice(&1000.0f64.to_be_bytes());
    tail.extend_from_slice(&250.0f64.to_be_bytes());
    write_varlong(&mut tail, 45_000).unwrap();
    assert_eq!(
        decode_world_border_tail(1, &tail),
        Some(WorldBorderEvent::LerpSize {
            old_diameter: 1000.0,
            new_diameter: 250.0,
            speed: 45_000,
        })
    );

    // Action 2: SET_CENTER
    tail.clear();
    tail.extend_from_slice(&(-12.5f64).to_be_bytes());
    tail.extend_from_slice(&88.25f64.to_be_bytes());
    assert_eq!(
        decode_world_border_tail(2, &tail),
        Some(WorldBorderEvent::SetCenter {
            x: -12.5,
            z: 88.25,
        })
    );

    // Action 3: INITIALIZE (wire order per S44PacketWorldBorder.java:57-66)
    let mut pkt_buf = Vec::new();
    write_varint(&mut pkt_buf, 3).unwrap();
    pkt_buf.extend_from_slice(&10.0f64.to_be_bytes()); // x
    pkt_buf.extend_from_slice(&(-20.0f64).to_be_bytes()); // z
    pkt_buf.extend_from_slice(&600.0f64.to_be_bytes()); // old_diameter
    pkt_buf.extend_from_slice(&400.0f64.to_be_bytes()); // new_diameter
    write_varlong(&mut pkt_buf, 120_000).unwrap(); // speed
    write_varint(&mut pkt_buf, 29_999_984).unwrap(); // portal_boundary
    write_varint(&mut pkt_buf, 12).unwrap(); // warning_blocks (warningDistance)
    write_varint(&mut pkt_buf, 25).unwrap(); // warning_time (warningTime)
    let decoded = ServerPacket::decode(0x44, &pkt_buf).unwrap();
    assert_eq!(
        decoded.world_border_event(),
        Some(WorldBorderEvent::Initialize {
            x: 10.0,
            z: -20.0,
            old_diameter: 600.0,
            new_diameter: 400.0,
            speed: 120_000,
            portal_boundary: 29_999_984,
            warning_blocks: 12,
            warning_time: 25,
        })
    );

    // Action 4: SET_WARNING_TIME
    tail.clear();
    write_varint(&mut tail, 15).unwrap();
    assert_eq!(
        decode_world_border_tail(4, &tail),
        Some(WorldBorderEvent::SetWarningTime { warning_time: 15 })
    );

    // Action 5: SET_WARNING_BLOCKS
    tail.clear();
    write_varint(&mut tail, 7).unwrap();
    assert_eq!(
        decode_world_border_tail(5, &tail),
        Some(WorldBorderEvent::SetWarningBlocks { warning_blocks: 7 })
    );

    // Unknown action or truncated tail returns None
    assert_eq!(decode_world_border_tail(6, &tail), None);
    assert_eq!(decode_world_border_tail(1, &[0u8; 8]), None);
}

#[test]
fn c12_update_sign_caps_lines_to_384_and_escapes_control_chars() {
    let escaped = escape_json_sign_line("a\"b\\c\nd\re\tf\u{0008}g\u{000C}h\u{0000}\u{001F}z");
    assert_eq!(
        escaped,
        "\"a\\\"b\\\\c\\nd\\re\\tf\\bg\\fh\\u0000\\u001fz\""
    );

    // Oversized plain line is capped cleanly within 384 UTF-16 code units with closing quote
    let huge = "\u{0001}".repeat(100); // 100 * 6 = 600 escaped units -> capped at 384
    let capped = escape_json_sign_line(&huge);
    assert!(capped.starts_with('"') && capped.ends_with('"'));
    assert!(capped.encode_utf16().count() <= 384);
    assert_eq!((capped.len() - 2) % 6, 0); // never splits a \u0001 escape

    // C12PacketUpdateSign wire encoder truncates each JSON line to 384 UTF-16 code units
    let overlong = "x".repeat(500);
    let (id, payload) = ClientPacket::UpdateSign {
        pos: BlockPos::new(1, 64, -2),
        lines_json: [overlong, escaped.clone(), "\"ok\"".into(), "\"\"".into()],
    }
    .encode()
    .unwrap();
    assert_eq!(id, 0x12);
    let mut cur = Cursor::new(payload.as_slice());
    assert_eq!(read_block_pos(&mut cur).unwrap(), BlockPos::new(1, 64, -2));
    let l0 = read_string(&mut cur).unwrap();
    assert_eq!(l0.encode_utf16().count(), 384);
    assert_eq!(read_string(&mut cur).unwrap(), escaped);
    assert_eq!(read_string(&mut cur).unwrap(), "\"ok\"");
    assert_eq!(read_string(&mut cur).unwrap(), "\"\"");
    assert_eq!(cur.position() as usize, payload.len());
}

#[test]
fn s25_and_s1e_unsigned_byte_accessors_preserve_high_bit() {
    // S25PacketBlockBreakAnim with wire byte 0xFF (255 = clear crack) and 0x80 (128)
    let mut buf = Vec::new();
    write_varint(&mut buf, 77).unwrap();
    buf.extend_from_slice(&BlockPos::new(3, 64, 5).to_long_189().to_be_bytes());
    buf.push(200u8);
    let pkt = ServerPacket::decode(0x25, &buf).unwrap();
    assert_eq!(pkt.destroy_stage_u8(), Some(200));

    // S1EPacketRemoveEntityEffect with wire byte 0x85 (133)
    buf.clear();
    write_varint(&mut buf, 99).unwrap();
    buf.push(133u8);
    let pkt = ServerPacket::decode(0x1E, &buf).unwrap();
    assert_eq!(pkt.effect_id_u8(), Some(133));
}

#[test]
fn p14_wire_safety_s0e_s1c_s38_s3e_and_malformed_fuzz() {
    // 1. S0EPacketSpawnObject: velocity shorts ONLY on wire when data > 0 (S0EPacketSpawnObject.java:84-88)
    let mut s0e_zero = Vec::new();
    write_varint(&mut s0e_zero, 501).unwrap();
    s0e_zero.push(72); // EyeOfEnder
    s0e_zero.extend_from_slice(&320i32.to_be_bytes());
    s0e_zero.extend_from_slice(&2048i32.to_be_bytes());
    s0e_zero.extend_from_slice(&(-640i32).to_be_bytes());
    s0e_zero.push(0); // pitch
    s0e_zero.push(64); // yaw
    s0e_zero.extend_from_slice(&0i32.to_be_bytes()); // data == 0 -> NO velocity shorts!
    assert_eq!(
        ServerPacket::decode(0x0E, &s0e_zero).unwrap(),
        ServerPacket::SpawnObject {
            entity_id: 501,
            obj_type: 72,
            x_fixed: 320,
            y_fixed: 2048,
            z_fixed: -640,
            pitch: 0,
            yaw: 64,
            data: 0,
            vx: 0,
            vy: 0,
            vz: 0,
        }
    );

    // data < 0 also has NO velocity shorts (`if (this.field_149020_k > 0)`)
    let mut s0e_neg = s0e_zero.clone();
    let tail = s0e_neg.len();
    s0e_neg[tail - 4..tail].copy_from_slice(&(-1i32).to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x0E, &s0e_neg).unwrap(),
        ServerPacket::SpawnObject {
            entity_id: 501,
            obj_type: 72,
            x_fixed: 320,
            y_fixed: 2048,
            z_fixed: -640,
            pitch: 0,
            yaw: 64,
            data: -1,
            vx: 0,
            vy: 0,
            vz: 0,
        }
    );

    // data > 0 MUST read vx, vy, vz shorts; truncating those 6 bytes MUST return Err (never panic)
    let mut s0e_pos = s0e_zero.clone();
    let tail = s0e_pos.len();
    s0e_pos[tail - 4..tail].copy_from_slice(&16385i32.to_be_bytes());
    assert!(ServerPacket::decode(0x0E, &s0e_pos).is_err());
    s0e_pos.extend_from_slice(&100i16.to_be_bytes());
    s0e_pos.extend_from_slice(&(-200i16).to_be_bytes());
    s0e_pos.extend_from_slice(&300i16.to_be_bytes());
    assert_eq!(
        ServerPacket::decode(0x0E, &s0e_pos).unwrap(),
        ServerPacket::SpawnObject {
            entity_id: 501,
            obj_type: 72,
            x_fixed: 320,
            y_fixed: 2048,
            z_fixed: -640,
            pitch: 0,
            yaw: 64,
            data: 16385,
            vx: 100,
            vy: -200,
            vz: 300,
        }
    );

    // 2. S1CPacketEntityMetadata: ALL 8 DataWatcher types (0..=7) + truncated metadata never panics
    let mut s1c = Vec::new();
    write_varint(&mut s1c, 77).unwrap();
    s1c.push((0 << 5) | 0);
    s1c.push(0x01); // Byte
    s1c.push((1 << 5) | 1);
    s1c.extend_from_slice(&300i16.to_be_bytes()); // Short
    s1c.push((2 << 5) | 2);
    s1c.extend_from_slice(&99999i32.to_be_bytes()); // Int
    s1c.push((3 << 5) | 6);
    s1c.extend_from_slice(&19.5f32.to_be_bytes()); // Float
    s1c.push((4 << 5) | 2);
    write_string(&mut s1c, "HypixelNPC").unwrap(); // String
    s1c.push((5 << 5) | 8);
    s1c.extend_from_slice(&(-1i16).to_be_bytes()); // Empty ItemStack
    s1c.push((6 << 5) | 10);
    s1c.extend_from_slice(&1i32.to_be_bytes());
    s1c.extend_from_slice(&64i32.to_be_bytes());
    s1c.extend_from_slice(&(-3i32).to_be_bytes()); // BlockPos
    s1c.push((7 << 5) | 11);
    s1c.extend_from_slice(&1.5f32.to_be_bytes());
    s1c.extend_from_slice(&2.5f32.to_be_bytes());
    s1c.extend_from_slice(&3.5f32.to_be_bytes()); // Rotations
    s1c.push(127); // Terminator
    let decoded_s1c = ServerPacket::decode(0x1C, &s1c).unwrap();
    match decoded_s1c {
        ServerPacket::EntityMetadata { entity_id, entries } => {
            assert_eq!(entity_id, 77);
            assert_eq!(entries.len(), 8);
            assert_eq!(entries[0].value, EntityMetadataValue::Byte(1));
            assert_eq!(entries[1].value, EntityMetadataValue::Short(300));
            assert_eq!(entries[2].value, EntityMetadataValue::Int(99999));
            assert_eq!(entries[3].value, EntityMetadataValue::Float(19.5));
            assert_eq!(entries[4].value, EntityMetadataValue::String("HypixelNPC".into()));
            assert_eq!(entries[5].value, EntityMetadataValue::ItemStack(None));
            assert_eq!(
                entries[6].value,
                EntityMetadataValue::BlockPos(BlockPos::new(1, 64, -3))
            );
            assert_eq!(entries[7].value, EntityMetadataValue::Rotations([1.5, 2.5, 3.5]));
        }
        other => panic!("expected EntityMetadata, got {other:?}"),
    }
    // Every prefix truncation of S1C must cleanly return Err without panicking!
    for cut in 0..s1c.len() {
        assert!(ServerPacket::decode(0x1C, &s1c[..cut]).is_err());
    }

    // 3. S38PacketPlayerListItem: empty properties, signed/unsigned, invalid action, absurd counts
    let mut s38 = Vec::new();
    write_varint(&mut s38, 0).unwrap(); // ADD_PLAYER
    write_varint(&mut s38, 1).unwrap();
    s38.extend_from_slice(&[0x42u8; 16]);
    write_string(&mut s38, "BungeeBot").unwrap();
    write_varint(&mut s38, 0).unwrap(); // 0 properties
    write_varint(&mut s38, 0).unwrap(); // survival
    write_varint(&mut s38, -1).unwrap(); // negative latency sent by some proxies
    s38.push(1); // has_display_name
    write_string(&mut s38, "").unwrap(); // empty display_name string
    let p38 = ServerPacket::decode(0x38, &s38).unwrap();
    match p38 {
        ServerPacket::PlayerListUpdate { action: 0, entries } => {
            assert_eq!(entries.len(), 1);
            assert!(entries[0].properties.is_empty());
            assert_eq!(entries[0].ping, Some(-1));
            assert_eq!(entries[0].display_name.as_deref(), Some(""));
        }
        other => panic!("unexpected S38 decode: {other:?}"),
    }
    // Malformed S38 with invalid action (99) and absurd count (50_000 on 5 bytes) never panics
    let mut bad_s38 = Vec::new();
    write_varint(&mut bad_s38, 99).unwrap();
    write_varint(&mut bad_s38, 1).unwrap();
    bad_s38.extend_from_slice(&[0u8; 16]);
    assert!(ServerPacket::decode(0x38, &bad_s38).is_err());

    let mut huge_s38 = Vec::new();
    write_varint(&mut huge_s38, 0).unwrap();
    write_varint(&mut huge_s38, 50_000).unwrap();
    assert!(ServerPacket::decode(0x38, &huge_s38).is_err());

    // 4. S3EPacketTeams: all 5 modes (0..=4) + truncated inputs never panic
    for mode in 0i8..=4 {
        let mut s3e = Vec::new();
        write_string(&mut s3e, "team_a").unwrap();
        s3e.push(mode as u8);
        if mode == 0 || mode == 2 {
            write_string(&mut s3e, "Team A").unwrap();
            write_string(&mut s3e, "[A] ").unwrap();
            write_string(&mut s3e, "").unwrap();
            s3e.push(3);
            write_string(&mut s3e, "always").unwrap();
            s3e.push(12);
        }
        if mode == 0 || mode == 3 || mode == 4 {
            write_varint(&mut s3e, 2).unwrap();
            write_string(&mut s3e, "Alice").unwrap();
            write_string(&mut s3e, "Bob").unwrap();
        }
        let decoded = ServerPacket::decode(0x3E, &s3e).unwrap();
        match decoded {
            ServerPacket::Teams {
                name,
                mode: m,
                display_name,
                players,
                ..
            } => {
                assert_eq!(name, "team_a");
                assert_eq!(m, mode);
                assert_eq!(display_name.is_some(), mode == 0 || mode == 2);
                assert_eq!(players.len(), if mode == 0 || mode == 3 || mode == 4 { 2 } else { 0 });
            }
            other => panic!("unexpected S3E mode {mode}: {other:?}"),
        }
        for cut in 0..s3e.len() {
            let _ = ServerPacket::decode(0x3E, &s3e[..cut]);
        }
    }

    // 5. All Play packet IDs 0x00..=0x49 must never panic on empty, 1-byte, or corrupt length payloads
    let bogus_payloads: &[&[u8]] = &[
        &[],
        &[0x00],
        &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F], // -1 VarInt / huge length
        &[0x80, 0x80, 0x80, 0x80, 0x80, 0x01], // VarIntTooLong
        &[0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF],
        &[0x7F, 0xFF, 0xFF, 0xFF, 0x7F], // huge positive string/array len
    ];
    for id in 0x00..=0x49 {
        for payload in bogus_payloads {
            let _ = ServerPacket::decode(id, payload);
        }
    }
}

#[test]
fn wave1b_s34_maps_and_s42_combat_event_tail_decoders() {
    // S34PacketMaps tail: 1 icon (type 3, dir 7, x -10, z 20), 2x2 pixel patch at (4, 8)
    let mut map_tail = Vec::new();
    write_varint(&mut map_tail, 1).unwrap();
    map_tail.push((3u8 << 4) | 7u8);
    map_tail.push((-10i8) as u8);
    map_tail.push(20u8);
    map_tail.push(2); // columns
    map_tail.push(2); // rows
    map_tail.push(4); // x
    map_tail.push(8); // z
    write_varint(&mut map_tail, 4).unwrap();
    map_tail.extend_from_slice(&[11, 12, 13, 14]);
    let decoded_map = decode_s34_maps_tail(&map_tail).expect("valid S34 tail");
    assert_eq!(
        decoded_map,
        MapDataTail {
            icons: vec![MapIconWire {
                icon_type: 3,
                direction: 7,
                x: -10,
                z: 20,
            }],
            columns: 2,
            rows: 2,
            x: 4,
            z: 8,
            data: vec![11, 12, 13, 14],
        }
    );

    // S34 with columns == 0 omits rows/x/z/data
    let empty_map_tail = vec![0u8, 0u8];
    let decoded_empty = decode_s34_maps_tail(&empty_map_tail).expect("valid 0-col S34");
    assert!(decoded_empty.icons.is_empty());
    assert_eq!(decoded_empty.columns, 0);
    assert!(decoded_empty.data.is_empty());

    // S42PacketCombatEvent: 0=EnterCombat, 1=EndCombat, 2=EntityDied
    assert_eq!(decode_s42_combat_event_tail(0, &[]), Some(CombatEvent::EnterCombat));

    let mut end_tail = Vec::new();
    write_varint(&mut end_tail, 120).unwrap();
    end_tail.extend_from_slice(&(-1i32).to_be_bytes());
    assert_eq!(
        decode_s42_combat_event_tail(1, &end_tail),
        Some(CombatEvent::EndCombat {
            duration: 120,
            entity_id: -1,
        })
    );

    let mut died_tail = Vec::new();
    write_varint(&mut died_tail, 7).unwrap();
    died_tail.extend_from_slice(&42i32.to_be_bytes());
    write_string(&mut died_tail, "Steve was slain by Zombie").unwrap();
    assert_eq!(
        decode_s42_combat_event_tail(2, &died_tail),
        Some(CombatEvent::EntityDied {
            player_id: 7,
            entity_id: 42,
            message: "Steve was slain by Zombie".to_owned(),
        })
    );
    assert_eq!(decode_s42_combat_event_tail(3, &[]), None);
}
