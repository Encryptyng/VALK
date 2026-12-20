//! Optional client-side controls. Keep the server clock, simulation and inventory untouched.
use super::GameSession;
use valkyria_ui::overlay_state::{ModId, OverlayProfile};

#[derive(Default)]
pub(super) struct Extras {
    pub weather: Option<u8>,
    time: Option<i64>,
    pub particles: Option<Particles>,
    pub fire: Option<f32>,
    pub fov: Option<(f32, bool)>,
    pub confirm: bool,
    pub confirm_until: f64,
    pub scroll: bool,
    pub tooltip: valkyria_ui::screens::TooltipScroll,
    pub tooltip_scroll_rev: u64,
    pub last_tooltip_screen_ver: Option<u64>,
    pub world_changed: bool,
    pub heads: super::head_icons::HeadIcons,
    pub selection: super::chat_selection::Selection,
    pub inventory_tick: Option<u64>,
    gui: f32,
    motion: f32,
    phosphor: Option<f32>,
    phosphor_clock: valkyria_render::post_process::PhosphorClock,
    trail_pose: Option<([f64; 3], i32)>,
    pub skin_depth: f32,
    pub local_layers_only: bool,
    pub cape_wave: f32,
    pub cape_fallback: bool,
    pub fallback_uploaded: bool,
    pub local_pixels: Option<Vec<u8>>,
    pub local_mask: Option<valkyria_models::cosmetics::SkinMask>,
    pub skin_masks: std::collections::HashMap<u64, valkyria_models::cosmetics::SkinMask>,
    view: Option<[f32; 2]>,
    chat: Chat,
}

#[derive(Default)]
struct Chat {
    stamp: bool,
    format:i16,
    group: bool,
    last: String,
    count: u32,
    id: i32,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Particles {
    density: usize,
    pub size: f32,
    tint: Option<[f32; 4]>,
}

impl Particles {
    pub fn keep(self, index: usize) -> bool {
        (index * 37 + 13) % 100 < self.density
    }
    pub fn color(self, rgba: &mut [f32; 4]) {
        if let Some(tint) = self.tint {
            let light = rgba[0].max(rgba[1]).max(rgba[2]);
            for i in 0..3 {
                rgba[i] = tint[i] * light;
            }
        }
    }
    #[cfg(test)]
    pub fn quads(self, vertices: &mut Vec<valkyria_particles::ParticleVertex>, indices: &mut Vec<u32>) {
        if vertices.len() % 4 != 0 || indices.len() != vertices.len() / 4 * 6 {
            return;
        }
        let mut kept = 0;
        for i in 0..vertices.len() / 4 {
            if !self.keep(i) {
                continue;
            }
            let mut center = [0.; 3];
            for v in &vertices[i * 4..i * 4 + 4] {
                for (j, p) in center.iter_mut().enumerate() {
                    *p += v.pos[j] * 0.25;
                }
            }
            for j in 0..4 {
                let mut v = vertices[i * 4 + j];
                for (p, c) in v.pos.iter_mut().zip(center) {
                    *p = c + (*p - c) * self.size;
                }
                self.color(&mut v.color);
                vertices[kept * 4 + j] = v;
            }
            for j in 0..6 {
                indices[kept * 6 + j] = indices[i * 6 + j].saturating_sub(((i - kept) * 4) as u32);
            }
            kept += 1;
        }
        vertices.truncate(kept * 4);
        indices.truncate(kept * 6);
    }
}

impl Extras {
    pub fn sync(&mut self, p: &OverlayProfile, tick: u64, dimension: i32) -> bool {
        let active = |id| {
            let cfg = p.get(id);
            cfg.enabled.then_some(cfg)
        };
        let strength = |id| active(id).map(|c| c.effects.strength.min(100) as f32 * 0.01);
        self.fire = strength(ModId::LowFire);
        self.fov = strength(ModId::FovChanger).map(|x| (x, p.get(ModId::FovChanger).animations.bow_fov));
        self.time = active(ModId::TimeChanger).map(|cfg| [6000, 12000, 18000, 23000][cfg.mode.min(3) as usize]);
        self.weather = active(ModId::WeatherChanger)
            .filter(|_| dimension == 0)
            .map(|cfg| cfg.mode.min(2));
        self.gui = strength(ModId::GuiBlur).unwrap_or_default();
        self.motion = strength(ModId::MotionBlur).unwrap_or_default();
        let blur = p.get(ModId::MotionBlur);
        self.phosphor = (self.motion > 0. && blur.mode == 0).then(|| {
            // Motion Blur 2.0 supplies the same coefficient for all three channels.
            (69 + 3 * blur.effects.phosphor_level()) as f32 / 100.
        });
        self.skin_depth = strength(ModId::SkinLayers).unwrap_or_default();
        self.local_layers_only = p.get(ModId::SkinLayers).mode == 1;
        self.cape_wave = strength(ModId::WavyCapes).unwrap_or_default();
        self.cape_fallback = active(ModId::WavyCapes).is_some_and(|cfg| cfg.mode == 0);
        let new_scroll = p.get(ModId::ScrollableTooltips).enabled;
        if self.scroll != new_scroll {
            self.scroll = new_scroll;
            self.tooltip_scroll_rev = self.tooltip_scroll_rev.wrapping_add(1);
            self.last_tooltip_screen_ver = None;
        }
        self.confirm = p.get(ModId::ConfirmDisconnect).enabled;
        let chat = p.get(ModId::ChatTweaks);
        self.chat.format=chat.val(valkyria_ui::details::Field::Stamp);
        self.chat.stamp = chat.enabled && chat.chat.timestamps;
        self.chat.group = chat.enabled && chat.chat.group_repeats;
        if !self.chat.group {
            self.chat.count = 0;
            self.chat.last.clear();
        }
        let old = self.particles;
        self.particles = active(ModId::Particles).map(|c| Particles {
            density: c.effects.strength.min(100) as usize,
            size: c.effects.particle_scale.clamp(25, 200) as f32 * 0.01,
            tint: c.effects.tint_particles.then(|| c.effect_rgba(tick as f64 / 20.)),
        });
        old != self.particles
    }
    pub fn decorate(&mut self, json: &str, spans: &mut Vec<valkyria_chat::interactive_chat::ChatSpan>) -> i32 {
        use valkyria_chat::interactive_chat::ChatSpan;
        let chat = &mut self.chat;
        if chat.stamp {
            let (h, m, s) = super::live_controller::local_wall_clock_hms();
            let time=match chat.format {
                1=>format!("{h:02}:{m:02}"),
                2=>format!("{}:{m:02} {}",(h+11)%12+1,if h<12 {"AM"} else {"PM"}),
                _=>format!("{h:02}:{m:02}:{s:02}"),
            };
            spans.insert(0,ChatSpan::plain(format!("§8[{time}] §r")));
        }
        if !chat.group {
            return 0;
        }
        if chat.count > 0 && chat.last == json {
            chat.count = chat.count.saturating_add(1);
            spans.push(ChatSpan::plain(format!(" §7(x{})", chat.count)));
        } else {
            chat.last.clear();
            chat.last.push_str(json);
            chat.count = 1;
            chat.id = chat.id.checked_sub(1).unwrap_or(-1);
        }
        chat.id
    }

