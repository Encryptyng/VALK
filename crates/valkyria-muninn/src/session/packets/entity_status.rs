//! Entity status and animation events, including their sounds and particles.

use crate::session::GameSession;
use crate::session::tick_gameplay::select_firework_sound_events;
use valkyria_audio::SoundCategory;
use valkyria_entities::EntityKind;
use valkyria_entities::living_state::EntityStatusEvent;
use valkyria_nbt::NbtTag;
use valkyria_world::ClientWorld;

impl GameSession {
    pub(super) fn handle_entity_status_packet(&mut self, world: &ClientWorld, entity_id: i32, status: i8) {
        let event = self.extended_entities.apply_status(entity_id, status);
        let is_silent = self.extended_entities.state(entity_id).is_some_and(|st| st.silent);
        match event {
            EntityStatusEvent::RabbitJump => self.show_jump_particles(world, entity_id),
            EntityStatusEvent::Hurt | EntityStatusEvent::Death => {
                self.show_hurt_or_death(entity_id, is_silent, matches!(event, EntityStatusEvent::Death))
            }
            EntityStatusEvent::IronGolemAttack => {
                // Vanilla `EntityIronGolem.handleStatusUpdate(4)` (`EntityIronGolem.java:174-176`):
                // attack swing is driven solely by `ext.iron_golem_attack_timer` (10 ticks), NOT `trigger_swing()`.
                // Sound `"mob.irongolem.throw"` is broadcast by the server via `S29` to all players.
            }
            EntityStatusEvent::TameFailSmoke
            | EntityStatusEvent::TameSuccessHearts
            | EntityStatusEvent::VillagerHearts
            | EntityStatusEvent::VillagerAngry
            | EntityStatusEvent::VillagerHappy
            | EntityStatusEvent::WitchMagic
            | EntityStatusEvent::BreedHearts
            | EntityStatusEvent::ExplosionSmoke => self.show_status_particles(entity_id, event),
            EntityStatusEvent::WolfShakeWater => {
                // Vanilla `EntityWolf.handleStatusUpdate(8)`: shake animation only;
                // `"mob.wolf.shake"` is sent by the server via `S29` to all players.
            }
            EntityStatusEvent::ItemUseFinished => {
                // Vanilla `EntityPlayer.handleStatusUpdate(9)` (`EntityPlayer.java:381-382`)
                if entity_id == self.self_entity_id {
                    let ctx = self.player_use_context();
                    let out = self.usable_items.handle_entity_status_finish(&ctx);
                    self.apply_item_use_output(out);
                }
            }
            EntityStatusEvent::SheepEatGrass => {
                // Vanilla `EntitySheep.handleStatusUpdate(10)` (`sheep_eat_timer = 40` already set)
                // and `EntityMinecartTNT.handleStatusUpdate(10)` (`minecart_tnt_fuse = 80` already set).
                if let Some(ent) = self.entities.get(entity_id)
                    && matches!(ent.kind, EntityKind::Object(10))
                {
                    self.vanilla_particles.handle_s2a_packet(
                        11, // SMOKE_NORMAL
                        false,
                        [ent.x as f32, (ent.y + 0.5) as f32, ent.z as f32],
                        [0.0, 0.0, 0.0],
                        1.0,
                        0,
                        &[],
                    );
                }
            }
            EntityStatusEvent::IronGolemRose => {
                // Vanilla `EntityIronGolem.handleStatusUpdate(11)`: hold poppy for 400 ticks.
                self.golem_rose_ticks.insert(entity_id, 400);
            }
            EntityStatusEvent::ZombieCure => {
                // Exact vanilla `EntityZombie.handleStatusUpdate(16)` (`EntityZombie.java:492-504`):
                // plays `"mob.zombie.remedy"` at `(x + 0.5, y + 0.5, z + 0.5)`.
                if !is_silent && let Some(ent) = self.entities.get(entity_id) {
                    let p = [ent.x + 0.5, ent.y + 0.5, ent.z + 0.5];
                    let vol = 1.0 + self.world_event_rng.next_float();
                    let pitch = self.world_event_rng.next_float() * 0.7 + 0.3;
                    self.audio
                        .play_sound_event("mob.zombie.remedy", SoundCategory::Hostile, Some(p), vol, pitch);
                }
            }
            EntityStatusEvent::FireworkExplode => self.explode_firework(entity_id),
            EntityStatusEvent::SquidResetRotation => {
                // Vanilla `EntitySquid.handleStatusUpdate(19)`: `squidRotation = 0.0F`
                // (already applied inside `extended_entities.apply_status`).
                log::trace!("Squid {} reset tentacle rotation (S19=19)", entity_id);
            }
            EntityStatusEvent::GuardianAttackSound => {
                // Vanilla `NetHandlerPlayClient.handleEntityStatus(21)` starts the looping
                // `GuardianSound` (handled continuously by `tick_world_entities_and_collisions`),
                // NOT a one-shot! Reset charge ticks when a new beam lock begins.
                let target_id = self
                    .extended_entities
                    .state(entity_id)
                    .and_then(|st| st.guardian())
                    .map(|g| g.targeted_entity_id)
                    .unwrap_or(0);
                self.guardian_beam_ticks.insert(entity_id, (target_id, 0));
            }
            EntityStatusEvent::ReducedDebugOn | EntityStatusEvent::ReducedDebugOff => {
                if entity_id == self.self_entity_id {
                    self.server_reduced_debug = matches!(event, EntityStatusEvent::ReducedDebugOn);
                }
            }
            EntityStatusEvent::OpLevel(lvl) => {
                // Vanilla `EntityPlayerSP.handleStatusUpdate(24..=28)` (`EntityPlayerSP.java:456-458`)
                if entity_id == self.self_entity_id {
                    self.op_level = lvl;
                }
            }
            EntityStatusEvent::Unknown(code) => {
                log::debug!("Unhandled S19 EntityStatus opcode {} for entity {}", code, entity_id);
            }
        }
    }

