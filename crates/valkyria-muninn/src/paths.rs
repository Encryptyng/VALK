//! Resolve one game directory without changing the launcher's working directory.
//! Login and launcher state stay with the launching application.
use valkyria_core::game_paths::GamePaths;
use std::io;
use std::path::{Path, PathBuf};

use valkyria_core::game_paths::minecraft_dir;

fn is_vanilla_jar(path: &Path) -> bool {
    use sha1::{Digest, Sha1};
    if !path.metadata().is_ok_and(|m| m.is_file() && m.len() == 8_461_484) {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut hash = Sha1::new();
    io::copy(&mut file, &mut hash).is_ok()
        && format!("{:x}", hash.finalize()) == valkyria_assets::VANILLA_189_CLIENT_SHA1
}

fn has_index(root: &Path) -> bool {
    root.join("indexes/1.8.json").is_file()
}

pub(crate) fn newer_options(path: &Path) -> bool {
    // 1.8.9 has no DataVersion line. Its serializer must not downgrade
    // another installation's versioned options file.
    std::fs::read(path).is_ok_and(|bytes| {
        bytes.split(|&b| b == b'\n').any(|line| {
            line.strip_prefix(&[0xef, 0xbb, 0xbf])
                .unwrap_or(line)
                .starts_with(b"version:")
        })
    })
}

fn resolve(args: &[String], cwd: &Path, default: Option<PathBuf>, exe: Option<&Path>) -> io::Result<GamePaths> {
    let arg = |flag: &str| -> io::Result<Option<PathBuf>> {
        let Some(i) = args.iter().position(|v| v == flag) else {
            return Ok(None);
        };
        args.get(i + 1)
            .filter(|v| !v.is_empty() && !v.starts_with("--"))
            .map(|v| Some(cwd.join(v)))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, format!("Expected a path after {flag}")))
    };
    let portable = args.iter().any(|v| v == "--portable");
    let explicit = arg("--gameDir")?;
    let mut paths = match explicit {
        Some(dir) => GamePaths::new(dir),
        None if portable => GamePaths::workspace(cwd.to_owned()),
        None => GamePaths::new(default.clone().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "No Minecraft data directory. Specify --gameDir or --portable.",
            )
        })?),
    };

    let mut assets = Vec::new();
    if let Some(jar) = arg("--client-jar")? {
        paths.jar = jar;
    } else {
        let mut candidates = vec![paths.jar.clone()];
        if let Some(mc) = &default {
            candidates.push(mc.join("versions/1.8.9/1.8.9.jar"));
        }
        for dir in std::iter::once(cwd).chain(exe) {
            candidates.extend([dir.join("client.zip"), dir.join("1.8.9.jar")]);
        }
        candidates.dedup();
        if let Some(jar) = candidates.into_iter().find(|p| is_vanilla_jar(p)) {
            paths.jar = jar;
        } else if let Some(found) = valkyria_launcher::discover_189_installs(&[])
            .into_iter()
            .find(|install| install.sha1_verified)
        {
            paths.jar = found.client_jar;
            assets.extend(found.assets_dir);
        } else if paths.jar.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The detected archive does not match Minecraft 1.8.9. Choose a custom archive with --client-jar.",
            ));
        }
    }
    if let Some(dir) = arg("--assetsDir")? {
        paths.assets = dir;
    } else if !has_index(&paths.assets) {
        // Standard versions/1.8.9 and launcher library layouts can be several
        // levels below the installation's shared assets directory.
        for parent in paths.jar.ancestors().skip(1).take(7) {
            assets.push(parent.join("assets"));
            if parent == cwd || Some(parent) == exe {
                assets.push(parent.join(".local/assets"));
            }
            if parent.file_name().is_none() {
                break;
            }
        }
        assets.extend(default.map(|mc| mc.join("assets")));
        assets.push(cwd.join(".local/assets"));
        if let Some(dir) = assets.into_iter().find(|p| has_index(p)) {
            paths.assets = dir;
        }
    }
    if let Some(dir) = arg("--resourcePackDir")? {
        paths.packs = dir;
    }
    if newer_options(&paths.options) {
        paths.options = paths.valk.join("options-1.8.9.txt");
    }
    Ok(paths)
}

pub(crate) fn from_args(args: &[String]) -> io::Result<GamePaths> {
    let exe = std::env::current_exe().ok();
    resolve(
        args,
        &std::env::current_dir()?,
        minecraft_dir(),
        exe.as_deref().and_then(Path::parent),
    )
}

