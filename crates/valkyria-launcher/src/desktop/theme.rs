//! Launcher colors. Keep the game and its overlay preferences independent.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Theme {
    #[default]
    System,
    #[serde(alias = "winter")]
    Violet,
    Black,
    Light,
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub sub: Color32,
    pub accent: Color32,
    pub purple: Color32,
    pub primary: Color32,
    pub on_primary: Color32,
    pub red: Color32,
    pub green: Color32,
    pub field: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub light: bool,
}
impl Theme {
    pub(crate) fn resolve(self, system: Option<egui::Theme>) -> Self {
        match (self, system) {
            (Self::System, Some(egui::Theme::Light)) => Self::Light,
            (Self::System, _) => Self::Violet,
            (manual, _) => manual,
        }
    }
    pub(super) fn colors(self) -> Palette {
        let c = Color32::from_rgb;
        use valkyria_ui::menus::TitleTheme;
        let shared = match self {
            Self::Violet | Self::System => TitleTheme::Violet,
            Self::Black => TitleTheme::Black,
            Self::Light => TitleTheme::Light,
        }
        .launcher_colors();
        let rgb = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
        match self {
            Self::Violet | Self::System => Palette {
                bg: rgb(shared.background),
                panel: rgb(shared.card),
                surface: c(34, 31, 47),
                line: c(51, 46, 68),
                ink: INK,
                sub: c(179, 174, 199),
                accent: rgb(shared.accent),
                purple: c(116, 76, 237),
                primary: c(111, 70, 226),
                on_primary: Color32::WHITE,
                red: RED,
                green: GREEN,
                field: rgb(shared.sidebar),
                hover: c(48, 45, 68),
                selected: c(49, 36, 82),
                light: false,
            },
            Self::Black => Palette {
                bg: rgb(shared.background),
                panel: rgb(shared.card),
                surface: c(33, 33, 37),
                line: c(47, 47, 51),
                ink: c(247, 247, 249),
                sub: c(172, 172, 181),
                accent: rgb(shared.accent),
                purple: c(125, 94, 242),
                primary: c(213, 199, 255),
                on_primary: c(21, 14, 34),
                red: c(255, 144, 149),
                green: c(108, 227, 175),
                field: rgb(shared.sidebar),
                hover: c(42, 42, 47),
                selected: c(45, 40, 67),
                light: false,
            },
            Self::Light => Palette {
                bg: rgb(shared.background),
                panel: rgb(shared.card),
                surface: c(232, 233, 241),
                line: c(213, 215, 228),
                ink: c(27, 27, 42),
                sub: c(85, 89, 110),
                accent: rgb(shared.accent),
                purple: c(94, 59, 201),
                primary: c(41, 28, 76),
                on_primary: Color32::WHITE,
                red: c(176, 45, 67),
                green: c(16, 119, 80),
                field: rgb(shared.sidebar),
                hover: c(230, 229, 245),
                selected: c(226, 220, 253),
                light: true,
            },
        }
    }
    pub fn install(self, ctx: &Context) {
        let resolved = self.resolve(ctx.system_theme());
        let key = Id::new("valk_theme");
        if ctx.data(|d| d.get_temp::<Theme>(key)) == Some(resolved) {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(key, resolved));
        let p = resolved.colors();
        ctx.set_theme(if p.light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        });
        let mut v = if p.light {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        v.panel_fill = p.bg;
        v.window_fill = p.panel;
        v.window_rounding = Rounding::same(14.);
        v.extreme_bg_color = p.field;
        v.override_text_color = Some(p.ink);
        v.faint_bg_color = p.surface;
        v.selection.bg_fill = p.selected;
        v.selection.stroke = Stroke::new(1_f32, p.accent);
        v.hyperlink_color = p.accent;
        for (w, fill, border) in [
            (&mut v.widgets.noninteractive, p.panel, p.line),
            (&mut v.widgets.inactive, p.surface, p.line),
            (&mut v.widgets.hovered, p.hover, p.accent),
            (&mut v.widgets.active, p.selected, p.accent),
            (&mut v.widgets.open, p.selected, p.line),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1_f32, border);
            w.fg_stroke = Stroke::new(1.4_f32, p.ink);
            w.rounding = Rounding::same(9.);
        }
        ctx.set_visuals(v);
    }
}
pub(super) fn current(ctx: &Context) -> Theme {
    ctx.data(|d| d.get_temp::<Theme>(Id::new("valk_theme")))
        .unwrap_or(Theme::Violet)
}
pub(super) fn palette(ui: &Ui) -> Palette {
    current(ui.ctx()).colors()
}