    fn show_jump_particles(&mut self, world: &ClientWorld, entity_id: i32) {
        // Vanilla `EntityRabbit.handleStatusUpdate(1)` (`EntityRabbit.java:382-385`)
        // and `EntityMinecartMobSpawner.handleStatusUpdate(1)`.
        if let Some(ent) = self.entities.get(entity_id) {
            match ent.kind {
                EntityKind::Mob(101) => {
                    let block_x = ent.x.floor() as i32;
                    let block_y = (ent.y - 0.2).floor() as i32;
                    let block_z = ent.z.floor() as i32;
                    let block_state = world.get_block(block_x, block_y, block_z);
                    if block_state != 0 {
                        let packed = (block_state & 0x0FFF) as i32 | (((block_state >> 12) as i32 & 0x0F) << 12);
                        let ox = (self.world_event_rng.next_float() - 0.5) * ent.width;
                        let oz = (self.world_event_rng.next_float() - 0.5) * ent.width;
                        self.vanilla_particles.handle_s2a_packet(
                            37, // BLOCK_CRACK
                            false,
                            [ent.x as f32 + ox, (ent.y + 0.1) as f32, ent.z as f32 + oz],
                            [(-ent.vx * 4.0) as f32, 1.5, (-ent.vz * 4.0) as f32],
                            1.0,
                            0,
                            &[packed],
                        );
                    }
                }
                EntityKind::Object(10) if ent.object_data == 4 => {
                    self.vanilla_particles.handle_s2a_packet(
                        11, // SMOKE_NORMAL
                        false,
                        [ent.x as f32, (ent.y + 0.5) as f32, ent.z as f32],
                        [0.0, 0.02, 0.0],
                        0.02,
                        1,
                        &[],
                    );
                    self.vanilla_particles.handle_s2a_packet(
                        26, // FLAME
                        false,
                        [ent.x as f32, (ent.y + 0.5) as f32, ent.z as f32],
                        [0.0, 0.02, 0.0],
                        0.02,
                        1,
                        &[],
                    );
                }
                _ => {}
            }
        }
    }

