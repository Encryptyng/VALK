//! Valkyria Muninn — Native Rust + wgpu (Vulkan/DX12) Minecraft 1.8.9 client.

mod app_controller;
mod app_menus;
mod item_icons;
mod night_menu;
mod paths;
pub(crate) use valkyria_core::game_paths::paths;
mod session;
mod singleplayer_sim;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use app_controller::SessionInputState;


use crate::app_controller::{
    ValkyriaAppController, load_saved_online_session, sync_font_metrics_from_snapshot,
};
use crate::item_icons::{build_vanilla_block_icon_atlas, set_active_biome_colormaps};
use crate::session::GameSession;
use crate::singleplayer_sim::load_or_init_options;
use valkyria_assets::VanillaAssets;
use valkyria_assets::extra_textures::load_biome_colormaps_from_pack_stack;
use valkyria_launcher::game_profile::parse_server_address;
use valkyria_mesher::BakedBlockCache;
use valkyria_physics::PlayerInput;
use valkyria_protocol::ping_server;
use valkyria_render::{LiveController, RenderResources};
use valkyria_render::mesher::{mesh_chunk, mesh_world};
use valkyria_world::ClientWorld;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn parse_host_port(raw: &str) -> (String, u16) {
    let trimmed = raw.trim();
    if let Ok((h, p)) = parse_server_address(trimmed) {
        return (h, p);
    }
    if trimmed.is_empty() {
        return ("127.0.0.1".to_owned(), 25565);
    }
    (trimmed.to_owned(), 25565)
}

/// Parsed vanilla 1.8.9 `net.minecraft.client.main.Main` launcher CLI flags alongside
/// Valk CLI options (`--username`/`--user`, `--server`+`--port`/`--connect`,
/// and account flags). File paths are resolved together in `paths`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct VanillaCliArgs {
    explicit_user: Option<String>,
    server_target: Option<(String, u16)>,
    online_requested: bool,
    offline_forced: bool,
    account_uuid: Option<String>,
}

fn parse_vanilla_cli_args(args: &[String]) -> VanillaCliArgs {
    let arg_val = |flag: &str| -> Option<&str> {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .map(String::as_str)
    };
    let explicit_user = arg_val("--username")
        .or_else(|| arg_val("--user"))
        .map(str::to_owned);
    let server_target = if let Some(target) = arg_val("--connect") {
        Some(parse_host_port(target))
    } else if let Some(host) = arg_val("--server") {
        let port = arg_val("--port")
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(25565);
        Some((host.to_owned(), port))
    } else {
        None
    };
    let online_requested = args.iter().any(|a| a == "--online");
    let offline_forced = args.iter().any(|a| a == "--offline");
    let account_uuid = arg_val("--account").map(str::to_owned);
    VanillaCliArgs {
        explicit_user,
        server_target,
        online_requested,
        offline_forced,
        account_uuid,
    }
}

