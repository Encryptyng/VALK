//! Fixed-rate simulation. Keep input, item use and movement in their wire order.

mod display_particles;
mod entities;
mod entity_particles;
mod environment;
mod interaction;
mod movement;
mod uploads;
mod visuals;

use crate::session::GameSession;
use crate::session::caches::TickActions;
use valkyria_core::{BlockPos, ChunkPos, Face};
use valkyria_entities::EntityHit;
use valkyria_models::PlayerAnimState;
use valkyria_physics::PlayerInput;
use valkyria_world::{BlockHit, ClientWorld, blocks};

/// Exact vanilla 1.8.9 `Entity.isInsideOfMaterial(Material.water)` (`Entity.java:833-846`):
/// uses `eye_height` (standing `1.62`, sneaking `1.54`, sleeping `0.2`), subtracts
/// `1.0 / 9.0` (`0.11111111F`) from `BlockLiquid.getLiquidHeightPercent(meta)`, and tests
/// `eye_y < (by + 1) - (pct - 1/9)`.
#[inline]
pub(crate) fn is_eye_in_water_189(world: &ClientWorld, pos_x: f64, pos_y: f64, pos_z: f64, eye_height: f32) -> bool {
    let eye_y = pos_y + f64::from(eye_height);
    let block_x = pos_x.floor() as i32;
    let block_y = eye_y.floor() as i32;
    let block_z = pos_z.floor() as i32;
    let eye_state = world.get_block(block_x, block_y, block_z);
    let eye_blk = blocks::block_id(eye_state);
    if matches!(eye_blk, 8 | 9) {
        let meta = blocks::meta(eye_state);
        let pct = if meta >= 8 {
            1.0 / 9.0
        } else {
            (f64::from(meta) + 1.0) / 9.0
        };
        let surface_y = (block_y as f64) + 1.0 - (pct - 1.0 / 9.0);
        eye_y < surface_y
    } else {
        false
    }
}

/// Exact vanilla 1.8.9 `EntityLivingBase.getArmSwingAnimationEnd()` (`EntityLivingBase.java:941-947`).
/// `haste_level` and `fatigue_level` are 1-based (`amplifier + 1`, `0` = inactive):
/// - Normal: `6` ticks
/// - Haste I/II/III/IV/V+: `(6 - haste_level).max(1)` (`5`, `4`, `3`, `2`, `1`)
/// - Mining Fatigue I/II/III: `6 + fatigue_level * 2` (`8`, `10`, `12`)
#[inline]
pub(crate) fn arm_swing_animation_end(haste_level: u8, fatigue_level: u8) -> u8 {
    if haste_level > 0 {
        (6i32 - i32::from(haste_level)).max(1) as u8
    } else if fatigue_level > 0 {
        (6i32 + i32::from(fatigue_level) * 2).min(255) as u8
    } else {
        6
    }
}

/// Exact vanilla 1.8.9 `SharedMonsterAttributes.attackDamage` evaluation (`Potion.java:39-42, 74-77`):
/// applies additive Weakness (op 0: `-0.5 * weak_lvl`) BEFORE multiplicative Strength
/// (op 2: `*(1.0 + 1.3 * str_lvl)`), then clamps at `0.0`.
#[cfg(test)]
#[inline]
pub(crate) fn compute_client_melee_attack_damage(
    base_weapon_dmg: f32,
    strength_level: i32,
    weakness_level: i32,
) -> f32 {
    let weak_lvl = weakness_level as f32;
    let str_lvl = strength_level as f32;
    ((base_weapon_dmg - 0.5 * weak_lvl) * (1.0 + 1.3 * str_lvl)).max(0.0)
}

