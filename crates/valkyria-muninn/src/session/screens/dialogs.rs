//! Sleep, end credits, achievements and statistics screens.

use crate::session::SessionScreen;
use crate::session::GameSession;
use valkyria_assets::VanillaAssets;
use valkyria_protocol::ClientPacket;
use valkyria_ui::achievements_and_stats::{AchievementsAction, StatsAction};
use valkyria_ui::extra_menus::EndCreditsState;
use valkyria_ui::menus::{SleepScreenAction, sleep_click_at};
use valkyria_ui::ScaledResolution;

impl GameSession {
    /// Loads the full vanilla 1.8.9 End Poem (`assets/minecraft/texts/end.txt`) and Credits
    /// (`assets/minecraft/texts/credits.txt`) from `client_jar_path` (or the assets directory),
    /// matching `GuiWinGame.java:63-116`.
    pub fn load_vanilla_end_credits(username: &str, client_jar_path: &std::path::Path) -> EndCreditsState {
        let read_text = |inner: &str| -> Option<String> {
            if let Ok(mut assets) = VanillaAssets::open(client_jar_path)
                && let Ok(bytes) = assets.read_bytes(inner)
                && let Ok(s) = String::from_utf8(bytes)
            {
                return Some(s.strip_prefix('\u{FEFF}').unwrap_or(&s).to_owned());
            }
            let local_path = crate::paths().assets.join(inner.strip_prefix("assets/")?);
            if let Ok(s) = std::fs::read_to_string(&local_path) {
                return Some(s.strip_prefix('\u{FEFF}').unwrap_or(&s).to_owned());
            }
            None
        };
        let end_txt = read_text("assets/minecraft/texts/end.txt");
        let credits_txt = read_text("assets/minecraft/texts/credits.txt");
        match (end_txt, credits_txt) {
            (Some(e), Some(c)) => EndCreditsState::from_vanilla_texts(&e, &c, username),
            (Some(e), None) => EndCreditsState::from_vanilla_texts(&e, "", username),
            (None, Some(c)) => EndCreditsState::from_vanilla_texts("", &c, username),
            (None, None) => EndCreditsState::new(username),
        }
    }

    pub fn handle_sleep_click(&mut self, resolution: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> bool {
        if self.sleeping && sleep_click_at(resolution, mouse_x_px, mouse_y_px) == Some(SleepScreenAction::LeaveBed) {
            self.audio.play_ui_click();
            self.sleeping = false;
            self.sleep_ticks = 0;
            self.sleep_bed_pos = None;
            self.chat_input.clear_input();
            self.tab_complete.reset();
            self.chat.reset_scroll();
            let _ = self.client.send(ClientPacket::EntityAction {
                entity_id: self.self_entity_id,
                action_id: 2, // STOP_SLEEPING
                action_param: 0,
            });
            return true;
        }
        false
    }

    pub fn handle_achievements_input(
        &mut self,
        resolution: ScaledResolution,
        left_click: bool,
        left_down: bool,
        scroll_delta: i32,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) {
        let mut close = false;
        if let Some(ach) = &mut self.achievements_screen {
            if left_click {
                if ach.mouse_down(resolution, mouse_x_px, mouse_y_px, 0) == AchievementsAction::CloseDone {
                    close = true;
                }
            } else if left_down {
                ach.mouse_drag(resolution, mouse_x_px, mouse_y_px);
            } else {
                ach.mouse_up();
            }
            if scroll_delta != 0 {
                ach.handle_mouse_wheel(scroll_delta as f32);
            }
        }
        if close {
            self.audio.play_ui_click();
            self.achievements_screen = None;
            self.set_screen(SessionScreen::PauseMenu);
        }
    }

    pub fn handle_stats_input(
        &mut self,
        resolution: ScaledResolution,
        left_click: bool,
        left_down: bool,
        scroll_delta: i32,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) {
        let mut close = false;
        if let Some(st) = &mut self.stats_screen {
            if left_click {
                match st.mouse_clicked(resolution, mouse_x_px, mouse_y_px, 0, self.elapsed_secs) {
                    StatsAction::CloseDone => close = true,
                    StatsAction::SwitchedTab(_) | StatsAction::SortedColumn(_) => {
                        self.audio.play_ui_click();
                    }
                    StatsAction::None => {}
                }
            } else if left_down {
                st.mouse_dragged(resolution, mouse_y_px);
            } else {
                st.mouse_released();
            }
            if scroll_delta != 0 {
                st.handle_mouse_wheel(scroll_delta as f32);
            }
        }
        if close {
            self.audio.play_ui_click();
            self.stats_screen = None;
            self.set_screen(SessionScreen::PauseMenu);
        }
    }
}
