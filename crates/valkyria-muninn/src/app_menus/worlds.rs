//! Local save selection, deletion, renaming and creation.

use super::input::apply_gui_text_field_input;
use super::input::{copy_field, form_characters, form_keys};
use crate::app_controller::{AppMode, CreateWorldBundle, ValkyriaAppController, WorldLaunchParams};
use crate::singleplayer_sim::delete_world_folder;
use valkyria_region::anvil_writer::save_level_dat;
use valkyria_render::FrameInput;
use valkyria_ui::debug_and_widgets::TextFieldKey;
use valkyria_ui::extra_menus::{
    CustomizeWorldState, FlatWorldState, RenameWorldAction, RenameWorldState, build_rename_world_screen,
    rename_world_click_at, rename_world_field_rect,
};
use valkyria_ui::resource_pack_and_lang_screens::{
    YesNoAction, YesNoDialogState, build_yes_no_screen, yes_no_click_at,
};
use valkyria_ui::world_and_server_screens::{
    CreateWorldAction, CreateWorldGameMode, CreateWorldState, CreateWorldType, SelectWorldAction, WorldGameMode,
    build_create_world_screen, build_select_world_screen, sanitize_save_dir_name,
};
use valkyria_ui::{ScaledResolution, ScreenDrawBatches};
use valkyria_world::ClientWorld;

/// Serializes `FlatWorldState` into a vanilla 1.8.9 Superflat preset string (version 3, bottom-to-top).
pub(crate) fn serialize_flat_world_preset(state: &FlatWorldState) -> String {
    let biome_id = valkyria_ui::extra_menus::vanilla_189_biome_id(&state.biome_name);
    if state.layers.is_empty() {
        return format!("3;minecraft:air;{biome_id};");
    }
    let layers_str: Vec<String> = state
        .layers
        .iter()
        .rev()
        .map(|l| {
            if l.layer_count <= 1 {
                l.block_id.clone()
            } else {
                format!("{}*{}", l.layer_count, l.block_id)
            }
        })
        .collect();
    format!("3;{};{biome_id};", layers_str.join(","))
}

/// Serializes `CustomizeWorldState` into a vanilla 1.8.9 Customized world JSON generatorOptions string.
pub(crate) fn serialize_customize_world_json(state: &CustomizeWorldState) -> String {
    format!(
        "{{\"seaLevel\":{},\"useCaves\":{},\"useStrongholds\":{},\"useVillages\":{},\"useMineShafts\":{},\"useTemples\":{},\"useMonuments\":{},\"useRavines\":{},\"useDungeons\":{},\"useWaterLakes\":{},\"useLavaLakes\":{},\"useLavaOceans\":{}}}",
        state.sea_level,
        state.caves,
        state.strongholds,
        state.villages,
        state.mineshafts,
        state.temples,
        state.monuments,
        state.ravines,
        state.dungeons,
        state.water_lakes,
        state.lava_lakes,
        state.lava_oceans,
    )
}

/// Lists all existing directory names inside `saves/` for vanilla save-folder deduplication.
pub(crate) fn existing_save_folder_names() -> Vec<String> {
    let saves_dir = &crate::paths().saves;
    let mut names = Vec::new();
    if let Ok(entries) = std::fs::read_dir(saves_dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir()
                && let Some(name) = entry.file_name().to_str()
            {
                names.push(name.to_owned());
            }
        }
    }
    names
}