impl GameSession {
    /// Run one fixed 20 TPS tick: entities, particles, arm swing, mining tracker, and 1.8.9 physics.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_20tps(
        &mut self,
        world: &mut ClientWorld,
        input: PlayerInput,
        yaw_deg: f32,
        pitch_deg: f32,
        mining_target: Option<(BlockPos, Face)>,
        holding_lmb: bool,
        holding_rmb: bool,
    ) {
        self.tick_20tps_with_click(
            world,
            input,
            yaw_deg,
            pitch_deg,
            mining_target,
            holding_lmb,
            holding_rmb,
            false,
        );
    }

    /// Run one fixed 20 TPS tick with explicit `fresh_lmb_click` edge flag for zero-delay
    /// `PlayerControllerMP.clickBlock` single-click breaking.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_20tps_with_click(
        &mut self,
        world: &mut ClientWorld,
        input: PlayerInput,
        yaw_deg: f32,
        pitch_deg: f32,
        mining_target: Option<(BlockPos, Face)>,
        holding_lmb: bool,
        holding_rmb: bool,
        fresh_lmb_click: bool,
    ) {
        self.tick_20tps_with_actions(
            world,
            input,
            yaw_deg,
            pitch_deg,
            mining_target,
            holding_lmb,
            holding_rmb,
            fresh_lmb_click,
            TickActions::default(),
            None,
            None,
        );
    }

    /// Exact vanilla 1.8.9 `Minecraft.runTick()` 20 TPS tick: executes edge-triggered combat,
    /// interaction, drop, item-use, and mining packets strictly BEFORE `physics.tick` and
    /// `build_walking_packets()` so every `C02`/`C07`/`C08`/`C0A` precedes `C03..C06` in the same
    /// tick with exact tick eye/rotation state and same-tick `apply_attack_sprint_reset()`.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_20tps_with_actions(
        &mut self,
        world: &mut ClientWorld,
        input: PlayerInput,
        yaw_deg: f32,
        pitch_deg: f32,
        mining_target: Option<(BlockPos, Face)>,
        holding_lmb: bool,
        holding_rmb: bool,
        fresh_lmb_click: bool,
        actions: TickActions,
        tick_block_hit: Option<&BlockHit>,
        tick_entity_hit: Option<&EntityHit>,
    ) {
        let pitch_clamped = pitch_deg.clamp(-90.0, 90.0);
        // Sync player look immediately at tick start so click/right-click/item-use rays see live yaw/pitch!
        self.physics.yaw = yaw_deg;
        self.physics.pitch = pitch_clamped;
        self.tick_session_timers();
        self.poll_resource_pack_download();
        self.tick_skin_uploads();
        self.tick_map_and_banner_uploads();
        self.tick_world_visuals(world, yaw_deg, pitch_deg);
        self.tick_enchanting_book();
        self.tick_particles_and_hud(world);
        self.tick_potion_effects();

        // Both precipitation and fire checks use the column sampled before movement.
        let column = (self.physics.pos_x.floor() as i32, self.physics.pos_z.floor() as i32);
        self.tick_air(world);
        self.tick_weather_audio(world, column);
        self.tick_sleep_and_music(world);
        self.tick_equipped_item_and_screens();
        self.tick_animated_textures(yaw_deg);

        // A fresh click can already have started mining or item use this tick.
        let haste = self.potions.haste_level();
        let fatigue = self.potions.effect_level(4);
        self.prepare_mining(haste, fatigue);
        let click = self.tick_click_actions(
            world,
            actions,
            holding_rmb,
            mining_target,
            tick_block_hit,
            tick_entity_hit,
        );
        // Entity attacks swing before PlayerControllerMP syncs the selected slot.
        // On a release or a quiet tick the slot still precedes use and movement.
        if self.spawned {
            self.sync_current_play_item();
        }
        let phys_input = self.tick_item_use(input, holding_rmb, click.started_use);

        // Vanilla `EntityPlayerSP.onUpdate` (`EntityPlayerSP.java:107`): do NOT simulate physics
        // or send `C03..C06`/`C0C` before spawned, while dead (including after clicking Respawn
        // before `S07 Respawn` replaces the entity!), or when standing in an unloaded chunk!
        if !self.spawned || self.dead_screen || (self.has_valid_health && self.health <= 0.0) {
            self.tick_world_entities_and_collisions(world);
            return;
        }
        let player_chunk_x = (self.physics.pos_x.floor() as i32) >> 4;
        let player_chunk_z = (self.physics.pos_z.floor() as i32) >> 4;
        if !world.chunks.contains_key(&ChunkPos::new(player_chunk_x, player_chunk_z)) {
            self.tick_world_entities_and_collisions(world);
            return;
        }
        let pre_move_x = self.physics.pos_x;
        let pre_move_z = self.physics.pos_z;
        let is_current_view = self.camera_entity_id.is_none();

        if !self.sleeping {
            self.tick_held_mining(world, mining_target, holding_lmb, fresh_lmb_click, click);
        }
        // Both a fresh click and continued digging can restart this tick's swing.
        self.tick_arm_swing(haste, fatigue);
        if self.sleeping {
            self.tick_sleeping_motion(phys_input, yaw_deg, pitch_clamped, is_current_view);
        } else {
            self.tick_flight_toggle(input.jump);
            if self.riding.is_riding() {
                self.tick_mounted_motion(world, phys_input, yaw_deg, pitch_clamped);
            } else {
                self.tick_walking(world, phys_input, yaw_deg, pitch_clamped, is_current_view);
            }
        }

        self.tick_moving_pistons(world);
        let touching_portal = self.tick_fire_and_water(world, column);
        self.tick_portal_overlay(touching_portal);
        self.tick_body_animation(pre_move_x, pre_move_z, yaw_deg);

        // Advance world entities AFTER click/interaction/mining/player physics so `C02 INTERACT_AT`
        // hitVec matches the raycasted entity position (`Minecraft.runTick()` runs `theWorld.updateEntities()`
        // AFTER `runTickKeyboard`/`processKeyBinds`!).
        self.self_cape_state.tick(
            [self.physics.pos_x, self.physics.pos_y, self.physics.pos_z],
            self.self_render_yaw_offset,
            self.physics.on_ground,
        );
        self.tick_world_entities_and_collisions(world);
    }
}

