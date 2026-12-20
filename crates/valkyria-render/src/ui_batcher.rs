//! CPU-side UI, entity, and spectator-vision batch packing plus Win32 clipboard helpers.

use std::ops::Range;

use valkyria_models::{EntityVertex, MobTextureKey};
use valkyria_ui::{ScreenDrawBatches, ScreenTexture, UiDrawList, UiVertex, VanillaHudBatches};

use crate::types::SpectatorVisionMode;

#[inline]
pub(crate) const fn mob_texture_key_index(key: MobTextureKey) -> usize {
    key.index()
}

#[inline]
pub(crate) const fn mob_texture_key_name(key: MobTextureKey) -> &'static str {
    key.asset_key()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EntityDrawCmd {
    pub(crate) skin: MobTextureKey,
    pub(crate) index_range: Range<u32>,
}

/// Pack all per-skin 3D entity batches into a single shared vertex/index buffer so the
/// 3D entity pass performs one GPU upload per frame with zero mid-pass buffer overwrites.
pub(crate) fn pack_entity_batches(
    batches: &[(MobTextureKey, Vec<EntityVertex>, Vec<u32>)],
    out_verts: &mut Vec<EntityVertex>,
    out_indices: &mut Vec<u32>,
    out_cmds: &mut Vec<EntityDrawCmd>,
) {
    out_verts.clear();
    out_indices.clear();
    out_cmds.clear();

    for (skin, verts, indices) in batches {
        if verts.is_empty() || indices.is_empty() {
            continue;
        }
        let base_vertex = out_verts.len() as u32;
        let idx_start = out_indices.len() as u32;
        out_verts.extend_from_slice(verts);
        out_indices.extend(indices.iter().map(|&idx| idx + base_vertex));
        let idx_end = out_indices.len() as u32;
        out_cmds.push(EntityDrawCmd {
            skin: *skin,
            index_range: idx_start..idx_end,
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScreenDrawCmd {
    pub(crate) texture: ScreenTexture,
    pub(crate) index_range: Range<u32>,
    /// When `true`, renders with `crosshair_invert_pipeline` (`OneMinusDstColor, OneMinusSrcColor`).
    pub(crate) invert_blend: bool,
}

/// Pack optional vanilla 1.8.9 HUD batches (`GuiWidgets` -> `GuiIcons` -> `GuiIcons[invert]` -> `Solid` -> `FontAscii`)
/// followed by optional interactive [`ScreenDrawBatches`] into a single shared vertex/index buffer
/// in exact painter's order so Pass 6 performs one GPU upload per frame.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn pack_ui_batches(
    hud: Option<&VanillaHudBatches>,
    screen: Option<&ScreenDrawBatches>,
    out_verts: &mut Vec<UiVertex>,
    out_indices: &mut Vec<u32>,
    out_cmds: &mut Vec<ScreenDrawCmd>,
) {
    out_verts.clear();
    out_indices.clear();
    out_cmds.clear();

    let mut append_list = |texture: ScreenTexture, list: &UiDrawList, invert_blend: bool| {
        if list.is_empty() {
            return;
        }
        let base_vertex = out_verts.len() as u32;
        let idx_start = out_indices.len() as u32;
        out_verts.extend_from_slice(&list.vertices);
        out_indices.extend(list.indices.iter().map(|&idx| idx + base_vertex));
        let idx_end = out_indices.len() as u32;
        out_cmds.push(ScreenDrawCmd {
            texture,
            index_range: idx_start..idx_end,
            invert_blend,
        });
    };

    if let Some(batches) = hud {
        let ordered: [(ScreenTexture, &UiDrawList, bool); 9] = [
            (ScreenTexture::GuiWidgets, &batches.widgets, false),
            (ScreenTexture::BlockAtlas, &batches.block_icons, false),
            (ScreenTexture::BlockIconAtlas, &batches.block_iso_icons, false),
            (ScreenTexture::ItemAtlas, &batches.item_icons, false),
            (ScreenTexture::GuiIcons, &batches.icons, false),
            (ScreenTexture::GuiIcons, &batches.crosshair, true),
            (ScreenTexture::Solid, &batches.solid, false),
            (ScreenTexture::FontAscii, &batches.font, false),
            (ScreenTexture::FontUnicode04, &batches.font_unicode04, false),
        ];
        for (texture, list, invert_blend) in ordered {
            append_list(texture, list, invert_blend);
        }
        for (&page, list) in &batches.font_unicode_pages {
            append_list(ScreenTexture::FontUnicodePage(page), list, false);
        }
    }

    if let Some(screen_batches) = screen {
        for (texture, list) in &screen_batches.batches {
            append_list(*texture, list, false);
        }
    }
}

pub(crate) fn append_screen_batches(
    batches: &ScreenDrawBatches,
    out_verts: &mut Vec<UiVertex>,
    out_indices: &mut Vec<u32>,
    out_cmds: &mut Vec<ScreenDrawCmd>,
) {
    append_screen_batches_with_blend(batches, false, out_verts, out_indices, out_cmds);
}

pub(crate) fn append_screen_batches_with_blend(
    batches: &ScreenDrawBatches,
    invert_blend: bool,
    out_verts: &mut Vec<UiVertex>,
    out_indices: &mut Vec<u32>,
    out_cmds: &mut Vec<ScreenDrawCmd>,
) {
    for (texture, list) in &batches.batches {
        if list.vertices.is_empty() || list.indices.is_empty() {
            continue;
        }
        let v_base = out_verts.len() as u32;
        let i_start = out_indices.len() as u32;
        out_verts.extend_from_slice(&list.vertices);
        out_indices.extend(list.indices.iter().map(|&idx| idx + v_base));
        let i_end = out_indices.len() as u32;
        if let Some(last) = out_cmds.last_mut()
            && last.texture == *texture
            && last.invert_blend == invert_blend
            && last.index_range.end == i_start
        {
            last.index_range.end = i_end;
        } else {
            out_cmds.push(ScreenDrawCmd {
                texture: *texture,
                index_range: i_start..i_end,
                invert_blend,
            });
        }
    }
}

/// Pure-Rust OS clipboard access (`user32.dll` / `kernel32.dll` on Windows, safe no-op elsewhere).
#[cfg(windows)]
mod win_clipboard {
    use std::ffi::c_void;

    pub(crate) const CF_UNICODETEXT: u32 = 13;
    pub(crate) const GMEM_MOVEABLE: u32 = 0x0002;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(u_format: u32) -> *mut c_void;
        fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalSize(h_mem: *mut c_void) -> usize;
    }

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }

    struct GlobalLockGuard(*mut c_void);
    impl Drop for GlobalLockGuard {
        fn drop(&mut self) {
            unsafe {
                GlobalUnlock(self.0);
            }
        }
    }

    pub fn read_text() -> Option<String> {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let _clip = ClipboardGuard;

            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return None;
            }
            let max_bytes = GlobalSize(handle);
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let _lock = GlobalLockGuard(handle);

            let max_units = max_bytes / std::mem::size_of::<u16>();
            if max_units == 0 {
                return Some(String::new());
            }
            let slice = std::slice::from_raw_parts(ptr, max_units);
            let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
            Some(String::from_utf16_lossy(&slice[..len]))
        }
    }

    pub fn write_text(text: &str) -> bool {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        let byte_len = wide.len().saturating_mul(std::mem::size_of::<u16>());

        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            let _clip = ClipboardGuard;

            if EmptyClipboard() == 0 {
                return false;
            }
            let h_mem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
            if h_mem.is_null() {
                return false;
            }
            let dst = GlobalLock(h_mem) as *mut u16;
            if dst.is_null() {
                GlobalFree(h_mem);
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            GlobalUnlock(h_mem);

            if SetClipboardData(CF_UNICODETEXT, h_mem).is_null() {
                // OS did not take ownership on failure; free allocation.
                GlobalFree(h_mem);
                return false;
            }
            true
        }
    }
}

