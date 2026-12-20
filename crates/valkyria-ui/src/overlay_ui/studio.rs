//! Shared mod settings, live widget preview and local presets.
use super::{
    ColorField, ColorTarget, HitAction, HitRegion, INK, INK_2, INK_3, LINE, OverlayActionOutput, OverlayInput,
    OverlayUiState, RAISE_2, SegField, build_overlay_hud_batches,
};
use super::canvas::Canvas;
use super::rows::SettingsRowCtx;
use super::widgets::tile;
use crate::details::Field;
use crate::overlay_state::{
    CrosshairStyle, ModConfig, ModId, OverlayMode, OverlayRuntime, OverlayTelemetry, SliderTarget, chroma_rgba,
    rgb_u8,
};
use crate::screens::ScreenTexture;
use crate::vanilla_hud::ScaledResolution;
#[cfg(test)]
use super::{build_overlay_full_batches, handle_overlay_input};
use crate::overlay_state::config::{HudStyle, ReticleOptions};
use crate::overlay_state::{decode_base64url, encode_base64url};

#[derive(Clone, Debug, Default)]
pub struct Studio {
    pub(super) value_edit: Option<(SliderTarget,String)>,
    pub(super) sample_slot: u8,
    pub import_png: bool,
    pub zoom_delta: f32,
    pub held_item: i16,
    pub preview: usize,
    pub advanced: Option<ModId>,
    copied: Option<CopiedStyle>,
    paint: Option<bool>,
    capture: Option<ModId>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum StudioAction {
    Select(Field, i16),
    Scene(usize),
    Import,
    Save,
    Load(usize),
    Export,
    Clear,
    Pixel(usize, usize),
    Copy,
    Paste,
    Advanced,
    Bind,
    RemoveKey(usize),
    Label,
    Order(usize, i8),
    Hand(i16),
    Grade(usize),
    ResetSlider(SliderTarget),
}

const STYLE_FIELDS: &[Field] = &[
    Field::Padding,
    Field::Border,
    Field::BorderAlpha,
    Field::Radius,
    Field::FontSize,
    Field::Align,
    Field::Blur,
];

/// Copy only portable settings. Text, placement, image data and item presets
/// stay with their own widgets.
#[derive(Clone, Copy, Debug)]
struct CopiedStyle {
    appearance: HudStyle,
    values: [i16; STYLE_FIELDS.len()],
}

impl CopiedStyle {
    fn capture(source: &ModConfig) -> Self {
        Self {
            appearance: source.style,
            values: std::array::from_fn(|i| source.val(STYLE_FIELDS[i])),
        }
    }

