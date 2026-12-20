//! Create New World (`GuiCreateWorld.java`)

use super::{
    DISALLOWED_SAVE_DIR_CHARS, DISALLOWED_WORLD_FILENAMES, FONT_LINE_HEIGHT, LABEL_GRAY_COLOR, WHITE,
    push_label_text, wrap_text_to_width,
};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_options_bg_tiled_region;
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_text};
use crate::debug_and_widgets::{GuiTextField, TextFieldKey};
use crate::i18n_bridge::tr;
use crate::screens::{BUTTON_HEIGHT, ScreenDrawBatches, ScreenTexture, mouse_to_gui, push_screen_text};
use crate::vanilla_hud::ScaledResolution;

/// Cyclable gamemode options on the vanilla 1.8.9 `GuiCreateWorld` screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CreateWorldGameMode {
    #[default]
    Survival,
    Hardcore,
    Creative,
}

impl CreateWorldGameMode {
    /// Cycles `Survival -> Hardcore -> Creative -> Survival` (`GuiCreateWorld.java:209-241`).
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Survival => Self::Hardcore,
            Self::Hardcore => Self::Creative,
            Self::Creative => Self::Survival,
        }
    }

    /// Exact vanilla button display string (`"Game Mode: Survival"` / `"Hardcore"` / `"Creative"`).
    #[inline]
    pub const fn button_label(self) -> &'static str {
        match self {
            Self::Survival => "Game Mode: Survival",
            Self::Hardcore => "Game Mode: Hardcore",
            Self::Creative => "Game Mode: Creative",
        }
    }

    /// Exact vanilla 2-line gamemode description (`en_US.lang`).
    #[inline]
    pub const fn description_lines(self) -> (&'static str, &'static str) {
        match self {
            Self::Survival => (
                "Search for resources, crafting, gain",
                "levels, health and hunger",
            ),
            Self::Hardcore => (
                "Same as survival mode, locked at hardest",
                "difficulty, and one life only",
            ),
            Self::Creative => (
                "Unlimited resources, free flying and",
                "destroy blocks instantly",
            ),
        }
    }
}

/// Cyclable world generator types on `GuiCreateWorld` (`WorldType.java:5-11`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CreateWorldType {
    #[default]
    Default,
    Superflat,
    LargeBiomes,
    Amplified,
    Customized,
}

impl CreateWorldType {
    /// Cycles `Default -> Superflat -> LargeBiomes -> Amplified -> Customized -> Default`.
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Default => Self::Superflat,
            Self::Superflat => Self::LargeBiomes,
            Self::LargeBiomes => Self::Amplified,
            Self::Amplified => Self::Customized,
            Self::Customized => Self::Default,
        }
    }

    /// Exact vanilla button display string (`selectWorld.mapType` + `generator.*`).
    #[inline]
    pub const fn button_label(self) -> &'static str {
        match self {
            Self::Default => "World Type: Default",
            Self::Superflat => "World Type: Superflat",
            Self::LargeBiomes => "World Type: Large Biomes",
            Self::Amplified => "World Type: AMPLIFIED",
            Self::Customized => "World Type: Customized",
        }
    }

    /// Optional world-type info notice rendered below the World Type button (`WorldType.java:8`).
    #[inline]
    pub const fn info_notice(self) -> Option<&'static str> {
        match self {
            Self::Amplified => Some("Notice: Just for fun, requires beefy computer"),
            _ => None,
        }
    }

    /// Returns `true` if vanilla shows the `"Customize"` button for this world type.
    #[inline]
    pub const fn is_customizable(self) -> bool {
        matches!(self, Self::Superflat | Self::Customized)
    }
}

