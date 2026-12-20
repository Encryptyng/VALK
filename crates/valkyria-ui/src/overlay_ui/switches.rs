//! Bind each switch to its stored value once. Painting, dirty markers,
//! click handling and animation slots all use the same declaration.

use crate::overlay_state::ModConfig;
use crate::overlay_state::OverlayPrefs;

macro_rules! switch_fields {
    ($name:ident($config:ty) { $($field:ident => $($path:ident).+),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($field),+
        }

        impl $name {
            pub(super) const COUNT: usize = [$(Self::$field),+].len();
            #[cfg(test)]
            const ALL: [Self; Self::COUNT] = [$(Self::$field),+];

            pub(super) fn read(self, config: &$config) -> bool {
                match self {
                    $(Self::$field => config.$($path).+),+
                }
            }

            pub(super) fn toggle(self, config: &mut $config) {
                let value = match self {
                    $(Self::$field => &mut config.$($path).+),+
                };
                *value = !*value;
            }
        }
    };
}

switch_fields! {
    BoolField(ModConfig) {
        Celestial => custom.celestial,
        HideClouds => custom.hide_clouds,
        Timestamps => chat.timestamps,
        GroupRepeats => chat.group_repeats,
        TintParticles => effects.tint_particles,
        BowFov => animations.bow_fov,
        Enabled => enabled,
        ShowBg => style.show_bg,
        TextShadow => style.text_shadow,
        ShowMouse => keystrokes.show_mouse,
        ShowCps => keystrokes.show_cps,
        ShowSpace => keystrokes.show_space,
        ShowLabel => hud.show_label,
        ShowFacing => hud.show_facing,
        ClockSeconds => hud.clock_seconds,
        ShowStatusText => hud.show_status_text,
        SmoothZoom => zoom.smooth,
        ItemBounce => items.bounce,
        ItemSettle => items.settle,
        ClassicBlock => animations.classic_block,
        ClassicEat => animations.classic_eat,
        ClassicBow => animations.classic_bow,
        ClassicRod => animations.classic_rod,
        ArmorPercent => hud.armor_show_percent,
        ScoreboardHideNumbers => scoreboard.hide_numbers,
        ScoreboardHidden => scoreboard.hidden,
        ShowReach => hud.show_reach,
        ShowCombo => hud.show_combo,
    }
}

switch_fields! {
    PrefField(OverlayPrefs) {
        MinecraftText => minecraft_text,
        OverlayPixelText => overlay_pixel_text,
        ReduceMotion => reduce_motion,
        TabbedMenu => tabbed_menu,
        NativePin => native_pin,
        NativePreview => native_preview,
        DimBackdrop => dim_backdrop,
        StartInEditor => start_in_editor,
        Snapping => snapping,
        ShowHintPill => show_hint_pill,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay_state::{ModId, OverlayRuntime, OverlayTelemetry};
    use crate::overlay_ui::Motion;

    #[test]
    fn switch_bindings_toggle_only_their_own_value() {
        let config = ModConfig::default();
        for field in BoolField::ALL {
            let mut changed = config.clone();
            field.toggle(&mut changed);
            for other in BoolField::ALL {
                assert_eq!(other.read(&changed) != other.read(&config), field == other);
            }
            field.toggle(&mut changed);
            assert_eq!(changed, config);
        }

        let prefs = OverlayPrefs::default();
        for field in PrefField::ALL {
            let mut changed = prefs.clone();
            field.toggle(&mut changed);
            for other in PrefField::ALL {
                assert_eq!(other.read(&changed) != other.read(&prefs), field == other);
            }
        }
    }

    #[test]
    fn only_mod_switches_keep_animation_state_across_pages() {
        let mut motion = Motion::default();
        let mut runtime = OverlayRuntime::default();
        let telemetry = OverlayTelemetry::default();
        motion.advance(&runtime, &telemetry);
        for id in ModId::ALL {
            assert_eq!(motion.mod_switch(id, true), 1.0);
        }
        for field in BoolField::ALL {
            assert_eq!(motion.setting_switch(field, false), 0.0);
        }
        for field in PrefField::ALL {
            assert_eq!(motion.preference_switch(field, true), 1.0);
        }
        // Zero elapsed time keeps initialized slots stationary.
        runtime.active_mod_settings = Some(ModId::ItemCounter);
        motion.advance(&runtime, &telemetry);
        assert_eq!(motion.mod_switch(ModId::ItemCounter, false), 1.0);
        assert_eq!(motion.setting_switch(BoolField::ShowCombo, true), 1.0);
        assert_eq!(motion.preference_switch(PrefField::ShowHintPill, false), 0.0);
    }
}
