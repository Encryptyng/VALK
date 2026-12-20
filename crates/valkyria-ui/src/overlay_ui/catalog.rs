//! Native Right Shift browser for the Modern glass theme.
use super::canvas::Canvas;
use super::icons::{self, IconKind, draw_icon};
use super::menu::filtered_mods;
use super::motion::{alpha, mix, preview};
use super::navigation::draw_star;
use super::{HitAction, HitRegion, INK, INK_2, LINE_2, OverlayUiState, WHITE};
use crate::overlay_state::{
    ModCategory, ModId, OverlayPage, OverlayRuntime, OverlayTelemetry, rgb_u8,
};
use crate::screens::ScreenTexture;

type Color = [f32; 4];

pub(super) const DEFAULT_ACCENT: [u8; 3] = [166, 212, 255];

pub(super) fn accent(rt: &OverlayRuntime) -> Color {
    let a = rt.store.accent_rgba(1.);
    if rt.store.prefs.light_menu() {
        let light=a[0]*0.299+a[1]*0.587+a[2]*0.114;
        let scale=0.46/light.max(0.46);
        return [a[0]*scale,a[1]*scale,a[2]*scale,1.];
    }
    if rt.store.prefs.custom_accent.is_none() && rt.store.prefs.accent_idx == 0 {
        rgb_u8(DEFAULT_ACCENT, 1.)
    } else {
        let brightness=a[0]*0.299+a[1]*0.587+a[2]*0.114;
        // Dark custom colors need a lighter tint for legible labels and focus marks.
        mix(a,WHITE,(0.61-brightness).max(0.)/(1.-brightness).max(0.01))
    }
}

fn short<'a>(c: &Canvas<'_>, text: &'a str, px: f32, width: f32, bold: bool) -> &'a str {
    let mut s = text;
    while !s.is_empty() && c.measure(px, bold, true, s) > width {
        s = &s[..s.char_indices().next_back().unwrap().0];
    }
    s
}

fn control(x: f32, y: f32, w: f32, h: f32, action: HitAction) -> HitRegion {
    HitRegion { x, y, w, h, action }
}

