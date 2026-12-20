//! Native cosmetic controls, separate from player physics and server state.
use glam::{Mat4, Vec3};
use valkyria_render::camera_fx::{orient_camera_adjusted, raycast_camera_collision_world};
use valkyria_ui::{
    overlay_state::{ModConfig, ModId, OverlayProfile},
    vanilla_hud::HotbarStyle,
};
use valkyria_world::ClientWorld;

#[derive(Default)]
pub(super) struct Tuning {
    pub sky: super::panorama::Panorama,
    pub reticle: super::reticle::Reticle,
    pub tags: Option<(i16, [u8; 4], bool)>,
    pub hotbar: Option<HotbarStyle>,
    pub sidebar: Option<valkyria_ui::vanilla_hud::SidebarStyle>,
    pub chat_gap: u8,
    pub chat_bg: Option<u8>,
    selector: Option<f32>,
    pub hand: Option<Mat4>,
    pub grade: u32,
    pub grade_extra: u32,
    pub held_id: i16,
    pub camera: Option<([f64; 3], f64)>,
    pub last_distance: Option<(u8, f64)>,
}

fn background(cfg: &ModConfig) -> [u8; 4] {
    let [r, g, b] = cfg.style.bg_color;
    [r, g, b, (cfg.style.bg_opacity.min(90) as f32 * 2.55).round() as u8]
}

impl Tuning {
    pub fn sync(&mut self, profile: &OverlayProfile) {
        let active = |id| {
            let c = profile.get(id);
            c.enabled.then_some(c)
        };
        self.tags = active(ModId::Nametags).map(|c| (c.custom.scale.clamp(-50, 60), background(c), c.mode == 1));
        use valkyria_ui::details::Field as F;
        self.sidebar = active(ModId::ScoreboardTweaks).map(|c| valkyria_ui::vanilla_hud::SidebarStyle {
            size: c.val(F::SidebarSize) as u8,
            x: c.val(F::SidebarX) as u8,
            y: c.val(F::SidebarY) as u8,
            gap: c.val(F::RowGap) as u8,
            alpha: c.style.bg_opacity.min(90),
        });
        self.chat_gap = active(ModId::ChatTweaks).map_or(0, |c| c.val(F::RowGap) as u8);
        self.chat_bg = active(ModId::ChatTweaks).map(|c| c.val(F::ChatAlpha) as u8);
        (self.grade, self.grade_extra) = active(ModId::ColorCorrection).map_or((0, 0), |c| {
            let t = &c.custom;
            let grade = valkyria_render::post_process::color_grade(t.saturation, t.contrast, t.temperature);
            let tone = valkyria_render::post_process::tone_controls(
                c.val(F::Gamma),
                c.val(F::Vibrance),
                c.val(F::Exposure),
                c.val(F::Highlights),
                c.val(F::Shadows),
            );
            (grade, tone)
        });
        self.camera = active(ModId::CameraTweaks).map(|c| {
            let t = &c.custom;
            (
                [
                    4. + t.distance.clamp(-30, 40) as f64 / 10.,
                    t.shoulder.clamp(-15, 15) as f64 / 10.,
                    t.elevation.clamp(-15, 15) as f64 / 10.,
                ],
                t.smooth.clamp(0, 30) as f64 * 0.01,
            )
        });
        self.hand = active(ModId::Viewmodel).map(|c| {
            let t = c.hand_presets.get(&self.held_id).unwrap_or(&c.custom);
            let offset = Vec3::from(t.offset.map(|v| v.clamp(-60, 60) as f32 * 0.005));
            let [x, y, z] = t.rotation.map(|v| (v.clamp(-90, 90) as f32).to_radians());
            let scale = 1. + t.scale.clamp(-50, 60) as f32 * 0.01;
            // Scale about the wrist, not the camera origin (which would cancel out under projection).
            let pivot = Vec3::new(0.35, -0.28, -0.68);
            Mat4::from_translation(offset + pivot)
                * Mat4::from_rotation_z(z)
                * Mat4::from_rotation_y(y)
                * Mat4::from_rotation_x(x)
                * Mat4::from_scale(Vec3::splat(scale))
                * Mat4::from_translation(-pivot)
        });
    }