    /// Keep collecting moving objects even when the camera is stationary.
    pub fn history(&mut self, paused: bool, pos: [f64; 3], perspective: i32, dt: f32) -> Option<f32> {
        let Some(coefficient) = self.phosphor.filter(|_| !paused) else {
            self.trail_pose = None;
            self.phosphor_clock.reset();
            return None;
        };
        let last = self.trail_pose.replace((pos, perspective));
        let continuous = last.is_some_and(|(previous, view)| {
            view == perspective && previous.into_iter().zip(pos).all(|(a, b)| (a - b).abs() < 4.)
        });
        if self.world_changed || !continuous {
            self.phosphor_clock.reset();
            return Some(0.);
        }
        Some(self.phosphor_clock.advance(coefficient, dt))
    }

    pub fn blur(&mut self, menu: bool, view: [f32; 2], delta_secs: f32, height: u32, fov: f32) -> u32 {
        if menu || self.motion == 0. || self.phosphor.is_some() {
            self.view = None;
            return if menu && self.gui > 0. {
                valkyria_render::post_process::gui_blur(0, (self.gui * height as f32 / 100.).round().clamp(1., 16.) as u32)
            } else {
                0
            };
        }
        let Some(last) = self.view.replace(view) else { return 0 };
        if !(0.0..0.15).contains(&delta_secs) {
            return 0;
        }
        let scale = self.motion * 0.012 * height as f32 / (delta_secs.max(0.001) * fov.max(10.));
        let dx = (view[0] - last[0] + 180.).rem_euclid(360.) - 180.;
        valkyria_render::post_process::motion_blur(dx * scale, (view[1] - last[1]) * scale)
    }
}

impl GameSession {
    pub(super) fn visual_time(&self) -> i64 {
        self.extras.time.map_or(self.time_of_day, |t| {
            (self.time_of_day.max(0) / 24000 * 24000).saturating_add(t)
        })
    }
    pub(super) fn visual_rain(&self, partial: f32) -> f32 {
        match self.extras.weather {
            None => self.weather.interpolated_rain(partial),
            Some(0) => 0.,
            Some(_) => 1.,
        }
    }
    pub(super) fn visual_thunder(&self, partial: f32) -> f32 {
        if self.extras.weather.is_some() {
            0.
        } else {
            self.weather.interpolated_thunder(partial)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_are_opt_in_and_weather_stays_in_overworld() {
        let mut profile = OverlayProfile::default_profile();
        let mut ex = Extras::default();
        assert!(!ex.sync(&profile, 1, 0));
        assert!(ex.fire.is_none() && ex.fov.is_none() && ex.weather.is_none());
        assert!(!profile.get(ModId::Exclusive).enabled);
        let weather = profile.get_mut(ModId::WeatherChanger);
        weather.enabled = true;
        weather.mode = 2;
        profile.get_mut(ModId::LowFire).enabled = true;
        ex.sync(&profile, 2, 0);
        assert_eq!(ex.weather, Some(2));
        assert!((ex.fire.unwrap() - 0.3).abs() < 0.0001);
        ex.sync(&profile, 3, -1);
        assert!(ex.weather.is_none());
    }

    #[test]
    fn phosphor_preserves_seven_reference_levels_and_resets_on_camera_cuts() {
        let mut profile = OverlayProfile::default_profile();
        let mut ex = Extras::default();
        for (strength, expected) in [(12, 0.72), (29, 0.75), (43, 0.78), (57, 0.81),
                                     (71, 0.84), (86, 0.87), (100, 0.90)] {
            let blur = profile.get_mut(ModId::MotionBlur);
            blur.enabled = true;
            blur.effects.strength = strength;
            ex.sync(&profile, 1, 0);
            assert_eq!(ex.history(true, [0.; 3], 0, 0.01), None);
            assert_eq!(ex.history(false, [0.; 3], 0, 0.01), Some(0.));
            assert_eq!(ex.history(false, [0.; 3], 0, 1. / 144.), Some(expected));
            assert_eq!(ex.history(false, [0.; 3], 0, 0.0001), Some(1.));
            assert_eq!(ex.history(false, [30.; 3], 0, 0.01), Some(0.));
            assert_eq!(ex.history(false, [30.; 3], 1, 0.01), Some(0.));
            assert_eq!(ex.history(false, [30.; 3], 1, 0.5), Some(0.));
        }
        profile.get_mut(ModId::MotionBlur).effects.strength = 0;
        ex.sync(&profile, 1, 0);
        assert_eq!(ex.history(false, [0.; 3], 0, 0.01), None);
    }

    #[test]
    fn blur_skips_idle_frames_and_resets_after_menus() {
        let mut ex = Extras { motion: 1., gui: 0.7, ..Default::default() };
        let mut frame = |menu, yaw| ex.blur(menu, [yaw, 0.], 0.01, 1080, 90.);
        assert_eq!(frame(false, 179.), 0);
        let packed = frame(false, -179.);
        assert!((129..192).contains(&(packed & 255)));
        assert_eq!(packed >> 8, 128);
        assert_eq!(frame(false, -179.), 0);
        assert!(frame(true, 0.) > 65536);
        assert_eq!(frame(false, 30.), 0);
    }

    #[test]
    fn chat_runs_only_replace_their_own_previous_message() {
        let mut ex = Extras::default();
        let mut spans = Vec::new();
        assert_eq!(ex.decorate("a", &mut spans), 0);
        ex.chat.group = true;
        let id = ex.decorate("a", &mut spans);
        assert_ne!(id, 0);
        assert_eq!(ex.decorate("a", &mut spans), id);
        assert!(spans[0].text.ends_with("(x2)"));
        assert_ne!(ex.decorate("b", &mut spans), id);
        assert_ne!(ex.decorate("a", &mut spans), id);
        assert_eq!(ex.chat.count, 1);
    }

    #[test]
    fn density_and_tint_preserve_alpha() {
        let style = Particles { density: 40, size: 2., tint: Some([1.,0.,0.,1.]) };
        let mut color = [0.2,0.3,0.6,0.4];
        style.color(&mut color);
        assert_eq!(color, [0.6,0.,0.,0.4]);
        assert_eq!((0..100).filter(|&i| style.keep(i)).count(), 40);
    }
}