fn draw_list(c: &mut Canvas<'_>, x: f32, y: f32, dp: f32, ink: Color) {
    c.push_solid(|d| {
        for i in [-1., 0., 1.] {
            let top = y + (i * 5. - 0.8) * dp;
            d.push_rect(x - 8. * dp, top, 2. * dp, 1.65 * dp, ink);
            d.push_rect(x - 3. * dp, top, 11. * dp, 1.65 * dp, ink);
        }
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sidebar(
    c: &mut Canvas<'_>,
    rt: &OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    page: OverlayPage,
    [x, y]: [f32; 2],
    [mx, my]: [f32; 2],
    s: f32,
    preview_grid: bool,
) {
    let active = accent(rt);
    let w = 190. * s;
    let x = x - 2.5 * s;
    if c.modern_font.is_some() {
        use crate::modern_font::{PINNED_MODERN_FONT_ATLAS_KEY, wordmark_uv};
        let mark=if c.light { active } else { WHITE };
        c.current_list_mut(ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY))
            .push_textured_rect(
                (x + 9. * s).round(),
                (y + 15.5 * s).round(),
                (100. * s).round(),
                (20. * s).round(),
                wordmark_uv(),
                mark,
            );
    } else {
        c.text(
            x + 9. * s,
            y + 15. * s,
            22. * s,
            true,
            true,
            "VALK",
            WHITE,
            false,
        );
    }
    let nav_top = y;
    let y = nav_top + 556. * s;
    let profile = control(x, y, w, 54. * s, HitAction::NavPage(OverlayPage::Profiles));
    let name = if tel.username.is_empty() {
        "Valk"
    } else {
        &tel.username
    };
    let over = profile.contains(mx, my);
    c.panel(
        [x, y + 4. * s, 46. * s, 46. * s],
        12. * s,
        s,
        alpha(active, if over { 0.25 } else { 0.11 }),
        alpha(active, 0.29),
    );
    if let Some(key) = tel.profile_skin {
        let d = c.current_list_mut(ScreenTexture::DynamicUiIcon(key));
        for (u, pad) in [(8., 8.), (40., 6.)] {
            d.push_textured_rect(
                x + pad * s,
                y + (4. + pad) * s,
                (46. - 2. * pad) * s,
                (46. - 2. * pad) * s,
                [u / 64., 8. / 64., (u + 8.) / 64., 16. / 64.],
                WHITE,
            );
        }
    } else {
        draw_icon(c, IconKind::User, x + 23. * s, y + 27. * s, 26. * s, active);
    }
    for (text, top, px, bold, ink) in [
        (name, 7., 17., true, WHITE),
        (
            rt.store.active_profile.as_str(),
            32.,
            13.,
            false,
            if over { active } else { INK_2 },
        ),
    ] {
        let text = short(c, text, px * s, w - 60. * s, bold);
        c.text(
            x + 59. * s,
            y + top * s,
            px * s,
            bold,
            true,
            text,
            ink,
            false,
        );
    }
    ui.hits.push(profile);
    let y = nav_top;
    for (label, dy) in [("Library", 66.), ("Categories", 208.)] {
        c.text(
            x + 9. * s,
            y + dy * s,
            13. * s,
            true,
            true,
            label,
            INK_2,
            false,
        );
    }
    let query = if preview_grid {
        String::new()
    } else {
        rt.search_query.trim().to_lowercase()
    };
    use ModCategory::*;
    for (cat, kind, dy) in [
        (All, IconKind::Grid, 87.),
        (Enabled, IconKind::Eye, 125.),
        (Favorites, IconKind::Plus, 163.),
        (Hud, IconKind::Layout, 230.),
        (Pvp, IconKind::Sword, 268.),
        (Visuals, IconKind::Sun, 306.),
        (Qol, IconKind::Magnet, 344.),
    ] {
        let selected =
            page == OverlayPage::Mods && cat == if preview_grid { All } else { rt.category };
        let top = y + dy * s;
        let hit = control(x, top, w, 35. * s, HitAction::SelectCategory(cat));
        let hot = hit.contains(mx, my);
        let t = ui.motion.category(cat, selected);
        let hover = ui.motion.nav_hover(cat as usize, hot);
        if t + hover > 0.005 {
            let opacity = 0.16 * t + 0.085 * hover;
            c.panel(
                [x, top, w, 35. * s],
                9. * s,
                s,
                alpha(active, opacity),
                alpha(active, 0.20 * t),
            );
        }
        let ink = mix(INK_2, WHITE, t.max(hover));
        if t > 0.005 {
            let h = 18. * s * t;
            c.push_solid(|d| d.push_rounded_rect(x - 9. * s, top + 17.5 * s - h * 0.5,
                3. * s, h, 1.5 * s, alpha(active, t)));
        }
        let mark = mix(ink, active, t);
        if cat == Favorites {
            draw_star(c, x + 18. * s, top + 17.5 * s, s, false, true, 0.);
        } else {
            draw_icon(c, kind, x + 18. * s, top + 17.5 * s, 18. * s, mark);
        }
        let label = if cat == Qol { "QoL" } else { cat.label() };
        c.text(
            x + 38. * s,
            top + 9.5 * s,
            15. * s,
            true,
            true,
            label,
            ink,
            false,
        );
        let count = filtered_mods(rt, cat, &query, &tel.server_host)
            .count()
            .to_string();
        let badge = alpha(active, 0.065 + 0.095 * t);
        c.push_solid(|d| d.push_rounded_rect(x + w - 34. * s, top + 7. * s, 30. * s,
            21. * s, 6. * s, badge));
        c.text_centered_in(
            x + w - 35. * s,
            top,
            32. * s,
            35. * s,
            12.5 * s,
            false,
            true,
            &count,
            mix(INK_2, active, t),
            false,
        );
        ui.hits.push(hit);
    }
    for dy in [388., 545.] {
        c.push_solid(|d| d.push_rect(x + 6. * s, y + dy * s, w - 12. * s, s.max(1.), LINE_2));
    }
    for (i, (label, kind, link)) in [
        ("Edit HUD", IconKind::Layout, None),
        ("Profiles", IconKind::User, Some(OverlayPage::Profiles)),
        ("Keybinds", IconKind::Keyboard, Some(OverlayPage::Keybinds)),
        (
            "Preferences",
            IconKind::Gear,
            Some(OverlayPage::Preferences),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let top = y + (397. + i as f32 * 36.) * s;
        let hit = control(
            x,
            top,
            w,
            34. * s,
            link.map_or(HitAction::EnterEditor, HitAction::NavPage),
        );
        let hot = hit.contains(mx, my);
        let on = link == Some(page);
        if on {
            c.push_solid(|d| d.push_rounded_rect(x - 9. * s, top + 8. * s, 3. * s, 18. * s, 1.5 * s, active));
        }
        let hover = ui.motion.nav_hover(7 + i, hot);
        if on || hover > 0.005 {
            c.panel(
                [x, top, w, 34. * s],
                9. * s,
                s,
                alpha(active, if on { 0.19 } else { 0.09 * hover }),
                alpha(active, if on { 0.19 } else { 0.10 * hover }),
            );
        }
        let ink = if on { WHITE } else { mix(INK_2, WHITE, hover) };
        draw_icon(
            c,
            kind,
            x + 18. * s,
            top + 17. * s,
            18. * s,
            if on { active } else { ink },
        );
        c.text(
            x + 38. * s,
            top + 9.5 * s,
            15. * s,
            true,
            true,
            label,
            ink,
            false,
        );
        ui.hits.push(hit);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn header(
    c: &mut Canvas<'_>,
    rt: &OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    [x, y, w]: [f32; 3],
    [mx, my]: [f32; 2],
    s: f32,
    preview_grid: bool,
) {
    let accent = accent(rt);
    let center = y + 25.5 * s;
    let cat = if preview_grid {
        ModCategory::All
    } else {
        rt.category
    };
    let query = if preview_grid {
        ""
    } else {
        rt.search_query.as_str()
    };
    let total = filtered_mods(rt, cat, &query.trim().to_lowercase(), &tel.server_host).count();
    let tx = c.text(
        x,
        center - 12. * s,
        24. * s,
        true,
        true,
        cat.label(),
        WHITE,
        false,
    );
    let badge = x + tx + 12. * s;
    c.panel(
        [badge, center - 12. * s, 37. * s, 24. * s],
        8. * s,
        s,
        alpha(accent, 0.09),
        alpha(accent, 0.16),
    );
    c.text_centered_in(
        badge,
        center - 12. * s,
        37. * s,
        24. * s,
        13. * s,
        true,
        true,
        &total.to_string(),
        accent,
        false,
    );

    let left = x + w - 86. * s;
    c.panel(
        [left, center - 20. * s, 86. * s, 40. * s],
        11. * s,
        s,
        if c.light {alpha(accent,0.07)}else{[0.01, 0.02, 0.04, 0.22]},
        alpha(INK, 0.10),
    );
    let selected = ui.motion.list_position(rt.store.prefs.catalog_list);
    c.push_solid(|d| {
        let start = (left + (3. + selected * 41.) * s).round();
        d.push_rounded_rect(start, center - 17. * s, 39. * s, 34. * s, 8. * s, alpha(accent, 0.19));
    });
    for (i, list) in [false, true].into_iter().enumerate() {
        let x = left + (3. + 41. * i as f32) * s;
        let hit = control(
            x,
            center - 17. * s,
            39. * s,
            34. * s,
            HitAction::CatalogList(list),
        );
        let on = rt.store.prefs.catalog_list == list;
        let over = hit.contains(mx, my);
        let fade = ui.motion.toolbar_hover(2 + i, over);
        if !on && fade > 0.005 {
            c.push_solid(|d| d.push_rounded_rect(x, hit.y, hit.w, hit.h, 8. * s, alpha(accent, 0.10 * fade)));
        }
        let color = if on { accent } else { mix(INK_2, WHITE, fade) };
        if list {
            draw_list(c, x + 19.5 * s, center, s, color);
        } else {
            draw_icon(c, IconKind::Grid, x + 19.5 * s, center, 19. * s, color);
        }
        ui.hits.push(hit);
    }
    let sx = left - 290. * s;
    let sw = 276. * s;
    let hit = control(sx, center - 20. * s, sw, 40. * s, HitAction::FocusSearch);
    let focused = rt.search_focused && !preview_grid;
    let t = ui.motion.focus;
    let hot = hit.contains(mx, my);
    let hover = ui.motion.toolbar_hover(4, hot);
    let edge = if c.light { super::DARK_INK } else { INK };
    c.panel(
        [sx, hit.y, sw, hit.h],
        11. * s,
        s,
        if c.light { alpha(WHITE, 0.78) } else { [0.018, 0.023, 0.048, 0.44 + 0.20 * t] },
        alpha(mix(edge, accent, t), 0.14 + 0.54 * t + 0.16 * hover),
    );
    ui.hits.push(hit);
    draw_icon(
        c,
        IconKind::Search,
        sx + 20. * s,
        center,
        18. * s,
        if focused { accent } else { INK_2 },
    );
    let px = 14. * s;
    let text_x = sx + 38. * s;
    if query.is_empty() && !focused {
        c.text(
            text_x,
            center - px * 0.5,
            px,
            false,
            true,
            "Search mods",
            INK_2,
            false,
        );
        let k = sx + sw - 66. * s;
        c.panel(
            [k, center - 10.5 * s, 56. * s, 21. * s],
            5. * s,
            s,
            alpha(edge, 0.045),
            alpha(edge, 0.10),
        );
        c.text_centered_in(
            k,
            center - 10.5 * s,
            56. * s,
            21. * s,
            11. * s,
            true,
            true,
            "Ctrl K",
            INK_2,
            false,
        );
    } else {
        let mut tail = query;
        while !tail.is_empty() && c.measure(px, false, true, tail) > sw - 80. * s {
            tail = &tail[tail.chars().next().unwrap().len_utf8()..];
        }
        let right = text_x
            + c.text(
                text_x,
                center - px * 0.5,
                px,
                false,
                true,
                tail,
                WHITE,
                false,
            );
        if focused && tel.elapsed_secs.fract() < 0.56 {
            c.push_solid(|d| {
                d.push_rect(right + 2. * s, center - 9. * s, s.max(1.), 18. * s, accent)
            });
        }
        if !query.is_empty() {
            let clear = control(
                sx + sw - 36. * s,
                center - 20. * s,
                36. * s,
                40. * s,
                HitAction::ClearSearch,
            );
            draw_icon(
                c,
                IconKind::Close,
                sx + sw - 18. * s,
                center,
                15. * s,
                if clear.contains(mx, my) { WHITE } else { INK_2 },
            );
            ui.hits.push(clear);
        }
    }
}

// Short descriptions keep every card the same height in either font.
// Russian search terms supplement the existing English registry.
pub(super) fn labels(id: ModId) -> (&'static str, &'static str) {
    use ModId::*;
    match id {
        Keystrokes => ("Keyboard and mouse", "клавиши нажатия мышь"),
        Cps => ("Clicks per second", "клики кпс"),
        Fps => ("Frame rate", "кадры фпс"),
        Coordinates => ("Position and direction", "координаты позиция"),
        Ping => ("Network latency", "пинг задержка сеть"),
        Clock => ("Local time", "часы время"),
        ToggleSprint => ("Sprint without holding", "автобег спринт бег"),
        Crosshair => ("Custom reticle", "прицел"),
        Zoom => ("Magnify your view", "приближение зум"),
        Fullbright => ("World brightness", "яркость свет освещение"),
        Freelook => ("Look around freely", "обзор поворот"),
        ArmorStatus => ("Armor durability", "броня прочность"),
        PotionEffects => ("Effects and timers", "зелья эффекты таймеры"),
        ScoreboardTweaks => ("Sidebar layout", "табло счёт"),
        ReachCombo => ("Hit distance and streaks", "дистанция комбо удар"),
        ItemPhysics => ("Dropped items", "предметы физика"),
        OldAnimations => ("Classic combat motion", "анимации"),
        BlockHighlight => ("Selected block outline", "подсветка рамка блок"),
        DamageTint => ("Hit flash color", "урон цвет"),
        HurtCam => ("Camera shake on hit", "тряска урон камера"),
        GlintCustomizer => ("Enchantment shine", "зачарование блеск"),
        LowFire => ("Fire overlay height", "огонь высота"),
        FovChanger => ("Field of view", "угол поле зрения"),
        Particles => ("Particle scale and tint", "частицы"),
        TimeChanger => ("Time of day", "время день ночь"),
        WeatherChanger => ("Rain and snow", "погода дождь снег"),
        ChatTweaks => ("Chat and timestamps", "чат сообщения"),
        ConfirmDisconnect => ("Ask before leaving", "выход подтверждение"),
        ScrollableTooltips => ("Scroll long tooltips", "подсказки прокрутка"),
        Exclusive => ("Display mode", "экран полноэкранный режим"),
        SkinLayers => ("Raised skin details", "скин объём слои"),
        WavyCapes => ("Animated cloth", "плащ ветер анимация"),
        InventoryHud => ("Inventory preview", "инвентарь"),
        PlayerPreview => ("Player model", "игрок модель"),
        GuiBlur => ("Menu background", "фон размытие меню"),
        MotionBlur => ("Blur while moving", "движение размытие"),
        Skybox => ("Sky and atmosphere", "небо скайбокс"),
        Viewmodel => ("Hand and item position", "рука предмет положение"),
        ColorCorrection => ("World color and tone", "цвет коррекция фильтр"),
        Hotbar => ("Quick access slots", "слоты хотбар"),
        CameraTweaks => ("Perspective controls", "камера перспектива"),
        Nametags => ("Player labels", "ники имена"),
        ItemCounter => ("Track item counts", "счётчик счетчик предметы"),
    }
}
pub(super) fn rows(list: bool) -> usize {
    if list { 7 } else { 4 }
}
pub(super) fn columns(list: bool) -> usize {
    if list { 1 } else { 3 }
}
pub(super) fn stride(list: bool, height: f32) -> f32 {
    // Express the gap as a fraction of the available space so wheel and
    // keyboard steps stay aligned after changing UI scale.
    height * if list { 1.016 / 7. } else { 1.026 / 4. }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn cards(
    c: &mut Canvas<'_>,
    rt: &OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    mods: &[ModId],
    [x, top, w, h]: [f32; 4],
    [mx, my]: [f32; 2],
    s: f32,
    preview_grid: bool,
) -> f32 {
    let list = rt.store.prefs.catalog_list;
    let cols = columns(list);
    let pitch = stride(list, h);
    let gap = pitch * rows(list) as f32 - h;
    let width = (w + gap) / cols as f32 - gap;
    let height = pitch - gap;
    let bottom = top + h;
    let total = mods.len().div_ceil(cols) as f32 * pitch - gap;
    let scroll = if preview_grid {
        0.
    } else {
        ui.motion.grid_scroll.clamp(0., (total - h).max(0.))
    };
    let accent = accent(rt);
    let card = super::native::Theme::new(rt).card;
    for (index, &id) in mods.iter().enumerate() {
        let row = index / cols;
        let left = x + (index % cols) as f32 * (width + gap);
        let y = top + row as f32 * pitch - scroll;
        if y >= bottom - 0.01 || y + height <= top + 0.01 {
            continue;
        }
        // The middle rows fit entirely within the scrolling viewport. Keep
        // clipping turned on for boundary cards and their hover effects.
        let clip = c.clip_y;
        if clip.is_some_and(|(lo, hi)| y > lo + 8. * s && y + height < hi - 8. * s) {
            c.clip_y = None;
        }
        let blocked = rt.blocked_reason(id, &tel.server_host);
        let on = rt.store.profile().get(id).enabled && blocked.is_none();
        let body = control(left, y, width, height, HitAction::OpenModSettings(id));
        let mid = if list { y + height * 0.5 } else { y + 30. * s };
        let sw = control(
            left + width - 65. * s,
            mid - 21. * s,
            59. * s,
            42. * s,
            HitAction::ToggleMod(id),
        );
        let star = control(
            sw.x - 38. * s,
            mid - 19. * s,
            38. * s,
            38. * s,
            HitAction::ToggleFavorite(id),
        );
        let inside = my >= top && my < bottom;
        let over_star = inside && star.contains(mx, my);
        let over_sw = inside && sw.contains(mx, my);
        let hot = inside && body.contains(mx, my);
        let focused = rt.keyboard_mod == Some(id);
        let hover = ui.motion.hover(id, hot || focused);
        let level = ui.motion.mod_switch(id, on);
        let mark = c.vertex_mark();
        let bg = if c.glass {
            alpha(
                mix(card, accent, 0.085 * level + 0.065 * hover),
                0.77 + 0.12 * hover,
            )
        } else {
            let base = card;
            mix(base, accent, 0.12 * level + 0.07 * hover)
        };
        let rim = alpha(
            mix(if c.light{[0.18,0.15,0.27,1.]}else{INK}, accent, level),
            if focused {
                0.92
            } else {
                0.09 + 0.17 * level + 0.25 * hover
            },
        );
        let radius = if list { 10. } else { 13. };
        c.panel([left, y, width, height], radius * s, s, bg, rim);
        if c.glass && !rt.store.prefs.reduce_motion {
            let pointer = hot.then_some([(mx - left) / width, (my - y) / height]);
            let [u, v] = ui.motion.card_light(id, pointer, hover);
            if hover > 0.01 {
                let glow = alpha(accent, if c.light { 0.15 } else { 0.22 } * hover);
                let r = if list { 52. } else { 86. };
                c.push_solid(|d| d.push_clipped_glow(
                    [left + u * width, y + v * height], r * s,
                    [left, y, width, height], radius * s, glow,
                ));
            }
        }
        let icon = if blocked.is_some() {
            IconKind::Lock
        } else {
            icons::mod_icon(id)
        };
        let tint = mix(INK_2, accent, level);
        let icon_x = left + 33. * s;
        let side = (34. + 2. * hover) * s;
        c.push_solid(|d| d.push_rounded_rect(icon_x - side * 0.5, mid - side * 0.5,
            side, side, 10. * s, alpha(accent, 0.072 + 0.10 * level + 0.08 * hover)));
        if c.modern_font.is_some() && blocked.is_none() {
            icons::symbol(
                c,
                icons::mod_symbol(id),
                icon_x,
                mid,
                (22. + hover * 2.) * s,
                tint,
            );
        } else {
            draw_icon(c, icon, icon_x, mid, 22. * s, tint);
        }
        let reveal = if blocked.is_none() && !over_sw && !over_star {
            hover
        } else {
            0.
        };
        if reveal > 0.001
            && rt.store.prefs.native_preview
            && (id.meta().is_hud || id == ModId::Crosshair)
        {
            ui.live_preview = true;
            // Reserve the otherwise empty strip for the existing live preview.
            let (cx, cy, scale) = if list {
                (left + width - 213. * s, mid, 0.71)
            } else {
                (left + width * 0.404, mid + 2. * s, 0.57)
            };
            c.fade(reveal, |c| {
                preview(c, rt, tel, &ui.motion, id, cx, cy, s * scale, reveal)
            });
        }
        let starred = rt.store.prefs.favorites.contains(&id);
        let [star_hover, switch_hover, pulse] = ui.motion.card_actions(id, starred, over_star, over_sw);
        let star_x = star.x + star.w * 0.5;
        let opacity = if starred { 1. } else { 0.82 + 0.18 * hover };
        let highlight = (0.11 * star_hover + 0.13 * pulse).min(0.24);
        if highlight > 0.001 {
            let gold = if c.light { [0.87, 0.47, 0.02, 1.] } else { [1., 0.79, 0.29, 1.] };
            c.push_solid(|d| d.push_circle(star_x, mid, (14. + 2. * pulse) * s, alpha(gold, highlight)));
        }
        c.fade(opacity, |c| {
            draw_star(c, star_x, mid, s * (1. + 0.17 * pulse + 0.08 * star_hover), starred, over_star, hover)
        });
        super::widgets::switch(c, [sw.x + sw.w * 0.5, mid], 20. * s, level, accent,
            hover * 0.22 + 0.78 * switch_hover);
        let tx = left + if list { 62. * s } else { 16. * s };
        let text_y = if list {
            mid - 21. * s
        } else {
            y + height - 53. * s
        };
        let name = id.meta().name;
        let size = if c.minecraft_text { 16. } else { 18. } * s;
        let size = size * ((width - 34. * s) / c.measure(size, true, true, name).max(1.)).min(1.);
        c.text(
            tx,
            text_y,
            size,
            true,
            true,
            name,
            if blocked.is_some() { INK_2 } else { WHITE },
            false,
        );
        let reason = blocked.map(|host| format!("Blocked on {host}"));
        let sub = reason.as_deref().unwrap_or_else(|| labels(id).0);
        let px = if c.minecraft_text { 12.8 } else { 14.2 } * s;
        c.text(
            tx,
            text_y + 24. * s,
            px,
            false,
            true,
            sub,
            if blocked.is_some() {
                super::BAD
            } else {
                mix(INK_2, WHITE, 0.16)
            },
            false,
        );
        let enter = super::motion::ease((ui.motion.age - row.min(3) as f32 * 0.016) / 0.18);
        let fade = enter * (0.62 + 0.38 * ui.motion.page);
        if fade < 1. || y < top - 0.1 || y + height > bottom + 0.1 {
            c.modulate_since(mark, |py| {
                let a = if y < top - 0.1 {
                    ((py - top) / (17. * s)).clamp(0., 1.)
                } else {
                    1.
                };
                let b = if y + height > bottom + 0.1 {
                    ((bottom - py) / (17. * s)).clamp(0., 1.)
                } else {
                    1.
                };
                fade * a * b
            });
        }
        c.clip_y = clip;
        ui.hits.extend([body, star, sw]);
    }
    total
}

pub(super) fn footer(
    c: &mut Canvas<'_>,
    rt: &OverlayRuntime,
    tel: &OverlayTelemetry,
    [x, y, w]: [f32; 3],
    s: f32,
) {
    let active = filtered_mods(rt, ModCategory::Enabled, "", &tel.server_host).count();
    let text = format!("{active} of {} enabled", rt.library().included_count());
    // Center the hints in the 35-unit footer plus the frame's lower inset.
    let mid = (y + (35. * s + (super::MENU_PAD * s).round()) * 0.5).round();
    let accent = accent(rt);
    let dot = if active > 0 { accent } else { INK_2 };
    c.push_solid(|d| d.push_circle(x + 4. * s, mid, 3.5 * s, dot));
    let end = x + 15. * s + c.text(x + 15. * s, mid - 6.5 * s, 13. * s, true, true, &text, INK_2, false);
    let shortcuts: &[(&str, &str)] = if rt.search_focused {
        &[("Enter", "Open"), ("Esc", "Clear")]
    } else {
        &[("Arrows", "Select"), ("Space", "Toggle"), ("Enter", "Settings")]
    };
    let edge = if c.light { super::DARK_INK } else { WHITE };
    let mut right = x + w;
    for &(key, action) in shortcuts.iter().rev() {
        let kw = c.measure(12. * s, true, true, key) + 15. * s;
        let tw = c.measure(13. * s, false, true, action);
        let left = right - tw - 7. * s - kw;
        if left < end + 16. * s { break; }
        c.push_solid(|d| {
            d.push_rounded_rect(left, mid - 10. * s, kw, 20. * s, 5. * s, alpha(edge, 0.06));
            d.push_rounded_border(left, mid - 10. * s, kw, 20. * s, 5. * s, false, alpha(edge, 0.11));
        });
        c.text_centered_in(left, mid - 10. * s, kw, 20. * s, 12. * s, true, true, key, INK, false);
        c.text(right - tw, mid - 6.5 * s, 13. * s, false, true, action, INK_2, false);
        right = left - 18. * s;
    }
}

pub(super) fn active(rt: &OverlayRuntime) -> bool {
    rt.mode == crate::overlay_state::OverlayMode::Menu
        && rt.page == OverlayPage::Mods
        && rt.active_mod_settings.is_none()
        && rt.store.prefs.catalog_layout()
}
pub(super) fn set_opacity(rt: &mut OverlayRuntime, ui: &OverlayUiState, x: f32, now: f64) {
    if let Some(hit) = ui
        .hits
        .iter()
        .find(|h| matches!(h.action, HitAction::GlassOpacity))
    {
        let t = ((x - hit.x) / hit.w.max(1.)).clamp(0., 1.);
        let opacity = 34 + (58. * t).round() as u8;
        if opacity != rt.store.prefs.glass_opacity {
            rt.store.prefs.glass_opacity = opacity;
            rt.mark_changed(now);
        }
    }
}

pub(super) fn keyboard(
    rt: &mut OverlayRuntime,
    ui: &OverlayUiState,
    input: &super::OverlayInput<'_>,
    host: &str,
) -> bool {
    if input.ctrl_down {
        return false;
    }
    let list = rt.store.prefs.catalog_list;
    let cols = columns(list);
    let delta = match input.last_pressed_key.unwrap_or("") {
        "ArrowUp" => -(cols as isize),
        "ArrowDown" => cols as isize,
        "ArrowLeft" if !rt.search_focused => -1,
        "ArrowRight" if !rt.search_focused => 1,
        "Space" if !rt.search_focused => 0,
        _ if input.enter_pressed && !rt.search_focused => 0,
        _ => return false,
    };
    let q = rt.search_query.trim().to_lowercase();
    let mods = super::menu::ordered_mods(rt, rt.category, &q, host);
    if mods.is_empty() {
        return false;
    }
    let current = mods.iter().position(|id| Some(*id) == rt.keyboard_mod);
    if delta == 0 {
        let Some(i) = current else { return false };
        let id = mods[i];
        if input.enter_pressed {
            rt.grid_return_y = rt.scroll_y;
            rt.active_mod_settings = Some(id);
            rt.invalidate();
        } else {
            rt.toggle_mod(id, host, input.now_secs);
            if !rt.category.matches(id, rt, host) {
                rt.keyboard_mod = mods
                    .get(i + 1)
                    .or_else(|| i.checked_sub(1).map(|k| &mods[k]))
                    .copied();
            }
        }
        return true;
    }
    let i = current.map_or(0, |i| i.saturating_add_signed(delta).min(mods.len() - 1));
    rt.search_focused = false;
    rt.keyboard_mod = Some(mods[i]);
    if let Some([_, _, _, height]) = ui.scroll_area {
        let step = stride(list, height);
        let y = (i / cols) as f32 * step;
        rt.scroll_y = rt
            .scroll_y
            .clamp((y - (rows(list) - 1) as f32 * step).max(0.), y);
    }
    rt.invalidate();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ScaledResolution,
        overlay_state::OverlayStore,
        overlay_ui::{OverlayInput, build_overlay_full_batches, handle_overlay_input},
    };

    #[test]
    fn cursor_light_follows_both_axes_and_stays_in_its_card() {
        let mut rt = OverlayRuntime::default();
        rt.store.prefs.glass_menu = true;
        rt.store.prefs.native_preview = false;
        rt.open_menu();
        let mut ui = OverlayUiState::default();
        draw(&mut rt, &mut ui);
        let card = ui.hits.iter().find(|r| matches!(r.action,
            HitAction::OpenModSettings(ModId::Crosshair))).unwrap().clone();
        for (i, (u, v)) in [(0.23, 0.18), (0.65, 0.83), (0.995, 0.99)].into_iter().enumerate() {
            let x = card.x + u * card.w;
            let y = card.y + v * card.h;
            let tel = OverlayTelemetry { elapsed_secs: i as f64 + 1., ..Default::default() };
            let batches = build_overlay_full_batches(&mut rt, &mut ui, &tel,
                ScaledResolution::new(1280,720,2,false), x,y,None);
            let light = batches.batches.iter().flat_map(|(_,b)| b.vertices.chunks_exact(4))
                .find(|q| q[0].uv[0] < -38. && q.iter().all(|p| p.pos[0] >= card.x &&
                    p.pos[0] <= card.x + card.w && p.pos[1] >= card.y && p.pos[1] <= card.y + card.h))
                .expect("highlight within Crosshair");
            // Reconstruct the center from the cropped radial texture coordinates.
            for axis in 0..2 {
                let radius = (light[2].pos[axis] - light[0].pos[axis]) /
                    (light[2].uv[axis] - light[0].uv[axis]);
                let center = light[0].pos[axis] - (light[0].uv[axis] + 40.) * radius;
                assert!((center - [x,y][axis]).abs() < 1.);
            }
        }
        rt.store.prefs.reduce_motion = true;
        let f = build_overlay_full_batches(&mut rt, &mut ui, &Default::default(),
            ScaledResolution::new(1280,720,2,false), card.x + 5., card.y + 5., None);
        assert!(f.batches.iter().flat_map(|(_, b)| b.vertices.chunks_exact(4))
            .all(|q| q[0].uv[0] > -38. || !card.contains(q[0].pos[0], q[0].pos[1])));
    }

    fn draw(rt: &mut OverlayRuntime, ui: &mut OverlayUiState) {
        build_overlay_full_batches(
            rt,
            ui,
            &OverlayTelemetry::default(),
            ScaledResolution::new(1280, 720, 2, false),
            0.,
            0.,
            None,
        );
    }
    #[test]
    fn glass_grid_and_list_keep_whole_rows_and_click_targets_in_both_fonts() {
        let font = crate::modern_font::ModernFontAtlas::try_load_bundled().unwrap();
        let tel = OverlayTelemetry {
            elapsed_secs: 2.,
            ..Default::default()
        };
        for (w, h) in [(640, 480), (1280, 720), (2560, 1385), (3440, 1440)] {
            for list in [false, true] {
                let res = ScaledResolution::new(w, h, 0, false);
                let mut reference = None;
                for pixel in [false, true] {
                    let mut rt = OverlayRuntime::default();
                    rt.open_menu();
                    rt.store.prefs.overlay_pixel_text = pixel;
                    rt.store.prefs.catalog_list = list;
                    let mut ui = OverlayUiState::default();
                    build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
                    let [left, top, _, height] = ui.scroll_area.unwrap();
                    let filters: Vec<_> = ui
                        .hits
                        .iter()
                        .filter(|r| matches!(r.action, HitAction::SelectCategory(_)))
                        .collect();
                    assert_eq!(filters.len(), ModCategory::ALL.len());
                    assert!(filters.iter().all(|r| r.x + r.w < left));
                    assert!(
                        ui.hits
                            .iter()
                            .any(|r| matches!(r.action, HitAction::EnterEditor))
                    );
                    let search = ui
                        .hits
                        .iter()
                        .find(|r| matches!(r.action, HitAction::FocusSearch))
                        .unwrap();
                    assert!(search.w > 5. * search.h && search.y + search.h < top);
                    let mut cards = Vec::new();
                    for r in &ui.hits {
                        if let HitAction::OpenModSettings(id) = r.action {
                            let star = ui
                                .hits
                                .iter()
                                .find(|a| matches!(a.action,HitAction::ToggleFavorite(k) if k==id))
                                .unwrap();
                            let toggle = ui
                                .hits
                                .iter()
                                .find(|a| matches!(a.action,HitAction::ToggleMod(k) if k==id))
                                .unwrap();
                            assert!(
                                star.x + star.w <= toggle.x + 0.01
                                    && toggle.x + toggle.w <= r.x + r.w
                            );
                            assert!(r.y >= top - 0.01 && r.y + r.h <= top + height + 0.01);
                            cards.push([r.x, r.y, r.w, r.h]);
                        }
                    }
                    assert_eq!(cards.len(), if list { 7 } else { 12 });
                    assert!(
                        (cards.last().unwrap()[1] + cards.last().unwrap()[3] - top - height).abs()
                            < 0.1
                    );
                    if let Some(bounds) = reference {
                        assert_eq!(cards, bounds);
                    }
                    reference = Some(cards);
                    rt.scroll_y = ui.max_scroll_y;
                    build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., Some(&font));
                    assert!(
                        ui.hits
                            .iter()
                            .any(|r| matches!(r.action, HitAction::ToggleMod(ModId::ItemCounter)))
                    );
                }
            }
        }
    }
    #[test]
    fn keyboard_and_russian_search_respect_server_restrictions() {
        let mut rt = OverlayRuntime::default();
        rt.open_menu();
        let mut ui = OverlayUiState::default();
        draw(&mut rt, &mut ui);
        let key = |rt: &mut OverlayRuntime, ui: &OverlayUiState, key| {
            handle_overlay_input(
                rt,
                ui,
                &OverlayInput {
                    last_pressed_key: Some(key),
                    enter_pressed: key == "Enter",
                    ..Default::default()
                },
                "mc.hypixel.net",
            );
        };
        for _ in 0..5 {
            key(&mut rt, &ui, "ArrowDown");
        }
        assert!(rt.scroll_y > 0.);
        key(&mut rt, &ui, "Enter");
        assert_eq!(rt.active_mod_settings, Some(ModId::PotionEffects));
        handle_overlay_input(
            &mut rt,
            &ui,
            &OverlayInput {
                escape_pressed: true,
                ..Default::default()
            },
            "",
        );
        assert!(rt.scroll_y > 0.);
        handle_overlay_input(
            &mut rt,
            &ui,
            &OverlayInput {
                ctrl_down: true,
                last_pressed_key: Some("KeyK"),
                ..Default::default()
            },
            "",
        );
        let typed = "ЯРКОСТЬ".chars().collect::<Vec<_>>();
        handle_overlay_input(
            &mut rt,
            &ui,
            &OverlayInput {
                typed_chars: &typed,
                ..Default::default()
            },
            "",
        );
        draw(&mut rt, &mut ui);
        assert!(
            ui.hits
                .iter()
                .any(|r| matches!(r.action, HitAction::ToggleMod(ModId::Fullbright)))
        );
        key(&mut rt, &ui, "ArrowDown");
        let before = rt.store.profile().get(ModId::Fullbright).enabled;
        key(&mut rt, &ui, "Space");
        assert_ne!(before, rt.store.profile().get(ModId::Fullbright).enabled);
        rt.keyboard_mod = Some(ModId::Freelook);
        rt.search_query.clear();
        let before = rt.store.profile().get(ModId::Freelook).enabled;
        key(&mut rt, &ui, "Space");
        assert_eq!(before, rt.store.profile().get(ModId::Freelook).enabled);
        assert!(rt.toast.is_some());
    }
    #[test]
    fn glass_opacity_and_list_survive_save_load() {
        let mut rt = OverlayRuntime::default();
        rt.open_menu();
        let mut ui = OverlayUiState::default();
        draw(&mut rt, &mut ui);
        let click = |rt: &mut OverlayRuntime, ui: &OverlayUiState, r: &HitRegion| {
            handle_overlay_input(
                rt,
                ui,
                &OverlayInput {
                    left_pressed: true,
                    left_down: true,
                    mouse_x: r.x + r.w * 0.5,
                    mouse_y: r.y + r.h * 0.5,
                    ..Default::default()
                },
                "",
            );
        };
        click(
            &mut rt,
            &ui,
            ui.hits
                .iter()
                .find(|h| matches!(h.action, HitAction::CatalogList(true)))
                .unwrap(),
        );
        assert!(
            !ui.hits
                .iter()
                .any(|h| matches!(h.action, HitAction::GlassOpacity))
        );
        rt.page = OverlayPage::Preferences;
        draw(&mut rt, &mut ui);
        click(
            &mut rt,
            &ui,
            ui.hits
                .iter()
                .find(|h| matches!(h.action, HitAction::GlassOpacity))
                .unwrap(),
        );
        assert_eq!(rt.store.prefs.glass_opacity, 63);
        handle_overlay_input(
            &mut rt,
            &ui,
            &OverlayInput {
                left_down: true,
                mouse_x: 1500.,
                ..Default::default()
            },
            "",
        );
        rt.close();
        assert!(!rt.dragging_glass);
        assert!(rt.dirty_save);
        let saved: OverlayStore =
            serde_json::from_slice(&serde_json::to_vec(&rt.store).unwrap()).unwrap();
        assert!(saved.prefs.catalog_list);
        assert_eq!(saved.prefs.glass_opacity, 92);
    }
}
