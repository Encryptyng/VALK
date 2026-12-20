//! Shader selection is transactional. A compiled candidate remains pending until
//! the owning render thread reports that its Vulkan pipeline is installed.

use super::{AppMode, ValkyriaAppController};
use valkyria_render::FrameExtras;
use valkyria_render::shaderpack::{self, CompiledShaderPack, ShaderPackEntry, ShaderPackUpdate};
use valkyria_ui::shader_screens::{
    ShaderOptionUiItem, ShaderOptionsScreenState, ShaderPackUiItem, ShaderProfileUiItem, ShadersScreenState,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

const OFF: &str = "Shaders: OFF (Vanilla 1.8.9 - Max FPS)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Startup,
    Selection,
    Options,
    Reload,
    Dimension,
}

struct Pending {
    pack: Option<Arc<CompiledShaderPack>>,
    change: Change,
}

pub(crate) struct ShaderPacks {
    pub(crate) directory: PathBuf,
    cache_dir: PathBuf,
    discovered: Vec<ShaderPackEntry>,
    active: Option<Arc<CompiledShaderPack>>,
    pending: Option<Pending>,
    failed_dimension: Option<i8>,
    status: String,
}

fn short_error(error: &str) -> String {
    let line = error
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("Unknown error")
        .trim();
    if line.chars().count() > 86 {
        format!("{}...", line.chars().take(83).collect::<String>())
    } else {
        line.to_owned()
    }
}

impl ShaderPacks {
    pub(super) fn new() -> Self {
        Self {
            directory: shaderpack::default_shaderpacks_dir(),
            cache_dir: shaderpack::default_shader_cache_dir(),
            discovered: Vec::new(),
            active: None,
            pending: None,
            failed_dimension: None,
            status: OFF.to_owned(),
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.active.is_some()
    }

    fn active_id(&self) -> Option<String> {
        self.active.as_ref().map(|pack| pack.entry.name.clone())
    }

    fn refresh(&mut self) {
        let _ = shaderpack::reference_pack::ensure_builtin_reference_shaderpack(&self.directory);
        self.discovered = shaderpack::discover_shader_packs(std::slice::from_ref(&self.directory));
        if !self
            .discovered
            .iter()
            .any(|p| valkyria_render::valk_shaders::is_valk_native_pack_name(&p.name))
        {
            self.discovered
                .insert(0, valkyria_render::valk_shaders::valk_native_shader_entry());
        }
    }

    fn compile(
        &self,
        id: &str,
        dimension: i8,
        overrides: Option<HashMap<String, String>>,
    ) -> Result<CompiledShaderPack, String> {
        let entry = self
            .discovered
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(id))
            .ok_or_else(|| format!("Shaderpack not found: {id}"))?;
        let cache_dir = Some(self.cache_dir.as_path());
        match overrides {
            Some(values) => shaderpack::compile_shader_pack_with_overrides(entry, dimension, cache_dir, values),
            None => shaderpack::load_and_compile_shader_pack(entry, dimension, cache_dir),
        }
    }

    fn stage(&mut self, pack: Option<CompiledShaderPack>, change: Change) {
        self.status = match &pack {
            Some(pack) => format!("Loading {}...", pack.entry.name),
            None => "Disabling shaders...".to_owned(),
        };
        self.pending = Some(Pending {
            pack: pack.map(Arc::new),
            change,
        });
    }