impl ValkyriaAppController {
    pub(super) fn update_select_world(
        &mut self,
        world: &mut ClientWorld,
        input: &FrameInput,
        res: ScaledResolution,
    ) -> ScreenDrawBatches {
        let AppMode::SelectWorld(state) = &mut self.mode else {
            unreachable!("expected SelectWorld")
        };
        let mut next_action: Option<SelectWorldAction> = None;
        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            next_action = Some(SelectWorldAction::Cancel);
        } else {
            if input.scroll_delta != 0 {
                state.handle_mouse_wheel(res, input.scroll_delta as f32);
            }
            if input.left_click_pressed {
                if let Some(menu_action) =
                    state.handle_mouse_click(res, input.mouse_x_px, input.mouse_y_px, self.elapsed_secs)
                {
                    self.menu_audio.play_ui_click();
                    next_action = Some(menu_action);
                }
            } else if input.left_mouse_down {
                state.handle_mouse_drag(res, input.mouse_y_px);
            } else {
                state.handle_mouse_release();
            }
        }
        let batches = build_select_world_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        match next_action {
            Some(SelectWorldAction::Cancel) => {
                self.mode = AppMode::MainMenu;
            }
            Some(SelectWorldAction::CreateNewWorld) => {
                self.mode = AppMode::CreateWorld(CreateWorldBundle::new(CreateWorldState::new()));
            }
            Some(SelectWorldAction::Recreate(idx)) => {
                if let Some(saved_world) = self.discovered_worlds.get(idx).cloned() {
                    let mut create_world = CreateWorldState::new();
                    create_world.world_name_field.set_text(&saved_world.entry.world_name);
                    create_world.world_seed_field.set_text(&saved_world.seed.to_string());
                    create_world.game_mode = match saved_world.entry.gamemode {
                        WorldGameMode::Creative => CreateWorldGameMode::Creative,
                        WorldGameMode::Hardcore => CreateWorldGameMode::Hardcore,
                        _ => CreateWorldGameMode::Survival,
                    };
                    create_world.allow_cheats = saved_world.entry.cheats_enabled;
                    create_world.allow_cheats_set_by_user = true;
                    create_world.generate_structures = saved_world.map_features;
                    create_world.world_type =
                        if saved_world.superflat || saved_world.generator_name.eq_ignore_ascii_case("flat") {
                            CreateWorldType::Superflat
                        } else if saved_world.generator_name.eq_ignore_ascii_case("largeBiomes") {
                            CreateWorldType::LargeBiomes
                        } else if saved_world.generator_name.eq_ignore_ascii_case("amplified") {
                            CreateWorldType::Amplified
                        } else if saved_world.generator_name.eq_ignore_ascii_case("customized") {
                            CreateWorldType::Customized
                        } else {
                            CreateWorldType::Default
                        };
                    self.mode = AppMode::CreateWorld(CreateWorldBundle::new(create_world));
                }
            }
            Some(SelectWorldAction::Delete(idx)) => {
                if let Some(saved_world) = self.discovered_worlds.get(idx).cloned() {
                    self.mode = AppMode::ConfirmDeleteWorld {
                        dialog: YesNoDialogState::delete_world(&saved_world.entry.world_name),
                        world_dir: saved_world.world_dir,
                    };
                }
            }
            Some(SelectWorldAction::Rename(idx)) => {
                if let Some(saved_world) = self.discovered_worlds.get(idx).cloned() {
                    self.mode = AppMode::RenameWorld {
                        state: RenameWorldState::new(&saved_world.entry.folder_name, &saved_world.entry.world_name),
                        world_dir: saved_world.world_dir,
                    };
                }
            }
            Some(SelectWorldAction::PlaySelected(idx)) => {
                if let Some(saved_world) = self.discovered_worlds.get(idx).cloned() {
                    let is_hardcore = saved_world.entry.gamemode == WorldGameMode::Hardcore;
                    let game_mode = match saved_world.entry.gamemode {
                        WorldGameMode::Survival | WorldGameMode::Hardcore => 0,
                        WorldGameMode::Creative => 1,
                        WorldGameMode::Adventure => 2,
                        WorldGameMode::Spectator => 3,
                    };
                    self.launch_native_singleplayer(
                        world,
                        WorldLaunchParams {
                            world_dir: saved_world.world_dir,
                            world_name: saved_world.entry.world_name,
                            seed: saved_world.seed,
                            gamemode: game_mode,
                            hardcore: is_hardcore,
                            superflat: saved_world.superflat,
                            world_type: if saved_world.generator_name.is_empty() {
                                if saved_world.superflat {
                                    "flat".to_owned()
                                } else {
                                    "default".to_owned()
                                }
                            } else {
                                saved_world.generator_name
                            },
                            generator_options: saved_world.generator_options,
                            generate_structures: saved_world.map_features,
                            bonus_chest: false,
                            allow_cheats: saved_world.entry.cheats_enabled,
                        },
                    );
                }
            }
            _ => {}
        }
        batches
    }

    pub(super) fn update_confirm_delete_world(
        &mut self,
        input: &FrameInput,
        res: ScaledResolution,
    ) -> ScreenDrawBatches {
        let AppMode::ConfirmDeleteWorld { dialog, world_dir } = &mut self.mode else {
            unreachable!("expected ConfirmDeleteWorld")
        };
        let mut outcome: Option<YesNoAction> = None;
        if input.escape_pressed {
            outcome = Some(YesNoAction::No);
        } else if input.left_click_pressed
            && let Some(menu_action) = yes_no_click_at(res, dialog, input.mouse_x_px, input.mouse_y_px)
        {
            self.menu_audio.play_ui_click();
            outcome = Some(menu_action);
        }
        let batches = build_yes_no_screen(res, dialog, input.mouse_x_px, input.mouse_y_px);
        let dir_clone = world_dir.clone();
        if let Some(menu_action) = outcome {
            if menu_action == YesNoAction::Yes {
                delete_world_folder(&dir_clone);
            }
            self.open_select_world();
        }
        batches
    }

    pub(super) fn update_create_world(
        &mut self,
        world: &mut ClientWorld,
        input: &FrameInput,
        res: ScaledResolution,
        pending_clipboard: &mut Option<String>,
    ) -> ScreenDrawBatches {
        let AppMode::CreateWorld(bundle) = &mut self.mode else {
            unreachable!("expected CreateWorld")
        };
        let existing_refs: Vec<&str> = bundle.existing_folders.iter().map(String::as_str).collect();
        let state = &mut bundle.state;
        let mut action: Option<CreateWorldAction> = None;

        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            action = Some(CreateWorldAction::Cancel);
        } else {
            if input.select_all_pressed {
                state.handle_key(TextFieldKey::SelectAll, false, true, &existing_refs);
            }
            if input.copy_pressed {
                let active_field = if state.in_more_world_options {
                    &state.world_seed_field
                } else {
                    &state.world_name_field
                };
                copy_field(active_field, pending_clipboard);
            }
            for key in form_keys(input) {
                state.handle_key(key, input.shift_down, input.ctrl_down, &existing_refs);
            }
            for ch in form_characters(input) {
                state.handle_char(ch, &existing_refs);
            }
            if input.enter_pressed {
                action = state.handle_enter();
            }
            if input.left_click_pressed {
                if let Some(menu_action) = state.handle_mouse_click(res, input.mouse_x_px, input.mouse_y_px) {
                    self.menu_audio.play_ui_click();
                    action = Some(menu_action);
                }
            }
        }
        let batches = build_create_world_screen(
            res,
            &bundle.state,
            input.mouse_x_px,
            input.mouse_y_px,
            self.elapsed_secs,
        );
        let flat_preset_clone = bundle.flat_preset.clone();
        let customize_json_clone = bundle.customize_json.clone();
        match action {
            Some(CreateWorldAction::Cancel) => {
                self.open_select_world();
            }
            Some(CreateWorldAction::CreateWorld(world_config)) => {
                let is_hardcore = world_config.game_mode == CreateWorldGameMode::Hardcore;
                let game_mode = match world_config.game_mode {
                    CreateWorldGameMode::Survival | CreateWorldGameMode::Hardcore => 0,
                    CreateWorldGameMode::Creative => 1,
                };
                let seed = world_config
                    .parsed_seed
                    .unwrap_or_else(|| (self.elapsed_secs * 1_000_000.0) as i64 ^ 0x1890_5EED);
                let is_flat = world_config.world_type == CreateWorldType::Superflat;
                let (world_type_str, gen_opts) = match world_config.world_type {
                    CreateWorldType::Superflat => ("flat".to_owned(), flat_preset_clone),
                    CreateWorldType::LargeBiomes => ("largeBiomes".to_owned(), String::new()),
                    CreateWorldType::Amplified => ("amplified".to_owned(), String::new()),
                    CreateWorldType::Customized => ("customized".to_owned(), customize_json_clone),
                    CreateWorldType::Default => ("default".to_owned(), String::new()),
                };
                // Refresh `saves/` once on actual world creation so external folder additions
                // can never collide, without paying any per-frame filesystem scan cost.
                let fresh_existing = existing_save_folder_names();
                let fresh_refs: Vec<&str> = fresh_existing.iter().map(String::as_str).collect();
                let unique_dir_name = sanitize_save_dir_name(&world_config.world_name, &fresh_refs);
                let world_dir = crate::paths().saves.join(&unique_dir_name);
                self.launch_native_singleplayer(
                    world,
                    WorldLaunchParams {
                        world_dir,
                        world_name: world_config.world_name,
                        seed,
                        gamemode: game_mode,
                        hardcore: is_hardcore,
                        superflat: is_flat,
                        world_type: world_type_str,
                        generator_options: gen_opts,
                        generate_structures: world_config.generate_structures,
                        bonus_chest: world_config.bonus_chest,
                        allow_cheats: world_config.allow_cheats,
                    },
                );
            }
            Some(CreateWorldAction::CustomizeWorldType) => {
                let prev_bundle = match std::mem::replace(&mut self.mode, AppMode::MainMenu) {
                    AppMode::CreateWorld(b) => b,
                    _ => CreateWorldBundle::new(CreateWorldState::new()),
                };
                if prev_bundle.state.world_type == CreateWorldType::Superflat {
                    let flat_st = prev_bundle.flat_state.clone();
                    self.mode = AppMode::CreateFlatWorld {
                        state: flat_st,
                        return_create: prev_bundle,
                    };
                } else {
                    let cust_st = prev_bundle.customize_state;
                    self.mode = AppMode::CustomizeWorld {
                        state: cust_st,
                        return_create: prev_bundle,
                    };
                }
            }
            _ => {}
        }
        batches
    }

    pub(super) fn update_rename_world(
        &mut self,
        input: &FrameInput,
        res: ScaledResolution,
        pending_clipboard: &mut Option<String>,
    ) -> ScreenDrawBatches {
        let AppMode::RenameWorld { state, world_dir } = &mut self.mode else {
            unreachable!("expected RenameWorld")
        };
        let mut menu_action: Option<RenameWorldAction> = None;
        let (fx, fy, fw, fh) = rename_world_field_rect(res);
        state.name_field.x = fx;
        state.name_field.y = fy;
        state.name_field.width = fw;
        state.name_field.height = fh;
        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            menu_action = Some(RenameWorldAction::Cancel);
        } else {
            let (_, copy_out) = apply_gui_text_field_input(&mut state.name_field, input);
            if copy_out.is_some() {
                *pending_clipboard = copy_out;
            }
            if input.enter_pressed && state.can_rename() {
                menu_action = Some(RenameWorldAction::Rename(state.trimmed_name().to_owned()));
            }
            if input.left_click_pressed {
                state
                    .name_field
                    .mouse_clicked(res, input.mouse_x_px, input.mouse_y_px, 0);
                if let Some(clicked_action) = rename_world_click_at(res, state, input.mouse_x_px, input.mouse_y_px) {
                    if !matches!(clicked_action, RenameWorldAction::FocusField) {
                        self.menu_audio.play_ui_click();
                    }
                    menu_action = Some(clicked_action);
                }
            }
        }
        let dir_clone = world_dir.clone();
        let batches = build_rename_world_screen(res, state, input.mouse_x_px, input.mouse_y_px, self.elapsed_secs);
        match menu_action {
            Some(RenameWorldAction::Rename(new_name)) => {
                let lvl_path = dir_clone.join("level.dat");
                let result = valkyria_region::read_level_dat_from_world_dir(&dir_clone).and_then(|mut level| {
                    level.level_name = new_name;
                    save_level_dat(&lvl_path, &level)
                });
                match result {
                    Ok(()) => self.open_select_world(),
                    Err(error) => self.world_io_error("rename world", error),
                }
            }
            Some(RenameWorldAction::Cancel) => {
                self.open_select_world();
            }
            Some(RenameWorldAction::FocusField) | None => {}
        }
        batches
    }
}
