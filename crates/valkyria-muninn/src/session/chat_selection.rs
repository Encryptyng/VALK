//! Selection in the open received-message history, independent of the outgoing draft.
use super::GameSession;
use valkyria_chat::{ChatHistory, ChatMessage};
use valkyria_render::FrameInput;
use valkyria_ui::{ScaledResolution, quad::chat_carets, vanilla_hud::calculate_chatbox_width};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Point {
    row: usize, // 0 is newest
    col: usize, // Unicode scalar index, excluding formatting
}

#[derive(Default)]
pub(super) struct Selection {
    from: Point,
    to: Point,
    press: Option<(f32, f32, bool)>,
    dragged: bool,
    version: u64,
    anchor: Option<(u64,String)>,
}

fn carets(msg: &ChatMessage, colors: bool) -> Vec<f32> {
    chat_carets(if colors { msg.formatted_text() } else { &msg.plain_text })
}

fn nearest(xs: &[f32], x: f32) -> usize {
    xs.windows(2).position(|p| x < (p[0] + p[1]) * 0.5).unwrap_or(xs.len()-1)
}

impl Selection {
    // Row numbers shift whenever the server pushes new messages. Keep the same anchor.
    fn rebase(&mut self, chat: &ChatHistory) {
        if self.version == chat.version() { return; }
        if let Some((tick,text)) = &self.anchor {
            let mut candidates = chat.messages().iter().enumerate()
                .filter(|(_,m)| m.received_tick == *tick && m.formatted_text() == text);
            if let Some((row,_)) = candidates.next() && candidates.next().is_none()
                && let Some(end) = self.to.row.checked_add(row).and_then(|v| v.checked_sub(self.from.row))
                && end < chat.messages().len() {
                self.from.row = row;
                self.to.row = end;
                self.version = chat.version();
                return;
            }
        }
        *self = Self::default();
        self.version = chat.version();
    }

    pub fn key(&self) -> u64 {
        if self.from == self.to { return 0; }
        let pack = |p: Point| (p.row as u64) << 32 | p.col as u64;
        pack(self.from).wrapping_mul(0x9e3779b97f4a7c15) ^ pack(self.to)
    }

    fn ranges<'a>(&self, chat: &'a ChatHistory) -> impl Iterator<Item=(usize,&'a ChatMessage,usize,usize)> {
        let (a,b) = if self.from.row > self.to.row ||
            (self.from.row == self.to.row && self.from.col < self.to.col) {
            (self.from,self.to)
        } else { (self.to,self.from) };
        let valid = self.version == chat.version() && a != b;
        (b.row..=a.row).rev().filter_map(move |i| {
            if !valid { return None; }
            let msg = chat.messages().get(i)?;
            let start = if i == a.row { a.col } else { 0 };
            let end = if i == b.row { b.col } else { msg.plain_text.chars().count() };
            Some((i,msg,start,end))
        })
    }

    fn text(&self, chat: &ChatHistory) -> String {
        self.ranges(chat).map(|(_,msg,l,r)| msg.plain_text.chars().skip(l)
            .take(r.saturating_sub(l)).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    pub fn highlights(&self, chat: &ChatHistory, colors: bool) -> Vec<(usize,f32,f32)> {
        self.ranges(chat).filter_map(|(row,msg,l,r)| {
            let xs = carets(msg, colors);
            Some((row,*xs.get(l)?,*xs.get(r)?))
        }).collect()
    }
}

impl GameSession {
    pub(super) fn select_chat(&mut self, resolution: ScaledResolution, input: &FrameInput, lines: usize, typed: bool) {
        let selection = &mut self.extras.selection;
        selection.rebase(&self.chat);
        if typed || input.paste_text.is_some() || input.cut_pressed || input.backspace_pressed
            || input.delete_pressed || input.select_all_pressed || input.up_pressed || input.down_pressed {
            *selection = Selection::default();
        }
        let (mouse_x_px,mouse_y_px) = (input.mouse_x_px,input.mouse_y_px);
        let gui_scale = resolution.scale_factor.max(1) as f32;
        let chat_scale = self.chat_scale.clamp(0.0,1.0);
        let first = self.chat.scroll_pos();
        let visible_lines = lines.min(self.chat.messages().len().saturating_sub(first));
        let clickable = visible_lines > 0 && chat_scale > 0. && self.chat_visibility < 2;
        if clickable && (input.left_click_pressed || input.right_click_pressed || selection.press.is_some()) {
            let chat_x = (mouse_x_px / gui_scale - 2.) / chat_scale;
            let line_height = (9. + self.tuning.chat_gap as f32) * chat_scale;
            let row_from_bottom = (resolution.scaled_height as f32 - 28. - mouse_y_px / gui_scale) / line_height;
            let inside = (0.0..visible_lines as f32).contains(&row_from_bottom)
                && chat_x >= 0.
                && chat_x <= calculate_chatbox_width(self.chat_width) as f32 / chat_scale + 4.;
            let row = first + (row_from_bottom.floor() as usize).min(visible_lines - 1);
            let msg = &self.chat.messages()[row];
            let caret_positions = carets(msg,self.chat_colors);
            let at = Point { row, col: nearest(&caret_positions, chat_x) };
            if input.right_click_pressed && inside && caret_positions.len() > 1 {
                *selection = Selection { from: Point {row,col:0}, to: Point {row,col:caret_positions.len()-1},
                    version:self.chat.version(), anchor:Some((msg.received_tick,msg.formatted_text().to_owned())),
                    ..Default::default() };
                self.pending_set_clipboard = Some(msg.plain_text.clone());
            } else if input.left_click_pressed {
                *selection = Selection::default();
                if inside {
                    selection.anchor = Some((msg.received_tick,msg.formatted_text().to_owned()));
                    selection.from = at;
                    selection.to = at;
                    selection.version = self.chat.version();
                    selection.press = Some((mouse_x_px,mouse_y_px,input.shift_down));
                }
            }
            if let Some((press_x_px,press_y_px,shift)) = selection.press {
                selection.dragged |= (mouse_x_px-press_x_px).abs().max((mouse_y_px-press_y_px).abs()) >= 2.0;
                if selection.dragged { selection.to = at; }
                if !input.left_mouse_down {
                    selection.press = None;
                    if !selection.dragged && inside {
                        self.handle_chat_click(resolution,press_x_px,press_y_px,shift);
                        return;
                    }
                }
            }
        } else if !clickable || input.left_click_pressed {
            *selection = Selection::default();
        }
        if input.copy_pressed {
            let text = selection.text(&self.chat);
            if !text.is_empty() {
                self.pending_set_clipboard = Some(text);
            } else if !self.chat_input.text.is_empty() {
                self.pending_set_clipboard = Some(self.chat_input.text.clone());
            }
        }
    }
}