    // Only the renderer acknowledges a switch. It processes this request
    // synchronously, including when a separate render thread owns the device.
    fn finish(&mut self, result: ShaderPackUpdate) -> Option<Result<Change, String>> {
        let Pending { pack, change } = self.pending.take()?;
        let error = match result {
            ShaderPackUpdate::Applied => {
                self.failed_dimension = None;
                self.active = pack;
                self.status = if let Some(active) = &self.active {
                    let report = &active.report;
                    let warnings = if report.warnings.is_empty() {
                        String::new()
                    } else {
                        format!(", {} warn", report.warnings.len())
                    };
                    format!(
                        "§aActive: {} ({} passes, {:.0} ms{})",
                        active.entry.name, report.compiled_programs, report.compile_ms, warnings
                    )
                } else {
                    OFF.to_owned()
                };
                return Some(Ok(change));
            }
            ShaderPackUpdate::Unavailable(error) => {
                self.active = None;
                error
            }
            ShaderPackUpdate::Rejected(error) => error,
        };
        if change == Change::Dimension {
            self.failed_dimension = pack.as_ref().map(|p| p.dimension);
        }
        let requested = pack.as_ref().map_or("OFF", |p| p.entry.name.as_str());
        Some(Err(format!("GPU rejected {requested}: {error}")))
    }

    fn needs_dimension(&mut self, dimension: i8) -> bool {
        if self.pending.is_some() {
            return false;
        }
        if self.active.as_ref().is_none_or(|pack| pack.dimension == dimension) {
            self.failed_dimension = None;
            return false;
        }
        self.failed_dimension != Some(dimension)
    }
}

impl ValkyriaAppController {
    pub(super) fn initialize_shaders(&mut self) {
        self.shaders.refresh();
        if let Some(saved) = self.vanilla_options.shader_pack.clone() {
            let dimension = self.mode.live_session().map_or(0, |s| s.dimension as i8);
            self.request_shader_pack(Some(&saved), dimension, Change::Startup, None);
        }
    }

    pub(crate) fn select_shader_pack(&mut self, id: Option<&str>, dimension: i8) {
        self.request_shader_pack(id, dimension, Change::Selection, None);
    }

    pub(crate) fn reload_shader_pack(&mut self, dimension: i8) {
        self.shaders.refresh();
        if let Some(id) = self.shaders.active_id() {
            self.request_shader_pack(Some(&id), dimension, Change::Reload, None);
        } else {
            self.shaders.status = OFF.to_owned();
            self.publish_shader_status(true);
        }
    }

    pub(crate) fn apply_shader_options(&mut self, state: &ShaderOptionsScreenState, dimension: i8) {
        let overrides = state
            .options
            .iter()
            .filter(|option| option.current_value != option.default_value)
            .map(|option| (option.name.clone(), option.current_value.clone()))
            .collect();
        self.request_shader_pack(Some(&state.pack_id), dimension, Change::Options, Some(overrides));
    }

    fn request_shader_pack(
        &mut self,
        id: Option<&str>,
        dimension: i8,
        change: Change,
        overrides: Option<HashMap<String, String>>,
    ) {
        let Some(id) = id else {
            self.shaders.stage(None, change);
            return;
        };
        match self.shaders.compile(id, dimension, overrides) {
            Ok(pack) => self.shaders.stage(Some(pack), change),
            Err(error) => {
                self.shaders.pending = None;
                if change == Change::Dimension {
                    self.shaders.failed_dimension = Some(dimension);
                }
                self.shader_error(&format!("Pack {id} (dimension {dimension}): {error}"));
                self.publish_shader_status(true);
            }
        }
    }

    pub(super) fn send_pending_shaders(&mut self, frame: &mut FrameExtras) {
        if let Some(dimension) = self.mode.live_session().map(|session| session.dimension as i8)
            && self.shaders.needs_dimension(dimension)
            && let Some(active) = &self.shaders.active
        {
            let name = active.entry.name.clone();
            let overrides = active.overrides.clone();
            self.request_shader_pack(Some(&name), dimension, Change::Dimension, Some(overrides));
        }
        frame.set_shader_pack = self.shaders.pending.as_ref().map(|request| request.pack.clone());
    }

