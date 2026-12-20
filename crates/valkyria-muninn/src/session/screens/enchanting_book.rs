//! The book pose belongs to one enchanting table window. Closing or replacing
//! the window drops the animation together with its input slot.
use crate::session::{GameSession, SessionScreen, WindowKind};

#[derive(Debug, Default)]
pub(super) struct EnchantingBook {
    open: f32,
    previous_open: f32,
    flip: f32,
    previous_flip: f32,
    target_flip: f32,
    flip_velocity: f32,
    previous_input: Option<(i16, i16)>,
}

impl EnchantingBook {
    fn tick(&mut self, input_item: Option<(i16, i16)>, has_enchant_options: bool, tick_count: u64) {
        if input_item != self.previous_input {
            self.previous_input = input_item;
            let mut rng = tick_count.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) ^ 0xA5A5_1890_u64;
            let mut next_i4 = || -> i32 {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((rng >> 32) % 4) as i32
            };
            for _ in 0..16 {
                let delta = (next_i4() - next_i4()) as f32;
                self.target_flip += delta;
                if self.flip > self.target_flip + 1.0 || self.flip < self.target_flip - 1.0 {
                    break;
                }
            }
        }
        self.previous_flip = self.flip;
        self.previous_open = self.open;
        if has_enchant_options || input_item.is_some() {
            self.open = (self.open + 0.2).min(1.0);
        } else {
            self.open = (self.open - 0.2).max(0.0);
        }
        let dv = ((self.target_flip - self.flip) * 0.4).clamp(-0.2, 0.2);
        self.flip_velocity += (dv - self.flip_velocity) * 0.9;
        self.flip += self.flip_velocity;
    }

    pub(in crate::session) fn pose(&self, partial_ticks: f32) -> (f32, f32) {
        let open = self.previous_open + (self.open - self.previous_open) * partial_ticks;
        let flip = self.previous_flip + (self.flip - self.previous_flip) * partial_ticks;
        (open.clamp(0.0, 1.0), flip)
    }
}

impl GameSession {
    pub(in crate::session) fn tick_enchanting_book(&mut self) {
        if let SessionScreen::Window(window) = &mut self.screen
            && window.kind == WindowKind::EnchantingTable
        {
            let item = window
                .container
                .slots
                .first()
                .and_then(Option::as_ref)
                .map(|stack| (stack.item_id, stack.damage));
            let has_options = self.enchanting_state.options.iter().any(|option| option.level_cost > 0);
            window.book.tick(item, has_options, self.tick_count);
        }
    }
}
