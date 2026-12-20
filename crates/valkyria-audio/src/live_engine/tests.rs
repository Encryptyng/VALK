use super::block_sounds::block_state_sound_group;
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

const MONO_OGG: &[u8] = include_bytes!("../../tests/fixtures/mono.ogg");

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    root: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "valkyria_live_engine_{label}_{}_{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create temp dir");
        Self { root }
    }

    fn write_object(&self, hash: &str, bytes: &[u8]) {
        let dir = self.root.join("objects").join(&hash[..2]);
        std::fs::create_dir_all(&dir).expect("create object dir");
        std::fs::write(dir.join(hash), bytes).expect("write object");
    }

    fn write_index(&self, name: &str, json: &str) {
        let dir = self.root.join("indexes");
        std::fs::create_dir_all(&dir).expect("create index dir");
        std::fs::write(dir.join(format!("{name}.json")), json).expect("write index");
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn peak_stereo(buf: &[f32]) -> (f32, f32) {
    let mut max_l = 0.0f32;
    let mut max_r = 0.0f32;
    for frame in buf.chunks_exact(2) {
        max_l = max_l.max(frame[0].abs());
        max_r = max_r.max(frame[1].abs());
    }
    (max_l, max_r)
}

#[test]
fn material_sound_group_lookup_covers_all_198_blocks_and_all_12_groups() {
    assert_eq!(BLOCK_SOUND_GROUPS.len(), 198);

    // Spot-check representative blocks across every single 1.8.9 sound group.
    assert_eq!(block_sound_group(1), BlockSoundGroup::Stone); // stone
    assert_eq!(block_sound_group(4), BlockSoundGroup::Stone); // cobblestone
    assert_eq!(block_sound_group(5), BlockSoundGroup::Wood); // planks
    assert_eq!(block_sound_group(17), BlockSoundGroup::Wood); // log
    assert_eq!(block_sound_group(2), BlockSoundGroup::Grass); // grass
    assert_eq!(block_sound_group(18), BlockSoundGroup::Grass); // leaves
    assert_eq!(block_sound_group(3), BlockSoundGroup::Gravel); // dirt
    assert_eq!(block_sound_group(13), BlockSoundGroup::Gravel); // gravel
    assert_eq!(block_sound_group(12), BlockSoundGroup::Sand); // sand
    assert_eq!(block_sound_group(88), BlockSoundGroup::Sand); // soul_sand
    assert_eq!(block_sound_group(20), BlockSoundGroup::Glass); // glass
    assert_eq!(block_sound_group(79), BlockSoundGroup::Glass); // ice
    assert_eq!(block_sound_group(89), BlockSoundGroup::Glass); // glowstone
    assert_eq!(block_sound_group(42), BlockSoundGroup::Metal); // iron_block
    assert_eq!(block_sound_group(154), BlockSoundGroup::Metal); // hopper
    assert_eq!(block_sound_group(78), BlockSoundGroup::Snow); // snow_layer
    assert_eq!(block_sound_group(80), BlockSoundGroup::Snow); // snow
    assert_eq!(block_sound_group(35), BlockSoundGroup::Cloth); // wool
    assert_eq!(block_sound_group(171), BlockSoundGroup::Cloth); // carpet
    assert_eq!(block_sound_group(65), BlockSoundGroup::Ladder); // ladder
    assert_eq!(block_sound_group(165), BlockSoundGroup::Slime); // slime
    assert_eq!(block_sound_group(145), BlockSoundGroup::Anvil); // anvil
    assert_eq!(block_sound_group(197), BlockSoundGroup::Wood); // dark_oak_door

    // Out-of-range block IDs fall back safely to Stone.
    assert_eq!(block_sound_group(198), BlockSoundGroup::Stone);
    assert_eq!(block_sound_group(u16::MAX), BlockSoundGroup::Stone);

    // Packed 16-bit block state helper ((id << 4) | meta).
    assert_eq!(block_state_sound_group((165 << 4) | 3), BlockSoundGroup::Slime);
    assert_eq!(block_state_sound_group((145 << 4) | 2), BlockSoundGroup::Anvil);

    // Verify all 12 BlockSoundGroups appear in the 198-entry table.
    for &group in &BlockSoundGroup::ALL {
        assert!(
            BLOCK_SOUND_GROUPS.contains(&group),
            "expected sound group {group:?} to be mapped in BLOCK_SOUND_GROUPS"
        );
        assert!(!group.break_sound().is_empty());
        assert!(!group.place_sound().is_empty());
        if group == BlockSoundGroup::Anvil {
            assert!(group.step_sound().is_empty());
        } else {
            assert!(!group.step_sound().is_empty());
        }
    }

    // Verify all 10 vanilla 1.8.9 Block.java sound group parity fixes.
    assert_eq!(block_sound_group(25), BlockSoundGroup::Stone); // noteblock
    assert_eq!(block_sound_group(30), BlockSoundGroup::Stone); // web
    assert_eq!(block_sound_group(84), BlockSoundGroup::Stone); // jukebox
    assert_eq!(block_sound_group(115), BlockSoundGroup::Stone); // nether_wart
    assert_eq!(block_sound_group(118), BlockSoundGroup::Stone); // cauldron
    assert_eq!(block_sound_group(131), BlockSoundGroup::Stone); // tripwire_hook
    assert_eq!(block_sound_group(132), BlockSoundGroup::Stone); // tripwire
    assert_eq!(block_sound_group(138), BlockSoundGroup::Stone); // beacon
    assert_eq!(block_sound_group(147), BlockSoundGroup::Wood); // light_weighted_pressure_plate
    assert_eq!(block_sound_group(148), BlockSoundGroup::Wood); // heavy_weighted_pressure_plate

    // Verify vanilla Glass / Anvil / Metal / Ladder / Slime event overrides.
    assert_eq!(BlockSoundGroup::Glass.break_sound(), "dig.glass");
    assert_eq!(BlockSoundGroup::Glass.place_sound(), "step.stone");
    assert_eq!(BlockSoundGroup::Anvil.place_sound(), "random.anvil_land");
    assert_eq!(BlockSoundGroup::Anvil.step_sound(), "");
    assert!((BlockSoundGroup::Anvil.volume() - 0.3).abs() < 1e-6);
    assert!((BlockSoundGroup::Metal.pitch() - 1.5).abs() < 1e-6);
    assert_eq!(BlockSoundGroup::Ladder.step_sound(), "step.ladder");
    assert_eq!(BlockSoundGroup::Slime.break_sound(), "mob.slime.big");
    assert_eq!(BlockSoundGroup::Slime.step_sound(), "mob.slime.small");
}

#[test]
fn lru_cache_evicts_least_recently_used_and_tracks_stats() {
    let mut cache = PcmLruCache::new(3);
    let c1 = Arc::new(PcmClip::mono(vec![0.1; 8], 44_100));
    let c2 = Arc::new(PcmClip::mono(vec![0.2; 8], 44_100));
    let c3 = Arc::new(PcmClip::mono(vec![0.3; 8], 44_100));
    let c4 = Arc::new(PcmClip::mono(vec![0.4; 8], 44_100));

    assert!(cache.insert("k1".into(), Arc::clone(&c1)).is_none());
    assert!(cache.insert("k2".into(), Arc::clone(&c2)).is_none());
    assert!(cache.insert("k3".into(), Arc::clone(&c3)).is_none());
    assert_eq!(cache.mru_keys(), vec!["k3", "k2", "k1"]);

    // Touch k1 so k2 becomes the LRU tail.
    assert!(cache.get("k1").is_some());
    assert_eq!(cache.hits(), 1);
    assert_eq!(cache.misses(), 0);
    assert_eq!(cache.mru_keys(), vec!["k1", "k3", "k2"]);

    // Query missing key records a miss without modifying order.
    assert!(cache.get("missing").is_none());
    assert_eq!(cache.misses(), 1);

    // Inserting k4 must evict k2.
    let evicted = cache.insert("k4".into(), Arc::clone(&c4)).expect("k2 evicted");
    assert_eq!(evicted.0, "k2");
    assert_eq!(cache.evictions(), 1);
    assert_eq!(cache.len(), 3);
    assert!(!cache.contains("k2"));
    assert_eq!(cache.mru_keys(), vec!["k4", "k1", "k3"]);

    // Updating an existing key promotes it without increasing len or evictions.
    assert!(cache.insert("k3".into(), c1).is_none());
    assert_eq!(cache.evictions(), 1);
    assert_eq!(cache.mru_keys(), vec!["k3", "k4", "k1"]);

    // Shrinking capacity evicts from LRU tail.
    cache.set_capacity(1);
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.evictions(), 3);
    assert_eq!(cache.mru_keys(), vec!["k3"]);
}

