//! Random block display effects around the active player.

use crate::session::GameSession;
use valkyria_audio::SoundCategory;
use valkyria_world::{ClientWorld, blocks};

impl GameSession {
    /// Client-side vanilla 1.8.9 `WorldClient.doVoidFogParticles` / `Block.randomDisplayTick`:
    /// samples blocks in `±16` around the player each tick and emits ambient block sounds
    /// (lava, flowing water, fire, nether portal) and ambient display particles (gated by
    /// `particle_setting`: `0 = All`, `1 = Decreased`, `2 = Minimal`).
    pub(in crate::session) fn tick_random_display_particles(&mut self, world: &ClientWorld) {
        if !self.spawned {
            return;
        }
        let px = self.physics.pos_x.floor() as i32;
        let py = self.physics.pos_y.floor() as i32;
        let pz = self.physics.pos_z.floor() as i32;
        let mut rng = self.tick_count.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) ^ 0x9E37_79B9_7F4A_7C15;
        let next_u32 = |s: &mut u64| -> u32 {
            *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (*s >> 32) as u32
        };
        let next_f32 = |s: &mut u64| -> f32 { (next_u32(s) & 0xFFFF) as f32 / 65536.0 };

        let show_barriers = self.gamemode == 1 && self.inventory.held_item().is_some_and(|st| st.item_id == 166);
        let allow_void_particles = self.dimension == 0 && !self.level_type.eq_ignore_ascii_case("flat");