    pub(super) fn finish_shader_pack(&mut self, result: ShaderPackUpdate) {
        let Some(outcome) = self.shaders.finish(result) else {
            return;
        };
        let change = match outcome {
            Ok(change) => change,
            Err(error) => {
                self.shader_error(&error);
                self.publish_shader_status(true);
                return;
            }
        };
        let mut notify = change == Change::Reload;
        let _ = std::fs::remove_file(crate::paths().valk.join("shader_error.log"));
        if change == Change::Selection {
            self.vanilla_options.shader_pack = self.shaders.active_id();
            self.persist_options();
        }
        if change == Change::Options
            && let Some(active) = &self.shaders.active
            && let Err(error) = shaderpack::save_pack_options(&active.entry, &active.overrides)
        {
            self.shader_error(&format!("Settings not saved: {error}"));
            notify = true;
        }
        self.publish_shader_status(notify);
    }

    fn shader_error(&mut self, error: &str) {
        log::warn!("Shaderpack: {error}");
        let _ = std::fs::create_dir_all(&crate::paths().valk);
        let _ = std::fs::write(crate::paths().valk.join("shader_error.log"), error);
        let active = self
            .shaders
            .active
            .as_ref()
            .map_or("OFF", |pack| pack.entry.name.as_str());
        self.shaders.status = format!("§c{} §7[Active: {active}]", short_error(error));
    }

    fn publish_shader_status(&mut self, notify_chat: bool) {
        if let AppMode::Shaders { state, .. } = &mut self.mode {
            state.active_pack_id = self.shaders.active_id();
            state.status_line.clone_from(&self.shaders.status);
        }
        let in_game = matches!(self.mode, AppMode::InGame(_));
        if let Some(session) = self.mode.live_session() {
            session.shaders_active = self.shaders.enabled();
            if notify_chat && in_game {
                let message = serde_json::json!({ "text": format!("[Shaders] {}", self.shaders.status) });
                session.chat.push_json(&message.to_string(), session.tick_count);
            }
        }
    }

    pub(crate) fn build_shaders_screen_state(&mut self) -> ShadersScreenState {
        self.shaders.refresh();
        let items = self
            .shaders
            .discovered
            .iter()
            .map(|p| ShaderPackUiItem {
                id: p.name.clone(),
                display_name: p.name.clone(),
                kind_tag: if valkyria_render::valk_shaders::is_valk_native_pack_name(&p.name) {
                    "VULKAN".to_string()
                } else if p.is_zip {
                    "ZIP".to_string()
                } else {
                    "Folder".to_string()
                },
            })
            .collect();
        ShadersScreenState::new(items, self.shaders.active_id(), self.shaders.status.clone())
    }

