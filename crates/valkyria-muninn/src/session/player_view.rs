//! Local player pose, mount interpolation, visibility and held item presentation.

use super::GameSession;
use super::tick_gameplay::arm_swing_animation_end;
use crate::item_icons::stack_has_glint;
use valkyria_entities::EntityKind;
use valkyria_models::PlayerAnimState;
use valkyria_nbt::ItemStack;
use valkyria_nbt::combat_and_enchants::{EnchantmentId, extract_applied_enchantments};
use valkyria_physics::projectiles_and_items::ItemUseAction;
use valkyria_physics::vehicles::wrap_angle_to_180_float as wrap_deg_180;
use valkyria_protocol::ClientPacket;
use valkyria_render::SpectatorVisionMode;

impl GameSession {
    pub fn trigger_arm_swing(&mut self) {
        // Vanilla EntityPlayerSP.swingItem(): ALWAYS sends C0A Animation (prevents NoSwing flags at >6.6 CPS)
        // and NEVER plays any swing sound (vanilla 1.8.9 has no arm-swing sound!).
        let _ = self.client.send(ClientPacket::Animation);
        // Exact EntityLivingBase.swingItem() (`EntityLivingBase.java:941-957`): restart when
        // `!isSwingInProgress || swingProgressInt >= getArmSwingAnimationEnd() / 2` (Haste/Fatigue aware!).
        let swing_end = arm_swing_animation_end(self.potions.haste_level(), self.potions.effect_level(4));
        let restart_threshold = i16::from(swing_end / 2);
        if !self.swing_in_progress || self.swing_ticks < 0 || self.swing_ticks >= restart_threshold {
            self.swing_ticks = -1;
            self.swing_in_progress = true;
        }
    }

    /// The client interpolates the last two completed ticks even if a click
    /// has already reset the integer phase for the next update.
    pub(super) fn interpolated_arm_swing(&self, partial_ticks: f32) -> f32 {
        let mut delta = self.swing_progress - self.prev_swing_progress;
        if delta < 0.0 {
            delta += 1.0;
        }
        self.prev_swing_progress + delta * partial_ticks.clamp(0.0, 1.0)
    }

    /// Smooth render-interpolated `PlayerAnimState` for the local player in F5 third-person
    /// matching vanilla `EntityLivingBase.updateDistance` + `moveEntityWithHeading`.
    pub(super) fn self_interpolated_anim(
        &self,
        partial_ticks: f32,
        self_yaw_deg: f32,
        self_pitch_deg: f32,
    ) -> PlayerAnimState {
        let swing = self.interpolated_arm_swing(partial_ticks);
        let (body_yaw_deg, head_yaw_deg) = if self.riding.is_riding()
            && let Some(mount_id) = self.riding.mounted_vehicle_id()
            && let Some(mount) = self.entities.get(mount_id)
            && matches!(mount.kind, EntityKind::Mob(_) | EntityKind::Player { .. })
        {
            // Exact vanilla `RendererLivingEntity.doRender` (`RendererLivingEntity.java:108-137`):
            // head stays at raw look yaw while body follows `head - clamp(head - veh_yaw, -85, 85)`!
            let veh_yaw = mount.interpolated_render_yaw_offset(partial_ticks);
            let clamped = wrap_deg_180(self_yaw_deg - veh_yaw).clamp(-85.0, 85.0);
            let mut body = self_yaw_deg - clamped;
            if clamped * clamped > 2500.0 {
                body += clamped * 0.2;
            }
            (body, self_yaw_deg)
        } else {
            let byaw = self.self_prev_render_yaw_offset
                + wrap_deg_180(self.self_render_yaw_offset - self.self_prev_render_yaw_offset) * partial_ticks;
            (byaw, self_yaw_deg)
        };
        let limb_swing_amount = (self.self_prev_limb_swing_amount
            + (self.self_limb_swing_amount - self.self_prev_limb_swing_amount) * partial_ticks)
            .clamp(0.0, 1.0);
        let limb_swing = self.self_limb_swing - self.self_limb_swing_amount * (1.0 - partial_ticks);
        PlayerAnimState {
            limb_swing,
            limb_swing_amount,
            age_in_ticks: self.tick_count as f32 + partial_ticks,
            head_yaw_deg,
            head_pitch_deg: self_pitch_deg,
            body_yaw_deg,
            swing_progress: swing,
            is_sneaking: !self.riding.is_riding() && self.physics.is_sneaking(),
            held_item_right: if self.usable_items.active_action() == ItemUseAction::Block {
                3
            } else if self.inventory.held_item().is_some() {
                1
            } else {
                0
            },
            aimed_bow: self.usable_items.active_action() == ItemUseAction::Bow,
            hurt_flash: false, // Exact vanilla GL_INTERPOLATE [1, 0, 0, 0.3] is applied via LitEntityBatch::overlay_color
        }
    }