        for _ in 0..180 {
            let block_x = px + (next_u32(&mut rng) % 33) as i32 - 16;
            let block_y = (py + (next_u32(&mut rng) % 33) as i32 - 16).clamp(0, 254);
            let block_z = pz + (next_u32(&mut rng) % 33) as i32 - 16;
            let st = world.get_block(block_x, block_y, block_z);
            if st == 0 {
                // Void dust (`SuspendedDepth`, ID 8) below Y=16 in non-flat Overworld (`WorldClient.doVoidFogParticles`).
                if allow_void_particles
                    && block_y < 16
                    && ((next_u32(&mut rng) % 16) as i32) > block_y
                    && self.should_spawn_ambient_particle()
                {
                    let p = [
                        block_x as f32 + next_f32(&mut rng),
                        block_y as f32 + next_f32(&mut rng),
                        block_z as f32 + next_f32(&mut rng),
                    ];
                    self.vanilla_particles
                        .handle_s2a_packet(8, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                }
                continue;
            }
            let id = blocks::block_id(st);
            let meta = blocks::meta(st);
            let block_center = [block_x as f64 + 0.5, block_y as f64 + 0.5, block_z as f64 + 0.5];
            match id {
                8 | 9 => {
                    // Flowing water ambient sound (`BlockLiquid.randomDisplayTick`): 1/64 chance
                    if (id == 8 || (meta > 0 && meta < 8)) && next_u32(&mut rng).is_multiple_of(64) {
                        let r1 = next_f32(&mut rng);
                        let r2 = next_f32(&mut rng);
                        self.audio.play_sound_event(
                            "liquid.water",
                            SoundCategory::Blocks,
                            Some(block_center),
                            r1 * 0.25 + 0.75,
                            r2 + 0.5,
                        );
                    }
                    // Water ceiling drip (`BlockLiquid.java:228-240`): `DripWater` (18)
                    if block_y >= 2 && next_u32(&mut rng).is_multiple_of(10) && self.should_spawn_ambient_particle() {
                        let below1 = world.get_block(block_x, block_y - 1, block_z);
                        let below2 = world.get_block(block_x, block_y - 2, block_z);
                        let b1_id = blocks::block_id(below1);
                        let b2_id = blocks::block_id(below2);
                        if below1 != 0
                            && valkyria_world::block_props(below1).solid_collision
                            && !matches!(b1_id, 8..=11)
                            && (below2 == 0
                                || (!valkyria_world::block_props(below2).solid_collision && !matches!(b2_id, 8..=11)))
                        {
                            let p = [
                                block_x as f32 + next_f32(&mut rng),
                                block_y as f32 - 1.05,
                                block_z as f32 + next_f32(&mut rng),
                            ];
                            self.vanilla_particles
                                .handle_s2a_packet(18, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                        }
                    }
                }
                50 => {
                    // Torch: flame (26) + smoke (11)
                    if self.should_spawn_ambient_particle() {
                        let (ox, oy, oz) = match meta {
                            1 => (0.23, 0.92, 0.5),
                            2 => (0.77, 0.92, 0.5),
                            3 => (0.5, 0.92, 0.23),
                            4 => (0.5, 0.92, 0.77),
                            _ => (0.5, 0.7, 0.5),
                        };
                        let p = [block_x as f32 + ox, block_y as f32 + oy, block_z as f32 + oz];
                        self.vanilla_particles
                            .handle_s2a_packet(26, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                        self.vanilla_particles
                            .handle_s2a_packet(11, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                62 => {
                    // Lit Furnace (`BlockFurnace.java:66-92`): flame (26) + smoke (11) on front facing side
                    if self.should_spawn_ambient_particle() {
                        let cx = block_x as f32 + 0.5;
                        let cy = block_y as f32 + next_f32(&mut rng) * (6.0 / 16.0);
                        let cz = block_z as f32 + 0.5;
                        let d3 = 0.52_f32;
                        let d4 = next_f32(&mut rng) * 0.6 - 0.3;
                        let p = match meta {
                            4 => [cx - d3, cy, cz + d4], // West
                            5 => [cx + d3, cy, cz + d4], // East
                            2 => [cx + d4, cy, cz - d3], // North
                            _ => [cx + d4, cy, cz + d3], // South (3)
                        };
                        self.vanilla_particles
                            .handle_s2a_packet(11, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                        self.vanilla_particles
                            .handle_s2a_packet(26, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                76 => {
                    // Lit redstone torch: redstone dust (30)
                    if self.should_spawn_ambient_particle() {
                        let p = [block_x as f32 + 0.5, block_y as f32 + 0.7, block_z as f32 + 0.5];
                        self.vanilla_particles
                            .handle_s2a_packet(30, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                51 => {
                    // Fire ambient crackle (`BlockFire.randomDisplayTick`): 1/24 chance
                    if next_u32(&mut rng).is_multiple_of(24) {
                        let r1 = next_f32(&mut rng);
                        let r2 = next_f32(&mut rng);
                        self.audio.play_sound_event(
                            "fire.fire",
                            SoundCategory::Blocks,
                            Some(block_center),
                            1.0 + r1,
                            r2 * 0.7 + 0.3,
                        );
                    }
                    // Fire: large smoke (12)
                    if self.should_spawn_ambient_particle() {
                        let p = [
                            block_x as f32 + next_f32(&mut rng),
                            block_y as f32 + next_f32(&mut rng) * 0.5 + 0.5,
                            block_z as f32 + next_f32(&mut rng),
                        ];
                        self.vanilla_particles
                            .handle_s2a_packet(12, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                90 => {
                    // Nether portal ambient hum (`BlockPortal.randomDisplayTick`): 1/100 chance
                    if next_u32(&mut rng).is_multiple_of(100) {
                        let r = next_f32(&mut rng);
                        self.audio.play_sound_event(
                            "portal.portal",
                            SoundCategory::Blocks,
                            Some(block_center),
                            0.5,
                            r * 0.4 + 0.8,
                        );
                    }
                    // Nether portal: portal swirl (24)
                    if self.should_spawn_ambient_particle() {
                        let p = [
                            block_x as f32 + next_f32(&mut rng),
                            block_y as f32 + next_f32(&mut rng),
                            block_z as f32 + next_f32(&mut rng),
                        ];
                        let vx = (next_f32(&mut rng) - 0.5) * 0.5;
                        let vy = (next_f32(&mut rng) - 0.5) * 0.5;
                        let vz = (next_f32(&mut rng) - 0.5) * 0.5;
                        self.vanilla_particles
                            .handle_s2a_packet(24, false, p, [vx, vy, vz], 1.0, 0, &[]);
                    }
                }
                10 | 11 => {
                    if world.get_block(block_x, block_y + 1, block_z) == 0 {
                        // Lava ambient rumble (1/200) & pop (1/100) (`BlockLiquid.randomDisplayTick`)
                        if next_u32(&mut rng).is_multiple_of(200) {
                            let r1 = next_f32(&mut rng);
                            let r2 = next_f32(&mut rng);
                            self.audio.play_sound_event(
                                "liquid.lava",
                                SoundCategory::Blocks,
                                Some(block_center),
                                0.2 + r1 * 0.2,
                                0.9 + r2 * 0.15,
                            );
                        }
                        if next_u32(&mut rng).is_multiple_of(100) {
                            let r1 = next_f32(&mut rng);
                            let r2 = next_f32(&mut rng);
                            self.audio.play_sound_event(
                                "liquid.lavapop",
                                SoundCategory::Blocks,
                                Some(block_center),
                                0.2 + r1 * 0.2,
                                0.9 + r2 * 0.15,
                            );
                        }
                        // Lava pop particle (27)
                        if next_u32(&mut rng).is_multiple_of(8) && self.should_spawn_ambient_particle() {
                            let p = [
                                block_x as f32 + next_f32(&mut rng),
                                block_y as f32 + 1.0,
                                block_z as f32 + next_f32(&mut rng),
                            ];
                            self.vanilla_particles
                                .handle_s2a_packet(27, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                        }
                    }
                    // Lava ceiling drip (`BlockLiquid.java:228-240`): `DripLava` (19)
                    if block_y >= 2 && next_u32(&mut rng).is_multiple_of(10) && self.should_spawn_ambient_particle() {
                        let below1 = world.get_block(block_x, block_y - 1, block_z);
                        let below2 = world.get_block(block_x, block_y - 2, block_z);
                        let b1_id = blocks::block_id(below1);
                        let b2_id = blocks::block_id(below2);
                        if below1 != 0
                            && valkyria_world::block_props(below1).solid_collision
                            && !matches!(b1_id, 8..=11)
                            && (below2 == 0
                                || (!valkyria_world::block_props(below2).solid_collision && !matches!(b2_id, 8..=11)))
                        {
                            let p = [
                                block_x as f32 + next_f32(&mut rng),
                                block_y as f32 - 1.05,
                                block_z as f32 + next_f32(&mut rng),
                            ];
                            self.vanilla_particles
                                .handle_s2a_packet(19, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                        }
                    }
                }
                110 => {
                    // Mycelium (`BlockMycelium.java:57-62`): `TownAura` (22) at 1/10 chance
                    if next_u32(&mut rng).is_multiple_of(10) && self.should_spawn_ambient_particle() {
                        let p = [
                            block_x as f32 + next_f32(&mut rng),
                            block_y as f32 + 1.1,
                            block_z as f32 + next_f32(&mut rng),
                        ];
                        self.vanilla_particles
                            .handle_s2a_packet(22, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                117 => {
                    // Brewing Stand (`BlockBrewingStand.java:104-109`): `SmokeNormal` (11)
                    if self.should_spawn_ambient_particle() {
                        let p = [
                            block_x as f32 + 0.4 + next_f32(&mut rng) * 0.2,
                            block_y as f32 + 0.7 + next_f32(&mut rng) * 0.3,
                            block_z as f32 + 0.4 + next_f32(&mut rng) * 0.2,
                        ];
                        self.vanilla_particles
                            .handle_s2a_packet(11, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                119 => {
                    // End Portal (`BlockEndPortal.java:68-76`): `SmokeNormal` (11)
                    if self.should_spawn_ambient_particle() {
                        let p = [
                            block_x as f32 + next_f32(&mut rng),
                            block_y as f32 + 0.8,
                            block_z as f32 + next_f32(&mut rng),
                        ];
                        self.vanilla_particles
                            .handle_s2a_packet(11, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                130 => {
                    // Ender Chest (`BlockEnderChest.java:97-109`): 3× `Portal` (24) swirl
                    if self.should_spawn_ambient_particle() {
                        for _ in 0..3 {
                            let j = if (next_u32(&mut rng) & 1) == 0 {
                                -1.0_f32
                            } else {
                                1.0_f32
                            };
                            let k = if (next_u32(&mut rng) & 1) == 0 {
                                -1.0_f32
                            } else {
                                1.0_f32
                            };
                            let p = [
                                block_x as f32 + 0.5 + 0.25 * j,
                                block_y as f32 + next_f32(&mut rng),
                                block_z as f32 + 0.5 + 0.25 * k,
                            ];
                            let v = [
                                next_f32(&mut rng) * j,
                                (next_f32(&mut rng) - 0.5) * 0.125,
                                next_f32(&mut rng) * k,
                            ];
                            self.vanilla_particles.handle_s2a_packet(24, false, p, v, 1.0, 0, &[]);
                        }
                    }
                }
                166 if show_barriers => {
                    // Creative Barrier (`WorldClient.java:239-241`): `Barrier` (35) when holding item 166
                    self.vanilla_particles.handle_s2a_packet(
                        35,
                        false,
                        [block_x as f32 + 0.5, block_y as f32 + 0.5, block_z as f32 + 0.5],
                        [0.0, 0.0, 0.0],
                        0.0,
                        0,
                        &[],
                    );
                }
                55 if meta > 0 => {
                    // Powered redstone wire: redstone sparkle (30)
                    if self.should_spawn_ambient_particle() {
                        let p = [
                            block_x as f32 + 0.5 + (next_f32(&mut rng) - 0.5) * 0.4,
                            block_y as f32 + 0.0625,
                            block_z as f32 + 0.5 + (next_f32(&mut rng) - 0.5) * 0.4,
                        ];
                        self.vanilla_particles
                            .handle_s2a_packet(30, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                74 => {
                    // Lit redstone ore: redstone sparkle (30)
                    if self.should_spawn_ambient_particle() {
                        let p = [
                            block_x as f32 + next_f32(&mut rng),
                            block_y as f32 + 1.05,
                            block_z as f32 + next_f32(&mut rng),
                        ];
                        self.vanilla_particles
                            .handle_s2a_packet(30, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                52 => {
                    // Mob spawner: flame (26) + smoke (11)
                    if self.should_spawn_ambient_particle() {
                        let p = [
                            block_x as f32 + next_f32(&mut rng),
                            block_y as f32 + next_f32(&mut rng),
                            block_z as f32 + next_f32(&mut rng),
                        ];
                        self.vanilla_particles
                            .handle_s2a_packet(26, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                        self.vanilla_particles
                            .handle_s2a_packet(11, false, p, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                116 => {
                    // Enchanting table: flying runes (25) from nearby bookshelves (47)
                    if self.should_spawn_ambient_particle() {
                        for dx in -2i32..=2 {
                            for dz in -2i32..=2 {
                                if dx.abs() != 2 && dz.abs() != 2 {
                                    continue;
                                }
                                if !next_u32(&mut rng).is_multiple_of(8) {
                                    continue;
                                }
                                for dy in 0i32..=1 {
                                    if blocks::block_id(world.get_block(block_x + dx, block_y + dy, block_z + dz)) == 47 {
                                        let p = [block_x as f32 + 0.5, block_y as f32 + 2.0, block_z as f32 + 0.5];
                                        let v = [
                                            dx as f32 + next_f32(&mut rng) - 0.5,
                                            dy as f32 - next_f32(&mut rng) - 1.0,
                                            dz as f32 + next_f32(&mut rng) - 0.5,
                                        ];
                                        self.vanilla_particles.handle_s2a_packet(25, false, p, v, 1.0, 0, &[]);
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
