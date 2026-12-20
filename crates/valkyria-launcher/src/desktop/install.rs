//! Resolve one verified 1.8.9 archive and a complete content-addressed asset cache.
//! The client reads entries directly from the JAR. Never unpack Java classes into the game directory.
use super::*;
use valkyria_core::{game_paths::GamePaths, storage::atomic_write};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

const VERSION: &str = "d546f1707a3f2b7d034eece5ea2e311eda875787";
const INDEX: &str = "f6ad102bcaa53b1a58358f16e376d548d44933ec";
const JAR: &str = valkyria_assets::VANILLA_189_CLIENT_SHA1;
const JAR_BYTES: u64 = 8_461_484;

#[derive(Clone, Debug)]
pub(super) struct Progress {
    pub stage: &'static str,
    pub done: usize,
    pub total: usize,
}
impl Default for Progress {
    fn default() -> Self {
        Self {
            stage: "Finding Minecraft 1.8.9",
            done: 0,
            total: 0,
        }
    }
}

pub(super) struct Job {
    pub progress: Progress,
    updates: mpsc::Receiver<Progress>,
    result: mpsc::Receiver<Outcome<GamePaths>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl Job {
    pub fn start(root: PathBuf, game: PathBuf, custom: String) -> Self {
        let (tx, updates) = mpsc::channel();
        let (complete, result) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        thread::spawn(move || {
            let custom = (!custom.is_empty()).then(|| root.join(custom));
            let out = prepare(
                &root,
                GamePaths::new(game),
                custom.as_deref(),
                &flag,
                &|p| {
                    let _ = tx.send(p);
                },
                &download,
            );
            let _ = complete.send(out);
        });
        Self {
            progress: Progress::default(),
            updates,
            result,
            cancel,
        }
    }
    pub fn poll(&mut self) -> Option<Outcome<GamePaths>> {
        for p in self.updates.try_iter() {
            if p.done >= self.progress.done {
                self.progress = p;
            }
        }
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Setup stopped unexpectedly. Please retry.".into())),
            Err(_) => None,
        }
    }
}

fn download(url: &str, size: u64) -> Outcome<Vec<u8>> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(
            PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows directory missing")?).join("System32/curl.exe"),
        );
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("curl");
    let output = cmd
        .args([
            "--disable",
            "--proto",
            "=https",
            "--fail",
            "--silent",
            "--show-error",
            "--connect-timeout",
            "10",
            "--max-time",
            "60",
            "--retry",
            "2",
            "--max-filesize",
            &size.to_string(),
            url,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Cannot run curl: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Mojang download failed (curl {}). Check your connection and retry.",
            output.status.code().unwrap_or(-1)
        ));
    }
    Ok(output.stdout)
}

fn matches(bytes: &[u8], hash: &str, size: u64) -> bool {
    bytes.len() as u64 == size && format!("{:x}", Sha1::digest(bytes)) == hash
}
fn verified(path: &Path, hash: &str, size: u64) -> Option<Vec<u8>> {
    let meta = path.metadata().ok()?;
    if !meta.is_file() || meta.len() != size {
        return None;
    }
    fs::read(path).ok().filter(|data| matches(data, hash, size))
}
type Download<'a> = dyn Fn(&str, u64) -> Outcome<Vec<u8>> + Sync + 'a;

fn ensure(
    dest: &Path,
    source: Option<&Path>,
    hash: &str,
    size: u64,
    url: &str,
    fetch: &Download<'_>,
) -> Outcome<Vec<u8>> {
    if let Some(data) = verified(dest, hash, size) {
        return Ok(data);
    }
    let data = match source.and_then(|path| verified(path, hash, size)) {
        Some(data) => data,
        None => fetch(url, size)?,
    };
    if !matches(&data, hash, size) {
        return Err("Downloaded file failed verification. Please retry.".into());
    }
    atomic_write(dest, &data).map_err(|e| format!("Cannot save {}: {e}", dest.display()))?;
    Ok(data)
}

#[derive(Deserialize)]
struct Index {
    objects: BTreeMap<String, Asset>,
}
#[derive(Deserialize)]
struct Asset {
    hash: String,
    size: u64,
}

