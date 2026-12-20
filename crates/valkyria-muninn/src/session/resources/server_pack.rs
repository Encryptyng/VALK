//! Server-supplied pack policy, prompts and download jobs.

use crate::session::GameSession;
use crate::session::caches::PendingServerResourcePack;
use valkyria_protocol::ClientPacket;
use valkyria_ui::ScaledResolution;
use valkyria_ui::resource_pack_and_lang_screens::{YesNoAction, YesNoDialogState, yes_no_click_at};
use valkyria_ui::world_and_server_screens::ServerResourcePackMode;
use std::path::{Path, PathBuf};

impl GameSession {
    /// Handles incoming `S48PacketResourcePackSend` matching vanilla 1.8.9
    /// `NetHandlerPlayClient.handleResourcePack` (`NetHandlerPlayClient.java:1309-1415`):
    /// - `level://<rel>` local world packs resolve under `saves_dir` (validating relative path &
    ///   archive, sending `FAILED_DOWNLOAD = 2` directly without `ACCEPTED = 3` if missing).
    /// - `ServerResourcePackMode::Disabled` immediately replies `C19(DECLINED = 1)` without downloading.
    /// - Non-HTTP(S) URLs immediately reply `C19(FAILED_DOWNLOAD = 2)` without first sending `ACCEPTED = 3`.
    /// - `ServerResourcePackMode::Enabled` sends `C19(ACCEPTED = 3)` and downloads asynchronously.
    /// - `ServerResourcePackMode::Prompt` opens `YesNoDialogState::server_resource_pack()` first.
    /// - Every new `S48` increments `server_pack_gen` so superseded concurrent downloads are ignored.
    pub(crate) fn handle_resource_pack_send_with_saves_dir(&mut self, url: String, hash: String, saves_dir: &Path) {
        log::info!(
            "Server offered resource pack '{}' (hash '{}', mode={:?})",
            url,
            hash,
            self.server_resource_pack_mode
        );
        self.server_pack_gen = self.server_pack_gen.wrapping_add(1);
        let req_gen = self.server_pack_gen;
        self.server_pack_rx = None;
        self.pending_resource_pack_prompt = None;

        if let Some(rel) = url.strip_prefix("level://") {
            let valid_rel = !rel.is_empty()
                && !rel.bytes().any(|b| b.is_ascii_control())
                && Path::new(rel)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)));
            let candidate = saves_dir.join(rel);
            if valid_rel && candidate.is_file() {
                let _ = self.client.send(ClientPacket::ResourcePackStatus {
                    hash: hash.clone(),
                    result: 3, // ACCEPTED
                });
                if valkyria_assets::resource_packs::ResourcePackSource::open(&candidate).is_ok() {
                    self.accept_verified_pack(candidate, hash);
                } else {
                    let _ = self.client.send(ClientPacket::ResourcePackStatus {
                        hash,
                        result: 2, // FAILED_DOWNLOAD
                    });
                }
            } else {
                let _ = self.client.send(ClientPacket::ResourcePackStatus {
                    hash,
                    result: 2, // FAILED_DOWNLOAD (no prior ACCEPTED for missing/invalid level://)
                });
            }
            return;
        }

        match self.server_resource_pack_mode {
            ServerResourcePackMode::Disabled => {
                let _ = self.client.send(ClientPacket::ResourcePackStatus {
                    hash,
                    result: 1, // DECLINED
                });
            }
            ServerResourcePackMode::Enabled => {
                self.start_http_resource_pack_download(url, hash, req_gen);
            }
            ServerResourcePackMode::Prompt => {
                if !is_valid_http_pack_url(&url) {
                    let _ = self.client.send(ClientPacket::ResourcePackStatus {
                        hash,
                        result: 2, // FAILED_DOWNLOAD without prior ACCEPTED
                    });
                    return;
                }
                self.pending_resource_pack_prompt = Some((
                    PendingServerResourcePack {
                        url,
                        hash,
                        generation: req_gen,
                    },
                    YesNoDialogState::server_resource_pack(),
                ));
            }
        }
    }

    pub(in crate::session) fn start_http_resource_pack_download(&mut self, url: String, hash: String, req_gen: u64) {
        if !is_valid_http_pack_url(&url) {
            let _ = self.client.send(ClientPacket::ResourcePackStatus {
                hash,
                result: 2, // FAILED_DOWNLOAD without prior ACCEPTED for non-HTTP(S) URLs
            });
            return;
        }
        let _ = self.client.send(ClientPacket::ResourcePackStatus {
            hash: hash.clone(),
            result: 3, // ACCEPTED
        });
        let (tx, rx) = std::sync::mpsc::channel();
        self.server_pack_rx = Some((req_gen, rx));
        std::thread::spawn(move || {
            let resolution = download_server_resource_pack(&url, &hash, req_gen);
            let _ = tx.send(resolution);
        });
    }

    /// Complete only the latest S48 download. A disconnected worker is dropped
    /// without acknowledging an unverified pack.
    pub(in crate::session) fn poll_resource_pack_download(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let Some((generation, receiver)) = &self.server_pack_rx else {
            return;
        };
        let generation = *generation;
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.server_pack_rx = None;
                return;
            }
        };
        self.server_pack_rx = None;
        if generation != self.server_pack_gen {
            log::debug!(
                "Ignoring superseded S48 download result (gen={}, current={})",
                generation,
                self.server_pack_gen
            );
            return;
        }
        match result {
            Ok((zip_path, hash)) => {
                log::info!(
                    "Loaded S48 server resource pack {:?} (hash '{}', gen={})",
                    zip_path,
                    hash,
                    generation
                );
                self.accept_verified_pack(zip_path, hash);
            }
            Err(hash) => {
                log::warn!(
                    "Failed to download/verify S48 server resource pack (hash '{}', gen={})",
                    hash,
                    generation
                );
                let _ = self.client.send(ClientPacket::ResourcePackStatus { hash, result: 2 });
            }
        }
    }

    fn accept_verified_pack(&mut self, path: PathBuf, hash: String) {
        self.active_server_pack = Some(path.clone());
        self.pending_server_pack_apply = Some(path);
        let _ = self.client.send(ClientPacket::ResourcePackStatus { hash, result: 0 });
    }

    /// Applies the user's Yes/No decision on an active S48 resource-pack prompt.
    pub fn handle_resource_pack_prompt_decision(&mut self, accept: bool) {
        let Some((pending, _)) = self.pending_resource_pack_prompt.take() else {
            return;
        };
        if accept {
            self.server_resource_pack_mode = ServerResourcePackMode::Enabled;
            self.pending_server_pack_mode_update = Some(ServerResourcePackMode::Enabled);
            if pending.generation == self.server_pack_gen {
                self.start_http_resource_pack_download(pending.url, pending.hash, pending.generation);
            }
        } else {
            self.server_resource_pack_mode = ServerResourcePackMode::Disabled;
            self.pending_server_pack_mode_update = Some(ServerResourcePackMode::Disabled);
            let _ = self.client.send(ClientPacket::ResourcePackStatus {
                hash: pending.hash,
                result: 1, // DECLINED
            });
        }
    }

    pub fn handle_resource_pack_prompt_click(&mut self, resolution: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) {
        let Some(act) = self
            .pending_resource_pack_prompt
            .as_ref()
            .and_then(|(_, dialog)| yes_no_click_at(resolution, dialog, mouse_x_px, mouse_y_px))
        else {
            return;
        };
        self.audio.play_ui_click();
        self.handle_resource_pack_prompt_decision(act == YesNoAction::Yes);
    }
}

