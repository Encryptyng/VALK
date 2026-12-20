//! Individual mod pages and the appearance options shared by HUD widgets.

use super::{
    BoolField, ColorField, HitAction, HitRegion, INK, INK_2, INK_3, OverlayUiState, RAISE_2, SegField, WHITE,
    counter, resize, studio,
};
use super::canvas::Canvas;
use super::icons::{IconKind, draw_icon, mod_icon};
use super::rows::SettingsRowCtx;
use super::widgets::{draw_pill_button, draw_switch_visual};
use crate::overlay_state::{ModConfig, ModId, OverlayRuntime, OverlayTelemetry, SliderTarget};
use crate::screens::ScreenTexture;

use crate::customization::Adjustment;

pub(super) const ENABLED_HEIGHT: f32 = 62.;

pub(super) fn grouped(canvas: &Canvas<'_>, id: ModId) -> bool {
    canvas.modern_menu && !(id == ModId::Hotbar && canvas.modern_font.is_some()) && !id.meta().is_hud && !matches!(id, ModId::Crosshair | ModId::Nametags)
}

fn master_switch(
    canvas: &mut Canvas<'_>, rt: &OverlayRuntime, ui: &mut OverlayUiState, id: ModId,
    x: f32, mid: f32, dp: f32,
) {
    let level = ui.motion.mod_switch(id, rt.store.profile().get(id).enabled);
    draw_switch_visual(canvas, x, mid - 10. * dp, 36. * dp, 20. * dp, level, if id==ModId::Hotbar && rt.store.prefs.catalog_layout() {super::catalog::accent(rt)}else{super::native::accent(rt,1.)});
    ui.hits.push(HitRegion {
        x: x - 4. * dp, y: mid - 16. * dp, w: 44. * dp, h: 32. * dp, action: HitAction::ToggleMod(id),
    });
}

pub(super) fn enabled_row(
    canvas: &mut Canvas<'_>, rt: &OverlayRuntime, ui: &mut OverlayUiState, id: ModId,
    [x, y, w]: [f32; 3], dp: f32,
) {
    let left = x + 32. * dp;
    canvas.text(left, y + 11. * dp, 16. * dp, true, true, "Enabled", INK, false);
    canvas.text(left, y + 34. * dp, 13. * dp, false, true, id.meta().desc, INK_2, false);
    master_switch(canvas, rt, ui, id, x + w - 56. * dp, y + ENABLED_HEIGHT * dp * 0.5, dp);
}

