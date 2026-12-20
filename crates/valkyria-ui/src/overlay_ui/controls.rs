//! Compact controls for Preferences and the custom hotbar.
use super::*;
use crate::vanilla_hud::{HotbarStyle, draw_custom_hotbar};
use crate::{
    customization::Adjustment,
    details::Field,
    overlay_state::{
        ACCENT_THEMES, COLOR_SWATCHES, INTERFACE_SCALES, OverlayPrefs,
        SidebarLayout,
    },
};
const BAR: ModId = ModId::Hotbar;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Scale,
    Sidebar,
    Pref(PrefField),
    Color(ColorTarget),
    Number(SliderTarget),
}

impl Setting {
    pub(in crate::overlay_ui) fn reset(self, rt: &mut OverlayRuntime, now: f64) {
        match self {
            Self::Scale => return set_interface_scale(rt, 100, now),
            Self::Sidebar => rt.store.prefs.sidebar_layout = SidebarLayout::Auto,
            Self::Pref(f) => {
                if f.read(&rt.store.prefs) != f.read(&OverlayPrefs::default()) {
                    f.toggle(&mut rt.store.prefs);
                }
            }
            Self::Color(ColorTarget::Widget(id, field)) => {
                return ColorTarget::Widget(id, field).apply(
                    rt,
                    field.read(&ModConfig::default_for(id)),
                    now,
                );
            }
            Self::Color(t) => t.inherit(rt),
            Self::Number(t) => {
                return studio::act(
                    rt,
                    StudioAction::ResetSlider(t),
                    now,
                    &mut Default::default(),
                );
            }
        }
        rt.mark_changed(now);
    }
}

impl Studio {
    pub(crate) fn clear_controls(&mut self) {
        self.value_edit = None;
    }
}

fn numeric(cfg: &ModConfig, t: SliderTarget) -> (i16, i16, i16, &'static str, i16) {
    match t {
        SliderTarget::Fine(f) => {
            let (min, _, max, unit) = f.spec();
            (cfg.val(f), min, max, unit, 1)
        }
        SliderTarget::BgOpacity => (cfg.style.bg_opacity as i16, 0, 90, "%", 1),
        SliderTarget::Adjust(Adjustment::Smooth) => (cfg.custom.smooth * 10, 0, 300, " ms", 10),
        _ => unreachable!("Only hotbar fields provide numeric editors"),
    }
}

pub(in crate::overlay_ui) fn input(
    rt: &mut OverlayRuntime,
    ui: &OverlayUiState,
    i: &OverlayInput<'_>,
) -> bool {
    if rt.mode != OverlayMode::Menu || rt.color_picker.is_some() || rt.capturing_keybind.is_some() {
        return false;
    }
    if rt.active_mod_settings != Some(BAR) {
        rt.studio.value_edit = None;
    }
    let under = || {
        ui.hits
            .iter()
            .rev()
            .filter(|h| h.contains(i.mouse_x, i.mouse_y))
    };
    if let Some((t, mut text)) = rt.studio.value_edit.take() {
        if i.escape_pressed
            || i.right_pressed
            || i.left_pressed
            || i.enter_pressed
            || i.backspace_pressed
            || i.ctrl_down
            || !i.typed_chars.is_empty()
            || i.paste_text.is_some()
        {
            rt.invalidate();
        }
        if i.escape_pressed {
            return true;
        }
        if i.right_pressed {
            if let Some(key) = under().find_map(|h| match h.action {
                HitAction::SettingRow(setting) => Some(setting),
                _ => None,
            }) {
                key.reset(rt, i.now_secs);
            }
            return true;
        }
        if i.backspace_pressed {
            text.pop();
        }
        if i.ctrl_down && i.last_pressed_key == Some("KeyA") {
            text.clear();
        }
        for ch in i
            .typed_chars
            .iter()
            .copied()
            .chain(i.paste_text.unwrap_or("").chars())
        {
            if ch.is_ascii_digit() && text.len() < 4 {
                text.push(ch);
            }
        }
        if i.enter_pressed || i.left_pressed {
            if let Ok(n) = text.parse::<i32>() {
                let (_, lo, hi, _, step) = numeric(rt.store.profile().get(BAR), t);
                let n = n.clamp(lo as i32, hi as i32) as i16;
                let frac = ((n - lo + step / 2) / step * step) as f32 / (hi - lo) as f32;
                actions::apply_slider_drag(rt, BAR, t, 0., 1., frac, i.now_secs);
            }
            return !i.left_pressed;
        }
        rt.studio.value_edit = Some((t, text));
        return true;
    }
    if i.right_pressed {
        let target = under().find_map(|h| match h.action {
            HitAction::SettingRow(setting) => Some(setting),
            _ => None,
        });
        if let Some(setting) = target {
            setting.reset(rt, i.now_secs);
            return true;
        }
    }
    false
}