#[test]
fn category_volume_table_applies_exact_linear_attenuation() {
    let mut vols = CategoryVolumes::new();
    assert_eq!(vols.effective_volume(SoundCategory::Master), 1.0);
    assert_eq!(vols.effective_volume(SoundCategory::Blocks), 1.0);

    vols.set_master(0.5);
    vols.set_blocks(0.4);
    vols.set_hostile(0.8);
    vols.set_neutral(0.25);
    vols.set_music(0.0);
    vols.set_records(1.5); // clamped to 1.0
    vols.set_weather(-0.3); // clamped to 0.0
    vols.set_players(f32::NAN); // sanitized to 0.0
    vols.set_ambient(0.6);

    // Master is applied once (not squared).
    assert!((vols.effective_volume(SoundCategory::Master) - 0.5).abs() < 1e-6);
    assert!((vols.effective_volume(SoundCategory::Blocks) - 0.2).abs() < 1e-6);
    assert!((vols.effective_volume(SoundCategory::Mobs) - 0.4).abs() < 1e-6);
    assert!((vols.effective_volume(SoundCategory::Animals) - 0.125).abs() < 1e-6);
    assert_eq!(vols.effective_volume(SoundCategory::Music), 0.0);
    assert!((vols.effective_volume(SoundCategory::Records) - 0.5).abs() < 1e-6);
    assert_eq!(vols.effective_volume(SoundCategory::Weather), 0.0);
    assert_eq!(vols.effective_volume(SoundCategory::Players), 0.0);
    assert!((vols.effective_volume(SoundCategory::Ambient) - 0.3).abs() < 1e-6);

    // End-to-end check inside LiveSoundEngine with a unit DC clip.
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine.registry_mut().load_json(r#"{
        "test.tone": { "category": "block", "sounds": ["test/unit"] }
    }"#).unwrap();
    engine.precache_clip(
        "minecraft/sounds/test/unit.ogg",
        Arc::new(PcmClip::mono(vec![1.0; 16], 48_000)),
    );
    engine.set_master_volume(0.5);
    engine.set_category_volume(SoundCategory::Blocks, 0.4);

    let id = engine
        .play_sound_event("test.tone", SoundCategory::Blocks, None, 1.0, 1.0)
        .expect("audible voice");
    let mut out = [0.0f32; 8];
    engine.mix_frame(&mut out);
    // 1.0 * 0.4 * 0.5 = 0.20 on both channels.
    for &s in &out {
        assert!((s - 0.20).abs() < 1e-5, "expected 0.20, got {s}");
    }
    assert!(engine.stop_voice(id));

    // Muting Blocks category prevents playback completely.
    engine.set_category_volume(SoundCategory::Blocks, 0.0);
    assert!(engine
        .play_sound_event("test.tone", SoundCategory::Blocks, None, 1.0, 1.0)
        .is_none());
}

#[test]
fn three_d_stereo_panning_and_large_coordinate_precision() {
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine.registry_mut().load_json(r#"{
        "dig.stone": { "category": "block", "sounds": ["dig/stone1"] }
    }"#).unwrap();
    engine.precache_clip(
        "minecraft/sounds/dig/stone1.ogg",
        Arc::new(PcmClip::mono(vec![1.0; 32], 48_000)),
    );

    // Place listener at a very large double-precision world coordinate facing South (+Z, yaw=0).
    // Facing +Z: West (-X) is RIGHT ear, East (+X) is LEFT ear.
    let base_x = 12_345_678.0f64;
    let base_z = -9_876_543.0f64;
    engine.update_listener([base_x, 64.0, base_z], 0.0, 0.0);

    // 4 blocks to the RIGHT (-X): attenuation = 0.75, pan = +1 => (L ~ 0, R ~ 0.75).
    let v_right = engine
        .play_sound_event(
            "dig.stone",
            SoundCategory::Blocks,
            Some([base_x - 4.0, 64.0, base_z]),
            1.0,
            1.0,
        )
        .expect("right voice");
    let mut out = [0.0f32; 16];
    engine.mix_frame(&mut out);
    let (l_peak, r_peak) = peak_stereo(&out);
    assert!(l_peak < 1e-4, "expected silent left, got {l_peak}");
    assert!((r_peak - 0.75).abs() < 1e-4, "expected 0.75 right, got {r_peak}");
    engine.stop_voice(v_right);

    // 8 blocks to the LEFT (+X): attenuation = 0.50, pan = -1 => (L ~ 0.50, R ~ 0).
    let v_left = engine
        .play_sound_event(
            "dig.stone",
            SoundCategory::Blocks,
            Some([base_x + 8.0, 64.0, base_z]),
            1.0,
            1.0,
        )
        .expect("left voice");
    engine.mix_frame(&mut out);
    let (l_peak2, r_peak2) = peak_stereo(&out);
    assert!((l_peak2 - 0.50).abs() < 1e-4, "expected 0.50 left, got {l_peak2}");
    assert!(r_peak2 < 1e-4, "expected silent right, got {r_peak2}");
    engine.stop_voice(v_left);

    // Beyond 16-block rolloff => completely attenuated, returns None.
    assert!(engine
        .play_sound_event(
            "dig.stone",
            SoundCategory::Blocks,
            Some([base_x + 20.0, 64.0, base_z]),
            1.0,
            1.0,
        )
        .is_none());
}

#[test]
fn procedural_fallback_tones_synthesize_crisp_audible_clips_and_cache_them() {
    // Verify every FallbackPatch produces finite, bounded, non-silent audio.
    let mut patches = vec![
        FallbackPatch::UiClick,
        FallbackPatch::Hurt,
        FallbackPatch::Splash,
        FallbackPatch::Explosion,
        FallbackPatch::Pop,
        FallbackPatch::Orb,
        FallbackPatch::LevelUp,
        FallbackPatch::Bow,
        FallbackPatch::Rain,
        FallbackPatch::CaveAmbient,
        FallbackPatch::Fizz,
        FallbackPatch::MobVoice,
        FallbackPatch::GenericTick,
    ];
    for &group in &BlockSoundGroup::ALL {
        patches.push(FallbackPatch::BlockBreak(group));
        patches.push(FallbackPatch::BlockPlace(group));
        patches.push(FallbackPatch::BlockStep(group));
    }

    for patch in patches {
        let clip = synthesize_fallback_clip(patch, SYNTH_SAMPLE_RATE);
        assert!(clip.frame_count() >= 1000, "{patch:?} clip too short");
        assert!(clip.samples.iter().all(|s| s.is_finite()));
        let peak = clip.samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(peak > 0.05 && peak <= 1.0, "{patch:?} unexpected peak {peak}");
    }

    // High-level API routing with fallback-only engine (no external .minecraft assets).
    let mut engine = LiveSoundEngine::with_fallback_tones();
    assert!(!engine.has_external_assets());
    engine.update_listener([0.0, 64.0, 0.0], 0.0, 0.0);

    // Air and Anvil produce no footstep sound (Anvil step is silent in vanilla 1.8.9).
    assert!(engine.play_block_break(0, [0.0, 64.0, 2.0]).is_none());
    assert!(engine.play_block_place(0, [0.0, 64.0, 2.0]).is_none());
    assert!(engine.play_footstep(0, [0.0, 64.0, 2.0]).is_none());
    assert!(engine.play_footstep(145, [0.0, 64.0, 2.0]).is_none());

    let mut buf = vec![0.0f32; 1024 * 2];

    // UI click (vanilla volume 0.25)
    assert!(engine.play_ui_click().is_some());
    engine.mix_frame(&mut buf);
    let (l, r) = peak_stereo(&buf);
    assert!(l > 0.02 && (l - r).abs() < 1e-5, "UI click should be audible & centered");
    engine.stop_all();

    // Block break (glass), block place (anvil), footstep (wood), hurt; swing is a 1.8.9 no-op.
    assert!(engine.play_block_break(20, [0.0, 64.0, 2.0]).is_some());
    assert!(engine.play_block_place(145, [0.0, 64.0, 2.0]).is_some());
    assert!(engine.play_footstep(5, [0.0, 64.0, 1.0]).is_some());
    assert!(engine.play_hurt(None).is_some());
    assert!(engine.play_swing().is_none());
    assert_eq!(engine.active_voice_count(), 4);

    engine.mix_frame(&mut buf);
    let (l2, r2) = peak_stereo(&buf);
    assert!(l2 > 0.05 && r2 > 0.05);

    // Repeated UI click must hit the LRU cache (no re-synthesis).
    let hits_before = engine.cache_hits();
    assert!(engine.play_ui_click().is_some());
    assert_eq!(engine.cache_hits(), hits_before + 1);
}