/// Exact vanilla 1.8.9 `GuiCreateWorld` buttons (`GuiCreateWorld.java:83-96`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CreateWorldButton {
    /// `id = 0` — `"Create New World"` (`(sw/2 - 155, sh - 28, 150, 20)`).
    CreateWorld,
    /// `id = 1` — `"Cancel"` (`(sw/2 + 5, sh - 28, 150, 20)`).
    Cancel,
    /// `id = 2` — `"Game Mode: ..."` (`(sw/2 - 75, 115, 150, 20)`).
    GameMode,
    /// `id = 3` — `"More World Options..."` / `"Done"` (`(sw/2 - 75, 187, 150, 20)`).
    MoreWorldOptions,
    /// `id = 4` — `"Generate Structures: ON/OFF"` (`(sw/2 - 155, 100, 150, 20)`).
    GenerateStructures,
    /// `id = 5` — `"World Type: ..."` (`(sw/2 + 5, 100, 150, 20)`).
    WorldType,
    /// `id = 6` — `"Allow Cheats: ON/OFF"` (`(sw/2 - 155, 151, 150, 20)`).
    AllowCheats,
    /// `id = 7` — `"Bonus Chest: ON/OFF"` (`(sw/2 + 5, 151, 150, 20)`).
    BonusChest,
    /// `id = 8` — `"Customize"` (`(sw/2 + 5, 120, 150, 20)`).
    CustomizeType,
}

const CREATE_WORLD_BUTTONS: [CreateWorldButton; 9] = [
    CreateWorldButton::CreateWorld,
    CreateWorldButton::Cancel,
    CreateWorldButton::GameMode,
    CreateWorldButton::MoreWorldOptions,
    CreateWorldButton::GenerateStructures,
    CreateWorldButton::WorldType,
    CreateWorldButton::AllowCheats,
    CreateWorldButton::BonusChest,
    CreateWorldButton::CustomizeType,
];

impl CreateWorldButton {
    /// Exact vanilla 1.8.9 `GuiButton.id` (`GuiCreateWorld.java:83-96`).
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::CreateWorld => 0,
            Self::Cancel => 1,
            Self::GameMode => 2,
            Self::MoreWorldOptions => 3,
            Self::GenerateStructures => 4,
            Self::WorldType => 5,
            Self::AllowCheats => 6,
            Self::BonusChest => 7,
            Self::CustomizeType => 8,
        }
    }
}

/// Snapshot of finalized world settings emitted when `"Create New World"` is clicked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateWorldConfig {
    pub world_name: String,
    pub save_dir_name: String,
    pub seed_text: String,
    /// `Some(seed)` when the user entered a non-empty seed, `None` for a random seed.
    pub parsed_seed: Option<i64>,
    pub game_mode: CreateWorldGameMode,
    pub generate_structures: bool,
    pub world_type: CreateWorldType,
    pub allow_cheats: bool,
    pub bonus_chest: bool,
}

/// Interactive actions returned by [`CreateWorldState::handle_mouse_click`] / [`CreateWorldState::handle_enter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateWorldAction {
    CreateWorld(CreateWorldConfig),
    Cancel,
    ToggleMoreOptions(bool),
    CycleGameMode(CreateWorldGameMode),
    ToggleGenerateStructures(bool),
    CycleWorldType(CreateWorldType),
    ToggleAllowCheats(bool),
    ToggleBonusChest(bool),
    CustomizeWorldType,
}

/// Interactive state for the vanilla 1.8.9 `GuiCreateWorld` screen.
#[derive(Clone, Debug, PartialEq)]
pub struct CreateWorldState {
    pub world_name_field: GuiTextField,
    pub world_seed_field: GuiTextField,
    pub save_dir_name: String,
    pub game_mode: CreateWorldGameMode,
    pub in_more_world_options: bool,
    pub generate_structures: bool,
    pub world_type: CreateWorldType,
    pub allow_cheats: bool,
    pub allow_cheats_set_by_user: bool,
    pub bonus_chest: bool,
}

impl Default for CreateWorldState {
    fn default() -> Self {
        Self::new()
    }
}

impl CreateWorldState {
    /// Creates a fresh `GuiCreateWorld` state matching vanilla defaults (`"New World"`, Survival,
    /// structures ON, cheats OFF, bonus chest OFF, Default world type).
    pub fn new() -> Self {
        let mut world_name_field = GuiTextField::new(9, 0, 60, 200, 20);
        world_name_field.set_text("New World");
        world_name_field.set_focused(true);

        let world_seed_field = GuiTextField::new(10, 0, 60, 200, 20);

        let mut state = Self {
            world_name_field,
            world_seed_field,
            save_dir_name: "New World".to_string(),
            game_mode: CreateWorldGameMode::Survival,
            in_more_world_options: false,
            generate_structures: true,
            world_type: CreateWorldType::Default,
            allow_cheats: false,
            allow_cheats_set_by_user: false,
            bonus_chest: false,
        };
        state.recalc_save_dir_name(&[]);
        state
    }