/// Fixed controls share the page title row and stay outside the settings scroll clip.
pub(super) fn render_mod_header(
    canvas: &mut Canvas<'_>,
    rt: &OverlayRuntime,
    ui: &mut OverlayUiState,
    id: ModId,
    [x, y, w, h]: [f32; 4],
    [mx, my]: [f32; 2],
    dp: f32,
) {
    use crate::overlay_state::{KeybindSlot, pretty_key_name};
    let meta = id.meta();
    let accent = if id==ModId::Hotbar && rt.store.prefs.catalog_layout() {super::catalog::accent(rt)}else{super::native::accent(rt, 1.)};
    let modern = canvas.modern_menu;
    let mid = y + h * 0.5;
    let separate = grouped(canvas, id);
    let mut right = x + w;
    if !separate {
        master_switch(canvas, rt, ui, id, right - 36. * dp, mid, dp);
        right -= 40. * dp;
    }
    let mut button = |label: &str, icon, width: f32, active, action| {
        right -= (width + 8.) * dp;
        draw_pill_button(
            canvas, ui, right, mid - 17. * dp, width * dp, 34. * dp, icon, label,
            active, false, accent, super::native::accent(rt, 0.20), mx, my, dp, action,
        );
    };
    if id==ModId::Hotbar && modern {
        button("Reset", Some(IconKind::Reset), 89., false, HitAction::ResetMod(id));
    } else {
        button("Reset", None, 68., false, HitAction::ResetMod(id));
    }
    if meta.is_hud {
        button("Move HUD", Some(IconKind::Layout), 114., false, HitAction::JumpToModInEditor(id));
    }
    let slot = KeybindSlot::ModToggle(id);
    let capturing = rt.capturing_keybind == Some(slot);
    let bound = rt.keybind_value(slot);
    let key = if capturing {
        "Press key...".to_owned()
    } else if bound.is_empty() {
        "Keybind".to_owned()
    } else {
        pretty_key_name(bound)
    };
    button(&key, Some(IconKind::Keyboard), 132., capturing || !bound.is_empty(), HitAction::StartRebind(slot));

    let icon_x = x + 20. * dp;
    let tile = if modern { super::motion::alpha(accent, 0.14) } else { RAISE_2 };
    canvas.push_solid(|d| d.push_rounded_rect(x, mid - 20. * dp, 40. * dp, 40. * dp, if modern { 12. * dp } else { 0. }, tile));
    if modern && canvas.modern_font.is_some() {
        super::icons::symbol(canvas, super::icons::mod_symbol(id), icon_x, mid, 24. * dp, accent);
    } else {
        draw_icon(canvas, mod_icon(id), icon_x, mid, 22. * dp, INK);
    }
    let text_x = x + 52. * dp;
    if separate && !capturing {
        canvas.text(text_x, mid - 10.5 * dp, 21. * dp, true, true, meta.name, INK, false);
        return;
    }
    let desc = if capturing { "Press a key to toggle this mod. Esc cancels, Backspace clears." } else { meta.desc };
    let max_w = right - text_x - 10. * dp;
    let size = 13.5 * dp;
    let size = size * (max_w / canvas.measure(size, false, modern, desc).max(1.)).min(1.);
    canvas.text(text_x, mid - 21. * dp, 20. * dp, true, modern, meta.name, INK, false);
    canvas.text(text_x, mid + 5. * dp, size, false, modern, desc, if capturing { INK } else { INK_2 }, false);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_mod_settings(
    canvas: &mut Canvas<'_>,
    runtime: &OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    id: ModId,
    x: f32,
    y_top: f32,
    w: f32,
    y_bottom: f32,
    mouse_x: f32,
    mouse_y: f32,
    dp: f32,
) -> f32 {
    if id == ModId::Hotbar && canvas.modern_menu && canvas.modern_font.is_some() {
        return super::native::controls::hotbar(canvas,ui,runtime,tel,
            [x,y_top-runtime.scroll_y,w],[mouse_x,mouse_y],dp);
    }
    let meta = id.meta();
    let cfg = runtime.store.profile().get(id);
    let sample = runtime.color_picker.as_ref().and_then(|p| p.preview_config(id, cfg));
    let cfg = sample.as_ref().unwrap_or(cfg);
    let def = ModConfig::default_for(id);
    let accent = super::native::accent(runtime, 1.0);
    let modern = canvas.modern_menu;
    let split = (meta.is_hud || id == ModId::Crosshair || (modern && id == ModId::Nametags)) && !matches!(id, ModId::ItemCounter | ModId::PlayerPreview);
    let mut cy = y_top - runtime.scroll_y;
    let grouped = grouped(canvas, id);
    let mut ctx = SettingsRowCtx {
        canvas, ui, x, w, y_top, y_bottom, mouse_x, mouse_y, dp, accent,
        grouped, first_section: true, row_index: 0,
        spacious: modern && id == ModId::Nametags, hover: 0.,
    };

    if split {
        studio::panel(&mut ctx, runtime, tel, id, cfg);
        ctx.canvas.clip_y = Some((y_top, y_bottom));
        if modern {
            let card = super::native::Theme::new(runtime).card;
            let surface = super::motion::alpha(card, if ctx.canvas.glass { 0.81 } else { 1. });
            let edge = super::motion::alpha(if ctx.canvas.light { super::DARK_INK } else { WHITE }, 0.08);
            let height = if id == ModId::Nametags { 288. * dp } else { y_bottom - y_top };
            ctx.canvas.push_solid(|d| {
                d.push_rounded_rect(x, y_top, ctx.w, height, 14. * dp, surface);
                d.push_rounded_border(x, y_top, ctx.w, height, 14. * dp, false, edge);
            });
            ctx.x += 14. * dp;
            ctx.w -= 28. * dp;
            cy += 5. * dp;
        }
    }
    let page = ModSettings { id, cfg, def: &def };
    cy = page.specific_rows(&mut ctx, runtime, tel, cy);
    cy = studio::specific(&mut ctx, runtime, tel, id, cfg, cy);
    if meta.is_hud {
        cy = page.hud_rows(&mut ctx, runtime, cy);
    } else if !grouped && matches!(id, ModId::Fullbright | ModId::Freelook) {
        if cy + 30.0 * dp >= y_top && cy <= y_bottom {
            let note = if id == ModId::Freelook {
                "Hold your Freelook key to orbit camera freely. Automatically disabled on hypixel.net."
            } else {
                "Sets effective lightmap gamma to maximum brightness everywhere."
            };
            ctx.canvas.text(x, cy + 8.0 * dp, 12.5 * dp, false, modern, note, INK_3, false);
        }
        cy += 36.0 * dp;
    }

    let rows = cy + runtime.scroll_y - y_top;
    if grouped { rows.max(0.) } else { rows + 16. * dp }
}

/// Current and factory values always refer to the same mod. Rows use both to mark edits.
struct ModSettings<'a> {
    id: ModId,
    cfg: &'a ModConfig,
    def: &'a ModConfig,
}