#[test]
fn loads_external_1_8_assets_decodes_ogg_and_falls_back_gracefully_if_missing() {
    let tmp = TempDir::new("assets_and_fallback");
    let stone_hash = "c52e7e5f29c82008b153c563a2a197c9f3f89894";
    let sounds_hash = "11223344556677889900aabbccddeeff00112233";

    let sounds_json = r#"{
        "dig.stone": {
            "category": "block",
            "sounds": ["dig/stone1"]
        },
        "dig.missing": {
            "category": "block",
            "sounds": ["dig/not_on_disk"]
        }
    }"#;
    let index_json = format!(
        r#"{{
            "objects": {{
                "minecraft/sounds/dig/stone1.ogg": {{ "hash": "{stone_hash}", "size": {} }},
                "minecraft/sounds.json": {{ "hash": "{sounds_hash}", "size": {} }}
            }}
        }}"#,
        MONO_OGG.len(),
        sounds_json.len(),
    );

    tmp.write_object(stone_hash, MONO_OGG);
    tmp.write_object(sounds_hash, sounds_json.as_bytes());
    tmp.write_index("1.8", &index_json);

    let mut engine = LiveSoundEngine::from_assets_dir(&tmp.root, "1.8", 48_000)
        .expect("load 1.8 assets");
    assert!(engine.has_external_assets());
    engine.update_listener([0.0, 64.0, 0.0], 0.0, 0.0);

    // First play decodes real OGG from disk and populates LRU cache.
    assert_eq!(engine.cache_len(), 0);
    assert!(engine.play_block_break(1, [-2.0, 64.0, 0.0]).is_some());
    assert_eq!(engine.cache_len(), 1);
    assert_eq!(engine.cache_misses(), 1);

    let mut buf = vec![0.0f32; 512 * 2];
    engine.mix_frame(&mut buf);
    let (l, r) = peak_stereo(&buf);
    assert!(l < 1e-4 && r > 0.05, "real OGG stone break panned right: L={l}, R={r}");

    // Delete object file from disk; second break must serve from LRU cache!
    let obj_path = tmp
        .root
        .join("objects")
        .join(&stone_hash[..2])
        .join(stone_hash);
    std::fs::remove_file(&obj_path).expect("remove ogg");
    engine.stop_all();

    assert!(engine.play_block_break(1, [2.0, 64.0, 0.0]).is_some());
    assert_eq!(engine.cache_hits(), 1);

    // Procedural fallback is disabled by default per vanilla SoundManager.java:248-253,
    // so missing assets stay silent instead of emitting synthetic beeps.
    assert!(!engine.fallback_enabled());
    assert!(engine
        .play_sound_event("dig.missing", SoundCategory::Blocks, Some([0.0, 64.0, 1.0]), 1.0, 1.0)
        .is_none());

    // When explicitly enabled, missing objects can still use procedural fallback synth.
    engine.set_fallback_enabled(true);
    assert!(engine
        .play_sound_event("dig.missing", SoundCategory::Blocks, Some([0.0, 64.0, 1.0]), 1.0, 1.0)
        .is_some());

    // Non-existent assets dir constructs a silent engine by default via `from_assets_dir_or_fallback`.
    let mut fallback_engine = LiveSoundEngine::from_assets_dir_or_fallback(
        tmp.root.join("does_not_exist"),
        "1.8",
        48_000,
    );
    assert!(!fallback_engine.has_external_assets());
    assert!(!fallback_engine.fallback_enabled());
    assert!(fallback_engine.play_ui_click().is_none());
    fallback_engine.set_fallback_enabled(true);
    assert!(fallback_engine.play_ui_click().is_some());
}

#[test]
fn ui_click_volume_matches_vanilla_0_25_and_swing_is_silent() {
    let mut engine = LiveSoundEngine::new(
        None,
        AssetIndex::default(),
        SoundRegistry::new(),
        48_000,
    );
    assert!(!engine.fallback_enabled());
    engine
        .registry_mut()
        .load_json(r#"{ "gui.button.press": { "category": "master", "sounds": ["random/click"] } }"#)
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/random/click.ogg",
        Arc::new(PcmClip::mono(vec![1.0; 16], 48_000)),
    );

    let id = engine.play_ui_click().expect("precached UI click plays");
    let mut out = [0.0f32; 8];
    engine.mix_frame(&mut out);
    for &s in &out {
        assert!((s - 0.25).abs() < 1e-5, "expected vanilla UI click gain 0.25, got {s}");
    }
    assert!(engine.stop_voice(id));

    // Vanilla 1.8.9 has no "game.player.swing" sound event; play_swing is always a silent no-op.
    engine.set_fallback_enabled(true);
    assert!(engine.play_swing().is_none());
    assert_eq!(engine.active_voice_count(), 0);
}

#[test]
fn resolves_sounds_json_category_over_caller_fallback() {
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine
        .registry_mut()
        .load_json(
            r#"{
                "mob.zombie.say": { "category": "hostile", "sounds": ["mob/zombie/say1"] },
                "ambient.weather.rain": { "category": "weather", "sounds": ["ambient/weather/rain1"] }
            }"#,
        )
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/mob/zombie/say1.ogg",
        Arc::new(PcmClip::mono(vec![1.0; 32], 48_000)),
    );
    engine.precache_clip(
        "minecraft/sounds/ambient/weather/rain1.ogg",
        Arc::new(PcmClip::mono(vec![1.0; 32], 48_000)),
    );

    // Set Hostile to 0.3 and Weather to 0.0 while Master stays 1.0.
    engine.set_category_volume(SoundCategory::Mobs, 0.3);
    engine.set_category_volume(SoundCategory::Weather, 0.0);

    // S29 passes Master as default caller category, but sounds.json resolves Hostile (0.3).
    let id = engine
        .play_sound_event("mob.zombie.say", SoundCategory::Master, None, 1.0, 1.0)
        .expect("hostile voice started");
    let mut out = [0.0f32; 8];
    engine.mix_frame(&mut out);
    for &s in &out {
        assert!((s - 0.3).abs() < 1e-5, "expected 0.30, got {s}");
    }
    assert!(engine.stop_voice(id));

    // Weather is muted -> calling with Master still respects sounds.json "weather" and skips!
    assert!(
        engine
            .play_sound_event("ambient.weather.rain", SoundCategory::Master, None, 1.0, 1.0)
            .is_none()
    );

    // Unknown event not in sounds.json falls back to caller's category.
    engine.set_category_volume(SoundCategory::Players, 0.0);
    assert!(
        engine
            .play_sound_event("custom.unregistered.hit", SoundCategory::Players, None, 1.0, 1.0)
            .is_none()
    );
    assert!(
        engine
            .play_sound_event("custom.unregistered.hit", SoundCategory::Blocks, None, 1.0, 1.0)
            .is_some()
    );
}