    /// Synchronizes both `GuiTextField` screen coordinates to `res` (`GuiCreateWorld.java:97, 100`).
    pub fn sync_layout(&mut self, res: ScaledResolution) {
        let rect = create_world_field_rect(res);
        self.world_name_field.set_gui_rect(rect);
        self.world_seed_field.set_gui_rect(rect);
    }

    /// Recomputes `save_dir_name` from `world_name_field` using exact vanilla sanitization.
    pub fn recalc_save_dir_name(&mut self, existing_folders: &[&str]) {
        self.save_dir_name = sanitize_save_dir_name(self.world_name_field.text(), existing_folders);
    }

    /// Returns `true` when Hardcore mode is currently active.
    #[inline]
    pub const fn is_hardcore(&self) -> bool {
        matches!(self.game_mode, CreateWorldGameMode::Hardcore)
    }

    /// Returns whether `button` is currently visible (`GuiCreateWorld.java:293-322`).
    #[inline]
    pub const fn is_button_visible(&self, button: CreateWorldButton) -> bool {
        match button {
            CreateWorldButton::CreateWorld
            | CreateWorldButton::Cancel
            | CreateWorldButton::MoreWorldOptions => true,
            CreateWorldButton::GameMode => !self.in_more_world_options,
            CreateWorldButton::GenerateStructures => {
                self.in_more_world_options && !matches!(self.world_type, CreateWorldType::Customized)
            }
            CreateWorldButton::WorldType
            | CreateWorldButton::AllowCheats
            | CreateWorldButton::BonusChest => self.in_more_world_options,
            CreateWorldButton::CustomizeType => {
                self.in_more_world_options && self.world_type.is_customizable()
            }
        }
    }

    /// Returns whether `button` is currently enabled (`GuiCreateWorld.java:217-240, 346`).
    #[inline]
    pub fn is_button_enabled(&self, button: CreateWorldButton) -> bool {
        if !self.is_button_visible(button) {
            return false;
        }
        match button {
            CreateWorldButton::CreateWorld => !self.world_name_field.text().is_empty(),
            CreateWorldButton::AllowCheats | CreateWorldButton::BonusChest => !self.is_hardcore(),
            _ => true,
        }
    }

