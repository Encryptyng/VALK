use super::*;

#[test]
fn vanilla_commands_suite_and_target_selectors() {
    let cfg = IntegratedServerConfig {
        world_name: "Commands Suite".to_string(),
        gamemode: 0,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "Steve").unwrap();
    assert!(recv_matching(&client, Duration::from_secs(3), |p| matches!(
        p,
        ServerPacket::PlayerPosLook { .. }
    ))
    .is_some());

    // /difficulty hard -> S41 ServerDifficulty(3)
    client
        .send(ClientPacket::ChatMessage("/difficulty hard".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::ServerDifficulty(3)
    ))
    .is_some());

    // /toggledownfall (Clear -> Rain) -> S2B ChangeGameState(1) (Begin raining)
    client
        .send(ClientPacket::ChatMessage("/toggledownfall".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::ChangeGameState { reason: 1, .. }
    ))
    .is_some());

    // /xp 5L @p -> S1F SetExperience(level: 5)
    client
        .send(ClientPacket::ChatMessage("/xp 5L @p".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetExperience { level: 5, .. }
    ))
    .is_some());

    // /effect @p speed 30 1 -> S1D EntityEffect(effect_id: 1, amplifier: 1)
    client
        .send(ClientPacket::ChatMessage(
            "/effect @p speed 30 1".to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::EntityEffect { effect_id: 1, amplifier: 1, .. }
    ))
    .is_some());

    // /effect @p clear -> S1E RemoveEntityEffect(effect_id: 1)
    client
        .send(ClientPacket::ChatMessage("/effect @p clear".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::RemoveEntityEffect { effect_id: 1, .. }
    ))
    .is_some());

    // /fill 5 4 5 6 4 6 glowstone -> S23 BlockChange(GLOWSTONE) at (6, 4, 6)
    client
        .send(ClientPacket::ChatMessage(
            "/fill 5 4 5 6 4 6 glowstone".to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::BlockChange { pos, state_id }
            if *pos == BlockPos::new(6, 4, 6) && *state_id == block_states::GLOWSTONE
    ))
    .is_some());

    // /title @a title {"text":"Hello World"} -> S45 Title(action: 0)
    client
        .send(ClientPacket::ChatMessage(
            r#"/title @a title {"text":"Hello World"}"#.to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::Title { action: 0, text_json: Some(j), .. } if j.contains("Hello World")
    ))
    .is_some());

    // /particle flame 0 5 0 0.1 0.1 0.1 0.05 5 -> S2A Particles(particle_id: 26, count: 5)
    client
        .send(ClientPacket::ChatMessage(
            "/particle flame 0 5 0 0.1 0.1 0.1 0.05 5".to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::Particles { particle_id: 26, count: 5, .. }
    ))
    .is_some());

    // /playsound random.orb @p -> S29 SoundEffect("random.orb")
    client
        .send(ClientPacket::ChatMessage(
            "/playsound random.orb @p".to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SoundEffect { sound_name, .. } if sound_name == "random.orb"
    ))
    .is_some());

    // /setworldspawn 10 5 10 -> S05 SpawnPosition(10, 5, 10)
    client
        .send(ClientPacket::ChatMessage(
            "/setworldspawn 10 5 10".to_string(),
        ))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SpawnPosition(pos) if *pos == BlockPos::new(10, 5, 10)
    ))
    .is_some());

    // /say, /me, /tell, /list, /clear, /spawnpoint, /defaultgamemode
    client
        .send(ClientPacket::ChatMessage("/say hello world".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::Chat { json, .. } if json.contains("[Steve] hello world")
    ))
    .is_some());

    client
        .send(ClientPacket::ChatMessage("/me waves".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::Chat { json, .. } if json.contains("* Steve waves")
    ))
    .is_some());

    client
        .send(ClientPacket::ChatMessage("/list".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::Chat { json, .. } if json.contains("1/8 players online")
    ))
    .is_some());

    client
        .send(ClientPacket::ChatMessage("/give @p stone 10".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::SetSlot { item: Some(s), .. } if s.item_id == 1 && s.count == 10
    ))
    .is_some());
    client
        .send(ClientPacket::ChatMessage("/clear @p".to_string()))
        .unwrap();
    assert!(recv_matching(&client, Duration::from_secs(2), |p| matches!(
        p,
        ServerPacket::WindowItems { window_id: 0, items } if items.iter().all(|s| s.is_none())
    ))
    .is_some());

    drop(client);
    handle.shutdown();
}