impl Desktop {
    pub(super) fn change_appearance(
        &mut self,
        ctx: &Context,
        value: Theme,
        snowfall: bool,
        holiday: bool,
        follow: bool,
        night: bool,
        minimal: bool,
    ) {
        let old = &self.session.cfg;
        if (value, snowfall, holiday, follow, night, minimal)
            == (
                old.theme,
                old.snowfall,
                old.holiday_background,
                old.match_game_scene,
                old.night_background,
                old.minimal_background,
            )
        {
            return;
        }
        let previous = old.clone();
        self.session.cfg.theme = value;
        self.session.cfg.snowfall = snowfall;
        self.session.cfg.holiday_background = holiday;
        self.session.cfg.match_game_scene = follow;
        self.session.cfg.night_background = night;
        self.session.cfg.minimal_background = minimal;
        if self.preview.is_none()
            && let Err(e) = self.session.save()
        {
            self.session.cfg = previous;
            self.session.error(e);
            return;
        }
        self.draft.theme = value;
        self.draft.snowfall = snowfall;
        self.draft.holiday_background = holiday;
        self.draft.match_game_scene = follow;
        self.draft.night_background = night;
        self.draft.minimal_background = minimal;
        value.install(ctx);
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_theme_tracks_native_changes_in_an_open_window() {
        let ctx = Context::default();
        for (requested, system, want) in [
            (Theme::System, egui::Theme::Light, Theme::Light),
            (Theme::System, egui::Theme::Dark, Theme::Violet),
            (Theme::Black, egui::Theme::Light, Theme::Black),
            (Theme::System, egui::Theme::Light, Theme::Light),
        ] {
            let _ = ctx.run(
                RawInput {
                    system_theme: Some(system),
                    ..Default::default()
                },
                |ctx| {
                    requested.install(ctx);
                    assert_eq!(current(ctx), want);
                    assert_eq!(ctx.style().visuals.dark_mode, !want.colors().light);
                },
            );
        }
    }

    #[test]
    fn first_launch_follows_the_game_with_snow_and_player_skin() {
        let cfg = LauncherConfig::default();
        assert_eq!(cfg.theme, Theme::Black);
        assert!(cfg.snowfall && cfg.holiday_background && cfg.animate_background);
        assert!(!cfg.minimal_background && cfg.match_game_scene);
        assert!(cfg.show_character && cfg.use_player_skin);
        assert!(!cfg.low_memory_mode && !cfg.weak_gpu_mode && !cfg.discord_rpc);
        assert!(cfg.active_account_id.is_none() && cfg.servers.is_empty());
    }

    #[test]
    fn system_follows_windows_and_manual_choice_wins() {
        let fresh: LauncherConfig = serde_json::from_str(r#"{"theme":"system"}"#).unwrap();
        assert_eq!(fresh.theme, Theme::System);
        assert!(fresh.snowfall);
        assert_eq!(fresh.theme.resolve(Some(egui::Theme::Light)), Theme::Light);
        assert_eq!(fresh.theme.resolve(Some(egui::Theme::Dark)), Theme::Violet);
        assert_eq!(Theme::Black.resolve(Some(egui::Theme::Light)), Theme::Black);
        assert_ne!(Theme::Black.colors().primary, Theme::Light.colors().primary);
    }
}