    fn show_hurt_or_death(&mut self, entity_id: i32, is_silent: bool, is_death: bool) {
        // Exact vanilla `EntityLivingBase.handleStatusUpdate(2/3)` (`EntityLivingBase.java:960-980`)
        // + `EntityPlayer.playSound` (`playSoundToNearExcept` on server) + `EntityPlayerSP.playSound`
        // (`EntityPlayerSP.java:382-385`):
        // - For LOCAL player (`self_entity_id`), server excludes victim from `S29`, so client plays
        //   `"game.player.hurt"` / `"game.player.die"` locally here!
        // - For OTHER entities, server broadcasts `S29` to all nearby players, so only apply visuals!
        if entity_id == self.self_entity_id {
            if !is_death {
                self.camera_fx.hurt_time = 10.0;
                self.camera_fx.max_hurt_time = 10.0;
            }
            if !is_silent {
                let pitch = 1.0 + (self.world_event_rng.next_float() - self.world_event_rng.next_float()) * 0.2;
                let snd = if is_death {
                    "game.player.die"
                } else {
                    "game.player.hurt"
                };
                self.audio.play_sound_event(
                    snd,
                    SoundCategory::Players,
                    Some([self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]),
                    1.0,
                    pitch,
                );
            }
        } else if let Some(ent) = self.entities.get_mut(entity_id) {
            if !is_death {
                ent.trigger_hurt();
            } else if matches!(ent.kind, EntityKind::Mob(99)) {
                // Vanilla `EntityIronGolem.onDeath`: village reputation penalty applies
                // only when `!isPlayerCreated()`.
                let player_created = self
                    .extended_entities
                    .state(entity_id)
                    .and_then(|st| st.iron_golem())
                    .is_some_and(|g| g.player_created);
                log::debug!("Iron Golem {} died (player_created={})", entity_id, player_created);
            }
        }
    }

    fn show_status_particles(&mut self, entity_id: i32, event: EntityStatusEvent) {
        if let Some(ent) = self.entities.get(entity_id) {
            let (pid, count, y_base): (i32, usize, f32) = match event {
                EntityStatusEvent::TameFailSmoke => (11, 7, 0.5),
                EntityStatusEvent::TameSuccessHearts => (34, 7, 0.5),
                EntityStatusEvent::VillagerHearts => (34, 5, 1.0),
                EntityStatusEvent::VillagerAngry => (20, 5, 1.0),
                EntityStatusEvent::VillagerHappy => (21, 5, 1.0),
                EntityStatusEvent::WitchMagic => (
                    17,
                    10 + (self.world_event_rng.next_float() * 35.0) as usize,
                    ent.height + 0.5,
                ),
                EntityStatusEvent::BreedHearts => (34, 7, 0.5),
                EntityStatusEvent::ExplosionSmoke => (0, 20, 0.0),
                _ => (0, 0, 0.0),
            };
            for _ in 0..count {
                let ox = (self.world_event_rng.next_float() - 0.5) * ent.width * 2.0;
                let oy = y_base + self.world_event_rng.next_float() * ent.height;
                let oz = (self.world_event_rng.next_float() - 0.5) * ent.width * 2.0;
                self.vanilla_particles.handle_s2a_packet(
                    pid,
                    false,
                    [ent.x as f32 + ox, ent.y as f32 + oy, ent.z as f32 + oz],
                    [0.0, 0.05, 0.0],
                    0.02,
                    1,
                    &[],
                );
            }
        }
    }