#[test]
fn live_category_volume_updates_and_dynamic_3d_respatialization() {
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine
        .registry_mut()
        .load_json(
            r#"{
                "mob.zombie.say": { "category": "hostile", "sounds": ["mob/zombie/say1"] },
                "dig.stone": { "category": "block", "sounds": ["dig/stone1"] }
            }"#,
        )
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/mob/zombie/say1.ogg",
        Arc::new(PcmClip::mono(vec![1.0; 256], 48_000)),
    );
    engine.precache_clip(
        "minecraft/sounds/dig/stone1.ogg",
        Arc::new(PcmClip::mono(vec![1.0; 256], 48_000)),
    );

    // Listener at origin facing South (+Z, yaw=0): West (-X) is RIGHT ear.
    engine.update_listener([0.0, 64.0, 0.0], 0.0, 0.0);
    let zombie_id = engine
        .play_sound_event(
            "mob.zombie.say",
            SoundCategory::Master,
            Some([-4.0, 64.0, 0.0]),
            1.0,
            1.0,
        )
        .expect("zombie voice");
    let block_id = engine
        .play_sound_event("dig.stone", SoundCategory::Blocks, None, 1.0, 1.0)
        .expect("block voice");

    // Initial mix: zombie panned right (0.0, 0.75) + block centered (1.0, 1.0) -> clamped.
    // Lower block volume to 0.25 live and verify immediate recomputation.
    engine.set_category_volume(SoundCategory::Blocks, 0.25);
    engine.set_category_volume(SoundCategory::Mobs, 0.5);
    let mut out = [0.0f32; 8];
    engine.mix_frame(&mut out);
    // Block: (0.25, 0.25); Zombie at -4X (atten 0.75, pan +1, vol 0.5): (0.0, 0.375)
    // Combined: L = 0.25, R = 0.625
    assert!((out[0] - 0.25).abs() < 1e-4, "expected L=0.25, got {}", out[0]);
    assert!((out[1] - 0.625).abs() < 1e-4, "expected R=0.625, got {}", out[1]);

    // Rotate listener 180° to face North (-Z, yaw=180): West (-X) is now LEFT ear!
    engine.update_listener([0.0, 64.0, 0.0], 180.0, 0.0);
    engine.mix_frame(&mut out);
    // Combined: L = 0.25 + 0.375 = 0.625, R = 0.25
    assert!((out[0] - 0.625).abs() < 1e-4, "expected L=0.625 after turn, got {}", out[0]);
    assert!((out[1] - 0.25).abs() < 1e-4, "expected R=0.25 after turn, got {}", out[1]);

    // Move listener onto the zombie's exact coordinates (distance == 0): full (0.5, 0.5)!
    engine.update_listener([-4.0, 64.0, 0.0], 180.0, 0.0);
    engine.mix_frame(&mut out);
    // Combined: L = 0.25 + 0.5 = 0.75, R = 0.25 + 0.5 = 0.75 (no -3 dB center drop!).
    assert!((out[0] - 0.75).abs() < 1e-4, "expected L=0.75 at dist 0, got {}", out[0]);
    assert!((out[1] - 0.75).abs() < 1e-4, "expected R=0.75 at dist 0, got {}", out[1]);

    // Setting Hostile slider to 0.0 immediately stops the zombie voice while block keeps playing!
    engine.set_category_volume(SoundCategory::Mobs, 0.0);
    assert!(!engine.is_voice_playing(zombie_id));
    assert!(engine.is_voice_playing(block_id));
    assert_eq!(engine.active_voice_count(), 1);

    // Vanilla SoundHandler.java:192-198: Master <= 0.0 stops ALL currently active voices
    // (including music and jukebox records) instead of muting them in place!
    engine.set_master_volume(0.0);
    assert!(!engine.is_voice_playing(block_id));
    assert_eq!(engine.active_voice_count(), 0);
    engine.mix_frame(&mut out);
    assert!(out[0].abs() < 1e-6 && out[1].abs() < 1e-6, "Master=0.0 must stop & silence output, got {:?}", out);

    // Raising Master back to 1.0 leaves stopped voices stopped, while newly played sounds play at Blocks=0.25.
    engine.set_master_volume(1.0);
    assert_eq!(engine.active_voice_count(), 0);
    let new_block_id = engine
        .play_sound_event("dig.stone", SoundCategory::Blocks, None, 1.0, 1.0)
        .expect("new sound plays after Master restored");
    assert!(engine.is_voice_playing(new_block_id));
    engine.mix_frame(&mut out);
    assert!((out[0] - 0.25).abs() < 1e-4, "expected L=0.25 after restoring Master, got {}", out[0]);
    assert!((out[1] - 0.25).abs() < 1e-4, "expected R=0.25 after restoring Master, got {}", out[1]);
}

#[test]
fn jukebox_record_tracking_and_missing_streaming_skips_without_beep() {
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine
        .registry_mut()
        .load_json(
            r#"{
                "records.cat": {
                    "category": "record",
                    "sounds": [{ "name": "records/cat", "stream": true }]
                },
                "records.blocks": {
                    "category": "record",
                    "sounds": [{ "name": "records/blocks", "stream": true }]
                },
                "records.missing": {
                    "category": "record",
                    "sounds": [{ "name": "records/missing", "stream": true }]
                },
                "music.menu": {
                    "category": "music",
                    "sounds": [{ "name": "music/menu/menu1", "stream": true }]
                }
            }"#,
        )
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/records/cat.ogg",
        Arc::new(PcmClip::mono(vec![0.8; 512], 48_000)),
    );
    engine.precache_clip(
        "minecraft/sounds/records/blocks.ogg",
        Arc::new(PcmClip::mono(vec![0.4; 512], 48_000)),
    );

    engine.update_listener([10.0, 64.0, 20.0], 0.0, 0.0);

    // Missing streaming record or music MUST NOT emit a 620Hz fallback beep!
    assert!(engine.play_record_at([10, 64, 20], "records.missing").is_none());
    assert!(
        engine
            .play_sound_event("music.menu", SoundCategory::Music, None, 1.0, 1.0)
            .is_none()
    );
    assert!(
        engine
            .play_sound_event("records.missing", SoundCategory::Records, None, 1.0, 1.0)
            .is_none()
    );
    assert_eq!(engine.active_voice_count(), 0);

    // Play records.cat at jukebox A and records.blocks at jukebox B.
    let pos_a = [10, 64, 20];
    let pos_b = [20, 64, 20];
    let id_cat = engine
        .play_record_at(pos_a, "records.cat")
        .expect("cat playing at pos_a");
    let id_blocks_b = engine
        .play_record_at(pos_b, "records.blocks")
        .expect("blocks playing at pos_b");
    assert!(engine.is_record_playing_at(pos_a));
    assert!(engine.is_record_playing_at(pos_b));
    assert_eq!(engine.active_voice_count(), 2);

    // Playing a new record at pos_a automatically stops the previous record at pos_a
    // while leaving pos_b untouched!
    let id_blocks_a = engine
        .play_record_at(pos_a, "records.blocks")
        .expect("blocks replaced cat at pos_a");
    assert!(!engine.is_voice_playing(id_cat));
    assert!(engine.is_voice_playing(id_blocks_a));
    assert!(engine.is_voice_playing(id_blocks_b));
    assert_eq!(engine.active_voice_count(), 2);

    // Stopping pos_a stops only pos_a.
    assert!(engine.stop_record_at(pos_a));
    assert!(!engine.is_record_playing_at(pos_a));
    assert!(engine.is_record_playing_at(pos_b));
    assert!(!engine.stop_record_at(pos_a));

    // Stopping pos_b cleans up the rest.
    assert!(engine.stop_record_at(pos_b));
    assert_eq!(engine.active_voice_count(), 0);

    // Jukebox record started OUTSIDE 64-block rolloff must still spawn a voice silently
    // and fade in smoothly when the player approaches!
    let far_pos = [100, 64, 20]; // 90 blocks away (> 64m rolloff)
    let far_id = engine
        .play_record_at(far_pos, "records.cat")
        .expect("jukebox record started outside 64m rolloff must still spawn voice");
    assert!(engine.is_voice_playing(far_id));
    assert!(engine.is_record_playing_at(far_pos));
    let mut buf = [0.0f32; 8];
    engine.mix_frame(&mut buf);
    assert!(buf.iter().all(|&s| s.abs() < 1e-6), "record at 90m should be silent");

    // Walk to 32 blocks away -> attenuation = 0.5, sample = 0.8 -> audible fade-in!
    engine.update_listener([68.0, 64.0, 20.0], 0.0, 0.0);
    engine.mix_frame(&mut buf);
    let (l_near, r_near) = peak_stereo(&buf);
    assert!(l_near > 0.3 || r_near > 0.3, "approaching jukebox should fade in: L={l_near}, R={r_near}");
    assert!(engine.stop_record_at(far_pos));
}