    pub(super) fn matches_local_owner(&self, owner: Option<&str>) -> bool {
        let Some(owner) = owner else {
            return false;
        };
        if owner.is_empty() {
            return false;
        }
        if owner.eq_ignore_ascii_case(&self.username) {
            return true;
        }
        let a: String = owner.chars().filter(|&c| c != '-').collect();
        let b: String = self.self_uuid.chars().filter(|&c| c != '-').collect();
        !a.is_empty() && a.eq_ignore_ascii_case(&b)
    }

    /// Returns whether the local player should render burning (fire overlay / 1st-person fire),
    /// matching vanilla `Entity.isBurning()`: `!capabilities.disable_damage && (fire_ticks > 0 || on_fire)`.
    #[inline]
    pub fn is_local_burning(&self) -> bool {
        !self.capabilities.disable_damage && (self.fire_ticks > 0 || self.on_fire)
    }

    /// Exact vanilla 1.8.9 `Entity.updateRiderPosition` (`vehicle.getMountedYOffset() + rider.getYOffset()`)
    /// including `EntityHorse` rearing offset, `EntityChicken` offset, `EntityBoat` horizontal offset,
    /// `EntitySpider` / `EntityMinecart` Y offsets, and rider-specific `getYOffset()`.
    pub fn vehicle_mounted_offset_ex(
        veh_kind: &EntityKind,
        veh_height: f32,
        veh_yaw_deg: f32,
        horse_rearing: f32,
        rider_kind: &EntityKind,
        rider_is_baby: bool,
    ) -> [f64; 3] {
        let rider_y_off: f64 = match rider_kind {
            EntityKind::Player { .. } => -0.35,
            EntityKind::Mob(51 | 54 | 57) => {
                if rider_is_baby {
                    0.0
                } else {
                    -0.35
                }
            }
            EntityKind::Mob(60) => 0.2,
            _ => 0.0,
        };
        let yaw_rad = (veh_yaw_deg as f64).to_radians();
        match veh_kind {
            EntityKind::Object(10) => [0.0, 0.0 + rider_y_off, 0.0], // Minecart
            EntityKind::Object(1) => {
                // Boat (`EntityBoat.java:369-371`)
                [yaw_rad.cos() * 0.4, -0.3 + rider_y_off, yaw_rad.sin() * 0.4]
            }
            EntityKind::Mob(52 | 59) => [0.0, (veh_height as f64) * 0.5 + rider_y_off, 0.0], // Spider
            EntityKind::Mob(93) => {
                // Chicken (`EntityChicken.java:242-249`)
                [
                    0.1 * yaw_rad.sin(),
                    (veh_height as f64) * 0.5 + rider_y_off,
                    -0.1 * yaw_rad.cos(),
                ]
            }
            EntityKind::Mob(100) => {
                // Horse (`EntityHorse.java:901-912`): rearing offset when rearing > 0
                let r = f64::from(horse_rearing);
                let (rx, ry, rz) = if r > 0.0 {
                    (0.7 * r * yaw_rad.sin(), 0.15 * r, -0.7 * r * yaw_rad.cos())
                } else {
                    (0.0, 0.0, 0.0)
                };
                [rx, (veh_height as f64) * 0.75 + ry + rider_y_off, rz]
            }
            _ => [0.0, (veh_height as f64) * 0.75 + rider_y_off, 0.0],
        }
    }

    /// Exact vanilla 1.8.9 `Entity.updateRiderPosition` for a player rider (`getYOffset() = -0.35`).
    pub fn vehicle_mounted_offset(kind: &EntityKind, height: f32, yaw_deg: f32) -> [f64; 3] {
        Self::vehicle_mounted_offset_ex(
            kind,
            height,
            yaw_deg,
            0.0,
            &EntityKind::Player {
                uuid: [0; 16],
                name: String::new(),
            },
            false,
        )
    }