    fn explode_firework(&mut self, entity_id: i32) {
        // Exact vanilla `EntityFirework.StarterFX` (`EntityFirework.java:221-239, 312-325`)
        if let Some(ent) = self.entities.get(entity_id) {
            let p = [ent.x as f32, ent.y as f32, ent.z as f32];
            let p64 = [ent.x, ent.y, ent.z];
            let dx = self.physics.pos_x - p64[0];
            let dy = self.physics.pos_y - p64[1];
            let dz = self.physics.pos_z - p64[2];
            let dist_sq = dx * dx + dy * dy + dz * dz;
            let mut explosion_count = 0usize;
            let mut any_type_1 = false;
            let mut any_twinkle = false;
            if let Some(fw_stack) = self.extended_entities.firework_item(entity_id)
                && let Some(nbt) = fw_stack.nbt.as_ref()
                && let Some(fw) = nbt.get_compound("Fireworks")
                && let Some(explosions) = fw.get_list("Explosions")
            {
                for tag in explosions {
                    if let NbtTag::Compound(ex) = tag {
                        let shape = ex.get_byte("Type").unwrap_or(0).max(0) as u8;
                        let colors: Vec<u32> = ex
                            .get_int_array("Colors")
                            .map(|arr| arr.iter().map(|&c| (c as u32) & 0x00FF_FFFF).collect())
                            .unwrap_or_default();
                        let fade_colors: Vec<u32> = ex
                            .get_int_array("FadeColors")
                            .map(|arr| arr.iter().map(|&c| (c as u32) & 0x00FF_FFFF).collect())
                            .unwrap_or_default();
                        let trail = ex.get_bool("Trail").unwrap_or(false);
                        let twinkle = ex.get_bool("Flicker").unwrap_or(false);
                        let palette: &[u32] = if colors.is_empty() { &[0xFFFFFF] } else { &colors };
                        self.vanilla_particles
                            .spawn_firework_burst(p, shape, palette, &fade_colors, trail, twinkle);
                        explosion_count += 1;
                        if shape == 1 {
                            any_type_1 = true;
                        }
                        if twinkle {
                            any_twinkle = true;
                        }
                    }
                }
            }
            if explosion_count == 0 {
                self.vanilla_particles.spawn_firework_burst(
                    p,
                    0,
                    &[0xFF4040, 0x40FF40, 0x4080FF, 0xFFFF40],
                    &[0xFFFFFF],
                    true,
                    true,
                );
            }
            let is_large = explosion_count >= 3 || any_type_1;
            let (blast, twinkle) = select_firework_sound_events(is_large, any_twinkle, dist_sq);
            let pitch = 0.95 + self.world_event_rng.next_float() * 0.1;
            self.audio
                .play_sound_with_distance_delay(blast, SoundCategory::Ambient, p64, 20.0, pitch, true);
            if let Some(twinkle) = twinkle {
                let pitch = 0.90 + self.world_event_rng.next_float() * 0.15;
                self.audio
                    .play_sound_with_distance_delay(twinkle, SoundCategory::Ambient, p64, 20.0, pitch, true);
            }
        }
    }

    pub(super) fn handle_entity_animation_packet(&mut self, entity_id: i32, animation: u8) {
        if entity_id == self.self_entity_id {
            match animation {
                // Exact vanilla `NetHandlerPlayClient.handleAnimation` (`NetHandlerPlayClient.java:667-685`)
                0 => self.trigger_arm_swing(),
                1 => self.camera_fx.trigger_hurt(0.0),
                2 => {
                    // Exact vanilla `EntityPlayer.wakeUpPlayer(false, true, true)`
                    // (`EntityPlayer.java:1169-1191`): restore standing 0.6x1.8 hitbox
                    // and set `sleep_ticks = 100` so the 10-tick wake fadeout (100..110) runs!
                    self.sleeping = false;
                    self.sleep_ticks = 100;
                    self.sleep_bed_pos = None;
                    self.physics.sleeping = false;
                    self.physics.set_size(0.6, 1.8);
                }
                4 | 5 => {
                    let p = [
                        self.physics.pos_x as f32,
                        self.physics.pos_y as f32,
                        self.physics.pos_z as f32,
                    ];
                    self.particles
                        .spawn_crit_burst_box(p, self.physics.width, self.physics.height, animation == 5);
                }
                _ => {}
            }
        }
        if let Some(ent) = self.entities.get_mut(entity_id) {
            match animation {
                0 => ent.trigger_swing(),
                // Exact vanilla `NetHandlerPlayClient.handleAnimation` case 1 -> `EntityLivingBase.performHurtAnimation`:
                // sets `hurtTime = maxHurtTime = 10` WITHOUT slamming `limb_swing_amount = 1.5`.
                1 => ent.perform_hurt_animation(),
                2 => {
                    // Exact vanilla `NetHandlerPlayClient.handleAnimation` case 2 (`EntityPlayer.wakeUpPlayer`):
                    ent.sleeping_bed_pos = None;
                    ent.width = 0.6;
                    ent.height = 1.8;
                }
                4 => {
                    let p = [ent.x as f32, ent.y as f32, ent.z as f32];
                    self.particles.spawn_crit_burst_box(p, ent.width, ent.height, false);
                }
                5 => {
                    let p = [ent.x as f32, ent.y as f32, ent.z as f32];
                    self.particles.spawn_crit_burst_box(p, ent.width, ent.height, true);
                }
                _ => {}
            }
        }
    }
}