impl ModSettings<'_> {
    fn switch(&self, ctx: &mut SettingsRowCtx<'_, '_>, y: f32, label: &str, field: BoolField) -> f32 {
        let value = field.read(self.cfg);
        ctx.switch_row(y, label, value, value != field.read(self.def), self.id, field)
    }

    fn specific_rows(
        &self,
        ctx: &mut SettingsRowCtx<'_, '_>,
        runtime: &OverlayRuntime,
        tel: &OverlayTelemetry,
        mut cy: f32,
    ) -> f32 {
        let Self { id, cfg, def } = *self;
        match id {
            ModId::Keystrokes => cy = self.keystrokes(ctx, cy),
            ModId::Cps => {
                cy = ctx.section(cy, "DISPLAY");
                cy = ctx.seg_row(
                    cy,
                    "Format",
                    &["Left | Right", "Left only"],
                    if cfg.hud.cps_both_buttons { 0 } else { 1 },
                    cfg.hud.cps_both_buttons != def.hud.cps_both_buttons,
                    id,
                    SegField::CpsFormat,
                );
                cy = self.switch(ctx, cy, "Show label", BoolField::ShowLabel);
            }
            ModId::Fps | ModId::Ping => {
                cy = ctx.section(cy, "DISPLAY");
                cy = self.switch(ctx, cy, "Show label", BoolField::ShowLabel);
            }
            ModId::Coordinates => {
                cy = ctx.section(cy, "DISPLAY");
                cy = self.switch(ctx, cy, "Show facing direction", BoolField::ShowFacing);
                cy = ctx.seg_row(
                    cy,
                    "Decimals",
                    &["0", "0.0"],
                    usize::from(cfg.hud.decimals != 0),
                    cfg.hud.decimals != def.hud.decimals,
                    id,
                    SegField::CoordsDecimals,
                );
            }
            ModId::Clock => {
                cy = ctx.section(cy, "DISPLAY");
                cy = ctx.seg_row(
                    cy,
                    "Format",
                    &["24h", "12h"],
                    usize::from(!cfg.hud.clock_24h),
                    cfg.hud.clock_24h != def.hud.clock_24h,
                    id,
                    SegField::ClockFormat,
                );
                cy = self.switch(ctx, cy, "Show seconds", BoolField::ClockSeconds);
            }
            ModId::ToggleSprint => {
                cy = ctx.section(cy, "DISPLAY");
                cy = self.switch(ctx, cy, "Show status text", BoolField::ShowStatusText);
            }
            ModId::Crosshair => {
                cy = studio::crosshair(ctx, runtime, cfg, cy);
            }
            ModId::Skybox => cy = self.skybox(ctx, runtime, tel, cy),
            ModId::Viewmodel => cy = self.viewmodel(ctx, tel, cy),
            ModId::ColorCorrection => {
                cy = ctx.section(cy, "WORLD COLOR");
                for (label, param) in [
                    ("Saturation", Adjustment::Saturation),
                    ("Contrast", Adjustment::Contrast),
                    ("Temperature", Adjustment::Temperature),
                ] {
                    cy = ctx.adjust(cy, label, id, param, cfg, def);
                }
            }
            ModId::CameraTweaks => {
                cy = ctx.section(cy, "THIRD PERSON");
                for (label, param) in [
                    ("Distance", Adjustment::Distance),
                    ("Shoulder offset", Adjustment::Shoulder),
                    ("Height", Adjustment::Elevation),
                    ("Smooth return", Adjustment::Smooth),
                ] {
                    cy = ctx.adjust(cy, label, id, param, cfg, def);
                }
            }
            ModId::Hotbar | ModId::Nametags => {
                cy = ctx.section(cy, "APPEARANCE");
                if id == ModId::Hotbar {
                    cy = ctx.adjust(cy, "Selection animation", id, Adjustment::Smooth, cfg, def);
                    cy = ctx.color_row(
                        cy,
                        "Selected slot",
                        cfg.effects.color,
                        cfg.style.chroma,
                        cfg.effects.color != def.effects.color || cfg.style.chroma,
                        id,
                        ColorField::Effect,
                        true,
                    );
                } else {
                    cy = ctx.adjust(cy, "Name size", id, Adjustment::Scale, cfg, def);
                    cy = ctx.seg_row(
                        cy,
                        "Lettering",
                        &["Regular", "Bold"],
                        cfg.mode as usize,
                        cfg.mode != 0,
                        id,
                        SegField::Mode,
                    );
                }
                if id == ModId::Nametags && ctx.canvas.modern_menu {
                    cy = ctx.section(cy, "BACKGROUND");
                }
                cy = ctx.color_row(
                    cy,
                    if id == ModId::Nametags { "Plate color" } else { "Background" },
                    cfg.style.bg_color,
                    false,
                    cfg.style.bg_color != def.style.bg_color,
                    id,
                    ColorField::Background,
                    false,
                );
                cy = ctx.slider_row(
                    cy,
                    "Opacity",
                    cfg.style.bg_opacity.min(90) as f32 / 90.,
                    &format!("{}%", cfg.style.bg_opacity),
                    cfg.style.bg_opacity != def.style.bg_opacity,
                    id,
                    SliderTarget::BgOpacity,
                );
            }
            ModId::TimeChanger | ModId::WeatherChanger => {
                cy = ctx.section(cy, "WORLD");
                let choices: &[&str] = if id == ModId::TimeChanger {
                    &["Noon", "Sunset", "Night", "Dawn"]
                } else {
                    &["Clear", "Rain", "Snow"]
                };
                cy = ctx.seg_row(cy, "Sky", choices, cfg.mode as usize, cfg.mode != def.mode, id, SegField::Mode);
            }
            ModId::ChatTweaks => {
                cy = ctx.section(cy, "MESSAGES");
                cy = self.switch(ctx, cy, "Timestamps", BoolField::Timestamps);
                cy = self.switch(ctx, cy, "Group repeated messages", BoolField::GroupRepeats);
            }
            ModId::Particles | ModId::LowFire | ModId::FovChanger | ModId::GuiBlur | ModId::MotionBlur
            | ModId::SkinLayers | ModId::WavyCapes => {
                cy = ctx.section(cy, "APPEARANCE");
                let choices: Option<(&str, [&str; 2])> = match id {
                    ModId::MotionBlur => Some(("Method", ["Phosphor", "Directional"])),
                    ModId::SkinLayers => Some(("Players", ["Nearby", "Only me"])),
                    ModId::WavyCapes => Some(("My cape", ["Account or VALK", "Account only"])),
                    _ => None,
                };
                if let Some((label, opts)) = choices {
                    cy = ctx.seg_row(cy,label,&opts,cfg.mode.min(1) as usize,cfg.mode != 0,id,SegField::Mode);
                }
                let label = match id {
                    ModId::SkinLayers => "Layer depth",
                    ModId::WavyCapes => "Wave strength",
                    ModId::Particles => "Particle density",
                    ModId::LowFire => "Fire height",
                    ModId::FovChanger => "Dynamic FOV",
                    _ => "Blur strength",
                };
                let phosphor = id == ModId::MotionBlur && cfg.mode == 0;
                let (fraction, value) = cfg.effects.strength_display(phosphor);
                let changed = if phosphor {
                    cfg.effects.phosphor_level() != def.effects.phosphor_level()
                } else {
                    cfg.effects.strength != def.effects.strength
                };
                cy = ctx.slider_row(
                    cy,
                    label,
                    fraction,
                    &value,
                    changed,
                    id,
                    SliderTarget::EffectStrength,
                );
                if id == ModId::Particles {
                    cy = ctx.slider_row(
                        cy,
                        "Particle size",
                        (cfg.effects.particle_scale.clamp(25, 200) - 25) as f32 / 175.,
                        &format!("{}%", cfg.effects.particle_scale),
                        cfg.effects.particle_scale != def.effects.particle_scale,
                        id,
                        SliderTarget::ParticleScale,
                    );
                    cy = self.switch(ctx, cy, "Tint particles", BoolField::TintParticles);
                    cy = ctx.color_row(
                        cy,
                        "Tint",
                        cfg.effects.color,
                        cfg.style.chroma,
                        cfg.effects.color != def.effects.color || cfg.style.chroma,
                        id,
                        ColorField::Effect,
                        true,
                    );
                } else if id == ModId::FovChanger {
                    cy = self.switch(ctx, cy, "Keep bow zoom", BoolField::BowFov);
                }
            }
            ModId::Exclusive | ModId::ConfirmDisconnect | ModId::ScrollableTooltips | ModId::PlayerPreview => {}
            ModId::InventoryHud => {}
            ModId::ItemCounter => {
                cy = counter::settings(ctx, runtime, tel, cy);
                cy =
                    ctx.seg_row(cy, "Layout", &["Row", "Column"], cfg.mode as usize, cfg.mode != 0, id, SegField::Mode);
            }
            ModId::OldAnimations => {
                cy = ctx.section(cy, "CLASSIC FIRST PERSON");
                for (name, field) in [
                    ("Block hit", BoolField::ClassicBlock),
                    ("Eating and drinking", BoolField::ClassicEat),
                    ("Bow draw", BoolField::ClassicBow),
                    ("Fishing rod", BoolField::ClassicRod),
                ] {
                    cy = self.switch(ctx, cy, name, field);
                }
            }
            ModId::BlockHighlight | ModId::DamageTint | ModId::HurtCam | ModId::GlintCustomizer => {
                cy = self.visual_effects(ctx, cy)
            }
            ModId::ItemPhysics => cy = self.item_physics(ctx, cy),
            ModId::Zoom => cy = self.zoom(ctx, cy),
            ModId::ArmorStatus => {
                cy = ctx.section(cy, "DISPLAY");
                cy = self.switch(ctx, cy, "Show durability percent", BoolField::ArmorPercent);
            }
            ModId::ScoreboardTweaks => cy = self.scoreboard(ctx, cy),
            ModId::ReachCombo => cy = self.reach_combo(ctx, cy),
            ModId::Fullbright | ModId::Freelook | ModId::PotionEffects => {}
        }

        cy
    }

    fn keystrokes(&self, ctx: &mut SettingsRowCtx<'_, '_>, mut cy: f32) -> f32 {
        let Self { id, cfg, def } = *self;
        cy = ctx.section(cy, "DISPLAY");
        cy = self.switch(ctx, cy, "Show mouse buttons", BoolField::ShowMouse);
        cy = self.switch(ctx, cy, "Show CPS on mouse buttons", BoolField::ShowCps);
        cy = self.switch(ctx, cy, "Show space bar", BoolField::ShowSpace);
        cy = ctx.color_row(
            cy,
            "Pressed key color",
            cfg.keystrokes.press_color,
            false,
            cfg.keystrokes.press_color != def.keystrokes.press_color,
            id,
            ColorField::PressColor,
            false,
        );
        cy
    }

    fn skybox(
        &self,
        ctx: &mut SettingsRowCtx<'_, '_>,
        runtime: &OverlayRuntime,
        tel: &OverlayTelemetry,
        mut cy: f32,
    ) -> f32 {
        let Self { id, cfg, def } = *self;
        let (x, w, dp, mouse_x, mouse_y, accent) = (ctx.x, ctx.w, ctx.dp, ctx.mouse_x, ctx.mouse_y, ctx.accent);
        let accent_soft = super::native::accent(runtime, 0.20);
        cy = ctx.section(cy, "360° PANORAMA");
        if let Some(key) = runtime.sky_preview {
            let exposure = 1. + cfg.custom.brightness.clamp(-90, 50) as f32 / 100.;
            let start = (cfg.custom.sky_angle as f32 / 360.
                + tel.elapsed_secs as f32 * cfg.custom.sky_speed as f32 / 360.)
                .rem_euclid(1.);
            let h = 92. * dp;
            let image = ctx.canvas.batches.batch_mut(ScreenTexture::DynamicUiIcon(key));
            for (u0, u1, left) in [(start, 1., 0.), (0., start, 1. - start)] {
                if u1 > u0 {
                    image.push_textured_rect(
                        x + left * w,
                        cy,
                        (u1 - u0) * w,
                        h,
                        [u0, 0.31, u1, 0.57],
                        [exposure, exposure, exposure, 1.],
                    );
                }
            }
            cy += h + 4. * dp;
        }
        let name = if runtime.sky_status.is_empty() {
            if cfg.custom.panorama.is_empty() { "Twilight" } else { &cfg.custom.panorama }
        } else {
            &runtime.sky_status
        };
        ctx.canvas.text(
            x + 10. * dp,
            cy + 10. * dp,
            14. * dp,
            false,
            false,
            &name.chars().take(62).collect::<String>(),
            INK,
            false,
        );
        cy += 36. * dp;
        use crate::customization::SkyAction;
        let controls = [
            ("Previous", SkyAction::Previous),
            ("Next", SkyAction::Next),
            ("Import", SkyAction::Import),
            ("Folder", SkyAction::Folder),
            ("Reload", SkyAction::Reload),
        ];
        let bw = (w - 32. * dp) / 5.;
        for (i, (label, action)) in controls.into_iter().enumerate() {
            draw_pill_button(
                ctx.canvas,
                ctx.ui,
                x + i as f32 * (bw + 8. * dp),
                cy,
                bw,
                36. * dp,
                None,
                label,
                false,
                false,
                accent,
                accent_soft,
                mouse_x,
                mouse_y,
                dp,
                HitAction::Sky(action),
            );
        }
        cy += 46. * dp;
        for (label, param) in
            [("Rotation", Adjustment::SkyAngle), ("Drift", Adjustment::SkySpeed), ("Brightness", Adjustment::Brightness)]
        {
            cy = ctx.adjust(cy, label, id, param, cfg, def);
        }
        cy = self.switch(ctx, cy, "Show sun, moon and stars", BoolField::Celestial);
        cy = self.switch(ctx, cy, "Hide clouds", BoolField::HideClouds);
        cy
    }

    fn viewmodel(&self, ctx: &mut SettingsRowCtx<'_, '_>, tel: &OverlayTelemetry, mut cy: f32) -> f32 {
        let Self { id, cfg, def } = *self;
        let mut item_cfg;
        let cfg = if let Some(custom) = cfg.hand_presets.get(&tel.held_id) {
            cy = ctx.section(cy, &format!("ITEM #{}   /   OVERRIDE", tel.held_id));
            item_cfg = ModConfig::default_for(id);
            item_cfg.custom = custom.clone();
            &item_cfg
        } else {
            cy = ctx.section(cy, "HAND & ITEM");
            cfg
        };
        cy = ctx.adjust(cy, "Scale", id, Adjustment::Scale, cfg, def);
        for (i, label) in ["Horizontal", "Vertical", "Depth"].into_iter().enumerate() {
            cy = ctx.adjust(cy, label, id, Adjustment::Offset(i), cfg, def);
        }
        for (i, label) in ["Pitch", "Yaw", "Roll"].into_iter().enumerate() {
            cy = ctx.adjust(cy, label, id, Adjustment::Rotation(i), cfg, def);
        }
        cy
    }

    fn visual_effects(&self, ctx: &mut SettingsRowCtx<'_, '_>, mut cy: f32) -> f32 {
        let Self { id, cfg, def } = *self;
        cy = ctx.section(cy, "APPEARANCE");
        if id != ModId::HurtCam {
            cy = ctx.color_row(
                cy,
                "Color",
                cfg.effects.color,
                cfg.style.chroma,
                cfg.effects.color != def.effects.color || cfg.style.chroma != def.style.chroma,
                id,
                ColorField::Effect,
                true,
            );
        }
        let label = match id {
            ModId::BlockHighlight => "Outline opacity",
            ModId::HurtCam => "Camera shake",
            ModId::DamageTint => "Flash intensity",
            _ => "Glow intensity",
        };
        cy = ctx.slider_row(
            cy,
            label,
            cfg.effects.strength.min(100) as f32 / 100.,
            &format!("{}%", cfg.effects.strength),
            cfg.effects.strength != def.effects.strength,
            id,
            SliderTarget::EffectStrength,
        );
        if id == ModId::BlockHighlight {
            cy = ctx.slider_row(
                cy,
                "Outline width",
                (cfg.effects.outline_width.clamp(1, 8) - 1) as f32 / 7.,
                &cfg.effects.outline_width.to_string(),
                cfg.effects.outline_width != def.effects.outline_width,
                id,
                SliderTarget::OutlineWidth,
            );
            cy = ctx.slider_row(
                cy,
                "Fill opacity",
                cfg.effects.fill_opacity.min(100) as f32 / 100.,
                &format!("{}%", cfg.effects.fill_opacity),
                cfg.effects.fill_opacity != def.effects.fill_opacity,
                id,
                SliderTarget::FillOpacity,
            );
        } else if id == ModId::GlintCustomizer {
            cy = ctx.slider_row(
                cy,
                "Scroll speed",
                cfg.effects.glint_speed.min(200) as f32 / 200.,
                &format!("{}%", cfg.effects.glint_speed),
                cfg.effects.glint_speed != def.effects.glint_speed,
                id,
                SliderTarget::GlintSpeed,
            );
        }
        cy
    }

    fn item_physics(&self, ctx: &mut SettingsRowCtx<'_, '_>, mut cy: f32) -> f32 {
        let Self { id, cfg, def } = *self;
        cy = ctx.section(cy, "DROPPED ITEMS");
        cy = ctx.slider_row(
            cy,
            "Spin speed",
            cfg.items.spin_speed.min(200) as f32 / 200.,
            &format!("{}%", cfg.items.spin_speed),
            cfg.items.spin_speed != def.items.spin_speed,
            id,
            SliderTarget::ItemSpinSpeed,
        );
        cy = self.switch(ctx, cy, "Smooth landing", BoolField::ItemSettle);
        cy = self.switch(ctx, cy, "Bounce on impact", BoolField::ItemBounce);
        cy
    }

    fn zoom(&self, ctx: &mut SettingsRowCtx<'_, '_>, mut cy: f32) -> f32 {
        let Self { id, cfg, def } = *self;
        cy = ctx.section(cy, "ZOOM");
        cy = ctx.slider_row(
            cy,
            "Zoom amount",
            (cfg.zoom.factor - 2.0) / 6.0,
            &format!("{:.1}×", cfg.zoom.factor),
            (cfg.zoom.factor - def.zoom.factor).abs() > 0.01,
            id,
            SliderTarget::ZoomFactor,
        );
        cy = self.switch(ctx, cy, "Smooth zoom", BoolField::SmoothZoom);
        cy
    }

    fn scoreboard(&self, ctx: &mut SettingsRowCtx<'_, '_>, mut cy: f32) -> f32 {
        cy = ctx.section(cy, "SIDEBAR");
        cy = self.switch(ctx, cy, "Hide red score numbers", BoolField::ScoreboardHideNumbers);
        cy = self.switch(ctx, cy, "Hide scoreboard completely", BoolField::ScoreboardHidden);
        cy
    }

    fn reach_combo(&self, ctx: &mut SettingsRowCtx<'_, '_>, mut cy: f32) -> f32 {
        cy = ctx.section(cy, "DISPLAY");
        cy = self.switch(ctx, cy, "Show hit reach (blocks)", BoolField::ShowReach);
        cy = self.switch(ctx, cy, "Show hit combo streak", BoolField::ShowCombo);
        cy
    }

    fn hud_rows(&self, ctx: &mut SettingsRowCtx<'_, '_>, runtime: &OverlayRuntime, mut cy: f32) -> f32 {
        let Self { id, cfg, def } = *self;
        cy = ctx.section(cy, "SIZE");
        cy = ctx.slider_row(
            cy,
            "Scale",
            (cfg.scale - resize::MIN_SCALE) / (resize::MAX_SCALE - resize::MIN_SCALE),
            &format!("{:.2}×", cfg.scale),
            (cfg.scale - def.scale).abs() > 0.01,
            id,
            SliderTarget::Scale,
        );

        cy = ctx.section(cy, "BACKGROUND");
        cy = self.switch(ctx, cy, "Show background", BoolField::ShowBg);
        cy = ctx.color_row(
            cy,
            "Background color",
            cfg.style.bg_color,
            false,
            cfg.style.bg_color != def.style.bg_color,
            id,
            ColorField::Background,
            false,
        );
        cy = ctx.slider_row(
            cy,
            "Background opacity",
            (cfg.style.bg_opacity as f32) / 90.0,
            &format!("{}%", cfg.style.bg_opacity),
            cfg.style.bg_opacity != def.style.bg_opacity,
            id,
            SliderTarget::BgOpacity,
        );

        if !matches!(id, ModId::InventoryHud | ModId::PlayerPreview) {
            cy = ctx.section(cy, "TEXT");
            cy = ctx.color_row(
                cy,
                "Text color",
                cfg.style.text_color,
                cfg.style.chroma,
                cfg.style.text_color != def.style.text_color || cfg.style.chroma != def.style.chroma,
                id,
                ColorField::TextColor,
                true,
            );
            cy = self.switch(ctx, cy, "Text shadow", BoolField::TextShadow);
            cy = ctx.seg_row(
                cy,
                "Font",
                &["Pixel", "Modern"],
                usize::from(cfg.style.modern_font),
                cfg.style.modern_font != def.style.modern_font,
                id,
                SegField::Font,
            );
        }

        studio::advanced(ctx, runtime, id, cfg, cy)
    }
}