#[test]
fn wave5_all_16_vanilla_commands_and_lan_publish() {
    let cfg = IntegratedServerConfig {
        world_name: "Wave 5 Commands".to_string(),
        gamemode: 1,
        difficulty: 2,
        view_distance: 1,
        superflat: true,
        allow_cheats: true,
        ..Default::default()
    };
    let handle = IntegratedServer::start(cfg).unwrap();
    let (client, _login) =
        ProtocolClient::connect_offline("127.0.0.1", handle.port(), "CmdMaster").unwrap();
    let _ = recv_matching(&client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("S08");

    // 1. /execute
    client
        .send(ClientPacket::ChatMessage("/summon Pig 4 4 4".to_string()))
        .unwrap();
    let _ = recv_matching(&client, Duration::from_secs(2), |p| {
        matches!(p, ServerPacket::SpawnMob { mob_type: 90, .. })
    })
    .expect("pig for /execute");
    client
        .send(ClientPacket::ChatMessage(
            "/execute @e[type=Pig] ~ ~ ~ setblock ~ ~2 ~ gold_block".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(4, 6, 4) && (*state_id >> 4) == 41)
        })
        .is_some(),
        "/execute must run nested command at entity position"
    );

    // 2. /scoreboard (objectives, players, teams -> S3B, S3C, S3D, S3E)
    client
        .send(ClientPacket::ChatMessage(
            "/scoreboard objectives add pts dummy Points".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::ScoreboardObjective { name, mode: 0, .. } if name == "pts")
        })
        .is_some(),
        "/scoreboard objectives add must send S3B"
    );
    client
        .send(ClientPacket::ChatMessage(
            "/scoreboard objectives setdisplay sidebar pts".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::DisplayScoreboard { position: 1, score_name } if score_name == "pts")
        })
        .is_some(),
        "/scoreboard objectives setdisplay must send S3D"
    );
    client
        .send(ClientPacket::ChatMessage(
            "/scoreboard players set @p pts 42".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::UpdateScore { item_name, objective_name, value: 42, .. } if item_name == "CmdMaster" && objective_name == "pts")
        })
        .is_some(),
        "/scoreboard players set must send S3C"
    );
    client
        .send(ClientPacket::ChatMessage(
            "/scoreboard teams add heroes Heroes".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Teams { name, mode: 0, .. } if name == "heroes")
        })
        .is_some(),
        "/scoreboard teams add must send S3E"
    );
    client
        .send(ClientPacket::ChatMessage(
            "/scoreboard teams join heroes @p".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Teams { name, mode: 3, players, .. } if name == "heroes" && players.contains(&"CmdMaster".to_string()))
        })
        .is_some(),
        "/scoreboard teams join must send S3E mode 3"
    );

    // 3. /clone + /testforblock + /testforblocks + /testfor
    client
        .send(ClientPacket::ChatMessage(
            "/clone 4 6 4 4 6 4 6 6 4".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::BlockChange { pos, state_id } if *pos == BlockPos::new(6, 6, 4) && (*state_id >> 4) == 41)
        })
        .is_some(),
        "/clone must copy blocks to destination"
    );
    client
        .send(ClientPacket::ChatMessage(
            "/testforblock 6 6 4 gold_block".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Chat { json, .. } if json.contains("Successfully found"))
        })
        .is_some(),
        "/testforblock must report match"
    );
    client
        .send(ClientPacket::ChatMessage(
            "/testforblocks 4 6 4 4 6 4 6 6 4".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Chat { json, .. } if json.contains("blocks compared"))
        })
        .is_some(),
        "/testforblocks must confirm identical regions"
    );
    client
        .send(ClientPacket::ChatMessage("/testfor @e[type=Pig]".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Chat { json, .. } if json.contains("Found Pig"))
        })
        .is_some(),
        "/testfor must find matching entities"
    );

    // 4. /tellraw
    client
        .send(ClientPacket::ChatMessage(
            r#"/tellraw @p {"text":"RAW_JSON_WAVE5","color":"gold"}"#.to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Chat { json, .. } if json.contains("RAW_JSON_WAVE5"))
        })
        .is_some(),
        "/tellraw must send raw JSON via S02"
    );

    // 5. /worldborder (set, center, warning, get -> S44)
    client
        .send(ClientPacket::ChatMessage("/worldborder set 250".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::WorldBorder { action: 0, .. })
        })
        .is_some(),
        "/worldborder set must broadcast S44 action=0"
    );
    client
        .send(ClientPacket::ChatMessage("/worldborder center 12 -8".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::WorldBorder { action: 2, .. })
        })
        .is_some(),
        "/worldborder center must broadcast S44 action=2"
    );
    client
        .send(ClientPacket::ChatMessage("/worldborder get".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Chat { json, .. } if json.contains("250"))
        })
        .is_some(),
        "/worldborder get must report current diameter"
    );

    // 6. /replaceitem entity
    client
        .send(ClientPacket::ChatMessage(
            "/replaceitem entity @p slot.hotbar.4 emerald 5".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::SetSlot { window_id: 0, slot: 40, item: Some(st) }
                    if st.item_id == 388 && st.count == 5
            )
        })
        .is_some(),
        "/replaceitem entity must update hotbar slot 4 (index 40)"
    );

    // 7. /blockdata & /entitydata
    client
        .send(ClientPacket::ChatMessage("/setblock 2 4 2 standing_sign".to_string()))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage(
            r#"/blockdata 2 4 2 {Text1:"HELLO_BLOCKDATA"}"#.to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::UpdateSign { lines_json, .. } if lines_json[0].contains("HELLO_BLOCKDATA"))
        })
        .is_some(),
        "/blockdata on sign must update sign text"
    );
    client
        .send(ClientPacket::ChatMessage(
            r#"/entitydata @e[type=Pig] {CustomName:"SirOinks"}"#.to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::EntityMetadata { entries, .. }
                    if entries.iter().any(|e| matches!(&e.value, valkyria_protocol::EntityMetadataValue::String(s) if s == "SirOinks"))
            )
        })
        .is_some(),
        "/entitydata must update entity CustomName metadata"
    );

    // 8. /spreadplayers
    client
        .send(ClientPacket::ChatMessage(
            "/spreadplayers 0 0 2 8 false @p".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::PlayerPosLook { .. })
        })
        .is_some(),
        "/spreadplayers must teleport target player"
    );

    // 9. /trigger + /stats
    client
        .send(ClientPacket::ChatMessage(
            "/scoreboard objectives add trig trigger".to_string(),
        ))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage(
            "/scoreboard players enable @p trig".to_string(),
        ))
        .unwrap();
    client
        .send(ClientPacket::ChatMessage("/trigger trig add 7".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::UpdateScore { objective_name, value: 7, .. } if objective_name == "trig")
        })
        .is_some(),
        "/trigger must update trigger objective score via S3C"
    );
    client
        .send(ClientPacket::ChatMessage(
            "/stats entity @p set AffectedBlocks @p pts".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Chat { json, .. } if json.contains("Updated command stat"))
        })
        .is_some(),
        "/stats must parse and acknowledge"
    );

    // 10. /achievement -> S37 Statistics
    client
        .send(ClientPacket::ChatMessage(
            "/achievement give achievement.openInventory @p".to_string(),
        ))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(
                p,
                ServerPacket::Statistics(stats)
                    if stats.iter().any(|(k, v)| k == "achievement.openInventory" && *v == 1)
            )
        })
        .is_some(),
        "/achievement give must send S37 Statistics"
    );

    // 11. /publish & open_to_lan: real 0.0.0.0 TCP listener forwarding into the server loop!
    let lan_port = handle.open_to_lan(1, true).expect("open_to_lan succeeds");
    assert!(lan_port > 0);
    assert_eq!(handle.lan_port(), Some(lan_port));
    client
        .send(ClientPacket::ChatMessage("/publish".to_string()))
        .unwrap();
    assert!(
        recv_matching(&client, Duration::from_secs(2), |p| {
            matches!(p, ServerPacket::Chat { json, .. } if json.contains(&lan_port.to_string()))
        })
        .is_some(),
        "/publish must report active LAN port"
    );
    // Connect a second client directly to the published LAN port!
    let (lan_client, _lan_login) =
        ProtocolClient::connect_offline("127.0.0.1", lan_port, "LanFriend").unwrap();
    let _ = recv_matching(&lan_client, Duration::from_secs(3), |p| {
        matches!(p, ServerPacket::PlayerPosLook { .. })
    })
    .expect("LAN S08");
    assert_eq!(handle.online_player_count(), 2);

    drop(lan_client);
    drop(client);
    handle.shutdown();
}