pub(crate) fn prepare(paths: &GamePaths) -> io::Result<()> {
    for dir in [
        &paths.root,
        &paths.valk,
        &paths.saves,
        &paths.screenshots,
        &paths.skyboxes,
        &paths.shaders,
    ] {
        std::fs::create_dir_all(dir).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", dir.display())))?;
    }
    if paths.packs == paths.root.join("resourcepacks") {
        std::fs::create_dir_all(&paths.packs)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn data_root_is_independent_of_archive_and_working_directory() {
        let cwd = std::env::temp_dir().join("Valk Path Test");
        let mc = cwd.join("roaming").join(".minecraft");
        let mut flags = vec!["--client-jar".into(), "client.zip".into()];
        let loc = resolve(&flags, &cwd, Some(mc.clone()), None).unwrap();
        assert_eq!(loc.saves, mc.join("saves"));
        assert_eq!(loc.screenshots, mc.join("screenshots"));
        assert_eq!(loc.jar, cwd.join("client.zip"));
        assert_eq!(loc.servers, mc.join("servers.dat"));
        assert_eq!(loc.valk, mc.join("valk"));
        flags.push("--portable".into());
        let portable = resolve(&flags, &cwd, None, None).unwrap();
        assert_eq!(portable.valk, cwd.join(".local"));
        assert_eq!(portable.saves, cwd.join("saves"));
        flags.extend([
            "--gameDir".into(),
            "custom instance".into(),
            "--assetsDir".into(),
            "library".into(),
        ]);
        let custom = resolve(&flags, &cwd, None, None).unwrap();
        assert_eq!(custom.packs, cwd.join("custom instance/resourcepacks"));
        assert_eq!(custom.assets, cwd.join("library"));
        assert!(resolve(&["--gameDir".to_owned()], &cwd, Some(mc), None).is_err());
    }

    #[test]
    fn versioned_options_are_preserved() {
        let root = std::env::temp_dir().join(format!("valk-versions-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let original = root.join("options.txt");
        fs::write(&original, b"version:4000\nlang:en_us\n").unwrap();
        let flags = ["--client-jar".into(), "custom.jar".into()];
        let paths = resolve(&flags, &root, Some(root.clone()), None).unwrap();
        assert_eq!(paths.options, root.join("valk/options-1.8.9.txt"));
        assert_eq!(fs::read(&original).unwrap(), b"version:4000\nlang:en_us\n");
        fs::remove_file(original).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    #[ignore = "Run alone with VALK_TEST_INSTALL pointing to a verified 1.8.9 installation"]
    fn storage_round_trip() {
        use crate::app_controller::ValkyriaAppController;
        use crate::singleplayer_sim as saves;
        use valkyria_render::{CameraState, FrameInput, LiveController};
        let mc = PathBuf::from(std::env::var_os("VALK_TEST_INSTALL").unwrap());
        let sandbox = std::env::temp_dir().join(format!("valk-storage-{}", std::process::id()));
        fs::create_dir(&sandbox).unwrap();
        let data = sandbox.join("Test Instance");
        let flags = ["--gameDir".into(), "Test Instance".into()];
        let resolved = resolve(&flags, &sandbox, Some(mc.clone()), None).unwrap();
        assert_eq!(resolved.jar, mc.join("versions/1.8.9/1.8.9.jar"));
        assert_eq!(resolved.assets, mc.join("assets"));
        prepare(&resolved).unwrap();
        valkyria_core::game_paths::install(resolved);
        let paths = crate::paths();
        let audio =
            valkyria_audio::live_engine::LiveSoundEngine::from_assets_dir(&paths.assets, "1.8", 44100).unwrap();
        let index = audio.asset_index();
        assert_eq!(index.objects.len(), 734);
        for key in index.objects.keys() {
            assert!(
                index.resolve_object_path(&paths.assets, key).unwrap().is_file(),
                "{key}"
            );
        }
        let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
            &paths.jar,
            &[],
            Some(&paths.assets),
            "ru_RU",
            0,
        )
        .unwrap();
        assert_ne!(snapshot.i18n.translate("menu.singleplayer"), "Singleplayer");
        let world_dir = paths.saves.join("Storage fixture");
        saves::ensure_world_on_disk_ex(
            &world_dir,
            "Storage fixture",
            123,
            0,
            true,
            "flat",
            saves::DEFAULT_FLAT_PRESET,
            false,
            false,
        );
        assert!(world_dir.join("level.dat").is_file());
        assert_eq!(saves::discover_saved_worlds()[0].seed, 123);
        let mut opts = saves::load_or_init_options();
        opts.gui_scale = 2;
        saves::save_options(&opts);
        assert!(data.join("options.txt").is_file());
        assert_eq!(saves::load_or_init_options().gui_scale, 2);
        let mut app = ValkyriaAppController::new(
            None,
            paths.jar.clone(),
            "Test".into(),
            None,
            snapshot.block_atlas.clone(),
            snapshot.item_atlas.clone(),
            snapshot.block_icon_atlas.clone(),
            None,
            String::new(),
        );
        assert_eq!(app.discovered_worlds.len(), 1);
        assert!(app.available_languages.len() >= 75);
        let camera = CameraState {
            pos: [0., 64., 0.],
            yaw_rad: 0.,
            pitch_rad: 0.,
        };
        let input = FrameInput {
            display_width: 1280,
            display_height: 720,
            f2_pressed: true,
            ..Default::default()
        };
        let mut world = valkyria_world::ClientWorld::new();
        let frame = app.update(&mut world, &camera, &input, 0.2, 5.);
        assert!(frame.take_screenshot);
        let shot = frame.screenshot_path.unwrap();
        assert_eq!(shot.parent(), Some(data.join("screenshots").as_path()));
        fs::write(
            &shot,
            valkyria_render::client_extras::encode_rgba_png(1, 1, &[255; 4]).unwrap(),
        )
        .unwrap();
        assert_ne!(
            app.update(&mut world, &camera, &input, 0.2, 5.).screenshot_path,
            Some(shot)
        );
        eprintln!(
            "Loaded {} languages, {} indexed resources, {} compatible worlds in source",
            app.available_languages.len(),
            index.objects.len(),
            saves::discover_worlds_in(&mc.join("saves")).len()
        );
        drop(app);
        saves::delete_world_folder(&world_dir);
        assert!(!world_dir.exists());
        fs::remove_dir_all(&sandbox).unwrap();
    }
}