    /// Interpolated local player world feet position, locked directly to the mounted vehicle's
    /// interpolated position + exact offset while riding so Steve never floats or lags behind!
    pub fn self_interpolated_render_pos(&self, partial_ticks: f32) -> [f64; 3] {
        if self.riding.is_riding()
            && let Some(mount_id) = self.riding.mounted_vehicle_id()
            && let Some(mount) = self.entities.get(mount_id)
        {
            let vpos = mount.interpolated_pos(partial_ticks);
            let vyaw = if matches!(mount.kind, EntityKind::Mob(_) | EntityKind::Player { .. }) {
                mount.interpolated_render_yaw_offset(partial_ticks)
            } else {
                mount.interpolated_yaw(partial_ticks)
            };
            let horse_rearing = self
                .extended_entities
                .state(mount_id)
                .map(|st| st.horse_rearing_amount(partial_ticks))
                .unwrap_or(0.0);
            let off = Self::vehicle_mounted_offset_ex(
                &mount.kind,
                mount.height,
                vyaw,
                horse_rearing,
                &EntityKind::Player {
                    uuid: [0; 16],
                    name: String::new(),
                },
                false,
            );
            return [vpos[0] + off[0], vpos[1] + off[1], vpos[2] + off[2]];
        }
        let t = partial_ticks as f64;
        [
            self.physics.prev_pos_x + (self.physics.pos_x - self.physics.prev_pos_x) * t,
            self.physics.prev_pos_y + (self.physics.pos_y - self.physics.prev_pos_y) * t,
            self.physics.prev_pos_z + (self.physics.pos_z - self.physics.prev_pos_z) * t,
        ]
    }

    /// Returns the helmet Respiration enchantment level (`0..=3`) for vanilla underwater fog.
    pub fn respiration_level(&self) -> u8 {
        self.inventory
            .slots
            .get(5)
            .and_then(|s| s.as_ref())
            .and_then(|st| {
                extract_applied_enchantments(st)
                    .into_iter()
                    .find(|e| e.id == EnchantmentId::Respiration)
                    .map(|e| e.level.clamp(0, 3) as u8)
            })
            .unwrap_or(0)
    }

    pub fn spectator_vision_mode(&self) -> SpectatorVisionMode {
        if self.gamemode != 3 || self.camera_fx.third_person_mode != 0 {
            return SpectatorVisionMode::None;
        }
        let Some(cam_eid) = self.camera_entity_id else {
            return SpectatorVisionMode::None;
        };
        let Some(ent) = self.entities.get(cam_eid) else {
            return SpectatorVisionMode::None;
        };
        match ent.kind {
            EntityKind::Mob(50) => SpectatorVisionMode::CreeperGreen,
            EntityKind::Mob(58) => SpectatorVisionMode::EndermanInvert,
            EntityKind::Mob(52 | 59) => SpectatorVisionMode::SpiderMultiEye,
            _ => SpectatorVisionMode::None,
        }
    }

    /// Active first-person item stack being rendered (`ItemRenderer.itemToRender`),
    /// falling back to `inventory.held_item()` before the first tick sync.
    #[inline]
    pub fn first_person_rendered_item(&self) -> Option<&ItemStack> {
        if self.equipped_item_slot >= 0 {
            self.item_to_render.as_ref()
        } else {
            self.inventory.held_item()
        }
    }

    pub fn held_item_has_glint(&self) -> bool {
        self.first_person_rendered_item().is_some_and(stack_has_glint)
    }

    /// Returns whether the local player is currently invisible (Potion ID `14` Invisibility or
    /// server entity metadata byte `0` bit `0x20`).
    #[inline]
    pub fn is_self_invisible(&self) -> bool {
        self.potions.has_effect(14) || self.self_invisible_flag
    }

    /// Returns `(held_item_id, held_block_light_value)` for OptiFine dynamic lights uniforms.
    pub fn held_item_shader_info(&self) -> (i32, i32) {
        let Some(stack) = self.inventory.held_item() else {
            return (0, 0);
        };
        let id = i32::from(stack.item_id);
        let light = match stack.item_id {
            89 | 91 | 124 | 138 | 169 | 327 => 15, // Glowstone, Jack o'Lantern, Lit Lamp, Beacon, Sea Lantern, Lava Bucket
            50 | 51 => 14,                         // Torch, Fire
            116 | 130 => 10,                       // Enchanting Table, Ender Chest
            369 => 10,                             // Blaze Rod
            76 => 7,                               // Redstone Torch
            377 => 8,                              // Blaze Powder
            _ => 0,
        };
        (id, light)
    }

    /// Returns whether the player is currently holding/breaking a block.
    pub fn is_hitting_block(&self) -> bool {
        self.mining.is_hitting_block()
    }

    /// Returns whether the player is currently using an item (eating, drinking, bow, sword block).
    pub fn is_using_item(&self) -> bool {
        self.usable_items.is_using_item()
    }
}