    pub(crate) fn build_shader_options_screen_state(&self) -> Option<ShaderOptionsScreenState> {
        let active = self.shaders.active.as_ref()?;
        let ui_opts: Vec<ShaderOptionUiItem> = active
            .options
            .iter()
            .cloned()
            .map(|o| ShaderOptionUiItem {
                name: o.name,
                display_name: o.display_name,
                is_bool: matches!(o.kind, valkyria_render::shaderpack::ShaderOptionKind::BoolToggle),
                default_value: o.default_value,
                current_value: o.current_value,
                allowed_values: o.values,
            })
            .collect();
        let ui_profs: Vec<ShaderProfileUiItem> = active
            .profiles
            .iter()
            .cloned()
            .map(|p| ShaderProfileUiItem {
                name: p.name,
                display_name: p.display_name,
                overrides: p.overrides,
            })
            .collect();
        let active_profile_index = ui_profs.iter().position(|prof| {
            prof.overrides.iter().all(|(k, v)| {
                ui_opts
                    .iter()
                    .find(|o| o.name == *k)
                    .is_some_and(|o| o.current_value == *v)
            })
        });
        Some(ShaderOptionsScreenState {
            pack_id: active.entry.name.clone(),
            pack_display_name: active.entry.name.clone(),
            profiles: ui_profs,
            active_profile_index,
            options: ui_opts,
            dirty: false,
            scroll_offset: 0.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(name: &str, dimension: i8) -> CompiledShaderPack {
        CompiledShaderPack {
            entry: ShaderPackEntry {
                name: name.into(),
                path: PathBuf::from(name),
                is_zip: false,
            },
            dimension,
            config: Default::default(),
            block_id_table: [0; 32],
            entity_id_map: Default::default(),
            options: vec![],
            profiles: vec![],
            overrides: Default::default(),
            programs: Default::default(),
            deferred_passes: vec![],
            composite_passes: vec![],
            custom_noisetex: None,
            stage_custom_textures: vec![],
            native_valk: None,
            report: Default::default(),
        }
    }

    #[test]
    fn only_a_confirmed_selection_can_change_the_saved_pack() {
        let mut state = ShaderPacks::new();
        state.stage(Some(candidate("old", 0)), Change::Startup);
        assert!(!state.enabled());
        assert_eq!(state.finish(ShaderPackUpdate::Applied), Some(Ok(Change::Startup)));
        assert_eq!(state.active_id().as_deref(), Some("old"));
        state.stage(Some(candidate("new", 0)), Change::Selection);
        assert_eq!(state.active_id().as_deref(), Some("old"));
        let error = state
            .finish(ShaderPackUpdate::Rejected("device limit".into()))
            .unwrap()
            .unwrap_err();
        assert!(error.contains("new") && error.contains("device limit"));
        assert_eq!(state.active_id().as_deref(), Some("old"));
        assert!(state.finish(ShaderPackUpdate::Applied).is_none());
        state.stage(None, Change::Selection);
        assert!(state.enabled());
        assert_eq!(state.finish(ShaderPackUpdate::Applied), Some(Ok(Change::Selection)));
        assert!(!state.enabled());
    }

    #[test]
    fn failed_options_preserve_the_old_runtime_but_worker_loss_clears_it() {
        let mut state = ShaderPacks::new();
        state.stage(Some(candidate("edition", 0)), Change::Startup);
        state.finish(ShaderPackUpdate::Applied).unwrap().unwrap();
        let mut edited = candidate("edition", 0);
        edited.overrides.insert("SHADOW_RES".into(), "4096".into());
        state.stage(Some(edited), Change::Options);
        assert!(
            state
                .finish(ShaderPackUpdate::Rejected("limits".into()))
                .unwrap()
                .is_err()
        );
        assert!(state.active.as_ref().unwrap().overrides.is_empty());
        state.stage(Some(candidate("edition", 0)), Change::Reload);
        assert!(
            state
                .finish(ShaderPackUpdate::Unavailable("lost".into()))
                .unwrap()
                .is_err()
        );
        assert!(!state.enabled());
    }

    #[test]
    fn dimension_failure_is_retried_only_after_leaving_that_dimension() {
        let mut state = ShaderPacks::new();
        state.stage(Some(candidate("test", 0)), Change::Startup);
        state.finish(ShaderPackUpdate::Applied).unwrap().unwrap();
        assert!(state.needs_dimension(-1));
        state.stage(Some(candidate("test", -1)), Change::Dimension);
        assert!(!state.needs_dimension(-1));
        assert!(
            state
                .finish(ShaderPackUpdate::Rejected("limits".into()))
                .unwrap()
                .is_err()
        );
        assert!(!state.needs_dimension(-1));
        assert_eq!(state.active.as_ref().unwrap().dimension, 0);
        assert!(!state.needs_dimension(0));
        assert!(state.needs_dimension(-1));
        state.stage(Some(candidate("test", -1)), Change::Dimension);
        state.finish(ShaderPackUpdate::Applied).unwrap().unwrap();
        assert!(!state.needs_dimension(-1));
        assert!(state.needs_dimension(1));
    }

    #[test]
    fn shader_error_summary_does_not_slice_utf8() {
        assert_eq!(short_error("  Ошибка шейдера\nstack trace"), "Ошибка шейдера");
        assert_eq!(short_error(&"🔥".repeat(90)), format!("{}...", "🔥".repeat(83)));
    }
}