    pub fn update_slot(&mut self, cfg: &ModConfig, slot: u8, time: f64, delta_secs: f32) {
        if !cfg.enabled {
            self.hotbar = None;
            self.selector = None;
            return;
        }
        let target = slot.min(8) as f32;
        let seconds = cfg.custom.smooth.clamp(0, 30) as f32 * 0.01;
        let mut x = self.selector.unwrap_or(target);
        if seconds == 0. || (target - x).abs() < 0.005 {
            x = target;
        } else {
            x += (target - x) * (1. - (-delta_secs.max(0.) * 5. / seconds).exp());
        }
        self.selector = Some(x);
        let accent = if cfg.style.chroma {
            let [r, g, b, _] = cfg.effect_rgba(time);
            [r, g, b].map(|v| (v * 255.).round() as u8)
        } else {
            cfg.effects.color
        };
        use valkyria_ui::details::Field as F;
        self.hotbar = Some(HotbarStyle {
            size: cfg.val(F::SlotSize) as u8,
            gap: cfg.val(F::SlotGap) as u8,
            border: cfg.val(F::Border) as u8,
            edge: cfg.style.edge_color,
            background: background(cfg),
            accent,
            selector: (x * 100.).round() as u16,
        });
    }

    pub fn third_person(
        &mut self,
        world: &ClientWorld,
        eye: [f64; 3],
        yaw: f32,
        pitch: f32,
        mode: u8,
        delta_secs: f32,
    ) -> ([f64; 3], f32, f32) {
        let Some((offsets, seconds)) = self.camera else {
            self.last_distance = None;
            return valkyria_render::camera_fx::orient_camera_third_person_world(world, eye, yaw, pitch, mode);
        };
        let (mut pos, y, p) = orient_camera_adjusted(eye, yaw, pitch, mode, offsets, |origin, dir, max| {
            raycast_camera_collision_world(world, origin, dir, max)
        });
        let distance = (0..3).map(|i| (pos[i] - eye[i]).powi(2)).sum::<f64>().sqrt();
        let mut actual = distance;
        if let Some((prev_mode, last)) = self.last_distance
            && prev_mode == mode
            && seconds > 0.
            && last < distance
        {
            // Pull in instantly at a wall. Only smooth when moving back into free space.
            actual = distance + (last - distance) * (-delta_secs.max(0.) as f64 * 4. / seconds).exp();
            for i in 0..3 {
                pos[i] = eye[i] + (pos[i] - eye[i]) * actual / distance;
            }
        }
        self.last_distance = Some((mode, actual));
        (pos, y, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hand_grade_and_hud_are_opt_in_and_reset_cleanly() {
        let mut profile = OverlayProfile::default_profile();
        let mut tuning = Tuning::default();
        tuning.sync(&profile);
        assert!(tuning.hand.is_none() && tuning.tags.is_none() && tuning.grade == 0);
        for id in [ModId::Nametags, ModId::Viewmodel, ModId::ColorCorrection, ModId::Hotbar] {
            profile.get_mut(id).enabled = true;
        }
        profile.get_mut(ModId::Viewmodel).custom.offset = [20, 0, 0];
        tuning.sync(&profile);
        let pivot = Vec3::new(0.35, -0.28, -0.68);
        assert!((tuning.hand.unwrap().transform_point3(pivot).x - 0.45).abs() < 0.0001);
        assert_ne!(tuning.grade, 0);
        assert_eq!(tuning.grade & 0x1ffff, 0);
        assert_eq!(tuning.tags.unwrap().0, 10);
        let bar = profile.get(ModId::Hotbar);
        tuning.update_slot(bar, 0, 0., 0.02);
        tuning.update_slot(bar, 7, 0., 0.02);
        assert!((1..700).contains(&tuning.hotbar.unwrap().selector));
        tuning.update_slot(bar, 7, 1., 1.);
        assert_eq!(tuning.hotbar.unwrap().selector, 700);
        tuning.sync(&OverlayProfile::default_profile());
        assert!(tuning.hand.is_none() && tuning.tags.is_none() && tuning.grade == 0);
    }
    #[test]
    fn f5_offset_retains_all_eight_collision_rays() {
        let rays = std::cell::Cell::new(0);
        let (pos, _, _) = orient_camera_adjusted([0.; 3], 0., 0., 1, [4., 1., 0.5], |_, dir, _| {
            assert!(dir[0] < 0. && dir[1] > 0. && dir[2] < 0.);
            rays.set(rays.get() + 1);
            Some(0.75)
        });
        assert_eq!(rays.get(), 8);
        assert!((pos.iter().map(|x| x * x).sum::<f64>().sqrt() - 0.75).abs() < 0.00001);
    }
}