    /// Returns the exact vanilla 1.8.9 display label for `button` (`GuiCreateWorld.java:121-146, 325-329`).
    pub fn button_label(&self, button: CreateWorldButton) -> &'static str {
        match button {
            CreateWorldButton::CreateWorld => "Create New World",
            CreateWorldButton::Cancel => "Cancel",
            CreateWorldButton::GameMode => self.game_mode.button_label(),
            CreateWorldButton::MoreWorldOptions => {
                if self.in_more_world_options {
                    "Done"
                } else {
                    "More World Options..."
                }
            }
            CreateWorldButton::GenerateStructures => {
                if self.generate_structures {
                    "Generate Structures: ON"
                } else {
                    "Generate Structures: OFF"
                }
            }
            CreateWorldButton::WorldType => self.world_type.button_label(),
            CreateWorldButton::AllowCheats => {
                if self.allow_cheats && !self.is_hardcore() {
                    "Allow Cheats: ON"
                } else {
                    "Allow Cheats: OFF"
                }
            }
            CreateWorldButton::BonusChest => {
                if self.bonus_chest && !self.is_hardcore() {
                    "Bonus Chest: ON"
                } else {
                    "Bonus Chest: OFF"
                }
            }
            CreateWorldButton::CustomizeType => "Customize",
        }
    }

    /// Cycles gamemode with exact vanilla side effects on `allow_cheats` & Hardcore lockouts.
    pub fn cycle_game_mode(&mut self) -> CreateWorldGameMode {
        self.game_mode = self.game_mode.next();
        if !self.allow_cheats_set_by_user {
            self.allow_cheats = matches!(self.game_mode, CreateWorldGameMode::Creative);
        }
        self.game_mode
    }

    /// Toggles `"More World Options..."` view and updates field focus cleanly.
    pub fn toggle_more_world_options(&mut self) -> bool {
        self.in_more_world_options = !self.in_more_world_options;
        self.world_name_field.set_focused(!self.in_more_world_options);
        self.world_seed_field.set_focused(self.in_more_world_options);
        self.in_more_world_options
    }

    /// Produces a [`CreateWorldConfig`] snapshot from the current UI fields.
    pub fn to_config(&self) -> CreateWorldConfig {
        let hardcore = self.is_hardcore();
        let seed_text = self.world_seed_field.text().to_string();
        CreateWorldConfig {
            world_name: self.world_name_field.text().trim().to_string(),
            save_dir_name: self.save_dir_name.clone(),
            parsed_seed: parse_world_seed(&seed_text),
            seed_text,
            game_mode: self.game_mode,
            generate_structures: self.generate_structures,
            world_type: self.world_type,
            allow_cheats: self.allow_cheats && !hardcore,
            bonus_chest: self.bonus_chest && !hardcore,
        }
    }

    /// Handles a typed character in whichever text field is currently visible & focused.
    pub fn handle_char(&mut self, ch: char, existing_folders: &[&str]) -> bool {
        if self.in_more_world_options {
            self.world_seed_field.handle_char(ch)
        } else {
            let changed = self.world_name_field.handle_char(ch);
            if changed {
                self.recalc_save_dir_name(existing_folders);
            }
            changed
        }
    }

    /// Handles a navigation/editing key in whichever text field is currently visible & focused.
    pub fn handle_key(
        &mut self,
        key: TextFieldKey,
        shift: bool,
        ctrl: bool,
        existing_folders: &[&str],
    ) -> bool {
        if self.in_more_world_options {
            self.world_seed_field.handle_key(key, shift, ctrl)
        } else {
            let consumed = self.world_name_field.handle_key(key, shift, ctrl);
            if consumed {
                self.recalc_save_dir_name(existing_folders);
            }
            consumed
        }
    }

    /// Handles pressing Enter (`GuiCreateWorld.java:342-344`): creates the world if enabled.
    pub fn handle_enter(&self) -> Option<CreateWorldAction> {
        if self.is_button_enabled(CreateWorldButton::CreateWorld) {
            Some(CreateWorldAction::CreateWorld(self.to_config()))
        } else {
            None
        }
    }

    /// Handles a left mouse click at physical display pixel `(mouse_x_px, mouse_y_px)`.
    pub fn handle_mouse_click(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<CreateWorldAction> {
        self.sync_layout(res);

        // Update active text box focus/cursor (`GuiCreateWorld.java:353-357`)
        if self.in_more_world_options {
            self.world_seed_field
                .mouse_clicked(res, mouse_x_px, mouse_y_px, 0);
        } else {
            self.world_name_field
                .mouse_clicked(res, mouse_x_px, mouse_y_px, 0);
        }

        let btn = create_world_button_at(res, self, mouse_x_px, mouse_y_px)?;
        if !self.is_button_enabled(btn) {
            return None;
        }

        match btn {
            CreateWorldButton::CreateWorld => {
                Some(CreateWorldAction::CreateWorld(self.to_config()))
            }
            CreateWorldButton::Cancel => Some(CreateWorldAction::Cancel),
            CreateWorldButton::GameMode => {
                Some(CreateWorldAction::CycleGameMode(self.cycle_game_mode()))
            }
            CreateWorldButton::MoreWorldOptions => {
                Some(CreateWorldAction::ToggleMoreOptions(self.toggle_more_world_options()))
            }
            CreateWorldButton::GenerateStructures => {
                self.generate_structures = !self.generate_structures;
                Some(CreateWorldAction::ToggleGenerateStructures(
                    self.generate_structures,
                ))
            }
            CreateWorldButton::WorldType => {
                self.world_type = self.world_type.next();
                Some(CreateWorldAction::CycleWorldType(self.world_type))
            }
            CreateWorldButton::AllowCheats => {
                self.allow_cheats_set_by_user = true;
                self.allow_cheats = !self.allow_cheats;
                Some(CreateWorldAction::ToggleAllowCheats(self.allow_cheats))
            }
            CreateWorldButton::BonusChest => {
                self.bonus_chest = !self.bonus_chest;
                Some(CreateWorldAction::ToggleBonusChest(self.bonus_chest))
            }
            CreateWorldButton::CustomizeType => Some(CreateWorldAction::CustomizeWorldType),
        }
    }
}