#[test]
fn delayed_sound_queue_fires_on_exact_tick_and_clears_on_stop_all() {
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine
        .registry_mut()
        .load_json(r#"{ "ambient.weather.thunder": { "category": "weather", "sounds": ["ambient/weather/thunder1"] } }"#)
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/ambient/weather/thunder1.ogg",
        Arc::new(PcmClip::mono(vec![0.5; 256], 48_000)),
    );

    engine.play_sound_delayed(
        "ambient.weather.thunder",
        SoundCategory::Weather,
        None,
        10_000.0,
        0.9,
        3,
    );
    assert_eq!(engine.active_voice_count(), 0);
    engine.tick_delayed_sounds(); // tick 1
    assert_eq!(engine.active_voice_count(), 0);
    engine.tick_delayed_sounds(); // tick 2
    assert_eq!(engine.active_voice_count(), 0);
    engine.tick_delayed_sounds(); // tick 3 -> fires!
    assert_eq!(engine.active_voice_count(), 1);

    // stop_all clears both playing voices and pending delayed sounds.
    engine.play_sound_delayed(
        "ambient.weather.thunder",
        SoundCategory::Weather,
        None,
        10_000.0,
        0.9,
        2,
    );
    engine.stop_all();
    assert_eq!(engine.active_voice_count(), 0);
    engine.tick_delayed_sounds();
    engine.tick_delayed_sounds();
    assert_eq!(engine.active_voice_count(), 0);
}

#[test]
fn entity_loop_sounds_update_live_position_volume_pitch_and_retain() {
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine
        .registry_mut()
        .load_json(
            r#"{
                "minecart.base": { "category": "neutral", "sounds": ["minecart/base"] },
                "mob.guardian.attack": { "category": "hostile", "sounds": ["mob/guardian/attack_loop"] }
            }"#,
        )
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/minecart/base.ogg",
        Arc::new(PcmClip::mono(vec![1.0; 16], 48_000)),
    );
    engine.precache_clip(
        "minecraft/sounds/mob/guardian/attack_loop.ogg",
        Arc::new(PcmClip::mono(vec![0.5; 16], 48_000)),
    );

    // Facing South (+Z, yaw=0): -X is RIGHT, +X is LEFT.
    engine.update_listener([0.0, 64.0, 0.0], 0.0, 0.0);

    // Stationary minecart (volume 0.0) does not spawn a voice yet.
    engine.update_entity_loop_sound(
        (10, 0),
        "minecart.base",
        SoundCategory::Neutral,
        Some([-4.0, 64.0, 0.0]),
        0.0,
        1.0,
    );
    assert_eq!(engine.active_voice_count(), 0);

    // Minecart starts moving 4 blocks to the right (-X): atten 0.75, vol 0.4 => R=0.30.
    engine.update_entity_loop_sound(
        (10, 0),
        "minecart.base",
        SoundCategory::Neutral,
        Some([-4.0, 64.0, 0.0]),
        0.4,
        1.0,
    );
    assert_eq!(engine.active_voice_count(), 1);
    let mut out = [0.0f32; 8];
    engine.mix_frame(&mut out);
    assert!(out[0].abs() < 1e-5);
    assert!((out[1] - 0.30).abs() < 1e-4, "expected R=0.30, got {}", out[1]);

    // Minecart moves to 8 blocks to the left (+X) at volume 0.8 => atten 0.5, L=0.40, R=0.0.
    engine.update_entity_loop_sound(
        (10, 0),
        "minecart.base",
        SoundCategory::Neutral,
        Some([8.0, 64.0, 0.0]),
        0.8,
        1.25,
    );
    assert_eq!(engine.active_voice_count(), 1);
    engine.mix_frame(&mut out);
    assert!((out[0] - 0.40).abs() < 1e-4, "expected L=0.40, got {}", out[0]);
    assert!(out[1].abs() < 1e-5);

    // Minecart stops (volume 0.0): stays alive silently without destroying voice, then resumes.
    engine.update_entity_loop_sound(
        (10, 0),
        "minecart.base",
        SoundCategory::Neutral,
        Some([8.0, 64.0, 0.0]),
        0.0,
        1.0,
    );
    assert_eq!(engine.active_voice_count(), 1);
    engine.mix_frame(&mut out);
    assert!(out.iter().all(|&s| s.abs() < 1e-6));

    // Add a second looping entity sound (Guardian beam, non-positional).
    engine.update_entity_loop_sound(
        (20, 1),
        "mob.guardian.attack",
        SoundCategory::Hostile,
        None,
        0.5,
        1.1,
    );
    assert_eq!(engine.active_voice_count(), 2);

    // retain_entity_loop_sounds drops (10, 0) and keeps (20, 1).
    engine.retain_entity_loop_sounds(|&k| k == (20, 1));
    assert_eq!(engine.active_voice_count(), 1);

    // stop_entity_loop_sound stops (20, 1).
    engine.stop_entity_loop_sound((20, 1));
    assert_eq!(engine.active_voice_count(), 0);
}

#[test]
fn music_ticker_matches_vanilla_delays_stops_on_type_change_and_skips_missing() {
    // Verify vanilla MusicTicker.java delay ranges.
    assert_eq!((MusicType::Menu.min_delay(), MusicType::Menu.max_delay()), (20, 600));
    assert_eq!((MusicType::Game.min_delay(), MusicType::Game.max_delay()), (12_000, 24_000));
    assert_eq!((MusicType::Creative.min_delay(), MusicType::Creative.max_delay()), (1_200, 3_600));
    assert_eq!((MusicType::Nether.min_delay(), MusicType::Nether.max_delay()), (1_200, 3_600));
    assert_eq!((MusicType::End.min_delay(), MusicType::End.max_delay()), (6_000, 24_000));
    assert_eq!((MusicType::EndBoss.min_delay(), MusicType::EndBoss.max_delay()), (0, 0));

    // 1. Missing streaming assets skip cleanly with zero voices and reschedule delay.
    let mut engine_missing = LiveSoundEngine::with_fallback_tones_at(48_000);
    let mut ticker = MusicTicker::with_seed(42);
    assert_eq!(ticker.time_until_next_music(), 100);
    for _ in 0..=100 {
        ticker.tick(&mut engine_missing, MusicType::Menu);
    }
    assert!(ticker.current_music().is_none());
    assert_eq!(engine_missing.active_voice_count(), 0);
    assert!(
        (20..=600).contains(&ticker.time_until_next_music()),
        "expected rescheduled menu delay in 20..=600, got {}",
        ticker.time_until_next_music()
    );

    // 2. With precached music tracks, ticker plays at timer == 0 and stops when MusicType changes.
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine
        .registry_mut()
        .load_json(
            r#"{
                "music.menu": {
                    "category": "music",
                    "sounds": [{ "name": "music/menu/menu1", "stream": true }]
                },
                "music.game.end.dragon": {
                    "category": "music",
                    "sounds": [{ "name": "music/game/end/boss", "stream": true }]
                }
            }"#,
        )
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/music/menu/menu1.ogg",
        Arc::new(PcmClip::mono(vec![0.5; 1024], 48_000)),
    );
    engine.precache_clip(
        "minecraft/sounds/music/game/end/boss.ogg",
        Arc::new(PcmClip::mono(vec![0.5; 1024], 48_000)),
    );

    let mut ticker2 = MusicTicker::with_seed(7);
    ticker2.set_time_until_next_music(1);
    ticker2.tick(&mut engine, MusicType::Menu); // 1 -> 0 (not started yet)
    assert!(ticker2.current_music().is_none());
    ticker2.tick(&mut engine, MusicType::Menu); // 0 <= 0 -> plays Menu!
    let (playing_type, menu_voice) = ticker2.current_music().expect("menu music started");
    assert_eq!(playing_type, MusicType::Menu);
    assert!(engine.is_voice_playing(menu_voice));
    assert_eq!(ticker2.time_until_next_music(), i32::MAX);

    // Switching to EndBoss (min_delay == 0) stops Menu immediately and starts EndBoss!
    ticker2.tick(&mut engine, MusicType::EndBoss);
    assert!(!engine.is_voice_playing(menu_voice));
    let (new_type, boss_voice) = ticker2.current_music().expect("boss music started");
    assert_eq!(new_type, MusicType::EndBoss);
    assert!(engine.is_voice_playing(boss_voice));

    // Explicit stop_music stops current track and resets timer to 0.
    ticker2.stop_music(&mut engine);
    assert!(ticker2.current_music().is_none());
    assert!(!engine.is_voice_playing(boss_voice));
    assert_eq!(ticker2.time_until_next_music(), 0);

    // 3. Switching from long Overworld Game delay (20,000 ticks) into Nether/Creative/Menu/EndBoss
    //    immediately clamps time_until_next_music to the new MusicType's max_delay().
    let mut ticker3 = MusicTicker::with_seed(99);
    ticker3.set_time_until_next_music(20_000);
    ticker3.tick(&mut engine_missing, MusicType::Nether);
    assert!(
        ticker3.time_until_next_music() <= MusicType::Nether.max_delay(),
        "Nether switch must clamp delay to <= 3600, got {}",
        ticker3.time_until_next_music()
    );
    ticker3.set_time_until_next_music(20_000);
    ticker3.tick(&mut engine_missing, MusicType::Menu);
    assert!(
        ticker3.time_until_next_music() <= MusicType::Menu.max_delay(),
        "Menu switch must clamp delay to <= 600, got {}",
        ticker3.time_until_next_music()
    );
    ticker3.set_time_until_next_music(20_000);
    ticker3.tick(&mut engine, MusicType::EndBoss);
    assert_eq!(
        ticker3.current_music().map(|(t, _)| t),
        Some(MusicType::EndBoss),
        "EndBoss max_delay=0 should clamp and start immediately"
    );
}

