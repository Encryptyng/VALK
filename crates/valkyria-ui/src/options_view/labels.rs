//! Scope typography to menu builders. Text fields, world labels and chat keep
//! the bitmap metrics used for caret placement, wrapping and hit tests.
use crate::modern_font::{ModernFontAtlas, PINNED_MODERN_FONT_ATLAS_KEY};
use crate::{ScreenDrawBatches, ScreenTexture, UiDrawList};
use std::{cell::RefCell, sync::Arc};

#[derive(Default)]
struct MenuStyle {
    modern: bool,
    font: Option<Arc<ModernFontAtlas>>,
}

thread_local! {
    static STYLE: RefCell<MenuStyle> = const { RefCell::new(MenuStyle { modern: false, font: None }) };
}

pub fn with_menu_style<T>(
    modern: bool,
    font: Option<Arc<ModernFontAtlas>>,
    build: impl FnOnce() -> T,
) -> T {
    struct Restore(MenuStyle);
    impl Drop for Restore {
        fn drop(&mut self) {
            STYLE.set(std::mem::take(&mut self.0));
        }
    }
    let _restore = Restore(STYLE.replace(MenuStyle { modern, font }));
    build()
}

pub fn modern_text_active() -> bool {
    STYLE.with_borrow(|style| style.font.is_some())
}

pub(crate) fn modern_controls() -> bool {
    STYLE.with_borrow(|style| style.modern)
}

pub(crate) fn modern_caption(
    list: &mut UiDrawList,
    x: f32,
    y: f32,
    width: f32,
    scale: f32,
    text: &str,
) -> bool {
    STYLE.with_borrow(|style| {
        let Some(font) = style.font.as_ref().filter(|f| f.supports(text)) else {
            return false;
        };
        let px = 11.5 * scale;
        let px = px * (width / font.measure_text(px, false, text).max(1.)).min(1.);
        let top = y + 4. * scale - font.line_height_px(px) * 0.5;
        font.push_text(
            list,
            x.round(),
            top.round(),
            px,
            false,
            text,
            [0.87, 0.9, 1., 1.],
            false,
        );
        true
    })
}

pub(crate) fn modern_label(
    list: &mut UiDrawList,
    [x, y, w, h]: [i32; 4],
    scale: f32,
    text: &str,
    color: [f32; 4],
) -> bool {
    STYLE.with_borrow(|style| {
        let Some(font) = style
            .font
            .as_ref()
            .filter(|f| f.supports(text) && !text.contains('§'))
        else {
            return false;
        };
        let px = if h == 8 { 13. } else { 11.5 } * scale;
        let width = font.measure_text(px, true, text);
        let px = px * (((w - 6).max(1) as f32 * scale) / width.max(1.)).min(1.);
        let left = (x as f32 + 0.5 * w as f32) * scale - font.measure_text(px, true, text) * 0.5;
        let top = (y as f32 + 0.5 * h as f32) * scale - font.line_height_px(px) * 0.5;
        let color = if color == crate::screens::BUTTON_TEXT_HOVERED {
            [1.; 4]
        } else {
            color
        };
        font.push_text(
            list,
            left.round(),
            top.round(),
            px,
            true,
            text,
            color,
            h == 8,
        );
        true
    })
}

pub(crate) fn push_modern_label(
    out: &mut ScreenDrawBatches,
    rect: [i32; 4],
    scale: f32,
    text: &str,
    color: [f32; 4],
) -> bool {
    if !modern_text_active() {
        return false;
    }
    let list = out.batch_mut(ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY));
    modern_label(list, rect, scale, text, color)
}
