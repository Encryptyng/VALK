//! The UI owns text entry only. The client validates, applies and saves a submitted limit.
use super::{
    HitAction, OverlayActionOutput, OverlayInput, OverlayMode, OverlayPage, OverlayRuntime, OverlayUiState,
};

#[derive(Clone, Debug, Default)]
pub struct RamEditor {
    pub current: String,
    pub(super) draft: Option<String>,
    pub(super) selected: bool,
    pub error: Option<String>,
}

impl RamEditor {
    pub(super) fn begin(&mut self) {
        self.draft.get_or_insert_with(|| self.current.clone());
        self.selected = true;
        self.error = None;
    }

    pub(crate) fn cancel(&mut self) {
        self.draft = None;
        self.selected = false;
        self.error = None;
    }

    pub fn applied(&mut self, value: String) {
        self.current = value;
        self.cancel();
    }
}

pub(super) fn input(
    rt: &mut OverlayRuntime,
    ui: &OverlayUiState,
    i: &OverlayInput<'_>,
    out: &mut OverlayActionOutput,
) -> bool {
    let Some(editor) = &mut rt.ram else { return false };
    let Some(value) = &mut editor.draft else { return false };
    if rt.mode != OverlayMode::Menu || rt.page != OverlayPage::Preferences || rt.color_picker.is_some() {
        editor.cancel();
        return false;
    }
    if i.escape_pressed {
        editor.cancel();
        rt.invalidate();
        return true;
    }
    if i.left_pressed {
        let hit = ui.hits.iter().rev().find(|r| r.contains(i.mouse_x, i.mouse_y));
        if !matches!(hit.map(|r| &r.action), Some(HitAction::RamEdit | HitAction::RamApply | HitAction::RamAuto)) {
            editor.cancel();
            rt.invalidate();
        }
        return false;
    }
    if i.ctrl_down && i.last_pressed_key == Some("KeyA") {
        editor.selected = true;
    }
    if i.backspace_pressed || i.last_pressed_key == Some("Delete") {
        if editor.selected || !i.backspace_pressed {
            value.clear();
        } else {
            value.pop();
        }
        editor.selected = false;
        editor.error = None;
    }
    if let Some(paste) = i.paste_text {
        let text = paste.trim();
        if text.is_empty() || text.len() > 9 || !text.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
        {
            editor.error = Some("Paste a number in GB".into());
            rt.invalidate();
            return true;
        }
        *value = text.replace(',', ".");
        editor.selected = false;
        editor.error = None;
    } else if !i.ctrl_down {
        for &ch in i.typed_chars {
            if !ch.is_ascii_digit() && !matches!(ch, '.' | ',') {
                continue;
            }
            if editor.selected {
                value.clear();
                editor.selected = false;
            }
            if value.len() < 9 {
                value.push(if ch == ',' { '.' } else { ch });
                editor.error = None;
            }
        }
    }
    if i.enter_pressed {
        out.ram_limit = Some(value.clone());
    }
    if i.enter_pressed
        || i.backspace_pressed
        || i.paste_text.is_some()
        || !i.typed_chars.is_empty()
        || i.last_pressed_key.is_some()
    {
        rt.invalidate();
    }
    true
}