#[test]
fn streaming_tracks_decode_off_main_thread_and_bypass_short_sfx_lru_cache() {
    let dir = TempDir::new("stream_bg");
    let music_hash = "aabbccddeeff00112233445566778899aabbccdd";
    let sounds_hash = "11223344556677889900aabbccddeeff00112233";
    let sounds_json = r#"{
        "music.menu": {
            "category": "music",
            "sounds": [{ "name": "music/menu/menu1", "stream": true }]
        }
    }"#;
    let index_json = format!(
        r#"{{
            "objects": {{
                "minecraft/sounds/music/menu/menu1.ogg": {{ "hash": "{music_hash}", "size": {} }},
                "minecraft/sounds.json": {{ "hash": "{sounds_hash}", "size": {} }}
            }}
        }}"#,
        MONO_OGG.len(),
        sounds_json.len(),
    );
    dir.write_object(music_hash, MONO_OGG);
    dir.write_object(sounds_hash, sounds_json.as_bytes());
    dir.write_index("1.8", &index_json);

    let mut engine = LiveSoundEngine::from_assets_dir(&dir.root, "1.8", DEFAULT_SAMPLE_RATE)
        .expect("load temp assets")
        .with_fallback_enabled(false);
    assert_eq!(engine.cache_len(), 0);

    let voice_id = engine
        .play_sound_event("music.menu", SoundCategory::Music, None, 1.0, 1.0)
        .expect("streaming music voice reserved immediately");
    assert!(engine.is_voice_playing(voice_id));
    // Streaming music MUST NOT pollute or bloat the short-SFX LRU cache!
    assert_eq!(engine.cache_len(), 0);

    // Wait briefly for the background decoder thread to attach the decoded PCM clip.
    let mut out = vec![0.0f32; 512 * 2];
    let mut audible = false;
    for _ in 0..100 {
        engine.mix_frame(&mut out);
        let (l, r) = peak_stereo(&out);
        if l > 0.01 && r > 0.01 {
            audible = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(audible, "background-decoded streaming track should become audible");
    assert_eq!(engine.cache_len(), 0, "streaming track must remain outside short-SFX LRU cache");
    assert!(engine.stop_voice(voice_id));
}

#[test]
fn update_listener_automatically_reaps_finished_voices() {
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine
        .registry_mut()
        .load_json(r#"{ "test.short": { "category": "block", "sounds": ["test/short"] } }"#)
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/test/short.ogg",
        Arc::new(PcmClip::mono(vec![0.5; 4], 48_000)),
    );

    let id = engine
        .play_sound_event("test.short", SoundCategory::Blocks, None, 1.0, 1.0)
        .expect("started");
    let mut out = [0.0f32; 16]; // 8 frames > 4 frame clip -> finishes
    engine.mix_frame(&mut out);
    assert!(!engine.is_voice_playing(id));

    // Calling update_listener automatically reaps finished voice slots so clips don't leak.
    engine.update_listener([1.0, 64.0, 2.0], 0.0, 0.0);
    assert_eq!(engine.reap_finished(), 0);
}

#[test]
fn verifies_real_local_1_8_9_assets_decode_without_fallback() {
    let assets_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join(".local")
        .join("assets");
    if !assets_dir.join("indexes").join("1.8.json").is_file() {
        return;
    }

    let mut engine = LiveSoundEngine::from_assets_dir(&assets_dir, "1.8", DEFAULT_SAMPLE_RATE)
        .expect("load real .local/assets 1.8.json and minecraft/sounds.json")
        .with_fallback_enabled(false);
    assert!(engine.has_external_assets());
    assert!(!engine.fallback_enabled());
    assert!(engine.asset_index().len() > 500);
    assert!(engine.registry().len() >= 200);

    engine.update_listener([0.0, 64.0, 0.0], 0.0, 0.0);

    let required_events = [
        // Core gameplay
        ("dig.grass", SoundCategory::Blocks),
        ("dig.stone", SoundCategory::Blocks),
        ("step.grass", SoundCategory::Neutral),
        ("step.stone", SoundCategory::Neutral),
        ("random.click", SoundCategory::Blocks),
        ("random.pop", SoundCategory::Players),
        ("random.bow", SoundCategory::Neutral),
        // Weather & Cave
        ("ambient.weather.rain", SoundCategory::Weather),
        ("ambient.weather.thunder", SoundCategory::Weather),
        ("ambient.cave.cave", SoundCategory::Ambient),
        // Liquid, Fire & Portal
        ("liquid.water", SoundCategory::Blocks),
        ("liquid.lava", SoundCategory::Blocks),
        ("liquid.lavapop", SoundCategory::Blocks),
        ("fire.fire", SoundCategory::Blocks),
        ("portal.portal", SoundCategory::Blocks),
        ("random.fizz", SoundCategory::Blocks),
        // Player actions
        ("random.eat", SoundCategory::Players),
        ("random.drink", SoundCategory::Players),
        ("random.burp", SoundCategory::Players),
        ("random.door_open", SoundCategory::Blocks),
        ("random.door_close", SoundCategory::Blocks),
        ("game.player.swim", SoundCategory::Players),
        ("game.player.swim.splash", SoundCategory::Blocks),
        ("game.player.hurt.fall.small", SoundCategory::Players),
        ("game.player.hurt.fall.big", SoundCategory::Players),
        ("game.player.hurt", SoundCategory::Players),
        ("game.player.die", SoundCategory::Players),
        // Mob ambient/living sounds
        ("mob.villager.idle", SoundCategory::Neutral),
        ("mob.zombie.say", SoundCategory::Hostile),
        ("mob.skeleton.say", SoundCategory::Hostile),
        ("mob.spider.say", SoundCategory::Hostile),
        ("mob.endermen.idle", SoundCategory::Hostile),
        ("mob.zombiepig.zpig", SoundCategory::Hostile),
        ("mob.ghast.moan", SoundCategory::Hostile),
        ("mob.blaze.breathe", SoundCategory::Hostile),
        ("mob.cow.say", SoundCategory::Neutral),
        ("mob.sheep.say", SoundCategory::Neutral),
        ("mob.pig.say", SoundCategory::Neutral),
        ("mob.chicken.say", SoundCategory::Neutral),
        ("mob.wolf.bark", SoundCategory::Neutral),
        ("mob.wolf.panting", SoundCategory::Neutral),
        ("mob.cat.meow", SoundCategory::Neutral),
        ("mob.horse.idle", SoundCategory::Neutral),
        ("mob.bat.idle", SoundCategory::Neutral),
        ("mob.silverfish.say", SoundCategory::Hostile),
        ("mob.guardian.idle", SoundCategory::Hostile),
    ];

    for (event_name, expected_category) in required_events {
        let def = engine
            .registry()
            .get(event_name)
            .unwrap_or_else(|| panic!("event '{event_name}' missing from real sounds.json"));
        assert!(!def.sounds.is_empty(), "event '{event_name}' has no sound entries");
        assert_eq!(
            def.category, expected_category,
            "event '{event_name}' category mismatch"
        );

        let voice_id = engine
            .play_sound_event(event_name, expected_category, Some([0.0, 64.0, 1.0]), 1.0, 1.0)
            .unwrap_or_else(|| {
                panic!("real .ogg playback failed for '{event_name}' with fallback disabled")
            });

        let mut out = vec![0.0f32; 4096 * 2];
        let mut max_l = 0.0f32;
        let mut max_r = 0.0f32;
        for _ in 0..8 {
            engine.mix_frame(&mut out);
            assert!(
                out.iter().all(|s| s.is_finite()),
                "real .ogg '{event_name}' produced non-finite mix"
            );
            let (l, r) = peak_stereo(&out);
            max_l = max_l.max(l);
            max_r = max_r.max(r);
            if max_l > 0.0001 && max_r > 0.0001 {
                break;
            }
        }
        assert!(
            max_l > 0.0001 && max_r > 0.0001,
            "real .ogg '{event_name}' produced silent mix: L={max_l}, R={max_r}"
        );
        engine.stop_voice(voice_id);

        // Inspect the real decoded clip that was inserted into the LRU cache.
        let mru_key = engine
            .clip_cache
            .mru_keys()
            .first()
            .copied()
            .expect("decoded clip cached");
        assert!(
            mru_key.starts_with("minecraft/sounds/") && mru_key.ends_with(".ogg"),
            "expected real asset key for '{event_name}', got '{mru_key}'"
        );
        let clip = engine.clip_cache.peek(mru_key).expect("cached clip");
        assert!(
            clip.samples.len() >= 1_000,
            "expected real multi-thousand-sample PCM clip for '{event_name}' ({mru_key}), got {} samples",
            clip.samples.len()
        );
        eprintln!(
            "VERIFIED {event_name:<22} -> {mru_key:<42} | {} samples ({} frames @ {} Hz, {:?})",
            clip.samples.len(),
            clip.frame_count(),
            clip.sample_rate,
            clip.channels,
        );
    }

    // Ensure zero procedural fallback clips ever entered the cache.
    for key in engine.clip_cache.mru_keys() {
        assert!(
            !key.starts_with("__fallback__/"),
            "unexpected fallback clip in cache: {key}"
        );
    }

    // Verify every downloaded gameplay .ogg object referenced by 1.8.json decodes cleanly
    // (skip multi-minute music/records tracks so unit tests remain fast if --include-music was used).
    let mut decoded_count = 0usize;
    let mut total_samples = 0u64;
    for key in engine.asset_index().objects.keys() {
        if !key.starts_with("minecraft/sounds/")
            || !key.ends_with(".ogg")
            || key.starts_with("minecraft/sounds/music/")
            || key.starts_with("minecraft/sounds/records/")
        {
            continue;
        }
        let path = engine
            .asset_index()
            .resolve_object_path(&assets_dir, key)
            .expect("object path");
        if !path.is_file() {
            continue;
        }
        let clip = load_ogg_file(&path)
            .unwrap_or_else(|err| panic!("failed to decode real 1.8.9 OGG '{key}' ({path:?}): {err}"));
        assert!(
            clip.frame_count() > 0 && clip.samples.iter().all(|s| s.is_finite()),
            "invalid PCM decoded from '{key}'"
        );
        decoded_count += 1;
        total_samples += clip.samples.len() as u64;
    }
    assert!(
        decoded_count >= 500,
        "expected at least 500 real 1.8.9 gameplay .ogg files on disk, decoded {decoded_count}"
    );
    eprintln!(
        "ALL-OGG SWEEP PASSED: {decoded_count} real 1.8.9 .ogg files decoded cleanly ({total_samples} total PCM samples)"
    );
}

#[test]
fn master_zero_stops_music_records_entity_loops_and_delayed_sounds() {
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine
        .registry_mut()
        .load_json(
            r#"{
                "music.menu": { "category": "music", "sounds": [{ "name": "music/menu/menu1", "stream": true }] },
                "records.cat": { "category": "record", "sounds": [{ "name": "records/cat", "stream": true }] },
                "minecart.base": { "category": "neutral", "sounds": ["minecart/base"] },
                "fireworks.blast": { "category": "ambient", "sounds": ["fireworks/blast1"] }
            }"#,
        )
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/music/menu/menu1.ogg",
        Arc::new(PcmClip::mono(vec![0.5; 1024], 48_000)),
    );
    engine.precache_clip(
        "minecraft/sounds/records/cat.ogg",
        Arc::new(PcmClip::mono(vec![0.5; 1024], 48_000)),
    );
    engine.precache_clip(
        "minecraft/sounds/minecart/base.ogg",
        Arc::new(PcmClip::mono(vec![0.5; 1024], 48_000)),
    );
    engine.precache_clip(
        "minecraft/sounds/fireworks/blast1.ogg",
        Arc::new(PcmClip::mono(vec![0.5; 1024], 48_000)),
    );

    let music_id = engine
        .play_sound_event("music.menu", SoundCategory::Music, None, 1.0, 1.0)
        .expect("music playing");
    let record_id = engine
        .play_record_at([0, 64, 0], "records.cat")
        .expect("record playing");
    engine.update_entity_loop_sound((42, 0), "minecart.base", SoundCategory::Neutral, None, 0.8, 1.0);
    engine.play_sound_event_delayed("fireworks.blast", SoundCategory::Ambient, None, 1.0, 1.0, 0.5);

    assert_eq!(engine.active_voice_count(), 3);
    assert_eq!(engine.pending_delayed_sound_count(), 1);
    assert!(engine.is_voice_playing(music_id));
    assert!(engine.is_voice_playing(record_id));
    assert!(engine.is_record_playing_at([0, 64, 0]));

    // Setting Master volume to <= 0.0 stops ALL voices + clears queued delayed sounds (`SoundHandler.java:192-198`).
    engine.set_master_volume(0.0);
    assert_eq!(engine.active_voice_count(), 0);
    assert_eq!(engine.pending_delayed_sound_count(), 0);
    assert!(!engine.is_voice_playing(music_id));
    assert!(!engine.is_voice_playing(record_id));
    assert!(!engine.is_record_playing_at([0, 64, 0]));

    // Also test via set_category_volume(SoundCategory::Master, 0.0).
    engine.set_master_volume(1.0);
    let m2 = engine
        .play_sound_event("music.menu", SoundCategory::Music, None, 1.0, 1.0)
        .expect("music restarted");
    assert!(engine.is_voice_playing(m2));
    engine.set_category_volume(SoundCategory::Master, -0.1);
    assert!(!engine.is_voice_playing(m2));
    assert_eq!(engine.active_voice_count(), 0);
}

