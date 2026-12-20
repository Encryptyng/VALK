//! Top-Right Achievement Notification Toast (`GuiAchievement.java`)

use super::{
    AchievementDef, FONT_LINE_HEIGHT, TOAST_DURATION_SECS, TOAST_HEADER_YELLOW, TOAST_HEIGHT, TOAST_SLIDE_DISTANCE,
    TOAST_WIDTH, UV_ACHIEVEMENT_TOAST, WHITE, is_valid_resolution, push_achievement_icon, wrap_text_lines,
};
use crate::i18n_bridge::tr;
use crate::screens::{ScreenDrawBatches, ScreenTexture, SlotItem, push_screen_text};
use crate::vanilla_hud::ScaledResolution;
use std::collections::{HashMap, VecDeque};

/// Exact 1-to-1 state machine for vanilla Minecraft 1.8.9 `GuiAchievement`.
///
/// Slides down smoothly from above the top-right screen edge (`y = -36` -> `y = 0`), holds at
/// `y = 0` for 2.25s, and slides back up to `y = -36` over a total of `3.0` seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AchievementToast {
    /// Currently displayed achievement (`None` when idle).
    pub active: Option<&'static AchievementDef>,
    /// Yellow top header string (`"Achievement get!"` in normal mode, achievement title in hint mode).
    pub header: String,
    /// White second-line string (achievement title in normal mode, hint description in permanent mode).
    pub description: String,
    /// Start timestamp in seconds (`GuiAchievement.notificationTime`).
    pub started_at_secs: f64,
    /// `true` when displaying the persistent `"Press 'E' to open your inventory."` tutorial banner.
    pub permanent: bool,
    /// FIFO queue of pending achievements waiting to display after the current toast finishes.
    pub queue: VecDeque<&'static AchievementDef>,
}

impl AchievementToast {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Immediately displays an achievement toast (`GuiAchievement.displayAchievement`).
    pub fn display_achievement(&mut self, achievement: &'static AchievementDef, now_secs: f64) {
        self.active = Some(achievement);
        self.header = tr("achievement.get", "Achievement get!").into_owned();
        self.description = tr(achievement.stat_id, achievement.title).into_owned();
        self.started_at_secs = if now_secs.is_finite() { now_secs } else { 0.0 };
        self.permanent = false;
    }

    /// Displays a permanent unformatted hint toast (e.g. `openInventory` tutorial banner,
    /// `GuiAchievement.displayUnformattedAchievement`).
    pub fn display_unformatted_achievement(
        &mut self,
        achievement: &'static AchievementDef,
        inventory_key_name: &str,
        now_secs: f64,
    ) {
        self.active = Some(achievement);
        self.header = tr(achievement.stat_id, achievement.title).into_owned();
        self.description = achievement.formatted_description(inventory_key_name);
        // Exact GuiAchievement.java:41: notificationTime = getSystemTime() + 2500L (starts mid-slide).
        self.started_at_secs = if now_secs.is_finite() {
            now_secs + 2.5
        } else {
            2.5
        };
        self.permanent = true;
    }

    /// Displays `achievement` immediately if idle (or replacing a permanent hint), otherwise queues it.
    pub fn enqueue_achievement(&mut self, achievement: &'static AchievementDef, now_secs: f64) {
        if self.active.is_none() || self.permanent || !self.is_visible_at(now_secs) {
            self.display_achievement(achievement, now_secs);
        } else {
            self.queue.push_back(achievement);
        }
    }

    /// Clears any active toast and queued notifications (`GuiAchievement.clearAchievements`).
    pub fn clear(&mut self) {
        self.active = None;
        self.header.clear();
        self.description.clear();
        self.started_at_secs = 0.0;
        self.permanent = false;
        self.queue.clear();
    }

    /// Advances toast expiration and automatically starts the next queued achievement if ready.
    pub fn update(&mut self, now_secs: f64) {
        if !now_secs.is_finite() {
            return;
        }
        if self.active.is_some() && !self.permanent {
            let t = (now_secs - self.started_at_secs) / TOAST_DURATION_SECS;
            if !(0.0..=1.0).contains(&t) {
                self.active = None;
            }
        }
        if self.active.is_none()
            && let Some(next) = self.queue.pop_front()
        {
            self.display_achievement(next, now_secs);
        }
    }

    /// Returns `true` if a toast is currently visible at `now_secs`.
    pub fn is_visible_at(&self, now_secs: f64) -> bool {
        self.current_y(now_secs).is_some()
    }