fn draw<'a, 'b>(
    c: &'a mut Canvas<'b>,
    ui: &'a mut OverlayUiState,
    rt: &OverlayRuntime,
    mouse: [f32; 2],
    s: f32,
) -> Draw<'a, 'b> {
    let accent = catalog::accent(rt);
    Draw {
        c,
        ui,
        mouse,
        s,
        accent,
        theme: Theme::new(rt),
        selected_level: None,
    }
}

impl Draw<'_, '_> {
    fn group(&mut self, [x, y, w, h]: [f32; 4], title: &str, icon: IconKind) {
        self.icon(icon, x + 10., y + 13., 18., self.accent);
        self.text(x + 28., y + 13., 17.5, w - 32., true, title, WHITE);
        let surface = motion::mix(self.theme.card, self.accent, 0.024);
        let edge = if self.c.light { BLACK } else { WHITE };
        let area = self.area([x, y + 34., w, h - 34.]);
        self.c.panel(area, 14. * self.s, self.s, surface, alpha(edge, 0.085));
    }
    fn line(&mut self, [x, y, w, h]: [f32; 4], index: usize, key: Setting, label: &str, max: f32) {
        let hot = self.hit([x, y, w, h], HitAction::SettingRow(key));
        // Register the whole row before the reset icon so the icon captures clicks first.
        if let Setting::Pref(field) = key {
            self.hit([x, y, w, h], HitAction::TogglePref(field));
        }
        let level = self.ui.motion.row_hover(index, hot);
        if level > 0.005 {
            self.panel(
                [x + 5., y + 3., w - 10., h - 6.],
                10.,
                alpha(self.accent, 0.09 * level),
            );
        }
        let mid = y + h * 0.5;
        self.text(
            x + 18.,
            mid,
            15.2,
            max,
            true,
            label,
            motion::mix(PAPER, WHITE, level),
        );
        if hot {
            let at = x
                + 18.
                + self
                    .c
                    .measure(15.2 * self.s, true, true, label)
                    .min(max * self.s)
                    / self.s
                + 16.;
            let over = self.hit(
                [at - 12., mid - 14., 25., 28.],
                HitAction::ResetSetting(key),
            );
            self.icon(
                IconKind::Reset,
                at,
                mid,
                15.,
                if over { self.accent } else { GREY },
            );
        }
    }

    fn option_row(
        &mut self,
        rt: &OverlayRuntime,
        bounds: [f32; 4],
        idx: usize,
        f: PrefField,
        label: &str,
    ) {
        let [x, y, w, h] = bounds;
        self.line(bounds, idx, Setting::Pref(f), label, w - 120.);
        let level = self.ui.motion.preference_switch(f, f.read(&rt.store.prefs));
        let hover = self.ui.motion.controls[idx].unwrap_or_default();
        let center = [(x + w - 37.) * self.s, (y + h * 0.5) * self.s];
        widgets::switch(self.c, center, 21. * self.s, level, self.accent, hover);
    }