#[test]
fn speed_of_sound_distance_delay_fires_via_tick_and_update() {
    let mut engine = LiveSoundEngine::with_fallback_tones_at(48_000);
    engine
        .registry_mut()
        .load_json(
            r#"{
                "fireworks.blast": { "category": "ambient", "sounds": ["fireworks/blast1"] },
                "fireworks.twinkle": { "category": "ambient", "sounds": ["fireworks/twinkle1"] }
            }"#,
        )
        .unwrap();
    engine.precache_clip(
        "minecraft/sounds/fireworks/blast1.ogg",
        Arc::new(PcmClip::mono(vec![0.6; 512], 48_000)),
    );
    engine.precache_clip(
        "minecraft/sounds/fireworks/twinkle1.ogg",
        Arc::new(PcmClip::mono(vec![0.4; 512], 48_000)),
    );

    engine.update_listener([0.0, 64.0, 0.0], 0.0, 0.0);

    // Distance <= 10 blocks (`dist_sq <= 100.0`) => zero delay (`WorldClient.java:321`).
    assert_eq!(
        LiveSoundEngine::compute_distance_delay_secs([0.0, 64.0, 0.0], [10.0, 64.0, 0.0]),
        0.0
    );
    let immediate = engine.play_sound_with_distance_delay(
        "fireworks.blast",
        SoundCategory::Ambient,
        [8.0, 64.0, 0.0],
        20.0,
        1.0,
        true,
    );
    assert!(immediate.is_some());
    assert_eq!(engine.active_voice_count(), 1);
    assert_eq!(engine.pending_delayed_sound_count(), 0);
    engine.stop_all();

    // Distance = 20 blocks => delay = 20 / 40 = 0.5s (10 ticks at 20 TPS).
    let delay = LiveSoundEngine::compute_distance_delay_secs([0.0, 64.0, 0.0], [20.0, 64.0, 0.0]);
    assert!((delay - 0.5).abs() < 1e-6);

    assert!(
        engine
            .play_sound_with_distance_delay(
                "fireworks.blast",
                SoundCategory::Ambient,
                [20.0, 64.0, 0.0],
                20.0,
                1.0,
                true,
            )
            .is_none()
    );
    assert_eq!(engine.active_voice_count(), 0);
    assert_eq!(engine.pending_delayed_sound_count(), 1);

    // 9 ticks (0.45s) -> still waiting; 10th tick (0.50s) -> fires!
    for _ in 0..9 {
        engine.tick();
    }
    assert_eq!(engine.active_voice_count(), 0);
    assert_eq!(engine.pending_delayed_sound_count(), 1);
    engine.tick();
    assert_eq!(engine.active_voice_count(), 1);
    assert_eq!(engine.pending_delayed_sound_count(), 0);
    engine.stop_all();

    // Continuous frame-time update(dt_secs) with explicit play_sound_event_delayed(..., 0.75).
    assert!(
        engine
            .play_sound_event_delayed(
                "fireworks.twinkle",
                SoundCategory::Ambient,
                Some([30.0, 64.0, 0.0]),
                20.0,
                1.0,
                0.75,
            )
            .is_none()
    );
    engine.update(0.5);
    assert_eq!(engine.active_voice_count(), 0);
    engine.update(0.25);
    assert_eq!(engine.active_voice_count(), 1);
    assert_eq!(engine.pending_delayed_sound_count(), 0);
}