    /// Computes the exact vanilla `GuiAchievement.updateAchievementWindow` Y coordinate (in scaled
    /// GUI pixels, ranging from `-36` off-screen up to `0` fully visible), or `None` if inactive/expired.
    pub fn current_y(&self, now_secs: f64) -> Option<i32> {
        let _ = self.active?;
        if !now_secs.is_finite() || !self.started_at_secs.is_finite() {
            return None;
        }
        let mut progress = (now_secs - self.started_at_secs) / TOAST_DURATION_SECS;
        if !self.permanent {
            if !(0.0..=1.0).contains(&progress) {
                return None;
            }
        } else if progress > 0.5 {
            progress = 0.5;
        } else if progress < 0.0 {
            // Permanent hint starts at `now + 2.5s` in vanilla; clamp to 0.0 until elapsed.
            progress = 0.0;
        }

        Some(achievement_toast_slide_y(progress))
    }
}

/// Exact vanilla `GuiAchievement.java:81-95` smooth quartic slide-in / hold / slide-out formula.
///
/// - `progress = 0.0` -> `-36` (off-screen above `y = -32`)
/// - `progress in 0.125..=0.875` -> `0` (held fully visible at top-right)
/// - `progress = 1.0` -> `-36` (off-screen)
#[inline]
pub fn achievement_toast_slide_y(progress: f64) -> i32 {
    if !progress.is_finite() {
        return -(TOAST_SLIDE_DISTANCE as i32);
    }
    let mut v = progress.clamp(0.0, 1.0) * 2.0;
    if v > 1.0 {
        v = 2.0 - v;
    }
    v *= 4.0;
    v = 1.0 - v;
    if v < 0.0 {
        v = 0.0;
    }
    v *= v;
    v *= v;
    -((v * TOAST_SLIDE_DISTANCE) as i32)
}

/// Renders the active top-right [`AchievementToast`] into [`ScreenDrawBatches`].
///
/// Matches `GuiAchievement.updateAchievementWindow` (`160×32` anchored at `(sw - 160, y)`,
/// yellow `"Achievement get!"` at `(+30, +7)`, white title at `(+30, +18)`, and `16×16` icon
/// at `(+8, +8)`).
pub fn build_achievement_toast(
    res: ScaledResolution,
    toast: &AchievementToast,
    now_secs: f64,
    icon_overrides: &HashMap<(u16, u16), SlotItem>,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }
    let Some(achievement) = toast.active else {
        return out;
    };
    let Some(y) = toast.current_y(now_secs) else {
        return out;
    };

    let gui_scale = res.scale_factor as f32;
    let gui_width = res.scaled_width as i32;
    let x = gui_width - TOAST_WIDTH;

    // 1. Authentic vanilla `achievement_background.png` toast plaque (`96, 202, 160, 32`)
    out.batch_mut(ScreenTexture::AchievementBackground)
        .push_textured_rect(
            (x as f32) * gui_scale,
            (y as f32) * gui_scale,
            (TOAST_WIDTH as f32) * gui_scale,
            (TOAST_HEIGHT as f32) * gui_scale,
            UV_ACHIEVEMENT_TOAST,
            WHITE,
        );

    // 2. Achievement icon (16x16 at (x + 8, y + 8))
    push_achievement_icon(
        &mut out,
        x + 8,
        y + 8,
        16.0,
        gui_scale,
        achievement,
        icon_overrides,
        WHITE,
    );

    // 3. Text lines (`GuiAchievement.java:101-106`, Unicode + localized)
    if toast.permanent {
        let wrapped = wrap_text_lines(&toast.description, 120);
        for (i, line) in wrapped.iter().take(2).enumerate() {
            push_screen_text(
                &mut out,
                ((x + 30) as f32) * gui_scale,
                ((y + 7 + (i as i32) * FONT_LINE_HEIGHT) as f32) * gui_scale,
                gui_scale,
                line,
                WHITE,
                false,
            );
        }
    } else {
        push_screen_text(
            &mut out,
            ((x + 30) as f32) * gui_scale,
            ((y + 7) as f32) * gui_scale,
            gui_scale,
            &toast.header,
            TOAST_HEADER_YELLOW,
            false,
        );
        push_screen_text(
            &mut out,
            ((x + 30) as f32) * gui_scale,
            ((y + 18) as f32) * gui_scale,
            gui_scale,
            &toast.description,
            WHITE,
            false,
        );
    }

    out.prune_empty();
    out
}