    fn apply(self, target: &mut ModConfig) {
        target.style = self.appearance;
        for (&field, value) in STYLE_FIELDS.iter().zip(self.values) {
            target.set(field, value);
        }
    }
}

pub(super) fn act(rt: &mut OverlayRuntime, a: StudioAction, now: f64, out: &mut OverlayActionOutput) {
    use StudioAction::*;
    let Some(id) = rt.active_mod_settings else { return };
    let c = rt.store.profile_mut().get_mut(id);
    match a {
        Scene(i) => {
            rt.studio.preview = i;
            return;
        }
        Import => {
            rt.studio.import_png = true;
            return;
        }
        Select(f, v) => c.set(f, v),
        Clear => c.reticle.pixels.clear(),
        Pixel(x, y) => {
            if x >= ReticleOptions::GRID_SIZE || y >= ReticleOptions::GRID_SIZE {
                return;
            }
            c.reticle.pixels.resize(ReticleOptions::GRID_SIZE, 0);
            c.reticle.pixels[y] ^= 1 << x;
            rt.studio.paint = Some(c.reticle.pixels[y] & (1 << x) != 0);
        }
        Save => {
            let saved = c.clone();
            let list = &mut rt.store.saved_reticles;
            list.retain(|p| p != &saved);
            list.insert(0, saved);
            list.truncate(3);
            rt.push_toast("Saved in recent presets", now);
        }
        Load(i) => {
            let Some(mut saved) = rt.store.saved_reticles.get(i).cloned() else {
                return;
            };
            saved.sanitize_reticle();
            let target = rt.store.profile_mut().get_mut(id);
            saved.enabled = target.enabled;
            *target = saved;
        }
        Export => {
            if let Ok(bytes) = serde_json::to_vec(c) {
                out.copy_to_clipboard = Some(format!("AIM1:{}", encode_base64url(&bytes)));
                rt.push_toast("Copied preset. Paste here with Ctrl+V", now);
            }
            return;
        }
        Copy => {
            rt.studio.copied = Some(CopiedStyle::capture(c));
            rt.push_toast("Style copied", now);
            return;
        }
        Paste => {
            let Some(style) = rt.studio.copied else { return };
            style.apply(c);
        }
        Advanced => {
            rt.studio.advanced = (rt.studio.advanced != Some(id)).then_some(id);
            return;
        }
        Bind | Label => {
            rt.studio.capture = Some(id);
            return;
        }
        RemoveKey(i) => {
            if i < c.keystrokes.keys.len() {
                c.keystrokes.keys.remove(i);
            }
        }
        Order(i, d) => {
            let j = i.saturating_add_signed(d as isize);
            if i < c.hud.counter_items.len() && j < c.hud.counter_items.len() {
                c.hud.counter_items.swap(i, j);
            }
        }
        Hand(item) => {
            if item <= 0 {
                return;
            }
            if c.hand_presets.remove(&item).is_none() {
                c.hand_presets.insert(item, c.custom.clone());
            }
        }
        Grade(i) => {
            let [sat, con, temp, gamma, vib, exp, light, dark] = [
                [0, 0, 0, 0, 0, 0, 0, 0],
                [2, 1, 0, 0, 3, 0, -1, 1],
                [0, 2, 3, 1, 2, -1, -3, 2],
                [-2, 1, -2, 2, 1, 0, -2, 4],
            ][i];
            c.custom.saturation = sat;
            c.custom.contrast = con;
            c.custom.temperature = temp;
            for (f, v) in [
                (Field::Gamma, gamma),
                (Field::Vibrance, vib),
                (Field::Exposure, exp),
                (Field::Highlights, light),
                (Field::Shadows, dark),
            ] {
                c.set(f, v);
            }
        }
        ResetSlider(target) => {
            let mut def = ModConfig::default_for(id);
            match target {
                SliderTarget::Fine(f) => c.set(f, f.spec().1),
                SliderTarget::Adjust(f) => {
                    let custom = c.hand_presets.get_mut(&rt.studio.held_item).unwrap_or(&mut c.custom);
                    *f.value(custom) = *f.value(&mut def.custom);
                }
                SliderTarget::Scale => c.scale = def.scale,
                SliderTarget::BgOpacity => c.style.bg_opacity = def.style.bg_opacity,
                SliderTarget::CrosshairSize => c.reticle.size = def.reticle.size,
                SliderTarget::CrosshairGap => c.reticle.gap = def.reticle.gap,
                SliderTarget::ZoomFactor => c.zoom.factor = def.zoom.factor,
                SliderTarget::ItemSpinSpeed => c.items.spin_speed = def.items.spin_speed,
                SliderTarget::ParticleScale => c.effects.particle_scale = def.effects.particle_scale,
                SliderTarget::EffectStrength => c.effects.strength = def.effects.strength,
                SliderTarget::FillOpacity => c.effects.fill_opacity = def.effects.fill_opacity,
                SliderTarget::OutlineWidth => c.effects.outline_width = def.effects.outline_width,
                SliderTarget::GlintSpeed => c.effects.glint_speed = def.effects.glint_speed,
            }
        }
    }
    rt.mark_changed(now);
}

pub(super) fn input(rt: &mut OverlayRuntime, ui: &OverlayUiState, inp: &OverlayInput<'_>) -> bool {
    if !inp.left_down {
        rt.studio.paint = None;
    }
    if rt.mode != OverlayMode::Menu || rt.color_picker.is_some() {
        return false;
    }
    let Some(id) = rt.active_mod_settings else {
        rt.studio.capture = None;
        return false;
    };
    if rt.studio.capture != Some(id) {
        rt.studio.capture = None;
    }
    if rt.studio.capture == Some(id) {
        if inp.escape_pressed || inp.left_pressed {
            rt.studio.capture = None;
            return !inp.left_pressed;
        }
        let c = rt.store.profile_mut().get_mut(id);
        if id == ModId::Keystrokes {
            if let Some(key) = inp.last_pressed_key {
                if c.keystrokes.keys.len() < 6 && !c.keystrokes.keys.iter().any(|k| k == key) {
                    c.keystrokes.keys.push(key.to_owned());
                }
                rt.studio.capture = None;
                rt.mark_changed(inp.now_secs);
            }
        } else {
            if inp.enter_pressed {
                rt.studio.capture = None;
            }
            if inp.backspace_pressed {
                c.hud.caption.pop();
            }
            for &ch in inp.typed_chars {
                if ch.is_ascii_graphic() || ch == ' ' {
                    if c.hud.caption.len() < 16 {
                        c.hud.caption.push(ch);
                    }
                }
            }
            if inp.backspace_pressed || !inp.typed_chars.is_empty() {
                rt.mark_changed(inp.now_secs);
            }
        }
        return true;
    }
    if id == ModId::Crosshair
        && let Some(data) = inp.paste_text.and_then(|t| t.trim().strip_prefix("AIM1:"))
    {
        if data.len() < 16384
            && let Ok(json) = decode_base64url(data)
            && let Ok(mut config) = serde_json::from_slice::<ModConfig>(&json)
        {
            config.sanitize_reticle();
            let c = rt.store.profile_mut().get_mut(id);
            config.enabled = c.enabled;
            *c = config;
            rt.mark_changed(inp.now_secs);
            rt.push_toast("Preset imported", inp.now_secs);
        } else {
            rt.push_toast("Invalid preset", inp.now_secs);
        }
        return true;
    }
    let hit = ui.hits.iter().rev().find(|h| h.contains(inp.mouse_x, inp.mouse_y));
    if let Some(hit) = hit {
        if inp.right_pressed {
            match hit.action {
                HitAction::DragSlider(_, target, _, _) => {
                    act(
                        rt,
                        StudioAction::ResetSlider(target),
                        inp.now_secs,
                        &mut Default::default(),
                    );
                }
                HitAction::Studio(StudioAction::Select(f, _)) => {
                    act(
                        rt,
                        StudioAction::Select(f, f.spec().1),
                        inp.now_secs,
                        &mut Default::default(),
                    );
                }
                HitAction::PickColor(_, field, _) | HitAction::OpenColor(ColorTarget::Widget(_, field)) => {
                    let def = ModConfig::default_for(id);
                    let color = field.read(&def);
                    ColorTarget::Widget(id, field).apply(rt, color, inp.now_secs);
                }
                _ => return false,
            }
            return true;
        }
        if let HitAction::Studio(StudioAction::Pixel(x, y)) = hit.action
            && let Some(on) = rt.studio.paint
            && inp.left_down
            && !inp.left_pressed
            && id == ModId::Crosshair
        {
            let c = rt.store.profile_mut().get_mut(id);
            if x < ReticleOptions::GRID_SIZE
                && let Some(row) = c.reticle.pixels.get_mut(y)
                && (*row & (1 << x) != 0) != on
            {
                *row ^= 1 << x;
                rt.mark_changed(inp.now_secs);
            }
            return true;
        }
    }
    false
}

pub(super) fn reticle(c: &mut Canvas<'_>, cx: f32, cy: f32, cfg: &ModConfig, dp: f32, mut color: [f32; 4]) {
    let size = cfg.reticle.size.clamp(ReticleOptions::MIN_SIZE, ReticleOptions::MAX_SIZE) as f32 * dp;
    let half = size * 0.5;
    let opacity = cfg.val(Field::Opacity) as f32 * 0.01;
    color[3] *= opacity;
    let outline = cfg.val(Field::Outline) as f32;
    let edge = rgb_u8(cfg.style.edge_color, 0.8 * opacity);
    let t = (cfg.val(Field::Thickness) as f32 * dp).min(half);
    if cfg.reticle.style == CrosshairStyle::Png && cfg.reticle.png.len() == ReticleOptions::ENCODED_LEN {
        c.batches
            .batch_mut(ScreenTexture::DynamicUiIcon(crate::details::RETICLE_KEY))
            .push_textured_rect(
                cx - half,
                cy - half,
                size,
                size,
                [0., 0., 1., 1.],
                [1., 1., 1., opacity],
            );
        return;
    }
    c.push_solid(|d| {
        if cfg.reticle.style == CrosshairStyle::Pixels {
            let unit = size / ReticleOptions::GRID_SIZE as f32;
            for (y, &row) in cfg.reticle.pixels.iter().take(ReticleOptions::GRID_SIZE).enumerate() {
                for x in 0..ReticleOptions::GRID_SIZE {
                    if row & (1 << x) != 0 {
                        d.push_rect(
                            cx - half + x as f32 * unit,
                            cy - half + y as f32 * unit,
                            unit,
                            unit,
                            color,
                        );
                    }
                }
            }
            return;
        }
        for (off, col) in [(outline, edge), (0., color)]
            .into_iter()
            .skip(usize::from(outline == 0.))
        {
            let dot = cfg.val(Field::Center) != 0;
            match cfg.reticle.style {
                CrosshairStyle::Circle => {
                    let r = (half - 1.).max(1.);
                    for j in 0..(t + 2. * off).ceil() as i32 {
                        d.push_circle_ring(cx, cy, (r + off - j as f32).max(0.5), false, col);
                    }
                    if !dot {
                        d.push_circle(cx, cy, t * 0.75 + off, col);
                    }
                }
                CrosshairStyle::Dot => d.push_circle(cx, cy, (size / 6.5).max(1.5 * dp) + off, col),
                _ => {
                    let gap = (cfg.reticle.gap as f32 * dp).min((half - 1.).max(0.));
                    let arm = half - gap;
                    for (x, y, w, h) in [
                        (-t / 2., -half, t, arm),
                        (-t / 2., gap, t, arm),
                        (-half, -t / 2., arm, t),
                        (gap, -t / 2., arm, t),
                    ] {
                        d.push_rect(cx + x - off, cy + y - off, w + 2. * off, h + 2. * off, col);
                    }
                    if dot {
                        d.push_circle(cx, cy, t * 0.65 + off, col);
                    }
                }
            }
        }
    });
}

impl SettingsRowCtx<'_, '_> {
    pub(super) fn button(&mut self, rect: [f32; 4], text: &str, on: bool, action: StudioAction) {
        let [x, y, w, h] = rect;
        if y + h < self.y_top || y > self.y_bottom {
            return;
        }
        let hit = HitRegion {
            x,
            y,
            w,
            h,
            action: HitAction::Studio(action),
        };
        let hover = hit.contains(self.mouse_x, self.mouse_y);
        let modern = self.canvas.modern_menu;
        if modern && on {
            let fill = if self.canvas.light { super::motion::alpha(self.accent, 0.16) } else { self.accent };
            self.canvas.panel([x, y, w, h], 8. * self.dp, self.dp, fill, LINE);
        } else {
            tile(self.canvas, x, y, w, h, self.dp, hover, on);
        }
        if on && !modern {
            self.canvas
                .push_solid(|d| d.push_rect(x, y + h - 2. * self.dp, w, 2. * self.dp, self.accent));
        }
        let size = (if modern { 13. } else { 12. }) * self.dp;
        let size = size * ((w - 6. * self.dp) / self.canvas.measure(size, true, modern, text).max(1.)).min(1.);
        self.canvas.text_centered_in(
            x,
            y,
            w,
            h,
            size,
            true,
            modern,
            text,
            if on && self.canvas.light { self.accent }
            else if on && modern { super::menu::bar_ink(self.accent, INK) }
            else if on || hover { INK } else { INK_2 },
            false,
        );
        self.ui.hits.push(hit);
    }
    fn buttons(&mut self, y: f32, opts: &[(&str, bool, StudioAction)]) -> f32 {
        let gap = 5. * self.dp;
        let step = (self.w + gap) / opts.len() as f32;
        for (i, &(s, on, act)) in opts.iter().enumerate() {
            self.button(
                [self.x + i as f32 * step, y + gap, step - gap, 31. * self.dp],
                s,
                on,
                act,
            );
        }
        y + 39. * self.dp
    }
    fn fine(&mut self, y: f32, id: ModId, c: &ModConfig, f: Field, label: &str) -> f32 {
        let (lo, default, hi, unit) = f.spec();
        let v = c.val(f);
        self.slider_row(
            y,
            label,
            (v - lo) as f32 / (hi - lo) as f32,
            &format!("{v}{unit}"),
            v != default,
            id,
            SliderTarget::Fine(f),
        )
    }
    fn choice(&mut self, y: f32, c: &ModConfig, f: Field, label: &str, opts: &[&str]) -> f32 {
        let v = c.val(f);
        let h = self.row_bg_and_label(y, label, v != f.spec().1);
        let step = (self.w * 0.55 / opts.len() as f32).min(102. * self.dp);
        for (i, opt) in opts.iter().enumerate() {
            self.button(
                [
                    self.x + self.w - step * (opts.len() - i) as f32,
                    y + 4. * self.dp,
                    step - 4. * self.dp,
                    h - 8. * self.dp,
                ],
                opt,
                v == i as i16,
                StudioAction::Select(f, i as i16),
            );
        }
        y + h
    }
}

pub(super) fn hud_sample(canvas:&mut Canvas<'_>,ui:&mut OverlayUiState,rt:&OverlayRuntime,
    tel:&OverlayTelemetry,id:ModId,c:&ModConfig,[cx,cy,w,h]:[f32;4],dp:f32) {
        let preview = ui.preview.get_or_insert_with(|| {
            let mut p = OverlayRuntime::new(Default::default());
            p.mode = OverlayMode::HudEditor;
            for m in ModId::ALL {
                p.store.profile_mut().get_mut(m).enabled = false;
            }
            Box::new(p)
        });
        let sample = preview.store.profile_mut().get_mut(id);
        sample.clone_from(c);
        sample.enabled = true;
        sample.hud.show_status_text = true;
        preview.key_motion = rt.key_motion;
        preview.lmb_clicks.clone_from(&rt.lmb_clicks);
        preview.rmb_clicks.clone_from(&rt.rmb_clicks);
        let mut batches = build_overlay_hud_batches(
            preview,
            tel,
            ScaledResolution::new(1280, 720, 0, false),
            canvas.modern_font,
        );
        preview.store.profile_mut().get_mut(id).enabled = false;
        if let Some(&(_, ox, oy, bw, bh)) = preview.hud_rects.first() {
            let fit = ((w - 24. * dp) / bw.max(1.)).min((h - 24. * dp) / bh.max(1.)).min(dp);
            for (_, batch) in &mut batches.batches {
                for v in &mut batch.vertices {
                    v.pos = [
                        cx + (v.pos[0] - ox - bw / 2.) * fit,
                        cy + (v.pos[1] - oy - bh / 2.) * fit,
                    ];
                }
            }
            canvas.batches.batches.extend(batches.batches);
        }
}

/// Use the same plate and formatted glyphs as the world renderer.
fn nametag_sample(
    canvas: &mut Canvas<'_>, tel: &OverlayTelemetry, cfg: &ModConfig,
    [cx, cy, width]: [f32; 3], dp: f32,
) {
    use crate::nametags_and_signs::{NAMETAG_PLATE_HEIGHT, build_single_nametag_local};
    let name = if tel.username.is_empty() { "Player" } else { &tel.username };
    let bold;
    let label = if cfg.mode == 1 {
        bold = format!("\u{a7}l{name}");
        bold.as_str()
    } else {
        name
    };
    let mut tag = crate::ScreenDrawBatches::new();
    build_single_nametag_local(label, None, &mut tag);
    let scale = 1. + cfg.custom.scale.clamp(-50, 60) as f32 * 0.01;
    let fit = (width - 30. * dp) / (crate::quad::measure_unicode_text(1., label) + 4.);
    let zoom = (2.55 * dp * scale).min(fit);
    let plate = rgb_u8(cfg.style.bg_color, cfg.style.bg_opacity.min(90) as f32 / 100.);
    let baseline = cy - 39. * dp + NAMETAG_PLATE_HEIGHT * zoom * 0.5;
    for (tex, batch) in &mut tag.batches {
        for v in &mut batch.vertices {
            v.pos = [cx + v.pos[0] * zoom, baseline + v.pos[1] * zoom];
            if *tex == ScreenTexture::Solid {
                v.color = plate;
            }
        }
    }
    canvas.batches.batches.extend(tag.batches);
    if let Some(key) = tel.profile_skin {
        let d = canvas.current_list_mut(ScreenTexture::DynamicUiIcon(key));
        for (u, radius) in [(8., 33. * dp), (40., 37. * dp)] {
            d.push_textured_rect(cx - radius, cy + 29. * dp - radius, 2. * radius, 2. * radius,
                [u / 64., 8. / 64., (u + 8.) / 64., 16. / 64.], [1.; 4]);
        }
    } else {
        super::icons::draw_icon(canvas, super::icons::IconKind::User, cx, cy + 28. * dp, 53. * dp, INK);
    }
}

pub(super) fn panel(
    ctx: &mut SettingsRowCtx<'_, '_>,
    rt: &OverlayRuntime,
    tel: &OverlayTelemetry,
    id: ModId,
    c: &ModConfig,
) {
    use StudioAction::*;
    let dp = ctx.dp;
    let (left, width) = (ctx.x, ctx.w);
    ctx.w = (width * 0.36).min(330. * dp);
    ctx.x = left + width - ctx.w;
    let x = ctx.x;
    let w = ctx.w;
    let mut y = ctx.section(ctx.y_top, "LIVE PREVIEW");
    let aim = id == ModId::Crosshair;
    let pixels = aim && c.reticle.style == CrosshairStyle::Pixels;
    let h = if pixels {
        80.
    } else if aim {
        152.
    } else {
        220.
    } * dp;
    let scene = rt.studio.preview.min(2);
    let tones = [[0.09, 0.105, 0.17, 1.], [0.27, 0.49, 0.23, 1.], [0.41, 0.64, 0.94, 1.]];
    let background = ctx.ui.motion.preview_tint(tones[scene]);
    let radius = if ctx.canvas.modern_menu { 12. * dp } else { 0. };
    ctx.canvas.push_solid(|d| {
        let start = d.vertices.len();
        d.push_rounded_rect(x, y, w, h, radius, background);
        for v in &mut d.vertices[start..] {
            let fy = (v.pos[1] - y) / h;
            v.color = super::motion::mix(background, [0.018, 0.024, 0.047, 1.], 0.45 * fy);
        }
        let cols = 12;
        let rows = (h / w * cols as f32).round().max(2.) as usize;
        for i in 0..cols {
            for j in 0..rows {
                if (i + j) % 2 == 0 {
                    d.push_rounded_rect_corners(
                        x + w * i as f32 / cols as f32,
                        y + h * j as f32 / rows as f32,
                        w / cols as f32,
                        h / rows as f32,
                        radius,
                        i == 0 && j == 0, i + 1 == cols && j == 0,
                        i + 1 == cols && j + 1 == rows, i == 0 && j + 1 == rows,
                        [1., 1., 1., 0.027],
                    );
                }
            }
        }
        d.push_rounded_border(x, y, w, h, radius, false, LINE);
    });
    let (cx, cy) = (x + w / 2., y + h / 2.);
    if aim {
        let col = if c.style.chroma {
            chroma_rgba(tel.elapsed_secs, 1.)
        } else {
            rgb_u8(c.reticle.color, 1.)
        };
        reticle(ctx.canvas, cx, cy, c, dp, col);
    } else if id == ModId::Nametags {
        nametag_sample(ctx.canvas, tel, c, [cx, cy, w], dp);
    } else {
        hud_sample(ctx.canvas,ctx.ui,rt,tel,id,c,[cx,cy,w,h],dp);
    }
    y = ctx.buttons(
        y + h,
        &[
            ("Dark", scene == 0, Scene(0)),
            ("Grass", scene == 1, Scene(1)),
            ("Sky", scene == 2, Scene(2)),
        ],
    );
    if pixels {
        let grid = ReticleOptions::GRID_SIZE;
        let cell = ((ctx.y_bottom - y - 43. * dp) / grid as f32)
            .min(w / grid as f32)
            .min(16. * dp)
            .floor()
            .max(1.);
        let ox = cx - grid as f32 * 0.5 * cell;
        for j in 0..grid {
            for i in 0..grid {
                let (x, y) = (ox + cell * i as f32, y + cell * j as f32);
                let hit = HitRegion {
                    x,
                    y,
                    w: cell,
                    h: cell,
                    action: HitAction::Studio(Pixel(i, j)),
                };
                let col = if c.reticle.pixels.get(j).is_some_and(|r| r & (1 << i) != 0) {
                    rgb_u8(c.reticle.color, 1.)
                } else if hit.contains(ctx.mouse_x, ctx.mouse_y) {
                    ctx.accent
                } else if i == grid / 2 || j == grid / 2 {
                    INK_3
                } else {
                    RAISE_2
                };
                ctx.canvas.push_solid(|d| d.push_rect(x, y, cell - 1., cell - 1., col));
                ctx.ui.hits.push(hit);
            }
        }
        ctx.buttons(y + grid as f32 * cell, &[("Clear drawing", false, Clear)]);
    } else if !aim && id != ModId::Nametags {
        if rt.studio.copied.is_some() {
            ctx.buttons(y, &[("Copy style", false, Copy), ("Paste style", false, Paste)]);
        } else {
            ctx.buttons(y, &[("Copy style", false, Copy)]);
        }
    }
    ctx.x = left;
    ctx.w = x - left - 20. * dp;
}

pub(super) fn crosshair(ctx: &mut SettingsRowCtx<'_, '_>, rt: &OverlayRuntime, c: &ModConfig, mut y: f32) -> f32 {
    use CrosshairStyle::*;
    use StudioAction::*;
    let id = ModId::Crosshair;
    let style = c.reticle.style;
    y = ctx.section(y, "RETICLE");
    y = ctx.seg_row(
        y,
        "Shape",
        &["Plus", "Dot", "Circle", "Pixels", "PNG"],
        style as usize,
        style != Plus,
        id,
        SegField::CrosshairStyle,
    );
    if style == Png {
        y = ctx.buttons(
            y,
            &[(
                if c.reticle.png.is_empty() { "Import PNG" } else { "Replace PNG" },
                true,
                Import,
            )],
        );
    }
    y = ctx.slider_row(
        y,
        "Size",
        (c.reticle.size as f32 - ReticleOptions::MIN_SIZE as f32)
            / (ReticleOptions::MAX_SIZE - ReticleOptions::MIN_SIZE) as f32,
        &format!("{} px", c.reticle.size),
        false,
        id,
        SliderTarget::CrosshairSize,
    );
    y = ctx.fine(y, id, c, Field::Opacity, "Opacity");
    if style != Png {
        y = ctx.color_row(
            y,
            "Color",
            c.reticle.color,
            c.style.chroma,
            false,
            id,
            ColorField::CrosshairColor,
            true,
        );
    }
    if style == Plus {
        y = ctx.slider_row(
            y,
            "Gap",
            c.reticle.gap as f32 / ReticleOptions::MAX_GAP as f32,
            &format!("{} px", c.reticle.gap),
            false,
            id,
            SliderTarget::CrosshairGap,
        );
    }
    if matches!(style, Plus | Circle) {
        y = ctx.fine(y, id, c, Field::Thickness, "Thickness");
        y = ctx.choice(
            y,
            c,
            Field::Center,
            "Center dot",
            if style == Circle {
                &["On", "Off"]
            } else {
                &["Off", "On"]
            },
        );
    }
    if !matches!(style, Png | Pixels) {
        y = ctx.fine(y, id, c, Field::Outline, "Outline");
        if c.val(Field::Outline) > 0 {
            y = ctx.color_row(
                y,
                "Outline color",
                c.style.edge_color,
                false,
                false,
                id,
                ColorField::Edge,
                false,
            );
        }
    }
    y = ctx.section(y, "PRESETS   /   CTRL+V TO IMPORT");
    y = ctx.buttons(y, &[("Save preset", false, Save), ("Copy code", false, Export)]);
    let labels = ["Recent 1", "Recent 2", "Recent 3"];
    let opts: Vec<_> = rt
        .store
        .saved_reticles
        .iter()
        .take(3)
        .enumerate()
        .map(|(i, _)| (labels[i], false, Load(i)))
        .collect();
    if !opts.is_empty() {
        y = ctx.buttons(y, &opts);
    }
    y
}

pub(super) fn specific(
    ctx: &mut SettingsRowCtx<'_, '_>,
    rt: &OverlayRuntime,
    tel: &OverlayTelemetry,
    id: ModId,
    c: &ModConfig,
    mut y: f32,
) -> f32 {
    use ModId::*;
    use StudioAction::*;
    let off_on = &["Off", "On"];
    let sliders: &[(Field, &str)] = match id {
        Keystrokes => {
            let mut keys: Vec<_> = c
                .keystrokes.keys
                .iter()
                .take(6)
                .enumerate()
                .map(|(i, k)| (k.as_str(), true, RemoveKey(i)))
                .collect();
            if keys.len() < 6 {
                keys.push((
                    if rt.studio.capture == Some(id) {
                        "Press key"
                    } else {
                        "+ Key"
                    },
                    false,
                    Bind,
                ));
            }
            y = ctx.buttons(y, &keys);
            &[
                (Field::KeySize, "Key size"),
                (Field::Gap, "Key spacing"),
                (Field::KeySpeed, "Animation speed"),
            ]
        }
        Cps => {
            if c.hud.cps_both_buttons {
                y = ctx.choice(y, c, Field::Vertical, "Layout", &["Row", "Column"]);
            }
            if c.hud.show_label {
                let active = rt.studio.capture == Some(id);
                let label = format!(
                    "Label   {}{}",
                    if c.hud.caption.is_empty() && !active {
                        "CPS"
                    } else {
                        &c.hud.caption
                    },
                    if active { "_" } else { "" }
                );
                y = ctx.buttons(y, &[(&label, active, Label)]);
            }
            &[]
        }
        Fps => &[(Field::LowFps, "Warn below"), (Field::Refresh, "Update interval")],
        Ping => &[(Field::HighPing, "Warn above"), (Field::Refresh, "Update interval")],
        Zoom => {
            y = ctx.choice(y, c, Field::Wheel, "Adjust with wheel", off_on);
            &[(Field::ZoomSpeed, "Zoom speed"), (Field::Sensitivity, "Mouse sensitivity")]
        }
        ArmorStatus => {
            y = ctx.choice(y, c, Field::Icons, "Equipment", &["Text", "Icons"]);
            y = ctx.choice(y, c, Field::Vertical, "Layout", &["Column", "Row"]);
            y = ctx.choice(y, c, Field::Bars, "Durability bars", off_on);
            y = ctx.choice(y, c, Field::Held, "Held item", off_on);
            &[(Field::Warning, "Warn below")]
        }
        PotionEffects => {
            y = ctx.choice(y, c, Field::Icons, "Effect icons", off_on);
            y = ctx.choice(y, c, Field::Sort, "Sort by", &["Default", "Duration"]);
            y = ctx.choice(y, c, Field::Reverse, "Order", &["Normal", "Reverse"]);
            &[(Field::Countdown, "Pulse below")]
        }
        ItemCounter => {
            let hidden = c.val(Field::HideZero) != 0;
            let h = ctx.row_bg_and_label(y, "Hide empty stacks", hidden);
            let s = ctx.dp;
            let level = ctx.ui.motion.hide_empty(hidden);
            super::widgets::draw_switch_visual(ctx.canvas, ctx.x + ctx.w - 36. * s, y + h * 0.5 - 10. * s,
                36. * s, 20. * s, level, ctx.accent);
            ctx.ui.hits.push(HitRegion {
                x: ctx.x, y, w: ctx.w, h, action: HitAction::Studio(StudioAction::Select(Field::HideZero, i16::from(!hidden))),
            });
            y += h;
            &[(Field::LowCount, "Warn at or below")]
        }
        Viewmodel => {
            let item = tel.held_id;
            if item > 0 {
                let has = c.hand_presets.contains_key(&item);
                let label = format!(
                    "{} for item #{}",
                    if has { "Remove override" } else { "Customize separately" },
                    item
                );
                y = ctx.buttons(y, &[(&label, has, Hand(item))]);
            }
            &[]
        }
        ColorCorrection => {
            y = ctx.buttons(
                y,
                &[
                    ("Neutral", false, Grade(0)),
                    ("Vivid", false, Grade(1)),
                    ("Warm", false, Grade(2)),
                    ("Cool", false, Grade(3)),
                ],
            );
            &[
                (Field::Gamma, "Gamma"),
                (Field::Vibrance, "Vibrance"),
                (Field::Exposure, "Exposure"),
                (Field::Highlights, "Highlights"),
                (Field::Shadows, "Shadows"),
            ]
        }
        Particles => &[
            (Field::Crit, "Critical hits"),
            (Field::Magic, "Magic hits"),
            (Field::Potions, "Potion effects"),
            (Field::Debris, "Block debris"),
        ],
        Hotbar => {
            y = ctx.color_row(
                y,
                "Slot border",
                c.style.edge_color,
                false,
                false,
                id,
                ColorField::Edge,
                false,
            );
            &[
                (Field::SlotSize, "Slot size"),
                (Field::SlotGap, "Slot spacing"),
                (Field::Border, "Border width"),
            ]
        }
        ScoreboardTweaks if !c.scoreboard.hidden => {
            y = ctx.slider_row(
                y,
                "Background opacity",
                c.style.bg_opacity.min(90) as f32 / 90.,
                &format!("{}%", c.style.bg_opacity),
                false,
                id,
                SliderTarget::BgOpacity,
            );
            &[
                (Field::SidebarSize, "Size"),
                (Field::SidebarX, "Horizontal"),
                (Field::SidebarY, "Vertical"),
                (Field::RowGap, "Line spacing"),
            ]
        }
        ChatTweaks => {
            if c.chat.timestamps {
                y = ctx.choice(y, c, Field::Stamp, "Time format", &["Seconds", "24 h", "12 h"]);
            }
            &[(Field::ChatAlpha, "Background opacity"), (Field::RowGap, "Line spacing")]
        }
        _ => &[],
    };
    for &(f, name) in sliders {
        y = ctx.fine(y, id, c, f, name);
    }
    y
}

pub(super) fn advanced(
    ctx: &mut SettingsRowCtx<'_, '_>,
    rt: &OverlayRuntime,
    id: ModId,
    c: &ModConfig,
    mut y: f32,
) -> f32 {
    use StudioAction::*;
    let open = rt.studio.advanced == Some(id);
    let advanced = (if open { "Hide advanced style" } else { "Advanced style" }, open, Advanced);
    if matches!(id, ModId::ItemCounter | ModId::PlayerPreview) {
        let step = 148. * ctx.dp;
        let x = ctx.x + ctx.w - step;
        let top = y + 10. * ctx.dp;
        let mut button = |at, label, on, action| {
            ctx.button([at, top, step - 6. * ctx.dp, 32. * ctx.dp], label, on, action);
        };
        button(x, advanced.0, advanced.1, advanced.2);
        if rt.studio.copied.is_some() {
            button(x - step, "Paste style", false, Paste);
            button(x - 2. * step, "Copy style", false, Copy);
        } else {
            button(x - step, "Copy style", false, Copy);
        }
        y += 50. * ctx.dp;
    } else {
        y = ctx.buttons(y, &[advanced]);
    }
    if !open {
        return y;
    }
    if !matches!(id, ModId::InventoryHud | ModId::PlayerPreview) {
        y = ctx.fine(y, id, c, Field::FontSize, "Text size");
    }
    if matches!(id, ModId::Cps | ModId::ReachCombo | ModId::Coordinates) {
        y = ctx.choice(y, c, Field::Align, "Text alignment", &["Left", "Center", "Right"]);
    }
    if id != ModId::Keystrokes {
        y = ctx.fine(y, id, c, Field::Padding, "Padding");
    }
    y = ctx.fine(y, id, c, Field::Radius, "Corner radius");
    y = ctx.fine(y, id, c, Field::Border, "Border width");
    if c.val(Field::Border) > 0 {
        y = ctx.color_row(
            y,
            "Border color",
            c.style.edge_color,
            false,
            false,
            id,
            ColorField::Edge,
            false,
        );
        y = ctx.fine(y, id, c, Field::BorderAlpha, "Border opacity");
    }
    ctx.fine(y, id, c, Field::Blur, "World blur")
}

pub(super) fn backdrop(canvas: &mut Canvas<'_>, c: &ModConfig, rect: [f32; 4], scale: f32, col: [f32; 4]) {
    let [x, y, w, h] = rect;
    let r = (c.val(Field::Radius) as f32 * scale).min(w.min(h) / 2.);
    let edge = rgb_u8(c.style.edge_color, c.val(Field::BorderAlpha) as f32 / 100.);
    canvas.push_solid(|d| {
        if col[3] > 0.005 {
            d.push_rounded_rect(x, y, w, h, r, col);
        }
        for i in 0..(c.val(Field::Border) as f32 * scale).ceil() as i32 {
            let a = i as f32;
            if 2. * a >= w.min(h) {
                break;
            }
            d.push_rounded_border(x + a, y + a, w - 2. * a, h - 2. * a, (r - a).max(0.), false, edge);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn png_profile_and_preset_round_trip() {
        let mut rt = OverlayRuntime::new(Default::default());
        rt.open_menu();
        rt.active_mod_settings = Some(ModId::Crosshair);
        let c = rt.store.profile_mut().get_mut(ModId::Crosshair);
        c.enabled = true;
        c.reticle.style = CrosshairStyle::Png;
        let payload = encode_base64url(&[128; 4096]);
        c.reticle.png = payload.clone();
        c.set(Field::Opacity, 55);
        let mut out = OverlayActionOutput::default();
        act(&mut rt, StudioAction::Export, 0., &mut out);
        let code = rt.export_active_profile_share_code().unwrap();
        let mut other = OverlayRuntime::new(Default::default());
        other.import_profile_share_code(&code, 0.).unwrap();
        assert_eq!(other.store.profile().get(ModId::Crosshair).reticle.png, payload);
        let c = rt.store.profile_mut().get_mut(ModId::Crosshair);
        c.enabled = false;
        c.reticle.png.clear();
        let pasted = OverlayInput {
            paste_text: out.copy_to_clipboard.as_deref(),
            ..Default::default()
        };
        assert!(input(&mut rt, &Default::default(), &pasted));
        let c = rt.store.profile().get(ModId::Crosshair);
        assert_eq!(c.reticle.png, payload);
        assert_eq!(c.val(Field::Opacity), 55);
        assert!(!c.enabled);
    }
    #[test]
    fn grid_paints_and_erases_without_changing_other_styles() {
        let mut rt = OverlayRuntime::new(Default::default());
        rt.open_menu();
        rt.active_mod_settings = Some(ModId::Crosshair);
        rt.store.profile_mut().get_mut(ModId::Crosshair).reticle.style = CrosshairStyle::Pixels;
        let mut ui = OverlayUiState::default();
        build_overlay_full_batches(
            &mut rt,
            &mut ui,
            &Default::default(),
            ScaledResolution::new(1280, 720, 2, false),
            0.,
            0.,
            None,
        );
        let cells: Vec<_> = ui
            .hits
            .iter()
            .filter(|h| matches!(h.action, HitAction::Studio(StudioAction::Pixel(..))))
            .collect();
        assert_eq!(cells.len(), 225);
        for expected in [3, 0] {
            for (i, h) in cells[..2].iter().enumerate() {
                let click = OverlayInput {
                    left_pressed: i == 0,
                    left_down: true,
                    mouse_x: h.x + h.w / 2.,
                    mouse_y: h.y + h.h / 2.,
                    display_width: 1280,
                    display_height: 720,
                    ..Default::default()
                };
                handle_overlay_input(&mut rt, &ui, &click, "");
            }
            assert_eq!(rt.store.profile().get(ModId::Crosshair).reticle.pixels[0], expected);
            handle_overlay_input(&mut rt, &ui, &OverlayInput::default(), "");
        }
    }
    #[test]
    fn copy_style_leaves_layout_and_data_intact() {
        let mut rt = OverlayRuntime::new(Default::default());
        let src = rt.store.profile_mut().get_mut(ModId::Cps);
        src.set(Field::Border, 99);
        src.style.edge_color = [25, 50, 100];
        rt.active_mod_settings = Some(ModId::Cps);
        act(&mut rt, StudioAction::Copy, 0., &mut Default::default());
        rt.active_mod_settings = Some(ModId::ItemCounter);
        let old = rt.store.profile().get(ModId::ItemCounter).clone();
        act(&mut rt, StudioAction::Paste, 0., &mut Default::default());
        let target = rt.store.profile().get(ModId::ItemCounter);
        assert_eq!(target.val(Field::Border), 4);
        assert_eq!(target.style.edge_color, [25, 50, 100]);
        assert_eq!(target.hud.counter_items, old.hud.counter_items);
        assert_eq!((target.x, target.y, target.scale), (old.x, old.y, old.scale));
        act(&mut rt, StudioAction::Order(1, -1), 0., &mut Default::default());
        assert_eq!(
            rt.store.profile().get(ModId::ItemCounter).hud.counter_items[0],
            old.hud.counter_items[1]
        );
    }
    #[test]
    fn old_profiles_load_without_overwriting_local_files() {
        use crate::overlay_state::OverlayStore;
        let mut data = serde_json::to_value(OverlayStore::default()).unwrap();
        data.as_object_mut().unwrap().remove("saved_reticles");
        if let Some(path) = std::env::var_os("VALKYRIA_PROFILE_TEST_FILE") {
            data = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        }
        let mut store: OverlayStore = serde_json::from_value(data).unwrap();
        let previous = store.active_profile.clone();
        store.sanitize();
        assert_eq!(previous, store.active_profile);
        let mut runtime = OverlayRuntime::new(store);
        let code = runtime.export_active_profile_share_code().unwrap();
        let original = runtime.store.profile().clone();
        runtime.import_profile_share_code(&code, 1.).unwrap();
        assert_eq!(&original, runtime.store.profile());
    }
}