#[cfg(target_os = "linux")]
mod win_clipboard {
    use std::io::Write;
    use std::process::{Command, Stdio};

    pub fn read_text() -> Option<String> {
        let try_cmd = |prog: &str, args: &[&str]| -> Option<String> {
            let out = Command::new(prog).args(args).output().ok()?;
            if out.status.success() {
                String::from_utf8(out.stdout).ok()
            } else {
                None
            }
        };
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            if let Some(t) = try_cmd("wl-paste", &["--no-newline"]) {
                return Some(t);
            }
        }
        try_cmd("xclip", &["-o", "-selection", "clipboard"])
            .or_else(|| try_cmd("xsel", &["--clipboard", "--output"]))
    }

    pub fn write_text(text: &str) -> bool {
        let try_write = |prog: &str, args: &[&str]| -> bool {
            let Ok(mut child) = Command::new(prog)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                return false;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            child.wait().is_ok_and(|s| s.success())
        };
        if std::env::var_os("WAYLAND_DISPLAY").is_some() && try_write("wl-copy", &[]) {
            return true;
        }
        try_write("xclip", &["-selection", "clipboard"])
            || try_write("xsel", &["--clipboard", "--input"])
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod win_clipboard {
    pub fn read_text() -> Option<String> {
        None
    }

    pub fn write_text(_text: &str) -> bool {
        false
    }
}

/// Safely reads UTF-8 text from the OS clipboard (`CF_UNICODETEXT` on Windows, `None` elsewhere).
pub fn read_clipboard_text() -> Option<String> {
    win_clipboard::read_text()
}

/// Safely writes UTF-8 text to the OS clipboard (`CF_UNICODETEXT` on Windows, no-op elsewhere).
pub fn write_clipboard_text(text: &str) -> bool {
    win_clipboard::write_text(text)
}

/// Builds lightweight fullscreen post-tint draw batches for vanilla 1.8.9 spectator mob vision
/// (`CreeperGreen`, `EndermanInvert`, `SpiderMultiEye`), rendered at the start of Pass 6.
pub(crate) fn build_spectator_vision_batches(
    mode: SpectatorVisionMode,
    width: f32,
    height: f32,
) -> Option<ScreenDrawBatches> {
    if mode == SpectatorVisionMode::None || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let mut batches = ScreenDrawBatches::new();
    let solid = batches.batch_mut(ScreenTexture::Solid);
    match mode {
        SpectatorVisionMode::None => return None,
        SpectatorVisionMode::CreeperGreen => {
            // Phosphor green CRT wash + subtle top/bottom vignette bars
            solid.push_rect(0.0, 0.0, width, height, [0.12, 0.72, 0.14, 0.34]);
            let band = (height * 0.08).max(8.0);
            solid.push_rect(0.0, 0.0, width, band, [0.02, 0.24, 0.04, 0.28]);
            solid.push_rect(0.0, height - band, width, band, [0.02, 0.24, 0.04, 0.28]);
        }
        SpectatorVisionMode::EndermanInvert => {
            // Exact vanilla 1.8.9 `shaders/post/invert.json` (`1.0 - DiffuseColor.rgb`):
            // a fullscreen pure-white quad rendered with `OneMinusDstColor, OneMinusSrcColor`
            // computes `1 * (1 - dst) + dst * (1 - 1) = 1.0 - dst` per channel!
            solid.push_rect(0.0, 0.0, width, height, [1.0, 1.0, 1.0, 1.0]);
        }
        SpectatorVisionMode::SpiderMultiEye => {
            // Multi-quad compound-eye tint & ocular partition bars (3×2 arachnid lens grid)
            solid.push_rect(0.0, 0.0, width, height, [0.42, 0.14, 0.12, 0.18]);
            let bar_h = (height * 0.015).max(3.0);
            let bar_w = (width * 0.012).max(3.0);
            let bar_col = [0.06, 0.02, 0.02, 0.44];
            // Horizontal midline divider
            solid.push_rect(0.0, height * 0.5 - bar_h * 0.5, width, bar_h, bar_col);
            // Vertical 1/3 and 2/3 dividers
            solid.push_rect(width / 3.0 - bar_w * 0.5, 0.0, bar_w, height, bar_col);
            solid.push_rect(width * (2.0 / 3.0) - bar_w * 0.5, 0.0, bar_w, height, bar_col);
            // Peripheral outer eye frame
            solid.push_rect(0.0, 0.0, width, bar_h * 2.0, bar_col);
            solid.push_rect(0.0, height - bar_h * 2.0, width, bar_h * 2.0, bar_col);
        }
    }
    Some(batches)
}

/// Pack optional spectator-vision backdrop, optional pre-HUD batches (tints + nametags),
/// optional vanilla HUD, optional overlays, and optional interactive screens into a single
/// Pass 6 vertex/index upload in exact painter's order.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pack_ui_batches_full(
    backdrop: Option<&ScreenDrawBatches>,
    backdrop_invert: bool,
    pre_hud: Option<&ScreenDrawBatches>,
    hud: Option<&VanillaHudBatches>,
    overlay: Option<&ScreenDrawBatches>,
    screen: Option<&ScreenDrawBatches>,
    out_verts: &mut Vec<UiVertex>,
    out_indices: &mut Vec<u32>,
    out_cmds: &mut Vec<ScreenDrawCmd>,
) {
    out_verts.clear();
    out_indices.clear();
    out_cmds.clear();

    if let Some(bg) = backdrop {
        append_screen_batches_with_blend(bg, backdrop_invert, out_verts, out_indices, out_cmds);
    }
    if let Some(pre) = pre_hud {
        append_screen_batches(pre, out_verts, out_indices, out_cmds);
    }

    if let Some(batches) = hud {
        let ordered: [(ScreenTexture, &UiDrawList, bool); 9] = [
            (ScreenTexture::GuiWidgets, &batches.widgets, false),
            (ScreenTexture::BlockAtlas, &batches.block_icons, false),
            (ScreenTexture::BlockIconAtlas, &batches.block_iso_icons, false),
            (ScreenTexture::ItemAtlas, &batches.item_icons, false),
            (ScreenTexture::GuiIcons, &batches.icons, false),
            (ScreenTexture::GuiIcons, &batches.crosshair, true),
            (ScreenTexture::Solid, &batches.solid, false),
            (ScreenTexture::FontAscii, &batches.font, false),
            (ScreenTexture::FontUnicode04, &batches.font_unicode04, false),
        ];
        for (texture, list, invert_blend) in ordered {
            if list.is_empty() {
                continue;
            }
            let base_vertex = out_verts.len() as u32;
            let idx_start = out_indices.len() as u32;
            out_verts.extend_from_slice(&list.vertices);
            out_indices.extend(list.indices.iter().map(|&idx| idx + base_vertex));
            let idx_end = out_indices.len() as u32;
            out_cmds.push(ScreenDrawCmd {
                texture,
                index_range: idx_start..idx_end,
                invert_blend,
            });
        }
        for (&page, list) in &batches.font_unicode_pages {
            if list.is_empty() {
                continue;
            }
            let base_vertex = out_verts.len() as u32;
            let idx_start = out_indices.len() as u32;
            out_verts.extend_from_slice(&list.vertices);
            out_indices.extend(list.indices.iter().map(|&idx| idx + base_vertex));
            let idx_end = out_indices.len() as u32;
            out_cmds.push(ScreenDrawCmd {
                texture: ScreenTexture::FontUnicodePage(page),
                index_range: idx_start..idx_end,
                invert_blend: false,
            });
        }
    }

    if let Some(ov) = overlay {
        append_screen_batches(ov, out_verts, out_indices, out_cmds);
    }
    if let Some(sc) = screen {
        append_screen_batches(sc, out_verts, out_indices, out_cmds);
    }
}

/// Pack optional spectator-vision backdrop, optional vanilla HUD, optional overlays, and optional
/// interactive screens into a single Pass 6 vertex/index upload in exact painter's order.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn pack_ui_batches_with_backdrop(
    backdrop: Option<&ScreenDrawBatches>,
    hud: Option<&VanillaHudBatches>,
    overlay: Option<&ScreenDrawBatches>,
    screen: Option<&ScreenDrawBatches>,
    out_verts: &mut Vec<UiVertex>,
    out_indices: &mut Vec<u32>,
    out_cmds: &mut Vec<ScreenDrawCmd>,
) {
    pack_ui_batches_full(
        backdrop,
        false,
        None,
        hud,
        overlay,
        screen,
        out_verts,
        out_indices,
        out_cmds,
    );
}