/// Applies a subtle vertical climbing leg cadence for Spider (`52`) and Cave Spider (`59`)
/// when `SpiderMetadata::climbing` (`EntitySpider.isBesideClimbableBlock`) is `true` and
/// horizontal walk speed is near zero, so wall-climbing spiders visibly scramble upward.
#[inline]
pub fn apply_spider_climbing_cadence(anim: &mut PlayerAnimState, climbing: bool) {
    if climbing && anim.limb_swing_amount < 0.25 {
        anim.limb_swing = anim.age_in_ticks * 0.65;
        anim.limb_swing_amount = anim.limb_swing_amount.max(0.35);
    }
}

/// Exact vanilla `EntityFirework.StarterFX` (`EntityFirework.java:223-238, 313-325`):
/// selects `_far` sound variants when `dist_sq >= 256.0` (distance >= 16 blocks),
/// `largeBlast` when `is_large` (`explosions.len() >= 3` or any `Type == 1`), and optional `twinkle`.
pub(crate) fn select_firework_sound_events(
    is_large: bool,
    has_twinkle: bool,
    dist_sq: f64,
) -> (&'static str, Option<&'static str>) {
    let is_far = dist_sq >= 256.0;
    let blast = match (is_large, is_far) {
        (true, true) => "fireworks.largeBlast_far",
        (true, false) => "fireworks.largeBlast",
        (false, true) => "fireworks.blast_far",
        (false, false) => "fireworks.blast",
    };
    let twinkle = has_twinkle.then_some(if is_far {
        "fireworks.twinkle_far"
    } else {
        "fireworks.twinkle"
    });
    (blast, twinkle)
}

/// Exact vanilla `MovingSoundMinecart.update` (`MovingSoundMinecart.java:26-33`):
/// keeps voice alive with `vol = 0.0` below speed `0.01`, otherwise `clamp(speed, 0.0, 0.5) * 0.7` (max `0.35`).
#[inline]
pub(crate) fn minecart_base_loop_volume(horiz_spd: f32) -> f32 {
    if horiz_spd >= 0.01 {
        horiz_spd.clamp(0.0, 0.5) * 0.7
    } else {
        0.0
    }
}

/// Exact vanilla `GuardianSound.update` (`GuardianSound.java:23-25`, `EntityGuardian.java:348-350`):
/// `f = charge_ticks / duration` (`80` normal / `60` elder), `vol = f * f`, `pitch = 0.7 + 0.5 * f`.
#[inline]
pub(crate) fn guardian_beam_loop_vol_pitch(charge_ticks: u16, is_elder: bool) -> (f32, f32) {
    let duration = if is_elder { 60.0_f32 } else { 80.0_f32 };
    let f = (f32::from(charge_ticks) / duration).clamp(0.0, 1.0);
    (f * f, 0.7 + 0.5 * f)
}

/// Returns `(precip_height_y, top_block_id)` matching vanilla `World.getPrecipitationHeight(pos)`:
/// `precip_height_y` is the first air Y above the highest solid/liquid block in column `(x, z)`.
pub(super) fn column_precip_height(world: &ClientWorld, x: i32, z: i32) -> (i32, u16) {
    for y in (0..256).rev() {
        let st = world.get_block(x, y, z);
        if st != 0 {
            let props = valkyria_world::block_props(st);
            if props.solid_collision || matches!(props.id, 8..=11) {
                return (y + 1, props.id);
            }
        }
    }
    (0, 0)
}