fn main() {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--version") {
        println!("VALK Muninn {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // Exit before resolving game paths, initializing sign-in, or creating log files.
    if std::env::args_os().nth(1).is_some_and(|arg| arg == valkyria_core::gpu::LIST_ARG) {
        let adapters = valkyria_render::hardware::vulkan_adapters();
        println!("{}", serde_json::to_string(&adapters).expect("GPU list"));
        return;
    }

    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current();
        let tname = thread.name().unwrap_or("unnamed");
        let msg = format!(
            "=== Valkyria Muninn Crash Report ===\nThread: {tname}\nPanic: {info}\n\nBacktrace:\n{bt}\n"
        );
        eprintln!("{msg}");
        let _ = std::fs::create_dir_all(&paths().valk);
        let _ = std::fs::write(paths().valk.join("last_crash.log"), msg.as_bytes());
    }));
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args: Vec<String> = std::env::args().collect();

    // 1. Server Status Ping (`--ping host:port`)
    if let Some(pos) = args.iter().position(|a| a == "--ping") {
        let target = args
            .get(pos + 1)
            .map(String::as_str)
            .unwrap_or("127.0.0.1:25565");
        let (host, port) = parse_host_port(target);
        println!("Pinging {}:{} (Minecraft 1.8.9, protocol 47)...", host, port);
        match ping_server(&host, port, Duration::from_secs(5)) {
            Ok(resp) => {
                println!("Latency: {} ms", resp.latency_ms);
                println!("Status JSON:\n{}", resp.json);
            }
            Err(e) => {
                eprintln!("Ping failed: {}", e);
                std::process::exit(1);
            }
        }
        return;
    }

    let resolved = paths::from_args(&args).unwrap_or_else(|e| {
        eprintln!("Cannot resolve game paths: {e}");
        std::process::exit(1);
    });
    if args.iter().any(|a| a == "--check-studio") {
        valkyria_core::game_paths::install(resolved);
        if let Err(why) = night_menu::check_studio() {
            eprintln!("Studio check failed: {why}");
            std::process::exit(1);
        }
        return;
    }
    let jar_path = resolved.jar.clone();
    if !jar_path.is_file() {
        eprintln!(
            "Could not find Minecraft 1.8.9 client jar at '{}'. Pass --client-jar <path>.",
            jar_path.display()
        );
        std::process::exit(1);
    }

    valkyria_core::game_paths::install(resolved);
    let cli = parse_vanilla_cli_args(&args);
    let online_requested = cli.online_requested;
    if online_requested && cli.offline_forced {
        eprintln!("Conflicting sign-in flags.");
        std::process::exit(1);
    }
    let saved_online_session = if cli.offline_forced {
        None
    } else if online_requested || cli.explicit_user.is_none() {
        load_saved_online_session(cli.account_uuid.as_deref())
    } else {
        None
    };
    let retail_menu = args.iter().any(|a| a == "--menu") && !cfg!(debug_assertions) && !args.iter().any(|a| a == "--capture-shots");
    if online_requested || retail_menu {
        match &saved_online_session {
            Some(sess) => {
                log::info!(
                    "--online enabled: loaded cached online account '{}' (UUID {}) from .local/auth_cache.json",
                    sess.username,
                    sess.uuid
                );
            }
            None => {
                log::warn!(
                    "Microsoft sign-in required. Open VALK Launcher and sign in again."
                );
                std::process::exit(1);
            }
        }
    }
    let explicit_user = cli.explicit_user.filter(|_| !online_requested && !retail_menu);
    let username = explicit_user
        .or_else(|| saved_online_session.as_ref().map(|s| s.username.clone()))
        .unwrap_or_else(|| "ValkyriaDev".to_owned());
    let username = username.as_str();

    // 2a. Interactive live 1.8.9 window (`--menu`, `--connect host:port`, or `--capture-shots <dir>`)
    // Fast-path: avoids duplicate SHA-1 jar inspect + redundant throwaway atlas decoding, and runs
    // the unified 12-domain resource snapshot + 880 JSON block model pre-bake in parallel!
    let open_menu = args.iter().any(|a| a == "--menu");
    let capture_dir = args
        .iter()
        .position(|a| a == "--capture-shots")
        .map(|pos| {
            args.get(pos + 1).map(PathBuf::from).unwrap_or_else(|| paths().screenshots.join("verify"))
        });
    let connect_arg = cli.server_target.clone().or_else(|| {
        capture_dir
            .as_ref()
            .map(|_| ("127.0.0.1".to_owned(), 25565))
    });
    let is_connect_test = args.iter().any(|a| a == "--connect-test");
    if !is_connect_test && (open_menu || connect_arg.is_some()) {
        paths::prepare(paths()).unwrap_or_else(|e| {
            eprintln!("Cannot prepare game directories: {e}");
            std::process::exit(1);
        });
        log::info!("Game directory {:?}, archive {:?}, assets {:?}", paths().root, jar_path, paths().assets);
        let t_snap = Instant::now();
        let startup_opts = load_or_init_options();
        let pack_dir = &paths().packs;
        // Vanilla options.txt stores lowest->highest priority; snapshot expects highest->lowest.
        let active_pack_paths: Vec<PathBuf> = startup_opts
            .resource_packs
            .iter()
            .rev()
            .filter_map(|name| {
                valkyria_settings::options::resolve_resource_pack_path(pack_dir, name)
            })
            .collect();
        let assets_dir = paths().assets.as_path();
        let assets_opt = if assets_dir.exists() {
            Some(assets_dir)
        } else {
            None
        };
        let (snapshot, startup_baked_models) = std::thread::scope(|s| {
            let baked_handle = s.spawn(|| {
                if let Ok(base_src) =
                    valkyria_assets::resource_packs::ResourcePackSource::open(&jar_path)
                {
                    let mut stack =
                        valkyria_assets::resource_packs::ResourcePackStack::new(base_src);
                    for p in &active_pack_paths {
                        if let Ok(ov) =
                            valkyria_assets::resource_packs::ResourcePackSource::open(p)
                        {
                            stack.push_lowest_overlay(ov);
                        }
                    }
                    let mut pack_baked = BakedBlockCache::new();
                    let count = pack_baked.preload_common_from_stack(&stack);
                    log::info!(
                        "Preloaded {} baked JSON block models in parallel from startup resource stack",
                        count
                    );
                    pack_baked
                } else {
                    let mut assets = VanillaAssets::open(&jar_path).expect("open 1.8.9 jar");
                    let mut fallback_baked = BakedBlockCache::new();
                    let mut resolver = assets.model_resolver();
                    let _ = fallback_baked.preload_common(&mut resolver);
                    fallback_baked
                }
            });
            let snap = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
                &jar_path,
                &active_pack_paths,
                assets_opt,
                &startup_opts.lang,
                startup_opts.mipmap_levels.max(0) as u32,
            )
            .expect("build unified 1.8.9 resource reload snapshot");
            let baked = baked_handle.join().expect("parallel baked model preload");
            (snap, baked)
        });
        sync_font_metrics_from_snapshot(&snapshot);
        set_active_biome_colormaps(Some(snapshot.biome_colormaps.clone()));
        valkyria_ui::quad::set_force_unicode_font(
            startup_opts.force_unicode_font || snapshot.i18n.check_unicode(),
        );
        log::info!(
            "Unified 12-domain startup snapshot ({} active packs): blocks {}x{} ({} tiles, mip {}), items {}x{} ({} tiles), {} 3D block icons, {} flipbooks in {:.2} ms",
            snapshot.active_pack_names.len(),
            snapshot.block_atlas.width,
            snapshot.block_atlas.height,
            snapshot.block_atlas.tiles.len(),
            snapshot.block_effective_mipmaps,
            snapshot.item_atlas.width,
            snapshot.item_atlas.height,
            snapshot.item_atlas.tiles.len(),
            snapshot.block_icon_atlas.uvs.len(),
            snapshot.flipbooks.len(),
            t_snap.elapsed().as_secs_f64() * 1000.0
        );
        let splash_text = if snapshot.splashes.is_empty() {
            "100% pure Rust!".to_owned()
        } else {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as usize)
                .unwrap_or(0);
            snapshot.splashes[seed % snapshot.splashes.len()].clone()
        };
        let mut controller = ValkyriaAppController::new(
            if open_menu { None } else { connect_arg },
            jar_path.clone(),
            username.to_owned(),
            saved_online_session,
            Arc::clone(&snapshot.block_atlas),
            Arc::clone(&snapshot.item_atlas),
            Arc::clone(&snapshot.block_icon_atlas),
            capture_dir,
            splash_text,
        );
        controller.on_resources_reloaded(&snapshot);
        let world = ClientWorld::new();
        let resources =
            RenderResources::from_reload_snapshot(&snapshot, Some(startup_baked_models));
        valkyria_render::run_viewer_live(world, resources, Box::new(controller));
        return;
    }

    let t_start = Instant::now();
    let summary = VanillaAssets::inspect(&jar_path).expect("inspect 1.8.9 jar");
    log::info!(
        "1.8.9 jar SHA-1: {} (official vanilla match: {}) | {} block textures, {} blockstates, {} block models",
        summary.sha1,
        summary.matches_vanilla_189,
        summary.block_textures,
        summary.blockstates,
        summary.block_models
    );

    let mut assets = VanillaAssets::open(&jar_path).expect("open 1.8.9 jar");
    let block_atlas = assets
        .build_block_atlas()
        .expect("build 1.8.9 block texture atlas");
    let item_atlas = assets
        .build_item_atlas()
        .expect("build 1.8.9 item texture atlas");
    let mob_textures = assets
        .load_mob_textures()
        .expect("load all 14 vanilla 1.8.9 mob skins");

    // Pre-bake 880 real 1.8.9 JSON blockstate models (stairs, fences, doors, torches, beds, etc.)
    let mut baked_models = BakedBlockCache::new();
    let baked_count = {
        let mut resolver = assets.model_resolver();
        baked_models.preload_common(&mut resolver)
    };
    log::info!(
        "Loaded 1.8.9 assets (block atlas {}x{}, item atlas {}x{}, 14 mob skins, 4 GUI screens, {} baked JSON models) in {:.2} ms",
        block_atlas.width,
        block_atlas.height,
        item_atlas.width,
        item_atlas.height,
        baked_count,
        t_start.elapsed().as_secs_f64() * 1000.0
    );

    // 2. Headless live 1.8.9 server connect + physics + real mobs + mesh test
    if let Some(pos) = args.iter().position(|a| a == "--connect-test") {
        let target = args
            .get(pos + 1)
            .map(String::as_str)
            .unwrap_or("127.0.0.1:25565");
        let (host, port) = parse_host_port(target);
        let ba = Arc::new(block_atlas);
        let ia = Arc::new(item_atlas);
        if let Ok(base_src) =
            valkyria_assets::resource_packs::ResourcePackSource::open(&jar_path)
        {
            let stack = valkyria_assets::resource_packs::ResourcePackStack::new(base_src);
            set_active_biome_colormaps(Some(load_biome_colormaps_from_pack_stack(&stack)));
        }
        let bia = Arc::new(build_vanilla_block_icon_atlas(
            &mut assets,
            &ba,
            Some(&mob_textures),
        ));
        let mut session = GameSession::connect(
            &host,
            port,
            username,
            Arc::clone(&ba),
            Arc::clone(&ia),
            Arc::clone(&bia),
        )
        .expect("connect to server");
        let mut world = ClientWorld::new();
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            session.pump_packets(&mut world);
            if session.spawned && world.chunks.len() >= 100 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let walk = PlayerInput {
            forward: true,
            ..PlayerInput::default()
        };
        for _ in 0..20 {
            session.tick_20tps(
                &mut world,
                walk,
                session.physics.yaw,
                session.physics.pitch,
                None,
                false,
                false,
            );
        }
        let dirty = world.take_dirty_chunks();
        let t_mesh = Instant::now();
        let mut total_opaque_tris = 0usize;
        let mut total_trans_tris = 0usize;
        for cpos in &dirty {
            let m = valkyria_render::mesher::mesh_chunk_with_baked(
                &world,
                *cpos,
                &ba,
                Some(&baked_models),
            );
            total_opaque_tris += m.opaque_indices.len() / 3;
            total_trans_tris += m.trans_indices.len() / 3;
        }
        let batches = session.build_lit_entity_batches(
            &world,
            1.0,
            false,
            0.0,
            0.0,
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        );
        let ent_tris: usize = batches.iter().map(|b| b.indices.len() / 3).sum();
        println!(
            "LIVE_CONNECT_OK: server={}:{} spawned={} pos=({:.1},{:.1},{:.1}) on_ground={} chunks={} ents={} mob_batches={} ent_tris={} opaque_tris={} trans_tris={} mesh_ms={:.2}",
            host,
            port,
            session.spawned,
            session.physics.pos_x,
            session.physics.pos_y,
            session.physics.pos_z,
            session.physics.on_ground,
            world.chunks.len(),
            session.entities.len(),
            batches.len(),
            ent_tris,
            total_opaque_tris,
            total_trans_tris,
            t_mesh.elapsed().as_secs_f64() * 1000.0
        );
        if !session.spawned || world.chunks.is_empty() {
            std::process::exit(2);
        }
        return;
    }

    // 4. Open a real vanilla 1.8.9 singleplayer Anvil save (`--world <dir>`)
    if let Some(pos) = args.iter().position(|a| a == "--world") {
        let dir = PathBuf::from(
            args.get(pos + 1)
                .map(String::as_str)
                .unwrap_or(".local/test_server/valkyria_world"),
        );
        let (lvl, world) =
            valkyria_region::load_world_around_spawn(&dir, 8).expect("load vanilla 1.8.9 world");
        log::info!(
            "Loaded Anvil 1.8.9 world '{}' (seed {}, spawn {},{},{}) -> {} chunks",
            lvl.level_name,
            lvl.seed,
            lvl.spawn_x,
            lvl.spawn_y,
            lvl.spawn_z,
            world.chunks.len()
        );
        valkyria_render::run_viewer(&world, block_atlas);
        return;
    }

    // 5. Offline showcase island or `--verify`
    let radius = args
        .iter()
        .position(|a| a == "--radius")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(8);
    let world = ClientWorld::generate_showcase(radius);

    if args.iter().any(|a| a == "--verify") {
        let t_mesh = Instant::now();
        let mesh = mesh_world(&world, &block_atlas);
        println!(
            "VERIFY OK: jar_match={} atlas={}x{} ({} tiles) chunks={} verts={} tris={} mesh_ms={:.2}",
            summary.matches_vanilla_189,
            block_atlas.width,
            block_atlas.height,
            block_atlas.tiles.len(),
            world.chunks.len(),
            mesh.vertices.len(),
            mesh.indices.len() / 3,
            t_mesh.elapsed().as_secs_f64() * 1000.0
        );
        return;
    }

    let _ = mesh_chunk;
    valkyria_render::run_viewer(&world, block_atlas);
}