/// Pass 19 — Full 1:1 sequential audit verification for `PlayerSelector`, `CommandScoreboard`,
/// `CommandGameRule`, `CommandTime`, `CommandTeleport`, `CommandMessage`, `CommandParticle`,
/// `CommandPlaySound`, `CommandReplaceItem`, `CommandSummon`, `CommandSetBlock`, `CommandFill`,
/// `CommandClone`, `CommandTestFor*`, `CommandCompare`, `CommandSpreadPlayers`, `CommandWorldBorder`,
/// `CommandStats`, and `CommandAchievement`.
#[test]
fn pass19_commands_selectors_scoreboards_and_worldborder_1to1() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            difficulty: 2,
            allow_cheats: true,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let shared = Arc::new(SharedServerState {
        running: AtomicBool::new(true),
        paused: AtomicBool::new(false),
        tick_count: AtomicU64::new(0),
        world_age: AtomicI64::new(1234),
        world_time: AtomicI64::new(5000),
        online_players: AtomicUsize::new(3),
        max_players: AtomicUsize::new(usize::from(DEFAULT_MAX_PLAYERS)),
        lan_port: AtomicU16::new(0),
        motd: Mutex::new("Pass19".to_string()),
        player_names_snapshot: Mutex::new(Vec::new()),
        compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
        access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
    });
    world.world_age = 1234;
    world.time_of_day = 5000;
    let (ev_tx, _ev_rx) = mpsc::channel::<ServerEvent>();
    let lan_ctx = LanPublishCtx {
        shared: Arc::clone(&shared),
        event_tx: ev_tx,
        accept_handles: Arc::new(Mutex::new(Vec::new())),
    };
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "Alice", 0, 10.5, 4.0, 10.5);
    p1.yaw = 355.0;
    p1.pitch = -10.0;
    let (mut p2, rx2) = make_wave8_player(2, 11, "Bob", 0, 15.5, 4.0, 10.5);
    p2.yaw = 180.0;
    p2.pitch = 45.0;
    let (mut p3, rx3) = make_wave8_player(3, 12, "NetherCaro", -1, 5.5, 64.0, 5.5);
    p3.yaw = 90.0;
    players.insert(1, p1);
    players.insert(2, p2);
    players.insert(3, p3);
    let mut next_eid = 100i32;

    let drain_decoded = |rx: &mpsc::Receiver<WriterCmd>| -> Vec<ServerPacket> {
        let mut out = Vec::new();
        while let Ok(cmd) = rx.try_recv() {
            if let WriterCmd::Send(pkt) = cmd
                && let Ok(dec) = ServerPacket::decode(pkt.id, &pkt.payload)
            {
                out.push(dec);
            }
        }
        out
    };

    // 1. PlayerSelector 1:1: negative r/rm ignored, block-center distance, wrap-around yaw, cross-dim @p, score__min guard
    let neg_r = resolve_target_entities("@e[r=-1,rm=-5]", (10.5, 4.0, 10.5), 0, None, &mut world, &players)
        .expect("negative r and rm must be ignored per PlayerSelector.java:287-297");
    assert!(neg_r.contains(&ResolvedEntity::Player(1)));
    let r0_center = resolve_target_entities("@e[x=10,y=4,z=10,r=0]", (0.0, 4.0, 0.0), 0, None, &mut world, &players)
        .expect("(10.5, 4.0, 10.5) must match x=10,y=4,z=10,r=0 via (int)getDistanceSqToCenter");
    assert_eq!(r0_center, vec![ResolvedEntity::Player(1)]);
    let wrap_yaw = resolve_target_entities("@a[rym=350,ry=10]", (10.5, 4.0, 10.5), 0, None, &mut world, &players)
        .expect("yaw 355 must match rym=350,ry=10");
    assert_eq!(wrap_yaw, vec![ResolvedEntity::Player(1)]);
    // Cross-dim @p (no world-binding args) finds NetherCaro from dim 1 when Alice/Bob are far or absent:
    let cross_p = resolve_target_entities("@p[name=NetherCaro]", (0.0, 64.0, 0.0), 0, None, &mut world, &players)
        .expect("@p without WORLD_BINDING_ARGS must search all dimensions");
    assert_eq!(cross_p, vec![ResolvedEntity::Player(3)]);
    // score__min length guard (`score_key == "_min"` must NOT strip to empty objective name!)
    world.scores.insert(("Alice".to_string(), "_min".to_string()), 3);
    let smin_ok = resolve_target_entities("@a[score__min=5]", (10.5, 4.0, 10.5), 0, None, &mut world, &players)
        .expect("score__min must target objective '_min' as upper bound (PlayerSelector.java:232)");
    assert_eq!(smin_ok, vec![ResolvedEntity::Player(1)]);

    // 2. Scoreboard criteria validation, read-only health auto-sync, non-negative add/remove, enable=0, `*`, `@e`, team deathMessageVisibility, live PvP/mob kill criteria
    handle_chat_message(1, "/scoreboard objectives add bad not_a_real_criteria", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(!world.objectives.contains_key("bad"), "Unknown criteria must be rejected");

    handle_chat_message(1, "/scoreboard objectives add hp health Health", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores.get(&("Alice".to_string(), "hp".to_string())), Some(&20), "Adding health objective must initialize player scores");
    // Read-only reject on set/add/operation:
    handle_chat_message(1, "/scoreboard players set Alice hp 99", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores.get(&("Alice".to_string(), "hp".to_string())), Some(&20), "health objective must be read-only");
    // Live damage updates health objective:
    damage_player(1, 5.0, DamageSourceKind::Fall, "fell", true, &mut world, &mut players, &mut next_eid);
    assert_eq!(world.scores.get(&("Alice".to_string(), "hp".to_string())), Some(&15), "health objective must sync live on damage");

    handle_chat_message(1, "/scoreboard objectives add pts dummy", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard players set Alice pts 10", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard players add Alice pts -5", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores.get(&("Alice".to_string(), "pts".to_string())), Some(&10), "add must reject negative value");
    handle_chat_message(1, "/scoreboard players remove Alice pts -3", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores.get(&("Alice".to_string(), "pts".to_string())), Some(&10), "remove must reject negative value");
    handle_chat_message(1, "/scoreboard players set Bob pts 4", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    // Wildcard `*` adds to all tracked holders; double `*` rejected in operation:
    handle_chat_message(1, "/scoreboard players add * pts 2", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores.get(&("Alice".to_string(), "pts".to_string())), Some(&12));
    assert_eq!(world.scores.get(&("Bob".to_string(), "pts".to_string())), Some(&6));
    handle_chat_message(1, "/scoreboard players operation * pts += * pts", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores.get(&("Alice".to_string(), "pts".to_string())), Some(&12), "operation * ... * must be rejected");
    // Trigger enable initializes score 0:
    handle_chat_message(1, "/scoreboard objectives add mytrig trigger", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard players enable Alice mytrig", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores.get(&("Alice".to_string(), "mytrig".to_string())), Some(&0));

    // Non-player entity in scoreboard players & teams:
    let pig_eid = spawn_server_mob_in_dim(90, 0, 12.5, 4.0, 10.5, &mut world, &players, &mut next_eid).unwrap();
    handle_chat_message(1, "/scoreboard players set @e[type=Pig] pts 77", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores.get(&(pig_eid.to_string(), "pts".to_string())), Some(&77));
    handle_chat_message(1, "/scoreboard teams add blue Blue", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard teams option blue color blue", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard teams join blue @e[type=Pig]", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(world.teams["blue"].members.contains(&pig_eid.to_string()));
    // Invalid team option & value rejected; deathMessageVisibility accepted:
    handle_chat_message(1, "/scoreboard teams option blue friendlyfire maybe", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(world.teams["blue"].friendly_fire, "invalid bool must not flip friendlyfire");
    handle_chat_message(1, "/scoreboard teams option blue deathMessageVisibility hideForOtherTeams", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.teams["blue"].death_message_visibility, "hideForOtherTeams");

    // Automatic kill/death criteria + deathMessageVisibility filtering:
    handle_chat_message(1, "/scoreboard objectives add deaths deathCount", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard objectives add pkills playerKillCount", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard objectives add tkills totalKillCount", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard objectives add tkblue teamkill.blue", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard objectives add kbred killedByTeam.red", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard teams add red Red", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard teams option red color red", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard teams join red Alice", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/scoreboard teams join blue Bob", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    // Alice kills Bob via PvP damage -> Bob is on team blue with hideForOtherTeams -> Alice must NOT see Bob's death message, Bob MUST!
    let _ = drain_decoded(&rx1);
    let _ = drain_decoded(&rx2);
    world.player_extra.entry(2).or_default().last_attacker_player = Some((1, 100));
    damage_player(2, 100.0, DamageSourceKind::Melee, "was slain by Alice", true, &mut world, &mut players, &mut next_eid);
    let a_pkts = drain_decoded(&rx1);
    let b_pkts = drain_decoded(&rx2);
    assert!(!a_pkts.iter().any(|p| matches!(p, ServerPacket::Chat { json, .. } if json.contains("was slain by Alice"))),
        "hideForOtherTeams must hide Bob's death message from Alice (team red)");
    assert!(b_pkts.iter().any(|p| matches!(p, ServerPacket::Chat { json, .. } if json.contains("was slain by Alice"))),
        "hideForOtherTeams must still show Bob's death message to Bob (team blue)");
    assert_eq!(world.scores.get(&("Bob".to_string(), "deaths".to_string())), Some(&1));
    assert_eq!(world.scores.get(&("Alice".to_string(), "pkills".to_string())), Some(&1));
    assert_eq!(world.scores.get(&("Alice".to_string(), "tkills".to_string())), Some(&1));
    assert_eq!(world.scores.get(&("Alice".to_string(), "tkblue".to_string())), Some(&1));
    assert_eq!(world.scores.get(&("Bob".to_string(), "kbred".to_string())), Some(&1));
    // Revive Bob for later tests:
    if let Some(b) = players.get_mut(&2) {
        b.is_dead = false;
        b.health = 20.0;
    }
    // Mob kill increments totalKillCount:
    damage_mob_by_id(pig_eid, 100.0, [0.0; 3], 0, Some(1), 0, &mut world, &players, &mut next_eid);
    assert_eq!(world.scores.get(&("Alice".to_string(), "tkills".to_string())), Some(&2));

    // 3. /gamerule, /time, /tell, /tp 1:1
    world.gamerules.keep_inventory = true;
    handle_chat_message(1, "/gamerule keepInventory banana", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(world.gamerules.keep_inventory, "invalid boolean gamerule value must be rejected");
    handle_chat_message(1, "/gamerule keepInventory", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.last_command_query_result, 1);

    handle_chat_message(1, "/time add -100", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.time_of_day, 5000, "/time add negative must be rejected");
    handle_chat_message(1, "/time query invalid_kind", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.last_command_success_count, 0);
    handle_chat_message(1, "/time query daytime", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.last_command_query_result, 5000);

    let _ = drain_decoded(&rx1);
    handle_chat_message(1, "/tell Alice hello self", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let p_tell = drain_decoded(&rx1);
    assert!(p_tell.iter().any(|p| matches!(p, ServerPacket::Chat { json, .. } if json.contains("to yourself"))),
        "/tell to self must be rejected");

    // /tp cross-dimension reject + dest yaw/pitch copy + pitch>90 flip!
    handle_chat_message(1, "/tp Alice NetherCaro", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!((players[&1].x - 10.5).abs() < 1e-6, "cross-dim /tp must be rejected");
    handle_chat_message(1, "/tp Alice Bob", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!((players[&1].x - 15.5).abs() < 1e-6);
    assert!((players[&1].yaw - (-180.0)).abs() < 1e-3 || (players[&1].yaw - 180.0).abs() < 1e-3);
    assert!((players[&1].pitch - 45.0).abs() < 1e-3, "/tp target dest must copy dest pitch");
    handle_chat_message(1, "/tp Alice 10 4 10 0 100", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!((players[&1].pitch - 80.0).abs() < 1e-3, "pitch 100 must flip to 80");
    assert!((players[&1].yaw.abs() - 180.0).abs() < 1e-3, "pitch flip must rotate yaw by 180");

    // 4. /particle parameterized + /playsound sender-relative + range validation
    let _ = drain_decoded(&rx1);
    handle_chat_message(1, "/particle iconcrack_264_0 5 64 5 0 0 0 0.1", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let pp = drain_decoded(&rx1);
    assert!(pp.iter().any(|p| matches!(
        p,
        ServerPacket::Particles { particle_id: 36, x, y, z, count: 0, extra_args, .. }
            if (*x - 5.5).abs() < 0.01 && (*y - 64.5).abs() < 0.01 && (*z - 5.5).abs() < 0.01 && extra_args == &vec![264, 0]
    )), "/particle iconcrack_264_0 must center coords, default count=0, and encode [264, 0]");

    let _ = drain_decoded(&rx2);
    handle_chat_message(1, "/playsound random.orb Bob ~ ~ ~ 1.0 3.0", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(drain_decoded(&rx2).is_empty(), "/playsound with pitch 3.0 must be rejected");
    handle_chat_message(1, "/playsound random.orb Bob ~ ~ ~", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let sp2 = drain_decoded(&rx2);
    assert!(sp2.iter().any(|p| matches!(
        p,
        ServerPacket::SoundEffect { x_fixed8, .. } if (f64::from(*x_fixed8) / 8.0 - players[&1].x).abs() < 0.25
    )), "/playsound ~ ~ ~ must resolve relative to sender (Alice), not target (Bob)");

    // 5. /summon ArmorStand + Riding + /replaceitem air/enderchest/ArmorStand/non-container reject
    handle_chat_message(1, "/summon ArmorStand 20 4 20 {ShowArms:1b,Small:1b}", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    let ast = world.armor_stands.iter().find(|a| (a.x - 20.5).abs() < 1e-6).expect("ArmorStand summoned centered");
    assert!(ast.show_arms && ast.small);
    handle_chat_message(1, "/replaceitem entity @e[type=ArmorStand] slot.armor.head diamond_helmet 1 0 {display:{Name:\"Crown\"}}", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.armor_stands[0].equipment[4].as_ref().map(|s| s.item_id), Some(310));
    handle_chat_message(1, "/replaceitem entity @e[type=ArmorStand] slot.armor.head air", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(world.armor_stands[0].equipment[4].is_none(), "/replaceitem ... air must clear slot");
    handle_chat_message(1, "/replaceitem entity Alice slot.enderchest.2 emerald 3", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(players[&1].ender_chest[2].as_ref().map(|s| (s.item_id, s.count)), Some((388, 3)));
    world.set_block_in_dim(0, BlockPos::new(22, 4, 22), 1 << 4); // Stone (not container)
    handle_chat_message(1, "/replaceitem block 22 4 22 slot.container.0 diamond 1", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(!world.tile_inventories.contains_key(&(0, BlockPos::new(22, 4, 22))), "/replaceitem block must reject non-container blocks");

    let _ = drain_decoded(&rx1);
    handle_chat_message(1, "/summon Zombie 25 4 25 {Riding:{id:\"Chicken\"}}", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(drain_decoded(&rx1).iter().any(|p| matches!(p, ServerPacket::EntityAttach { leash: false, .. })),
        "/summon with Riding must emit S1B attach");

    // 6. /fill out-of-world Y reject & NBT + /clone out-of-world reject + /testfor & /testforblock NBT + /testforblocks cap
    handle_chat_message(1, "/fill 30 -1 30 30 5 30 stone", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.last_command_success_count, 0, "/fill y=-1 must be rejected");
    handle_chat_message(1, "/fill 30 5 30 30 5 30 standing_sign 0 replace {Text1:\"SIGN_FILL\"}", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.sign_lines.get(&(0, BlockPos::new(30, 5, 30))).map(|l| l[0].as_str()), Some("SIGN_FILL"));
    handle_chat_message(1, "/testforblock 30 5 30 standing_sign 0 {Text1:\"SIGN_FILL\"}", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.last_command_success_count, 1);
    handle_chat_message(1, "/testforblock 30 5 30 standing_sign 0 {Text1:\"WRONG\"}", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.last_command_success_count, 0);
    handle_chat_message(1, "/testfor @e[type=ArmorStand] {ShowArms:1b}", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.last_command_success_count, 1);
    handle_chat_message(1, "/testfor @e[type=ArmorStand] {Marker:1b}", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.last_command_success_count, 0);
    handle_chat_message(1, "/clone 30 5 30 30 5 30 30 256 30", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.last_command_success_count, 0, "/clone dest y=256 must be rejected");

    // 7. /spreadplayers respectTeams=true places teammates at identical (x, z)
    handle_chat_message(1, "/scoreboard teams join red Bob", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/spreadplayers 0 0 2 10 true Alice Bob", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!((players[&1].x - players[&2].x).abs() < 1e-6 && (players[&1].z - players[&2].z).abs() < 1e-6,
        "/spreadplayers respectTeams=true must place teammates together");

    // 8. /worldborder strict validation
    handle_chat_message(1, "/worldborder set 200", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/worldborder set 0.5", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!((world.world_border.current_diameter() - 200.0).abs() < 1e-6, "size < 1.0 must be rejected");
    handle_chat_message(1, "/worldborder damage buffer -5", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!((world.world_border.damage_buffer - 5.0).abs() < 1e-6, "negative damage buffer must be rejected");

    // 9. /stats write-back (ONLY when holder already has a score on the target objective!)
    handle_chat_message(1, "/scoreboard objectives add stat_out dummy", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/stats entity Alice set AffectedBlocks Alice stat_out", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/fill 40 5 40 41 5 40 stone", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert!(!world.scores.contains_key(&("Alice".to_string(), "stat_out".to_string())),
        "/stats must NOT create missing score (CommandResultStats.java:86 entityHasObjective)");
    handle_chat_message(1, "/scoreboard players set Alice stat_out 0", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    handle_chat_message(1, "/fill 40 5 40 41 5 41 stone", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(world.scores.get(&("Alice".to_string(), "stat_out".to_string())), Some(&4),
        "/stats AffectedBlocks must write back 4 filled blocks to Alice's existing stat_out score");

    // 10. /achievement parent prerequisite chain on give + dependent revocation on take + all 34 on *
    handle_chat_message(1, "/achievement give achievement.buildPickaxe Alice", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    for req in ["achievement.openInventory", "achievement.mineWood", "achievement.buildWorkBench", "achievement.buildPickaxe"] {
        assert_eq!(players[&1].achievements.get(req), Some(&1), "give buildPickaxe must grant parent {req}");
    }
    handle_chat_message(1, "/achievement take achievement.mineWood Alice", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(players[&1].achievements.get("achievement.openInventory"), Some(&1));
    for rev in ["achievement.mineWood", "achievement.buildWorkBench", "achievement.buildPickaxe"] {
        assert_eq!(players[&1].achievements.get(rev), Some(&0), "take mineWood must revoke child {rev}");
    }
    handle_chat_message(1, "/achievement give * Alice", &mut world, &mut players, &mut next_eid, &shared, &lan_ctx);
    assert_eq!(players[&1].achievements.values().filter(|&&v| v == 1).count(), 34, "/achievement give * must grant all 34 vanilla 1.8.9 achievements");
    let _ = drain_decoded(&rx3);
}