/// Exact vanilla `GuiCreateWorld.calcSaveDirName` + `getUncollidingSaveDirName`
/// (`GuiCreateWorld.java:107-119, 148-162`).
pub fn sanitize_save_dir_name(raw_name: &str, existing_folders: &[&str]) -> String {
    let mut name = raw_name.trim().to_string();
    for &bad in DISALLOWED_SAVE_DIR_CHARS {
        if name.contains(bad) {
            name = name.replace(bad, "_");
        }
    }
    if name.is_empty() {
        name = "World".to_string();
    }
    name = name.replace(['.', '/', '"'], "_");
    for &reserved in DISALLOWED_WORLD_FILENAMES {
        if name.eq_ignore_ascii_case(reserved) {
            name = format!("_{name}_");
        }
    }
    while existing_folders.iter().any(|&f| f == name) {
        name.push('-');
    }
    name
}

/// Parses a world seed string matching `GuiCreateWorld.java:183-192`
/// (64-bit decimal integer if non-zero, otherwise Java `String.hashCode()` for non-empty strings).
pub fn parse_world_seed(raw: &str) -> Option<i64> {
    if raw.is_empty() {
        return None;
    }
    if let Ok(parsed) = raw.parse::<i64>() {
        if parsed != 0 {
            return Some(parsed);
        }
        return None;
    }
    // Exact Java `String.hashCode()` over UTF-16 code units
    let mut hash: i32 = 0;
    for unit in raw.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(unit as i32);
    }
    Some(hash as i64)
}

/// Returns `(x, y, width, height)` for the active `GuiTextField` in `GuiCreateWorld`
/// (`GuiCreateWorld.java:97, 100`: `(sw / 2 - 100, 60, 200, 20)`).
#[inline]
pub const fn create_world_field_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    ((res.scaled_width as i32) / 2 - 100, 60, 200, 20)
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a `GuiCreateWorld` button
/// (`GuiCreateWorld.java:83-96`).
#[inline]
pub const fn create_world_button_rect(
    res: ScaledResolution,
    button: CreateWorldButton,
) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let gui_height = res.scaled_height as i32;
    match button {
        CreateWorldButton::CreateWorld => (gui_center_x - 155, gui_height - 28, 150, BUTTON_HEIGHT),
        CreateWorldButton::Cancel => (gui_center_x + 5, gui_height - 28, 150, BUTTON_HEIGHT),
        CreateWorldButton::GameMode => (gui_center_x - 75, 115, 150, BUTTON_HEIGHT),
        CreateWorldButton::MoreWorldOptions => (gui_center_x - 75, 187, 150, BUTTON_HEIGHT),
        CreateWorldButton::GenerateStructures => (gui_center_x - 155, 100, 150, BUTTON_HEIGHT),
        CreateWorldButton::WorldType => (gui_center_x + 5, 100, 150, BUTTON_HEIGHT),
        CreateWorldButton::AllowCheats => (gui_center_x - 155, 151, 150, BUTTON_HEIGHT),
        CreateWorldButton::BonusChest => (gui_center_x + 5, 151, 150, BUTTON_HEIGHT),
        CreateWorldButton::CustomizeType => (gui_center_x + 5, 120, 150, BUTTON_HEIGHT),
    }
}