#[test]
fn resource_pack_audio_overlay_reloads_zip_and_dir_packs_and_clears_cache() {
    use crate::mixer::ChannelLayout;
    const STEREO_OGG: &[u8] = include_bytes!("../../tests/fixtures/stereo.ogg");

    let base = TempDir::new("rp_audio_base");
    let stone_hash = "c52e7e5f29c82008b153c563a2a197c9f3f89894";
    let sounds_hash = "11223344556677889900aabbccddeeff00112233";

    // Vanilla has dig.stone with one valid file (stone1) and one missing sibling (stone_missing).
    let sounds_json = r#"{
        "dig.stone": {
            "category": "block",
            "sounds": ["dig/stone1", "dig/stone_missing"]
        }
    }"#;
    let index_json = format!(
        r#"{{
            "objects": {{
                "minecraft/sounds/dig/stone1.ogg": {{ "hash": "{stone_hash}", "size": {} }},
                "minecraft/sounds.json": {{ "hash": "{sounds_hash}", "size": {} }}
            }}
        }}"#,
        MONO_OGG.len(),
        sounds_json.len(),
    );
    base.write_object(stone_hash, MONO_OGG);
    base.write_object(sounds_hash, sounds_json.as_bytes());
    base.write_index("1.8", &index_json);

    let mut engine = LiveSoundEngine::from_assets_dir(&base.root, "1.8", 48_000)
        .expect("load vanilla base");
    // Missing sibling `dig/stone_missing` was pruned automatically at load time!
    assert_eq!(engine.registry().total_weight("dig.stone"), 1);

    // Play vanilla stone1 -> decodes MONO_OGG (44.1 kHz Mono) and caches it.
    assert!(
        engine
            .play_sound_event("dig.stone", SoundCategory::Blocks, None, 1.0, 1.0)
            .is_some()
    );
    let cached_vanilla = engine
        .clip_cache
        .peek("minecraft/sounds/dig/stone1.ogg")
        .expect("vanilla clip cached");
    assert_eq!(cached_vanilla.channels, ChannelLayout::Mono);
    assert_eq!(cached_vanilla.sample_rate, 44_100);

    // 1. Directory resource pack overrides `dig/stone1.ogg` with STEREO_OGG (48 kHz Stereo)
    //    AND defines a custom sound event in `assets/minecraft/sounds.json`.
    let dir_pack = TempDir::new("rp_audio_dir");
    let dir_sounds = dir_pack.root.join("assets").join("minecraft").join("sounds");
    std::fs::create_dir_all(dir_sounds.join("dig")).unwrap();
    std::fs::write(dir_sounds.join("dig").join("stone1.ogg"), STEREO_OGG).unwrap();
    std::fs::write(
        dir_pack.root.join("assets").join("minecraft").join("sounds.json"),
        r#"{
            "custom.pack_ping": {
                "category": "master",
                "sounds": ["dig/stone1"]
            }
        }"#,
    )
    .unwrap();

    let overrides = engine.reload_resource_pack_sounds(std::slice::from_ref(&dir_pack.root));
    assert_eq!(overrides, 1);
    assert!(engine.has_pack_override("minecraft/sounds/dig/stone1.ogg"));
    // Active voice stopped and stale cached vanilla clip evicted!
    assert_eq!(engine.active_voice_count(), 0);
    assert!(!engine.clip_cache.contains("minecraft/sounds/dig/stone1.ogg"));

    // Replaying dig.stone now decodes the pack's STEREO_OGG (48 kHz Stereo)!
    assert!(
        engine
            .play_sound_event("dig.stone", SoundCategory::Blocks, None, 1.0, 1.0)
            .is_some()
    );
    let cached_pack = engine
        .clip_cache
        .peek("minecraft/sounds/dig/stone1.ogg")
        .expect("pack clip cached");
    assert_eq!(cached_pack.channels, ChannelLayout::Stereo);
    assert_eq!(cached_pack.sample_rate, 48_000);
    // Custom pack event also plays!
    assert!(
        engine
            .play_sound_event("custom.pack_ping", SoundCategory::Master, None, 1.0, 1.0)
            .is_some()
    );

    // 2. ZIP resource pack (e.g. Bombies 180k) stacked on top supplies `dig/stone_missing.ogg`
    //    and replaces `custom.pack_ping`.
    let zip_dir = TempDir::new("rp_audio_zip");
    let zip_path = zip_dir.root.join("bombies_180k.zip");
    let zip_sounds_json = br#"{
        "custom.pack_ping": {
            "category": "block",
            "replace": true,
            "sounds": ["dig/stone_missing"]
        }
    }"#;
    let zip_bytes = crate::pack_zip::tests::build_test_zip(&[
        ("assets/minecraft/sounds.json", 0, zip_sounds_json, zip_sounds_json.len()),
        (
            "assets/minecraft/sounds/dig/stone_missing.ogg",
            0,
            MONO_OGG,
            MONO_OGG.len(),
        ),
    ]);
    std::fs::write(&zip_path, &zip_bytes).unwrap();

    // zip_path is highest priority, dir_pack is second priority.
    let stacked = engine.reload_resource_pack_sounds(&[zip_path, dir_pack.root.clone()]);
    assert_eq!(stacked, 2);
    // Previously missing vanilla variant `dig/stone_missing` is now resolvable via the ZIP pack!
    assert_eq!(engine.registry().total_weight("dig.stone"), 2);
    assert!(
        engine
            .play_sound_event("custom.pack_ping", SoundCategory::Master, None, 1.0, 1.0)
            .is_some()
    );
    let cached_zip = engine
        .clip_cache
        .peek("minecraft/sounds/dig/stone_missing.ogg")
        .expect("zip ogg decoded and cached");
    assert_eq!(cached_zip.channels, ChannelLayout::Mono);

    // 3. Reloading with empty pack list restores vanilla base & evicts overridden cache entries!
    assert_eq!(engine.reload_resource_pack_sounds(&[]), 0);
    assert_eq!(engine.pack_override_count(), 0);
    assert_eq!(engine.registry().total_weight("dig.stone"), 1);
    assert!(engine.registry().get("custom.pack_ping").is_none());
    assert!(!engine.clip_cache.contains("minecraft/sounds/dig/stone1.ogg"));

    assert!(
        engine
            .play_sound_event("dig.stone", SoundCategory::Blocks, None, 1.0, 1.0)
            .is_some()
    );
    let restored = engine
        .clip_cache
        .peek("minecraft/sounds/dig/stone1.ogg")
        .expect("vanilla clip re-decoded");
    assert_eq!(restored.channels, ChannelLayout::Mono);
}

#[cfg(feature = "live-output")]
#[test]
fn live_output_thread_starts_and_stops_cleanly_or_reports_output_error() {
    let mut engine = LiveSoundEngine::with_fallback_tones();
    match engine.start_live_output() {
        Ok(info) => {
            assert!(info.sample_rate > 0);
            assert!(info.channels > 0);
            assert!(engine.is_live_output_active());
            assert_eq!(engine.live_output_info(), Some(info));
            // Idempotent second start returns same info.
            assert_eq!(engine.start_live_output().unwrap(), info);
            engine.stop_live_output();
            assert!(!engine.is_live_output_active());
        }
        Err(AudioError::Output(msg)) => {
            assert!(!msg.is_empty());
            assert!(!engine.is_live_output_active());
        }
        Err(other) => panic!("unexpected error variant: {other}"),
    }
}