fn prepare(
    root: &Path,
    paths: GamePaths,
    custom: Option<&Path>,
    cancel: &AtomicBool,
    report: &(impl Fn(Progress) + Sync),
    fetch: &Download<'_>,
) -> Outcome<GamePaths> {
    setup(paths, root, custom, cancel, report, fetch, || {
        discover_189_installs(&[root.to_owned()])
            .into_iter()
            .find(|i| i.sha1_verified)
    })
}

fn setup(
    mut paths: GamePaths,
    root: &Path,
    custom: Option<&Path>,
    cancel: &AtomicBool,
    report: &(impl Fn(Progress) + Sync),
    fetch: &Download<'_>,
    discover: impl FnOnce() -> Option<valkyria_launcher::DetectedInstall>,
) -> Outcome<GamePaths> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Setup cancelled".into());
    }
    let mut source = None;
    let private = paths.valk.join("versions/1.8.9/1.8.9.jar");
    if let Some(file) = custom {
        if verified(file, JAR, JAR_BYTES).is_none() {
            return Err("The selected file is not the original 1.8.9 JAR. Use Auto-detect in Settings.".into());
        }
        paths.jar = file.to_owned();
    } else if verified(&paths.jar, JAR, JAR_BYTES).is_none() {
        if verified(&private, JAR, JAR_BYTES).is_some() {
            paths.jar = private;
        } else if let Some(found) = discover() {
            paths.jar = found.client_jar;
            source = found.assets_dir;
        } else {
            // Preserve a customized or damaged installation. Never replace its JAR or metadata.
            let metadata = paths.jar.with_extension("json");
            if paths.jar.exists() || (metadata.exists() && verified(&metadata, VERSION, 18244).is_none()) {
                paths.jar = private;
            }
            report(Progress {
                stage: "Installing Minecraft 1.8.9",
                ..Default::default()
            });
            ensure(
                &paths.jar.with_extension("json"),
                None,
                VERSION,
                18244,
                &format!("https://piston-meta.mojang.com/v1/packages/{VERSION}/1.8.9.json"),
                fetch,
            )?;
            if cancel.load(Ordering::Relaxed) {
                return Err("Setup cancelled".into());
            }
            ensure(
                &paths.jar,
                None,
                JAR,
                JAR_BYTES,
                &format!("https://piston-data.mojang.com/v1/objects/{JAR}/client.jar"),
                fetch,
            )?;
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Setup cancelled".into());
    }
    report(Progress {
        stage: "Checking the asset index",
        ..Default::default()
    });
    let source = source
        .or_else(|| {
            paths
                .jar
                .ancestors()
                .skip(1)
                .take(7)
                .map(|p| p.join("assets"))
                .find(|a| a != &paths.assets && a.join("indexes/1.8.json").is_file())
        })
        .unwrap_or_else(|| root.join(".local/assets"));
    let index_file = "indexes/1.8.json";
    let index = ensure(
        &paths.assets.join(index_file),
        Some(&source.join(index_file)),
        INDEX,
        78494,
        &format!("https://piston-meta.mojang.com/v1/packages/{INDEX}/1.8.json"),
        fetch,
    )?;
    let index: Index = serde_json::from_slice(&index).map_err(|_| "Invalid asset index.")?;
    // The pinned, verified index is the only source of object names.
    let objects: Vec<_> = index
        .objects
        .into_values()
        .map(|a| (a.hash, a.size))
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .collect();
    let done = AtomicUsize::new(0);
    let total = objects.len();
    let workers = 6;
    let failed = AtomicBool::new(false);
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for group in objects.chunks(total.div_ceil(workers)) {
            let (done, failed, source, assets) = (&done, &failed, &source, &paths.assets);
            handles.push(scope.spawn(move || -> Outcome<()> {
                for (hash, size) in group {
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Setup cancelled".into());
                    }
                    if failed.load(Ordering::Relaxed) {
                        break;
                    }
                    let suffix = format!("{}/{hash}", &hash[..2]);
                    let file = format!("objects/{suffix}");
                    let url = format!("https://resources.download.minecraft.net/{suffix}");
                    if let Err(e) = ensure(&assets.join(&file), Some(&source.join(&file)), hash, *size, &url, fetch) {
                        failed.store(true, Ordering::Relaxed);
                        return Err(e);
                    }
                    report(Progress {
                        stage: "Verifying game resources",
                        done: done.fetch_add(1, Ordering::Relaxed) + 1,
                        total,
                    });
                }
                Ok(())
            }));
        }
        for handle in handles {
            handle.join().map_err(|_| "Resource worker failed")??;
        }
        Ok::<_, String>(())
    })?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Setup cancelled".into());
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sandbox(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("valk-setup-{}-{label}", std::process::id()));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn rejects_bad_download_without_damaging_previous_file() {
        let dir = sandbox("integrity");
        let file = dir.join("old");
        fs::write(&file, b"old").unwrap();
        assert!(ensure(&file, None, JAR, 3, "", &|_, _| Ok(b"bad".to_vec())).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"old");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancel_does_not_create_game_directory() {
        let dir = sandbox("cancel");
        let root = dir.join("game");
        assert!(
            prepare(
                &dir,
                GamePaths::new(root.clone()),
                None,
                &AtomicBool::new(true),
                &|_| {},
                &|_, _| panic!()
            )
            .is_err()
        );
        assert!(!root.exists());
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "Uses a local, complete Minecraft installation as a read-only fixture"]
    fn fresh_install_verify_repair_and_reuse() {
        let source = GamePaths::new(minecraft_dir().unwrap());
        let dir = sandbox("install");
        let game = dir.join("New install");
        let fetch = |url: &str, _| {
            let file = if url.ends_with("/client.jar") {
                source.jar.clone()
            } else if url.ends_with("/1.8.9.json") {
                source.jar.with_extension("json")
            } else if url.ends_with("/1.8.json") {
                source.assets.join("indexes/1.8.json")
            } else {
                source
                    .assets
                    .join("objects")
                    .join(url.strip_prefix("https://resources.download.minecraft.net/").unwrap())
            };
            fs::read(file).map_err(|e| e.to_string())
        };
        let never = |_: &str, _| -> Outcome<Vec<u8>> { panic!("unexpected download") };
        let run = |get: &Download<'_>| {
            let count = AtomicUsize::new(0);
            let result = setup(
                GamePaths::new(game.clone()),
                &dir,
                None,
                &AtomicBool::new(false),
                &|p| {
                    count.fetch_max(p.done, Ordering::Relaxed);
                },
                get,
                || None,
            )
            .unwrap();
            assert_eq!(count.load(Ordering::Relaxed), 722);
            result
        };
        let first = run(&fetch);
        assert!(verified(&first.jar, JAR, JAR_BYTES).is_some());
        assert!(verified(&first.jar.with_extension("json"), VERSION, 18244).is_some());
        run(&never);
        let index: Index = serde_json::from_slice(&fs::read(first.assets.join("indexes/1.8.json")).unwrap()).unwrap();
        let asset = &index.objects["minecraft/lang/ru_RU.lang"];
        let file = first.assets.join("objects").join(&asset.hash[..2]).join(&asset.hash);
        fs::write(&file, b"invalid").unwrap();
        let repairs = AtomicUsize::new(0);
        run(&|url, size| {
            repairs.fetch_add(1, Ordering::Relaxed);
            assert!(url.ends_with(&asset.hash));
            fetch(url, size)
        });
        assert_eq!(repairs.load(Ordering::Relaxed), 1);
        assert!(verified(&file, &asset.hash, asset.size).is_some());
        fs::write(&first.jar, b"custom").unwrap();
        let repaired = run(&fetch);
        assert_ne!(first.jar, repaired.jar);
        assert_eq!(fs::read(&first.jar).unwrap(), b"custom");
        run(&never);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "Checks actual Mojang HTTPS endpoints without writing any files"]
    fn official_metadata_and_object_download() {
        for (hash, size, filename) in [(VERSION, 18244, "1.8.9.json"), (INDEX, 78494, "1.8.json")] {
            let bytes = download(
                &format!("https://piston-meta.mojang.com/v1/packages/{hash}/{filename}"),
                size,
            )
            .unwrap();
            assert!(matches(&bytes, hash, size));
            if hash == INDEX {
                let index: Index = serde_json::from_slice(&bytes).unwrap();
                let a = &index.objects["minecraft/sounds.json"];
                let url = format!("https://resources.download.minecraft.net/{}/{}", &a.hash[..2], a.hash);
                assert!(matches(&download(&url, a.size).unwrap(), &a.hash, a.size));
            }
        }
    }
}