/// Hit-tests visible `GuiCreateWorld` buttons at physical pixel `(mouse_x_px, mouse_y_px)`.
pub fn create_world_button_at(
    res: ScaledResolution,
    state: &CreateWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<CreateWorldButton> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for button in CREATE_WORLD_BUTTONS {
        if !state.is_button_visible(button) {
            continue;
        }
        let (bx, by, bw, bh) = create_world_button_rect(res, button);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(button);
        }
    }
    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiCreateWorld` draw batches.
pub fn build_create_world_screen(
    res: ScaledResolution,
    state: &CreateWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    elapsed_secs: f64,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_create_world_screen_into(&mut out, res, state, mouse_x_px, mouse_y_px, elapsed_secs);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 `GuiCreateWorld` draw batches into `out`.
pub fn build_create_world_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &CreateWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    elapsed_secs: f64,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let half_w = gui_width / 2;
    let gui_scale = res.scale_factor as f32;
    let hovered_btn = create_world_button_at(res, state, mouse_x_px, mouse_y_px);

    // 1. Real tiled `options_background.png` backdrop (`64/255` tint)
    push_options_bg_tiled_region(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        0,
        gui_width,
        gui_height,
        gui_scale,
        false,
    );

    // 2. Active `GuiTextField` aligned to exact vanilla `(sw/2 - 100, 60, 200, 20)`
    let field = if state.in_more_world_options { &state.world_seed_field } else { &state.world_name_field };
    field.render_at(out, res, create_world_field_rect(res), elapsed_secs);

    // 3. Visible vanilla `widgets.png` buttons
    {
        let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
        for button in CREATE_WORLD_BUTTONS {
            if !state.is_button_visible(button) {
                continue;
            }
            let (bx, by, bw, bh) = create_world_button_rect(res, button);
            let enabled = state.is_button_enabled(button);
            let hovered = hovered_btn == Some(button);
            push_vanilla_button_bg(widgets, bx, by, bw, bh, button_uv(enabled, hovered), gui_scale);
        }
    }

    // 4. Title, labels, descriptions, and button text (localized, ASCII + Cyrillic)
    let title = tr("selectWorld.create", "Create New World");
    push_centered_text(out, half_w, 30, &title, WHITE, gui_scale);

    if state.in_more_world_options {
        let enter_seed = tr("selectWorld.enterSeed", "Seed for the World Generator");
        let seed_info = tr("selectWorld.seedInfo", "Leave blank for a random seed");
        push_label_text(out, half_w - 100, 47, &enter_seed, LABEL_GRAY_COLOR, gui_scale);
        push_label_text(out, half_w - 100, 85, &seed_info, LABEL_GRAY_COLOR, gui_scale);
        if state.is_button_visible(CreateWorldButton::GenerateStructures) {
            let structures_info = tr("selectWorld.mapFeatures.info", "Villages, dungeons etc");
            push_label_text(out, half_w - 150, 122, &structures_info, LABEL_GRAY_COLOR, gui_scale);
        }
        if state.is_button_visible(CreateWorldButton::AllowCheats) {
            let cheats_info = tr(
                "selectWorld.allowCommands.info",
                "Commands like /gamemode, /xp",
            );
            push_label_text(out, half_w - 150, 172, &cheats_info, LABEL_GRAY_COLOR, gui_scale);
        }
        if let Some(notice_fallback) = state.world_type.info_notice() {
            let notice = tr("generator.amplified.info", notice_fallback);
            let (mt_x, mt_y, mt_w, _) =
                create_world_button_rect(res, CreateWorldButton::WorldType);
            let wrapped = wrap_text_to_width(&notice, mt_w);
            for (line_idx, line) in wrapped.iter().enumerate() {
                push_screen_text(
                    out,
                    ((mt_x + 2) as f32) * gui_scale,
                    ((mt_y + 22 + (line_idx as i32) * FONT_LINE_HEIGHT) as f32) * gui_scale,
                    gui_scale,
                    line,
                    LABEL_GRAY_COLOR,
                    false,
                );
            }
        }
    } else {
        let enter_name = tr("selectWorld.enterName", "World Name");
        push_label_text(out, half_w - 100, 47, &enter_name, LABEL_GRAY_COLOR, gui_scale);
        let folder_prefix = tr("selectWorld.resultFolder", "Will be saved in:");
        let folder_line = format!("{folder_prefix} {}", state.save_dir_name);
        push_label_text(out, half_w - 100, 85, &folder_line, LABEL_GRAY_COLOR, gui_scale);
        let (desc1_fb, desc2_fb) = state.game_mode.description_lines();
        let (k1, k2) = match state.game_mode {
            CreateWorldGameMode::Survival => (
                "selectWorld.gameMode.survival.line1",
                "selectWorld.gameMode.survival.line2",
            ),
            CreateWorldGameMode::Hardcore => (
                "selectWorld.gameMode.hardcore.line1",
                "selectWorld.gameMode.hardcore.line2",
            ),
            CreateWorldGameMode::Creative => (
                "selectWorld.gameMode.creative.line1",
                "selectWorld.gameMode.creative.line2",
            ),
        };
        let desc1 = tr(k1, desc1_fb);
        let desc2 = tr(k2, desc2_fb);
        push_label_text(out, half_w - 100, 137, &desc1, LABEL_GRAY_COLOR, gui_scale);
        push_label_text(out, half_w - 100, 149, &desc2, LABEL_GRAY_COLOR, gui_scale);
    }

    let on_text = tr("options.on", "ON");
    let off_text = tr("options.off", "OFF");
    for button in CREATE_WORLD_BUTTONS {
        if !state.is_button_visible(button) {
            continue;
        }
        let (bx, by, bw, bh) = create_world_button_rect(res, button);
        let enabled = state.is_button_enabled(button);
        let hovered = hovered_btn == Some(button);
        let label = match button {
            CreateWorldButton::CreateWorld => tr("selectWorld.create", state.button_label(button)),
            CreateWorldButton::Cancel => tr("gui.cancel", state.button_label(button)),
            CreateWorldButton::CustomizeType => {
                tr("selectWorld.customizeType", state.button_label(button))
            }
            CreateWorldButton::MoreWorldOptions => {
                if state.in_more_world_options {
                    tr("gui.done", state.button_label(button))
                } else {
                    tr("selectWorld.moreWorldOptions", state.button_label(button))
                }
            }
            CreateWorldButton::GameMode => {
                let prefix = tr("selectWorld.gameMode", "Game Mode");
                let val = match state.game_mode {
                    CreateWorldGameMode::Survival => tr("selectWorld.gameMode.survival", "Survival"),
                    CreateWorldGameMode::Hardcore => tr("selectWorld.gameMode.hardcore", "Hardcore"),
                    CreateWorldGameMode::Creative => tr("selectWorld.gameMode.creative", "Creative"),
                };
                std::borrow::Cow::Owned(format!("{prefix}: {val}"))
            }
            CreateWorldButton::GenerateStructures => {
                let prefix = tr("selectWorld.mapFeatures", "Generate Structures");
                let val = if state.generate_structures {
                    &on_text
                } else {
                    &off_text
                };
                std::borrow::Cow::Owned(format!("{prefix}: {val}"))
            }
            CreateWorldButton::WorldType => {
                let prefix = tr("selectWorld.mapType", "World Type:");
                let val = match state.world_type {
                    CreateWorldType::Default => tr("generator.default", "Default"),
                    CreateWorldType::Superflat => tr("generator.flat", "Superflat"),
                    CreateWorldType::LargeBiomes => tr("generator.largeBiomes", "Large Biomes"),
                    CreateWorldType::Amplified => tr("generator.amplified", "AMPLIFIED"),
                    CreateWorldType::Customized => tr("generator.customized", "Customized"),
                };
                std::borrow::Cow::Owned(format!("{prefix} {val}"))
            }
            CreateWorldButton::AllowCheats => {
                let prefix = tr("selectWorld.allowCommands", "Allow Cheats");
                let val = if state.allow_cheats && !state.is_hardcore() {
                    &on_text
                } else {
                    &off_text
                };
                std::borrow::Cow::Owned(format!("{prefix}: {val}"))
            }
            CreateWorldButton::BonusChest => {
                let prefix = tr("selectWorld.bonusItems", "Bonus Chest");
                let val = if state.bonus_chest && !state.is_hardcore() {
                    &on_text
                } else {
                    &off_text
                };
                std::borrow::Cow::Owned(format!("{prefix}: {val}"))
            }
        };
        push_centered_button_label(
            out,
            bx,
            by,
            bw,
            bh,
            &label,
            button_text_color(enabled, hovered),
            gui_scale,
        );
    }

    out.prune_empty();
}