    fn colors(
        &mut self,
        rt: &OverlayRuntime,
        bounds: [f32; 4],
        idx: usize,
        target: ColorTarget,
        label: &str,
        colors: &[[u8; 3]],
    ) {
        let [x, y, w, h] = bounds;
        let mid = y + h * 0.5;
        let radius = if colors.len() == 5 { 11. } else { 9. };
        let step = if colors.len() == 5 { 36. } else { 30. };
        let right = x + w - 34.;
        let first = right - 12. - step * colors.len() as f32;
        let rgb = widgets::theme_rgb(rt, target);
        let effect = target == ColorTarget::Widget(BAR, ColorField::Effect);
        let chroma = effect && rt.store.profile().get(BAR).style.chroma;
        self.line(
            bounds,
            idx,
            Setting::Color(target),
            label,
            first - x - if effect { 129. } else { 70. },
        );
        if effect {
            let pos = [first - 72., mid - 13., 48., 26.];
            let hot = self.hit(pos, HitAction::ToggleChroma(BAR));
            self.panel(
                pos,
                7.,
                if chroma {
                    self.accent
                } else if hot {
                    HOVER
                } else {
                    BASE
                },
            );
            self.middle(pos, 12.5, "RGB", if chroma { BLACK } else { PAPER });
        }
        for (i, &col) in colors.iter().enumerate() {
            let cx = first + i as f32 * step;
            let act = match target {
                ColorTarget::Widget(id, f) => HitAction::PickColor(id, f, col),
                ColorTarget::Accent => HitAction::SetAccent(i),
                _ if i == 0 => HitAction::ResetSetting(Setting::Color(target)),
                _ => HitAction::SetThemeColor(target, col),
            };
            let hot = self.hit([cx - step * 0.5, mid - 17., step, 34.], act);
            let selected = col == rgb && !chroma;
            if selected || hot {
                self.circle(cx, mid, radius + 4., if selected { WHITE } else { GREY });
                self.circle(cx, mid, radius + 2.2, BASE);
            }
            self.circle(cx, mid, radius + 0.9, alpha(WHITE, 0.22));
            self.circle(cx, mid, radius, rgb_u8(col, 1.));
        }
        self.rect(
            [right - step * 0.5 - 6., mid - 11., 1., 22.],
            alpha(WHITE, 0.13),
        );
        let hot = self.hit(
            [right - 17., mid - 17., 34., 34.],
            HitAction::OpenColor(target),
        );
        let custom = !colors.contains(&rgb) && !chroma;
        if custom || hot {
            self.circle(right, mid, radius + 4., if custom { WHITE } else { GREY });
        }
        let fill = if custom { rgb_u8(rgb, 1.) } else { HOVER };
        self.circle(right, mid, radius + 2., BASE);
        self.circle(right, mid, radius + 1., fill);
        let ink = menu::bar_ink(fill, WHITE);
        self.rect([right - 5., mid - 0.8, 10., 1.6], ink);
        self.rect([right - 0.8, mid - 5., 1.6, 10.], ink);
    }
}
pub(in crate::overlay_ui) fn preferences(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    rt: &OverlayRuntime,
    [x, y, w]: [f32; 3],
    mouse: [f32; 2],
    s: f32,
) -> f32 {
    let mut d = draw(c, ui, rt, mouse, s);
    let (x, y, w) = (x / s, y / s, w / s);
    let col = (w - 18.) * 0.5;
    let rx = x + col + 18.;
    let start = y + 34.;
    d.group([x, y, col, 265.], "Interface", IconKind::Layout);
    d.group([rx, y, col, 265.], "Theme", IconKind::Sun);
    let reset = [rx + col - 115., y, 115., 26.];
    let over = d.hit(reset, HitAction::ResetMenuColors);
    if over {
        d.panel(reset, 7., motion::mix(d.theme.card, d.accent, 0.12));
    }
    d.icon(IconKind::Reset, reset[0] + 14., y + 13., 14., d.accent);
    d.text(
        reset[0] + 28.,
        y + 13.,
        13.,
        82.,
        true,
        "Reset colors",
        d.accent,
    );
    d.group([x, y + 283., col, 175.], "HUD editor", IconKind::Magnet);
    let title = if rt.ram.is_some() { "Menu and memory" } else { "Text and motion" };
    d.group([rx, y + 283., col, 175.], title, IconKind::Eye);
    d.line(
        [x, start, col, 48.],
        0,
        Setting::Scale,
        "GUI scale",
        col - 220.,
    );
    let shortcut = "Ctrl + mouse wheel";
    let len = d.c.measure(13. * s, false, true, shortcut) / s;
    d.text(x + col - 18. - len, start + 24., 13., len, false, shortcut, GREY);
    let rail = [x + 16., start + 46., col - 32., 40.];
    d.hit(rail, HitAction::SettingRow(Setting::Scale));
    d.panel(rail, 10., BLACK);
    let step = (rail[2] - 6.) / INTERFACE_SCALES.len() as f32;
    let active = INTERFACE_SCALES
        .iter()
        .position(|v| *v == rt.store.prefs.interface_scale)
        .unwrap_or(2);
    let selected = d.ui.motion.scale_position(active);
    d.panel(
        [rail[0] + 3. + selected * step, rail[1] + 3., step, 34.],
        8.,
        if d.c.light {
            motion::mix(d.theme.card, d.accent, 0.24)
        } else {
            d.accent
        },
    );
    for (i, &val) in INTERFACE_SCALES.iter().enumerate() {
        let pos = [rail[0] + 3. + i as f32 * step, rail[1] + 3., step, 34.];
        let hot = d.hit(pos, HitAction::SetInterfaceScale(val));
        if hot && i != active {
            d.panel(pos, 8., alpha(WHITE, 0.07));
        }
        d.middle(
            pos,
            14.,
            &scale_label(val),
            if (selected - i as f32).abs() < 0.5 {
                menu::bar_ink(d.accent, WHITE)
            } else if hot {
                WHITE
            } else {
                GREY
            },
        );
    }
    let sy = start + 94.;
    d.line(
        [x, sy, col, 44.],
        1,
        Setting::Sidebar,
        "Sidebar",
        col - 333.,
    );
    let pos = x + col - 298.;
    d.panel([pos, sy + 4., 281., 36.], 9., BLACK);
    let selected = d.ui.motion.sidebar_position(rt.store.prefs.sidebar_layout as usize);
    d.panel(
        [pos + 3. + selected * 69., sy + 7., 68., 30.],
        7.,
        motion::mix(if d.c.light { d.theme.card } else { PLATE }, d.accent, 0.27),
    );
    for (i, (layout, label)) in [
        (SidebarLayout::Auto, "Auto"),
        (SidebarLayout::Wide, "Wide"),
        (SidebarLayout::Compact, "Compact"),
        (SidebarLayout::Icons, "Icons"),
    ]
    .into_iter()
    .enumerate()
    {
        let cell = [pos + 3. + 69. * i as f32, sy + 7., 68., 30.];
        let hot = d.hit(cell, HitAction::SetSidebar(layout));
        let active = rt.store.prefs.sidebar_layout == layout;
        if hot && !active {
            d.panel(cell, 7., alpha(d.accent, 0.10));
        }
        d.middle(
            cell,
            12.7,
            label,
            if active && d.c.light {
                d.accent
            } else if active || hot {
                WHITE
            } else {
                GREY
            },
        );
    }
    d.option_row(
        rt,
        [x, sy + 44., col, 44.],
        2,
        PrefField::NativePin,
        "Pin favorites first",
    );
    d.option_row(
        rt,
        [x, sy + 88., col, 44.],
        3,
        PrefField::NativePreview,
        "HUD previews",
    );
    // A preset sets all four rows. Subsequent swatch edits override just one.
    use crate::menus::TitleTheme;
    let palette = rt.store.prefs.menu_palette;
    let base = palette.unwrap_or(rt.launcher_theme).launcher_colors();
    let track = [rx + 16., start + 9., col - 32., 38.];
    d.panel(track, 10., BLACK);
    let cell_w = (track[2] - 6.) / 4.;
    let palettes = [
        (None, "Launcher"),
        (Some(TitleTheme::Violet), "VALK"),
        (Some(TitleTheme::Black), "Black"),
        (Some(TitleTheme::Light), "Light"),
    ];
    let selected = palettes.iter().position(|(value, _)| *value == palette).unwrap_or_default();
    let position = d.ui.motion.palette_position(selected);
    d.panel([track[0] + 3. + position * cell_w, track[1] + 3., cell_w, 32.],
        8., motion::mix(d.theme.card, d.accent, 0.24));
    for (i, (value, label)) in palettes.into_iter().enumerate() {
        let left = track[0] + 3. + cell_w * i as f32;
        let cell = [left, track[1] + 3., cell_w, 32.];
        let hot = d.hit(cell, HitAction::SetMenuPalette(value));
        let active = palette == value;
        if hot && !active {
            d.panel(cell, 8., alpha(d.accent, 0.09));
        }
        let preview = value.unwrap_or(rt.launcher_theme);
        let label_size = 13.5 * s;
        let label_w = d.c.measure(label_size, true, true, label).min((cell_w - 32.) * s);
        let cx = left + (cell_w - label_w / s - 8.) * 0.5;
        let cy = cell[1] + 16.;
        d.circle(cx, cy, 6.7, preview.colors().accent);
        d.circle(cx, cy, 5.3, alpha(preview.glass_style().fill, 1.));
        d.text(cx + 13., cy, 13.5, label_w / s, true, label,
            if active { d.accent } else if hot { WHITE } else { GREY });
    }
    let mut accents = ACCENT_THEMES.map(|v| v.0);
    accents[0] = base.accent;
    for (i, (target, colors)) in [
        (ColorTarget::Accent, accents),
        (
            ColorTarget::MenuBackground,
            [
                base.background,
                [12, 21, 42],
                [30, 16, 45],
                [8, 33, 30],
                [42, 18, 26],
            ],
        ),
        (
            ColorTarget::CardBackground,
            [
                base.card,
                [28, 44, 74],
                [51, 34, 72],
                [19, 55, 50],
                [68, 33, 44],
            ],
        ),
        (
            ColorTarget::Sidebar,
            [
                base.sidebar,
                [13, 25, 48],
                [38, 27, 64],
                [9, 44, 40],
                [56, 25, 38],
            ],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        d.colors(
            rt,
            [rx, start + 50. + 44. * i as f32, col, 44.],
            4 + i,
            target,
            target.label(),
            &colors,
        );
    }
    let shortcut = pretty_key_name(&rt.store.keybinds.open_menu);
    let editor = if rt.store.keybinds.open_menu.is_empty() {
        "Open HUD editor first".to_owned()
    } else {
        format!("Open editor with {shortcut}")
    };
    for (i, (f, label)) in [
        (PrefField::StartInEditor, editor.as_str()),
        (PrefField::Snapping, "Snap widgets while dragging"),
        (PrefField::ShowHintPill, "Show shortcut hint on first use"),
    ]
    .into_iter()
    .enumerate()
    {
        d.option_row(rt, [x, y + 317. + i as f32 * 47., col, 47.], 8 + i, f, label);
    }
    for (i, (field, label, hint)) in [
        (PrefField::OverlayPixelText, "Pixel menu text", "HUD widgets keep their own fonts"),
        (PrefField::ReduceMotion, "Reduce motion", "Skip menu and control transitions"),
    ].into_iter().enumerate() {
        if rt.ram.is_some() {
            d.option_row(rt, [rx, y + 317. + i as f32 * 47., col, 47.], 11 + i, field, label);
            continue;
        }
        let row = y + 317. + i as f32 * 70.;
        let bounds = [rx, row, col, 70.];
        let hot = d.hit(bounds, HitAction::SettingRow(Setting::Pref(field)));
        let hover = d.ui.motion.row_hover(11 + i, hot);
        d.panel([rx + 5., row + 3., col - 10., 64.], 10., alpha(d.accent, hover * 0.09));
        d.text(rx + 18., row + 24., 15.2, col - 110., true, label, PAPER);
        d.text(rx + 18., row + 46., 13.5, col - 110., false, hint, GREY);
        d.hit(bounds, HitAction::TogglePref(field));
        let level = d.ui.motion.preference_switch(field, field.read(&rt.store.prefs));
        d.switch(rx + col - 56., row + 35., 21., level, hot);
    }
    if let Some(editor) = &rt.ram {
        let cy = y + 434.5;
        let right = rx + col - 18.;
        let left = right - 244.;
        let editing = editor.draft.is_some();
        let value = editor.draft.as_ref().unwrap_or(&editor.current);
        let field = [left,cy-16.,104.,32.];
        let hot = d.hit(field, HitAction::RamEdit);
        let ink = if d.c.light { [0.68,0.12,0.18,1.] } else { BAD };
        let edge = if editor.error.is_some() { ink } else if hot || editing { d.accent } else { alpha(GREY,0.4) };
        let label_y = if editor.error.is_some() { cy - 9. } else { cy };
        d.text(rx+18.,label_y,15.2,left-rx-26.,true,"Game RAM limit",PAPER);
        if let Some(msg) = &editor.error {
            d.text(rx+18.,cy+10.,12.5,left-rx-25.,false,msg,ink);
        }
        d.panel(field,8.,BLACK);
        let [fx,fy,fw,fh] = d.area(field);
        d.c.push_solid(|q| q.push_rounded_border(fx,fy,fw,fh,8.*s,false,edge));
        if editing && editor.selected && !value.is_empty() {
            d.panel([left+6.,cy-11.,65.,22.],4.,alpha(d.accent,0.25));
        }
        let shown = if value.is_empty() && !editing { "Auto" } else { value.as_str() };
        let len = d.text(left+10.,cy,14.,58.,true,shown,if value.is_empty() { GREY } else { WHITE });
        if editing && (!editor.selected || value.is_empty()) {
            d.rect([left+11.+len,cy-8.,1.3,16.],d.accent);
        }
        d.middle([left+72.,cy-16.,27.,32.],12.5,"GB",GREY);
        d.button([left+111.,cy-16.,61.,32.],"Auto",HitAction::RamAuto);
        let apply = [right-65.,cy-16.,65.,32.];
        let hot = editing && d.hit(apply,HitAction::RamApply);
        let fill = if editing { motion::mix(d.theme.card,d.accent,if hot {0.35} else {0.22}) } else { PLATE };
        d.panel(apply,8.,fill);
        d.middle(apply,14.,"Apply",if editing { d.accent } else { GREY });
    }
    458. * s
}

impl Draw<'_, '_> {
    fn number(
        &mut self,
        rt: &OverlayRuntime,
        bounds: [f32; 4],
        idx: usize,
        label: &str,
        target: SliderTarget,
    ) {
        let [x, y, w, h] = bounds;
        let (v, min, max, unit, _) = numeric(rt.store.profile().get(BAR), target);
        let mid = y + h * 0.5;
        let b = x + w - 113.;
        let a = x + w * 0.43;
        self.line(bounds, idx, Setting::Number(target), label, a - x - 50.);
        let hot = self.hit(
            [a - 8., mid - 19., b - a + 16., 38.],
            HitAction::DragSlider(BAR, target, a * self.s, b * self.s),
        );
        let end = a + (b - a) * ((v - min) as f32 / (max - min) as f32).clamp(0., 1.);
        self.panel([a, mid - 2., b - a, 4.], 2., TRACK);
        if end > a {
            self.panel([a, mid - 2., end - a, 4.], 2., self.accent);
        }
        if hot {
            self.circle(end, mid, 12., alpha(self.accent, 0.22));
        }
        self.circle(end, mid, 6.6, self.accent);
        let box_ = [b + 18., mid - 16., 77., 32.];
        let hover = self.hit(box_, HitAction::EditValue(target));
        let edit = rt.studio.value_edit.as_ref().filter(|(t, _)| *t == target);
        if edit.is_some() {
            self.panel([box_[0] - 1.5, box_[1] - 1.5, 80., 35.], 9., self.accent);
        }
        self.panel(box_, 8., if hover { HOVER } else { BASE });
        let text = match edit {
            Some((_, text)) if text.is_empty() => format!("{min}–{max}"),
            Some((_, text)) => format!("{text}|"),
            None => format!("{v}{unit}"),
        };
        self.middle(
            box_,
            14.,
            &text,
            if edit.is_some() { self.accent } else { PAPER },
        );
    }
}

pub(in crate::overlay_ui) fn hotbar(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    rt: &OverlayRuntime,
    tel: &OverlayTelemetry,
    [x, y, w]: [f32; 3],
    mouse: [f32; 2],
    s: f32,
) -> f32 {
    let mut d = draw(c, ui, rt, mouse, s);
    let (x, y, w) = (x / s, y / s, w / s);
    let cfg = rt.store.profile().get(BAR);
    let col = (w - 18.) * 0.5;
    let rx = x + col + 18.;
    let rh = 62.;
    let top = y + 34.;
    let section = 34. + 4. * rh;
    d.group([x, y, col, section], "Appearance", IconKind::Sun);
    d.group([rx, y, col, section], "Layout", IconKind::Layout);
    for (i, (field, label)) in [
        (ColorField::Effect, "Selected slot"),
        (ColorField::Background, "Background"),
        (ColorField::Edge, "Slot border"),
    ]
    .into_iter()
    .enumerate()
    {
        d.colors(
            rt,
            [x, top + rh * i as f32, col, rh],
            i,
            ColorTarget::Widget(BAR, field),
            label,
            &COLOR_SWATCHES,
        );
    }
    d.number(
        rt,
        [x, top + rh * 3., col, rh],
        3,
        "Opacity",
        SliderTarget::BgOpacity,
    );
    for (i, (f, name)) in [
        (Field::SlotSize, "Slot size"),
        (Field::SlotGap, "Slot spacing"),
        (Field::Border, "Border width"),
    ]
    .into_iter()
    .enumerate()
    {
        d.number(
            rt,
            [rx, top + rh * i as f32, col, rh],
            4 + i,
            name,
            SliderTarget::Fine(f),
        );
    }
    d.number(
        rt,
        [rx, top + rh * 3., col, rh],
        7,
        "Animation",
        SliderTarget::Adjust(Adjustment::Smooth),
    );
    let sy = y + section + 18.;
    d.group([x, sy, w, 206.], "Slot preview", IconKind::Grid);
    let center = sy + 110.;
    let gap = cfg.val(Field::SlotGap);
    let size = cfg.val(Field::SlotSize);
    let scale = 2.4 * size as f32 * 0.01;
    let step = scale * (20 + gap) as f32;
    let left = x + w * 0.5 - 4. * step - 10. * scale;
    let selected =
        d.ui.motion
            .sample_selection(rt.studio.sample_slot, cfg.custom.smooth as f32 * 0.01);
    let [r, g, b] = cfg.style.bg_color;
    let [cr, cg, cb, _] = cfg.effect_rgba(tel.elapsed_secs);
    let style = HotbarStyle {
        background: [
            r,
            g,
            b,
            (cfg.style.bg_opacity.min(90) as f32 * 2.55).round() as u8,
        ],
        size: size as u8,
        gap: gap as u8,
        edge: cfg.style.edge_color,
        border: cfg.val(Field::Border) as u8,
        selector: (selected * 100.).round() as u16,
        accent: [cr, cg, cb].map(|c| (c * 255.).round() as u8),
    };
    d.c.push_solid(|list| {
        draw_custom_hotbar(list, style, left * s, (center - 11. * scale) * s, scale * s)
    });
    for i in 0..9 {
        let rect = [
            left + i as f32 * step,
            center - 11. * scale,
            20. * scale,
            22. * scale,
        ];
        let hot = d.hit(rect, HitAction::TrySlot(i));
        if hot {
            d.rect(rect, alpha(WHITE, 0.10));
        }
        let mut ink = if i == rt.studio.sample_slot {
            WHITE
        } else {
            GREY
        };
        if cfg.style.bg_opacity > 55 && r as u16 + g as u16 + b as u16 > 490 {
            ink = BLACK;
        }
        d.middle(rect, 7.4 * scale, &(i + 1).to_string(), ink);
    }
    d.middle(
        [x, sy + 157., w, 30.],
        13.5,
        "Click a slot to try the animation",
        GREY,
    );
    d.text(
        x + 2.,
        sy + 224.,
        13.,
        w - 8.,
        false,
        "Click a value to type   ·   Right-click a setting to reset it",
        GREY,
    );
    (section + 254.) * s
}