#[inline]
fn is_valid_http_pack_url(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && !url.bytes().any(|b| b.is_ascii_control() || b == b' ')
}

/// Non-blocking `S48PacketResourcePackSend` downloader with 50 MB vanilla cap, SHA-1 validation,
/// `.local/server-resource-packs/` disk cache, per-request unique `.tmp` path (no concurrent races),
/// and real archive validation via `ResourcePackSource`.
fn download_server_resource_pack(url: &str, hash: &str, request_gen: u64) -> Result<(PathBuf, String), String> {
    use sha1::{Digest as _, Sha1};
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

    if !is_valid_http_pack_url(url) {
        return Err(hash.to_owned());
    }
    let cache_dir = crate::paths().server_packs.clone();
    let _ = std::fs::create_dir_all(&cache_dir);
    let expected_sha1 = {
        let lower = hash.trim().to_ascii_lowercase();
        if lower.len() == 40 && lower.bytes().all(|b| b.is_ascii_hexdigit()) {
            Some(lower)
        } else {
            None
        }
    };
    let file_stem = expected_sha1.clone().unwrap_or_else(|| {
        let mut h = Sha1::new();
        h.update(url.as_bytes());
        format!("{:x}", h.finalize())
    });
    let dest = cache_dir.join(format!("{file_stem}.zip"));

    let verify_file = |path: &PathBuf| -> bool {
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        if bytes.is_empty() || bytes.len() > 50 * 1024 * 1024 {
            return false;
        }
        if let Some(ref exp) = expected_sha1 {
            let mut h = Sha1::new();
            h.update(&bytes);
            let actual = format!("{:x}", h.finalize());
            if actual != *exp {
                return false;
            }
        }
        valkyria_assets::resource_packs::ResourcePackSource::open(path).is_ok()
    };

    if dest.is_file() && verify_file(&dest) {
        return Ok((dest, hash.to_owned()));
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = cache_dir.join(format!("{file_stem}.{}.{request_gen}.{seq}.tmp", std::process::id()));
    let status = std::process::Command::new("curl")
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--max-filesize",
            "52428800",
            "--max-time",
            "30",
            "--output",
        ])
        .arg(&tmp)
        .arg("--")
        .arg(url)
        .status();
    match status {
        Ok(s) if s.success() && verify_file(&tmp) => {
            if std::fs::rename(&tmp, &dest).is_err() {
                let _ = std::fs::copy(&tmp, &dest);
                let _ = std::fs::remove_file(&tmp);
            }
            Ok((dest, hash.to_owned()))
        }
        _ => {
            let _ = std::fs::remove_file(&tmp);
            Err(hash.to_owned())
        }
    }
}
