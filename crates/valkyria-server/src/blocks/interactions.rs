use std::collections::HashMap;

use valkyria_core::{BlockPos, Face};
use valkyria_nbt::combat_and_enchants::{
    EnchantmentId, applied_enchantment_level, extract_applied_enchantments,
};
use valkyria_nbt::commands_and_loot::{BlockLootContext, compute_block_drops};
use valkyria_nbt::{ItemStack, NbtCompound};
use valkyria_world::wave6_mechanics::{cake_eat_next_meta, flower_pot_meta_for_item};

use crate::*;

// ============================================================================
// Block Breaking, Drops & Bow Release (`C07PacketPlayerDigging`)
// ============================================================================

#[cfg(test)]
pub(crate) fn handle_player_digging(
    conn_id: u64,
    status: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    handle_player_digging_with_face(conn_id, status, pos, -1, world, players, next_entity_id);
}

pub(crate) fn handle_player_digging_with_face(
    conn_id: u64,
    status: i32,
    pos: BlockPos,
    face: i8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let Some((gamemode, dim, px, py, pz)) = players
        .get(&conn_id)
        .map(|p| (p.gamemode, p.dimension, p.x, p.y, p.z))
    else {
        return;
    };
    let dim_i8 = dim as i8;

    match status {
        // 0 = START_DESTROY_BLOCK, 1 = ABORT_DESTROY_BLOCK, 2 = STOP_DESTROY_BLOCK
        0 | 1 | 2 => {
            if !(0..256).contains(&pos.y) {
                return;
            }
            // Exact vanilla `NetHandlerPlayServer.processPlayerDigging` (`NetHandlerPlayServer.java:444-458`):
            // reach `<= 36.0` (from `(x+0.5, y+0.5 - 1.5, z+0.5)`) and WorldBorder containment!
            let rdx = px - (f64::from(pos.x) + 0.5);
            let rdy = py - (f64::from(pos.y) + 0.5) + 1.5;
            let rdz = pz - (f64::from(pos.z) + 0.5);
            if rdx * rdx + rdy * rdy + rdz * rdz > 36.0 {
                return;
            }
            let current = world.get_block_in_dim(dim, pos);
            let block_id = current >> 4;
            if status == 1 {
                // `ABORT_DESTROY_BLOCK` (`NetHandlerPlayServer.java:462-468`): resync non-air block.
                if block_id != 0
                    && let Some(p) = players.get(&conn_id)
                {
                    p.send(pkt_block_change(pos, current));
                }
                return;
            }
            if !world.world_border.contains_block_in_dim(dim, pos) {
                if let Some(p) = players.get(&conn_id) {
                    p.send(pkt_block_change(pos, current));
                }
                return;
            }
            if block_id == 0 {
                return;
            }
            // Exact vanilla `ItemInWorldManager.java:115-130, 194-209`:
            // - Spectator (3) can never break blocks.
            // - Adventure (2) can ONLY break blocks allowed by held item's `CanDestroy` NBT!
            if gamemode == 3 {
                if let Some(p) = players.get(&conn_id) {
                    p.send(pkt_block_change(pos, current));
                }
                return;
            }
            if gamemode == 2 {
                let can_destroy = players
                    .get(&conn_id)
                    .and_then(|p| p.held_item())
                    .is_some_and(|st| st.can_destroy_block(block_id));
                if !can_destroy {
                    if let Some(p) = players.get(&conn_id) {
                        p.send(pkt_block_change(pos, current));
                    }
                    return;
                }
            }
            // Extinguish Fire (`51`) on `status == 0` when clicking Fire directly OR `pos.offset(face)` (`World.extinguishFire`)!
            if status == 0 {
                if block_id == 51 {
                    world.set_block_in_dim(dim, pos, block_states::AIR);
                    broadcast_dim(players, dim, &pkt_block_change(pos, block_states::AIR));
                    broadcast_effect_near_except(players, dim, conn_id, 1004, pos, 0);
                    return;
                }
                let adj_fire_opt = if (0..=5).contains(&face) {
                    Face::ALL.get(face as usize).map(|f| {
                        let [fx, fy, fz] = f.normal();
                        BlockPos::new(pos.x + fx, pos.y + fy, pos.z + fz)
                    })
                } else {
                    players.get(&conn_id).map(|p| {
                        let vx = p.x - (f64::from(pos.x) + 0.5);
                        let vy = (p.y + p.eye_height()) - (f64::from(pos.y) + 0.5);
                        let vz = p.z - (f64::from(pos.z) + 0.5);
                        let (ax, ay, az) = (vx.abs(), vy.abs(), vz.abs());
                        if ay >= ax && ay >= az {
                            BlockPos::new(pos.x, pos.y + if vy >= 0.0 { 1 } else { -1 }, pos.z)
                        } else if ax >= az {
                            BlockPos::new(pos.x + if vx >= 0.0 { 1 } else { -1 }, pos.y, pos.z)
                        } else {
                            BlockPos::new(pos.x, pos.y, pos.z + if vz >= 0.0 { 1 } else { -1 })
                        }
                    })
                };
                if let Some(adj_fire_pos) = adj_fire_opt
                    && (0..256).contains(&adj_fire_pos.y)
                    && (world.get_block_in_dim(dim, adj_fire_pos) >> 4) == 51
                {
                    world.set_block_in_dim(dim, adj_fire_pos, block_states::AIR);
                    broadcast_dim(
                        players,
                        dim,
                        &pkt_block_change(adj_fire_pos, block_states::AIR),
                    );
                    broadcast_effect_near_except(players, dim, conn_id, 1004, adj_fire_pos, 0);
                    return;
                }
            }
            // Note Block (25) Survival left-click plays its note (`BlockNote.onBlockClicked`, `BlockNote.java:45`)!
            if status == 0 && block_id == 25 && gamemode != 1 {
                play_note_block(dim, pos, world, players);
                if let Some(p) = players.get_mut(&conn_id) {
                    p.add_stat("stat.noteblockPlayed", 1);
                }
            }
            // Cake (92) Survival/Adventure left-click eats a slice (`BlockCake.onBlockClicked`, `BlockCake.java:66-68`)!
            if status == 0 && block_id == 92 && gamemode != 1 {
                eat_cake_slice_in_dim(
                    conn_id,
                    dim,
                    pos,
                    (current & 0x0F) as u8,
                    world,
                    players,
                    next_entity_id,
                );
            }
            // Redstone Ore (`73` unlit & `74` lit) activates on punch (`BlockRedstoneOre.onBlockClicked`, `BlockRedstoneOre.java:36-57`):
            // emits 6-face REDSTONE (`30`) particles and transitions `73 -> 74`!
            if status == 0 && matches!(block_id, 73 | 74) && gamemode != 1 {
                activate_redstone_ore_in_dim(dim, pos, world, players);
            }
            // Dragon Egg (122) Survival left-click: teleport to nearby air block & emit portal particles!
            // Creative left-click breaks it normally (`BlockDragonEgg.onBlockClicked` / `ItemInWorldManager`).
            if status == 0 && block_id == 122 && gamemode != 1 {
                try_teleport_dragon_egg(dim, pos, world, players, next_entity_id);
                return;
            }
            // In Survival/Adventure, all unbreakable blocks (`hardness < 0`: Bedrock, PistonExtension, Portal, EndPortal, EndPortalFrame, CommandBlock, Barrier) cannot be broken!
            if (gamemode == 0 || gamemode == 2) && matches!(block_id, 7 | 36 | 90 | 119 | 120 | 137 | 166) {
                if let Some(p) = players.get(&conn_id) {
                    p.send(pkt_block_change(pos, current));
                }
                return;
            }
            // Exact vanilla 1.8.9 `ItemInWorldManager.java:140, 189`:
            // - Creative (`gamemode == 1`): swords (`267|268|272|276|283`) NEVER break blocks!
            // - Survival/Adventure (`0|2`) on `C07(status=0)`: harvest immediately whenever
            //   `block_break_damage_per_tick_with_modifiers(...) >= 1.0` (e.g. Shears on Leaves,
            //   Shovel on Snow, Efficiency/Haste instant-mine) so there are zero ghost blocks!
            let held_id_now = players
                .get(&conn_id)
                .and_then(|p| p.held_item())
                .map(|s| s.item_id)
                .unwrap_or(0);
            let creative_holding_sword =
                gamemode == 1 && matches!(held_id_now, 267 | 268 | 272 | 276 | 283);
            let survival_instant_mine = if status == 0 && (gamemode == 0 || gamemode == 2) {
                if is_instant_break_block(block_id) {
                    true
                } else if let Some(p) = players.get(&conn_id) {
                    let efficiency_level = p
                        .held_item()
                        .map(|s| {
                            applied_enchantment_level(s, EnchantmentId::Efficiency).clamp(0, 255) as u8
                        })
                        .unwrap_or(0);
                    let haste_level = p
                        .effects
                        .get(&3)
                        .map(|e| e.amplifier.saturating_add(1))
                        .unwrap_or(0);
                    let mining_fatigue_level = p
                        .effects
                        .get(&4)
                        .map(|e| e.amplifier.saturating_add(1))
                        .unwrap_or(0);
                    // Vanilla `EnchantmentHelper.getAquaAffinityModifier` (`EnchantmentHelper.java:213-215`):
                    // scans all 4 armor slots (`player.getInventory()` = `armorInventory`, slots `5..=8`).
                    let aqua_affinity = (5..=8usize).any(|si| {
                        p.inventory
                            .get(si)
                            .and_then(|s| s.as_ref())
                            .is_some_and(|st| {
                                applied_enchantment_level(st, EnchantmentId::AquaAffinity) > 0
                            })
                    });
                    let in_water = is_eye_in_water_in_dim(
                        dim,
                        p.x,
                        p.y + p.eye_height(),
                        p.z,
                        world,
                    );
                    let mods = valkyria_world::mining::MiningModifiers {
                        efficiency_level,
                        haste_level,
                        mining_fatigue_level,
                        aqua_affinity,
                    };
                    valkyria_world::mining::block_break_damage_per_tick_with_modifiers(
                        current,
                        held_id_now,
                        p.on_ground,
                        in_water,
                        mods,
                    ) >= 1.0
                } else {
                    false
                }
            } else {
                false
            };
            let should_break = match status {
                2 => !creative_holding_sword,
                0 => (gamemode == 1 && !creative_holding_sword) || survival_instant_mine,
                _ => false,
            };
            // Extract container / flower pot / jukebox / banner / skull contents BEFORE `set_block_in_dim` cleans up TileEntities!
            let key = (dim_i8, pos);
            let pre_jukebox_disc = if should_break && block_id == 84 {
                world.jukeboxes.remove(&key).map(|disc_id| {
                    world
                        .jukebox_record_items
                        .remove(&key)
                        .unwrap_or_else(|| ItemStack::new(disc_id, 1, 0))
                })
            } else {
                None
            };
            let pre_flower_pot = if should_break && block_id == 140 {
                world.flower_pots.remove(&key)
            } else {
                None
            };
            let pre_banner = if should_break && matches!(block_id, 176 | 177) {
                world.banners.remove(&key)
            } else {
                None
            };
            let pre_skull = if should_break && block_id == 144 {
                world.skulls.remove(&key)
            } else {
                None
            };
            let pre_tile_items = if should_break {
                world.tile_inventories.remove(&key)
            } else {
                None
            };
            if should_break && let Some(old_state) = world.set_block_in_dim(dim, pos, block_states::AIR) {
                let held_clone = players
                    .get(&conn_id)
                    .and_then(|p| p.held_item().cloned());
                if let Some(p) = players.get_mut(&conn_id) {
                    p.blocks_broken += 1;
                    let stat_block_id = canonical_mine_block_stat_id(block_id);
                    *p.stats_mine_block.entry(stat_block_id).or_insert(0) += 1;
                    if matches!(block_id, 17 | 162) {
                        grant_achievement(p, "achievement.mineWood");
                    } else if block_id == 56 {
                        grant_achievement(p, "achievement.diamonds");
                    }
                    if gamemode == 0 || gamemode == 2 {
                        p.add_exhaustion(0.025);
                    }
                }
                let change_pkt = pkt_block_change(pos, block_states::AIR);
                broadcast_dim(players, dim, &change_pkt);

                // Vanilla RenderGlobal.java:2002-2020 expects `data = (meta << 12) | (block_id & 0xFFF)`,
                // broadcast to OTHER players (excluding breaker, matching ServerPlayerInteractionManager).
                let old_block_id = old_state >> 4;
                let old_id = i32::from(old_block_id) & 0x0FFF;
                let old_meta = i32::from(old_state & 0x0F);
                let effect_data = (old_meta << 12) | old_id;
                broadcast_effect_near_except(players, dim, conn_id, EFFECT_BLOCK_BREAK, pos, effect_data);

                // Paired Piston Base (`29`/`33`) <-> Piston Head (`34`) & Moving Piston (`36`) break sync
                // (`BlockPistonBase`, `BlockPistonExtension.java:40-65`, `BlockPistonMoving.java:64-70`).
                let mut paired_piston_pos: Option<BlockPos> = None;
                if matches!(old_block_id, 29 | 33)
                    && (old_state & 8) != 0
                    && let Some((dx, dy, dz)) = piston_facing_offset((old_state & 0x0F) as u8)
                {
                    let head_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                    if (0..256).contains(&head_pos.y) {
                        let head_st = world.get_block_in_dim(dim, head_pos);
                        let head_block_id = head_st >> 4;
                        let is_paired_head = head_block_id == 34 && (head_st & 7) == (old_state & 7);
                        let is_paired_moving_head = head_block_id == 36
                            && world.moving_pistons.iter().any(|mp| {
                                mp.dimension == dim
                                    && mp.pos == head_pos
                                    && mp.is_head
                                    && mp.extending
                                    && mp.facing == (old_state & 7) as u8
                            });
                        if is_paired_head || is_paired_moving_head {
                            world.set_block_in_dim(dim, head_pos, block_states::AIR);
                            broadcast_dim(players, dim, &pkt_block_change(head_pos, block_states::AIR));
                            paired_piston_pos = Some(head_pos);
                        }
                    }
                } else if old_block_id == 34
                    && let Some((dx, dy, dz)) = piston_facing_offset((old_state & 0x0F) as u8)
                {
                    let base_pos = BlockPos::new(pos.x - dx, pos.y - dy, pos.z - dz);
                    if (0..256).contains(&base_pos.y) {
                        let base_st = world.get_block_in_dim(dim, base_pos);
                        let base_id = base_st >> 4;
                        if matches!(base_id, 29 | 33) && (gamemode == 1 || (base_st & 8) != 0) {
                            world.set_block_in_dim(dim, base_pos, block_states::AIR);
                            broadcast_dim(players, dim, &pkt_block_change(base_pos, block_states::AIR));
                            // Vanilla `BlockPistonExtension.breakBlock` (`BlockPistonExtension.java:61-64`):
                            // breaking a piston head in Survival/Adventure drops the paired extended Piston Base item.
                            if gamemode != 1 && gamemode != 3 && world.gamerules.do_tile_drops {
                                let ctx = BlockLootContext::new(base_id, (base_st & 0x0F) as u8);
                                let drop_result = compute_block_drops(&ctx, &mut world.rng);
                                for d in drop_result.items {
                                    spawn_dropped_item_at_in_dim(
                                        dim,
                                        f64::from(base_pos.x) + 0.5,
                                        f64::from(base_pos.y) + 0.5,
                                        f64::from(base_pos.z) + 0.5,
                                        ItemStack::new(d.item_id, d.count, d.metadata),
                                        10,
                                        world,
                                        players,
                                        next_entity_id,
                                    );
                                }
                            }
                            paired_piston_pos = Some(base_pos);
                        }
                    }
                } else if old_block_id == 36
                    && let Some((dx, dy, dz)) = piston_facing_offset((old_state & 0x0F) as u8)
                {
                    let base_pos = BlockPos::new(pos.x - dx, pos.y - dy, pos.z - dz);
                    if (0..256).contains(&base_pos.y) {
                        let base_st = world.get_block_in_dim(dim, base_pos);
                        if matches!(base_st >> 4, 29 | 33) && (base_st & 8) != 0 {
                            world.set_block_in_dim(dim, base_pos, block_states::AIR);
                            broadcast_dim(players, dim, &pkt_block_change(base_pos, block_states::AIR));
                            paired_piston_pos = Some(base_pos);
                        }
                    }
                }

                // Creative breaking one half of a Door, Bed, or DoublePlant clears the partner half
                // BEFORE `on_block_changed_in_dim` so it never spawns survival drops!
                if gamemode == 1 {
                    let partner_pos: Option<BlockPos> = match old_block_id {
                        64 | 71 | 175 | 193..=197 => {
                            if (old_state & 8) != 0 {
                                Some(BlockPos::new(pos.x, pos.y - 1, pos.z))
                            } else {
                                Some(BlockPos::new(pos.x, pos.y + 1, pos.z))
                            }
                        }
                        26 => {
                            let (dx, dz) = horiz_offset((old_state & 3) as u8);
                            if (old_state & 8) != 0 {
                                Some(BlockPos::new(pos.x - dx, pos.y, pos.z - dz))
                            } else {
                                Some(BlockPos::new(pos.x + dx, pos.y, pos.z + dz))
                            }
                        }
                        _ => None,
                    };
                    if let Some(pp) = partner_pos
                        && (0..256).contains(&pp.y)
                        && (world.get_block_in_dim(dim, pp) >> 4) == old_block_id
                    {
                        world.set_block_in_dim(dim, pp, block_states::AIR);
                        broadcast_dim(players, dim, &pkt_block_change(pp, block_states::AIR));
                    }
                }

                // Drop any stored jukebox disc (with S28 1005 stop), flower pot item, and container items!
                if let Some(rec_stack) = pre_jukebox_disc {
                    broadcast_effect_near(players, dim, 1005, pos, 0);
                    spawn_dropped_item_at_in_dim(
                        dim,
                        f64::from(pos.x) + 0.5,
                        f64::from(pos.y) + 0.5,
                        f64::from(pos.z) + 0.5,
                        rec_stack,
                        10,
                        world,
                        players,
                        next_entity_id,
                    );
                }
                if let Some((pop_id, pop_dmg)) = pre_flower_pot
                    && gamemode != 1
                    && gamemode != 3
                    && world.gamerules.do_tile_drops
                {
                    spawn_dropped_item_at_in_dim(
                        dim,
                        f64::from(pos.x) + 0.5,
                        f64::from(pos.y) + 0.5,
                        f64::from(pos.z) + 0.5,
                        ItemStack::new(pop_id, 1, pop_dmg),
                        10,
                        world,
                        players,
                        next_entity_id,
                    );
                }
                if let Some(tile_items) = pre_tile_items {
                    for slot in tile_items.into_iter().flatten() {
                        spawn_inventory_helper_stack_in_dim(
                            dim,
                            pos,
                            slot,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                }

                // Real vanilla 1.8.9 survival/adventure drops, Silk Touch/Fortune harvest, Ice->Water, XP orbs & tool durability.
                if gamemode == 0 || gamemode == 2 {
                    let mut silk_touch = false;
                    let mut fortune: u8 = 0;
                    let mut tool_id: Option<i16> = None;
                    if let Some(ref tool) = held_clone {
                        tool_id = Some(tool.item_id);
                        for ench in extract_applied_enchantments(tool) {
                            match ench.id {
                                EnchantmentId::SilkTouch if ench.level > 0 => silk_touch = true,
                                EnchantmentId::Fortune if ench.level > 0 => {
                                    fortune = fortune.max(ench.level.clamp(0, 255) as u8);
                                }
                                _ => {}
                            }
                        }
                    }

                    // Vanilla `BlockIce.harvestBlock`: mining Ice (79) without Silk Touch over solid/liquid in Overworld/End turns to Water (8)!
                    if old_block_id == 79 && !silk_touch && dim != -1 && pos.y > 0 {
                        let below = world.get_block_in_dim(dim, BlockPos::new(pos.x, pos.y - 1, pos.z));
                        if valkyria_world::interactions::is_material_solid(below)
                            || matches!(below >> 4, 8..=11)
                        {
                            let water_st = 8 << 4;
                            world.set_block_in_dim(dim, pos, water_st);
                            broadcast_dim(players, dim, &pkt_block_change(pos, water_st));
                            enqueue_fluid_pos_in_dim(dim, pos, 5, world);
                        }
                    }

                    if world.gamerules.do_tile_drops {
                        if old_block_id == 144 {
                            // Vanilla `BlockSkull.breakBlock` (`BlockSkull.java:128-148`):
                            // preserve `skull_type` and `SkullOwner` NBT!
                            let stack = skull_drop_item_stack(pre_skull.as_ref());
                            spawn_dropped_item_at_in_dim(
                                dim,
                                f64::from(pos.x) + 0.5,
                                f64::from(pos.y) + 0.5,
                                f64::from(pos.z) + 0.5,
                                stack,
                                10,
                                world,
                                players,
                                next_entity_id,
                            );
                        } else if old_block_id == 97 && !silk_touch {
                            // Vanilla `BlockSilverfish.dropBlockAsItemWithChance` (`BlockSilverfish.java:57-64`):
                            // breaking Monster Egg (`97`) without Silk Touch spawns EntitySilverfish (`60`) + smoke!
                            spawn_silverfish_from_monster_egg_in_dim(
                                dim,
                                pos,
                                world,
                                players,
                                next_entity_id,
                            );
                        } else if old_block_id == 175
                            && (old_state & 8) != 0
                            && tool_id == Some(359)
                            && pos.y > 0
                            && {
                                let below_pos = BlockPos::new(pos.x, pos.y - 1, pos.z);
                                let below_st = world.get_block_in_dim(dim, below_pos);
                                (below_st >> 4) == 175 && matches!(below_st & 7, 2 | 3)
                            }
                        {
                            // Vanilla `BlockDoublePlant.onBlockHarvested` (`BlockDoublePlant.java:148-165`):
                            // shearing the UPPER half of Double Tallgrass (`175:2`) or Large Fern (`175:3`)
                            // clears the lower half cleanly and drops 2x Tall Grass (`31:1`) or 2x Fern (`31:2`)!
                            let below_pos = BlockPos::new(pos.x, pos.y - 1, pos.z);
                            let below_variant = world.get_block_in_dim(dim, below_pos) & 7;
                            world.set_block_in_dim(dim, below_pos, block_states::AIR);
                            broadcast_dim(players, dim, &pkt_block_change(below_pos, block_states::AIR));
                            let grass_meta = if below_variant == 2 { 1i16 } else { 2i16 };
                            spawn_dropped_item_at_in_dim(
                                dim,
                                f64::from(pos.x) + 0.5,
                                f64::from(pos.y) + 0.5,
                                f64::from(pos.z) + 0.5,
                                ItemStack::new(31, 2, grass_meta),
                                10,
                                world,
                                players,
                                next_entity_id,
                            );
                        } else {
                            let mut ctx = BlockLootContext::new(old_block_id, (old_state & 0x0F) as u8)
                                .with_silk_touch(silk_touch)
                                .with_fortune(fortune);
                            if let Some(tid) = tool_id {
                                ctx = ctx.with_tool(tid);
                            }
                            let drop_result = compute_block_drops(&ctx, &mut world.rng);
                            for d in drop_result.items {
                                let stack = if d.item_id == 425 {
                                    banner_drop_item_stack(pre_banner.as_ref())
                                } else {
                                    ItemStack::new(d.item_id, d.count, d.metadata)
                                };
                                spawn_dropped_item_at_in_dim(
                                    dim,
                                    f64::from(pos.x) + 0.5,
                                    f64::from(pos.y) + 0.5,
                                    f64::from(pos.z) + 0.5,
                                    stack,
                                    10,
                                    world,
                                    players,
                                    next_entity_id,
                                );
                            }
                            if drop_result.xp > 0 {
                                spawn_xp_orb_in_dim(
                                    dim,
                                    f64::from(pos.x) + 0.5,
                                    f64::from(pos.y) + 0.5,
                                    f64::from(pos.z) + 0.5,
                                    drop_result.xp.min(i16::MAX as u32) as i16,
                                    world,
                                    players,
                                    next_entity_id,
                                );
                            }
                        }
                    }

                    // Tool durability loss (`ItemTool.onBlockDestroyed`, `ItemSword.onBlockDestroyed`, `ItemShears.onBlockDestroyed`).
                    if let Some(tid) = tool_id {
                        let loss = if tid == 359 {
                            // `ItemShears.java:19-31`: damages 1 on leaves, web, tallgrass, vine, tripwire, wool.
                            if matches!(old_block_id, 18 | 30 | 31 | 35 | 106 | 132 | 161) {
                                1
                            } else {
                                0
                            }
                        } else if !is_instant_break_block(old_block_id) {
                            if valkyria_nbt::is_sword(tid) {
                                2
                            } else if valkyria_nbt::is_pickaxe(tid)
                                || valkyria_nbt::is_shovel(tid)
                                || valkyria_nbt::is_axe(tid)
                            {
                                1
                            } else {
                                0
                            }
                        } else {
                            0
                        };
                        if loss > 0 {
                            damage_held_tool_in_survival(conn_id, loss, world, players);
                        }
                    }
                }

                // Unified vanilla neighbor pop-off, falling column, fluid spread, and redstone update in `dim`.
                on_block_changed_in_dim(dim, pos, world, players, next_entity_id);
                if let Some(pp) = paired_piston_pos {
                    on_block_changed_in_dim(dim, pp, world, players, next_entity_id);
                }
            }
        }
        // 3 = DROP_ALL_ITEMS (Ctrl+Q), 4 = DROP_ITEM (Q)
        3 | 4 => {
            let dropped: Option<ItemStack> = if let Some(p) = players.get_mut(&conn_id)
                && p.gamemode != 3
            {
                let slot_idx = 36 + (p.held_slot as usize).min(8);
                let taken = if let Some(stack) = p.inventory[slot_idx].as_mut() {
                    if status == 3 || stack.count <= 1 {
                        p.inventory[slot_idx].take()
                    } else {
                        stack.count -= 1;
                        let mut one = stack.clone();
                        one.count = 1;
                        Some(one)
                    }
                } else {
                    None
                };
                if taken.is_some() {
                    p.add_stat("stat.drop", 1);
                    let updated = p.inventory[slot_idx].clone();
                    p.send(pkt_set_slot(0, slot_idx as i16, updated.as_ref()));
                }
                taken
            } else {
                None
            };
            if let Some(stack) = dropped {
                spawn_dropped_item_from_player(conn_id, stack, world, players, next_entity_id);
            }
        }
        // 5 = RELEASE_USE_ITEM (bow release / stop eating / stop sword blocking)
        5 => {
            let (had_use, bow_charge): (bool, Option<f32>) = if let Some(p) = players.get_mut(&conn_id) {
                let start = p.item_use_start_tick.take();
                let had_use = start.is_some();
                let bow_stack = p.held_item().filter(|s| s.item_id == 261).cloned();
                let charge = if let Some(ref bow) = bow_stack
                    && p.gamemode != 3
                    && let Some(s) = start
                {
                    let has_infinity = applied_enchantment_level(bow, EnchantmentId::Infinity) > 0;
                    // Exact vanilla `ItemBow.onPlayerStoppedUsing`: require active draw AND `power >= 0.1`
                    // BEFORE consuming any arrow or damaging the bow!
                    let ticks = (world.world_age - s).max(0) as f32;
                    let f = (ticks / 20.0).min(1.0);
                    let power = ((f * f + f * 2.0) / 3.0).min(1.0);
                    if power < 0.1 {
                        None
                    } else {
                        // Drawing requires an arrow in Survival. Once drawn, Infinity
                        // also permits release if the last arrow was removed meanwhile.
                        let can_shoot = if p.gamemode == 1 || has_infinity {
                            true
                        } else if let Some(arrow_slot) = (36..45)
                            .chain(9..36)
                            .find(|&i| p.inventory[i].as_ref().is_some_and(|s| s.item_id == 262))
                        {
                            if let Some(arrow_stack) = p.inventory[arrow_slot].as_mut() {
                                if arrow_stack.count <= 1 {
                                    p.inventory[arrow_slot] = None;
                                } else {
                                    arrow_stack.count -= 1;
                                }
                                let updated = p.inventory[arrow_slot].clone();
                                p.send(pkt_set_slot(0, arrow_slot as i16, updated.as_ref()));
                            }
                            true
                        } else {
                            false
                        };
                        if can_shoot { Some(ticks) } else { None }
                    }
                } else {
                    None
                };
                (had_use, charge)
            } else {
                (false, None)
            };

            if had_use {
                sync_player_flags_now(conn_id, world, players);
            }

            if let Some(charge_ticks) = bow_charge {
                let f = (charge_ticks / 20.0).min(1.0);
                let power = ((f * f + f * 2.0) / 3.0).min(1.0);
                let speed = f64::from(power) * 3.0;
                spawn_projectile_from_player(
                    conn_id,
                    ProjectileKind::Arrow,
                    speed,
                    0.0,
                    0.05,
                    0.99,
                    0,
                    world,
                    players,
                    next_entity_id,
                );
                damage_held_tool_in_survival(conn_id, 1, world, players);
                if let Some(p) = players.get_mut(&conn_id) {
                    *p.stats_use_item.entry(261).or_insert(0) += 1;
                }
            }
        }
        _ => {}
    }
}

#[inline]
pub(crate) fn is_instant_break_block(block_id: u16) -> bool {
    matches!(
        block_id,
        6 | 31 | 32 | 37 | 38 | 39 | 40 | 46 | 50 | 51 | 55 | 59 | 75 | 76 | 83 | 93 | 94 | 104
            | 105 | 111 | 115 | 131 | 132 | 140 | 141 | 142 | 149 | 150 | 165 | 175
    )
}

// ============================================================================
// Block Placement, Interactive Blocks & Item Use (`C08PacketPlayerBlockPlacement`)
// ============================================================================

#[inline]
pub(crate) fn player_horizontal_facing(yaw: f32) -> u8 {
    // Vanilla EnumFacing.getHorizontal: 0=South(+Z), 1=West(-X), 2=North(-Z), 3=East(+X)
    valkyria_world::interactions::horizontal_index(
        valkyria_world::interactions::horizontal_facing_from_yaw(yaw),
    )
}

#[inline]
pub(crate) fn face_to_horiz(face: i8) -> Option<u8> {
    match face {
        3 => Some(0), // South
        4 => Some(1), // West
        2 => Some(2), // North
        5 => Some(3), // East
        _ => None,
    }
}

#[inline]
pub(crate) fn opposite_face(face: i8) -> i8 {
    match face {
        0 => 1,
        1 => 0,
        2 => 3,
        3 => 2,
        4 => 5,
        5 => 4,
        _ => 0,
    }
}

#[inline]
pub(crate) fn horiz_offset(horiz: u8) -> (i32, i32) {
    match horiz & 3 {
        0 => (0, 1),  // South
        1 => (-1, 0), // West
        2 => (0, -1), // North
        _ => (1, 0),  // East
    }
}

/// Exact vanilla 1.8.9 `BlockRedstoneOre.activate` + `spawnParticles` (`BlockRedstoneOre.java:46-57, 90-126`):
/// spawns 1 `EnumParticleTypes.REDSTONE` (`30`) particle outside each of the 6 faces adjacent to a non-opaque block,
/// and transitions unlit Redstone Ore (`73`) to lit Redstone Ore (`74`) with `S23`.
pub(crate) fn activate_redstone_ore_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let cur = world.get_block_in_dim(dimension, pos);
    let block_id = cur >> 4;
    if !matches!(block_id, 73 | 74) {
        return;
    }
    const OFFSET: f64 = 0.0625;
    for face in 0..6 {
        let mut px = f64::from(pos.x) + world.rng.next_double();
        let mut py = f64::from(pos.y) + world.rng.next_double();
        let mut pz = f64::from(pos.z) + world.rng.next_double();
        let adj = match face {
            0 => BlockPos::new(pos.x, pos.y + 1, pos.z),
            1 => BlockPos::new(pos.x, pos.y - 1, pos.z),
            2 => BlockPos::new(pos.x, pos.y, pos.z + 1),
            3 => BlockPos::new(pos.x, pos.y, pos.z - 1),
            4 => BlockPos::new(pos.x + 1, pos.y, pos.z),
            _ => BlockPos::new(pos.x - 1, pos.y, pos.z),
        };
        let adj_opaque = (0..256).contains(&adj.y)
            && valkyria_world::block_registry::block_props(world.get_block_in_dim(dimension, adj))
                .opaque;
        if !adj_opaque {
            match face {
                0 => py = f64::from(pos.y) + OFFSET + 1.0,
                1 => py = f64::from(pos.y) - OFFSET,
                2 => pz = f64::from(pos.z) + OFFSET + 1.0,
                3 => pz = f64::from(pos.z) - OFFSET,
                4 => px = f64::from(pos.x) + OFFSET + 1.0,
                _ => px = f64::from(pos.x) - OFFSET,
            }
            broadcast_dim(
                players,
                dimension,
                &pkt_particles(
                    30, // EnumParticleTypes.REDSTONE
                    false,
                    px as f32,
                    py as f32,
                    pz as f32,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1,
                    &[],
                ),
            );
        }
    }
    if block_id == 73 {
        let lit = 74 << 4;
        world.set_block_in_dim(dimension, pos, lit);
        broadcast_dim(players, dimension, &pkt_block_change(pos, lit));
    }
}

/// Exact vanilla 1.8.9 `BlockSilverfish.dropBlockAsItemWithChance` (`BlockSilverfish.java:57-64`):
/// spawns `EntitySilverfish` (`60`) at `(pos.x + 0.5, pos.y, pos.z + 0.5)` and emits 20
/// `EXPLOSION_NORMAL` (`0`) smoke particles (`EntityLiving.spawnExplosionParticle`).
pub(crate) fn spawn_silverfish_from_monster_egg_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let sx = f64::from(pos.x) + 0.5;
    let sy = f64::from(pos.y);
    let sz = f64::from(pos.z) + 0.5;
    let _ = spawn_server_mob_in_dim(60, dimension, sx, sy, sz, world, players, next_entity_id);
    for _ in 0..20 {
        let px = sx + (world.rng.next_double() * 0.8 - 0.4);
        let py = sy + world.rng.next_double() * 0.3;
        let pz = sz + (world.rng.next_double() * 0.8 - 0.4);
        broadcast_dim(
            players,
            dimension,
            &pkt_particles(
                0, // EnumParticleTypes.EXPLOSION_NORMAL
                false,
                px as f32,
                py as f32,
                pz as f32,
                0.0,
                0.0,
                0.0,
                0.02,
                1,
                &[],
            ),
        );
    }
}

pub(crate) fn is_replaceable_block(state: u16) -> bool {
    valkyria_world::interactions::is_replaceable(state)
}

/// World-aware vanilla 1.8.9 `Block.isReplaceable(World, BlockPos)` (`BlockDoublePlant.java:65-72`):
/// handles the upper half of Double Tallgrass (`175:2`) & Large Fern (`175:3`) by inspecting `pos.down()`.
pub(crate) fn is_replaceable_block_at_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
) -> bool {
    if !(0..256).contains(&pos.y) {
        return false;
    }
    let state = world.get_block_in_dim(dimension, pos);
    if (state >> 4) == 175 && (state & 8) != 0 {
        if pos.y == 0 {
            return false;
        }
        let lower = world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y - 1, pos.z));
        return (lower >> 4) == 175 && (lower & 8) == 0 && matches!(lower & 7, 2 | 3);
    }
    is_replaceable_block(state)
}

/// Vanilla 1.8.9 block collision box for player AABB overlap protection (`World.java:2223-2233`).
pub(crate) fn block_collision_box(block_id: u16, meta: u16, pos: BlockPos) -> Option<([f64; 3], [f64; 3])> {
    let x = f64::from(pos.x);
    let y = f64::from(pos.y);
    let z = f64::from(pos.z);
    match block_id {
        // Non-colliding / pass-through blocks
        0 | 6 | 8 | 9 | 10 | 11 | 27 | 28 | 30 | 31 | 32 | 37 | 38 | 39 | 40 | 50 | 51 | 55
        | 59 | 63 | 66 | 68 | 69 | 70 | 72 | 75 | 76 | 77 | 83 | 104 | 105 | 106 | 115 | 131
        | 132 | 141 | 142 | 143 | 147 | 148 | 157 | 175 | 176 | 177 => None,
        // Slabs: bottom [0..0.5], top [0.5..1.0]
        44 | 126 | 182 => {
            if (meta & 8) != 0 {
                Some(([x, y + 0.5, z], [x + 1.0, y + 1.0, z + 1.0]))
            } else {
                Some(([x, y, z], [x + 1.0, y + 0.5, z + 1.0]))
            }
        }
        // Snow layers: meta 0 has no collision; meta 1..=7 has height (meta / 8.0)
        78 => {
            let layers = (meta & 7) as usize;
            if layers == 0 {
                None
            } else {
                Some(([x, y, z], [x + 1.0, y + (layers as f64) * 0.125, z + 1.0]))
            }
        }
        26 => Some(([x, y, z], [x + 1.0, y + 0.5625, z + 1.0])), // Bed
        92 => Some(([x + 0.0625, y, z + 0.0625], [x + 0.9375, y + 0.5, z + 0.9375])), // Cake
        93 | 94 | 149 | 150 => Some(([x, y, z], [x + 1.0, y + 0.125, z + 1.0])), // Diode
        111 => Some(([x, y, z], [x + 1.0, y + 0.015625, z + 1.0])), // Lily Pad
        144 => Some(([x + 0.25, y, z + 0.25], [x + 0.75, y + 0.5, z + 0.75])), // Skull
        171 => Some(([x, y, z], [x + 1.0, y + 0.0625, z + 1.0])), // Carpet
        _ => Some(([x, y, z], [x + 1.0, y + 1.0, z + 1.0])),
    }
}

/// Width and height in Entity.setPosition are floats, even though positions are doubles.
/// In particular, a player centered at x + 1.3 still overlaps the positive X face.
fn body_overlaps(
    (lo, hi): ([f64; 3], [f64; 3]),
    x: f64, y: f64, z: f64, width: f32, height: f32,
) -> bool {
    let half = f64::from(width * 0.5);
    x + half > lo[0] && x - half < hi[0]
        && y + f64::from(height) > lo[1] && y < hi[1]
        && z + half > lo[2] && z - half < hi[2]
}

fn blocking_player(
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    bounds: ([f64; 3], [f64; 3]),
) -> bool {
    players.values().any(|p| {
        p.gamemode != 3 && !p.is_dead && p.dimension == dimension
            && body_overlaps(bounds, p.x, p.y, p.z, 0.6, 1.8)
    })
}

pub(crate) fn intersects_any_player(
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    block_id: u16,
    meta: u16,
    pos: BlockPos,
) -> bool {
    block_collision_box(block_id, meta, pos)
        .is_some_and(|bounds| blocking_player(players, dimension, bounds))
}

/// World.canBlockBePlaced checks the default block state before applying facing.
/// ItemSlab and ItemSnow instead pass their explicitly merged state.
pub(crate) fn placement_blocked_by_entity(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    block_id: u16,
    meta: u16,
    pos: BlockPos,
) -> bool {
    let [x, y, z] = [pos.x, pos.y, pos.z].map(f64::from);
    let bounds = match block_id {
        81 => ([x + 0.0625, y, z + 0.0625], [x + 0.9375, y + 0.9375, z + 0.9375]),
        88 => ([x, y, z], [x + 1., y + 0.875, z + 1.]),
        107 | 183..=187 => ([x, y, z + 0.375], [x + 1., y + 1.5, z + 0.625]),
        139 => {
            let lookup = server_block_lookup(world, dimension);
            let Some(b) = valkyria_world::block_shapes::selection_bounds_for_block(
                &lookup, pos.x, pos.y, pos.z, (block_id << 4) | meta,
            ) else { return false };
            ([b.min_x, y, b.min_z], [b.max_x, y + 1.5, b.max_z])
        }
        _ => match block_collision_box(block_id, meta, pos) {
            Some(bounds) => bounds,
            None => return false,
        },
    };
    let overlaps = |dim, x, y, z, width, height| {
        dim == dimension && body_overlaps(bounds, x, y, z, width, height)
    };
    // Only entities marked preventEntitySpawning participate. Dropped stacks,
    // experience orbs and flying projectiles may occupy the placed block.
    blocking_player(players, dimension, bounds)
        || world.mobs.iter().any(|mob| {
            if mob.dimension != dimension || mob.hp <= 0.0 { return false; }
            let (width, height) = mob_hitbox_size_for_mob(
                mob.mob_type, mob.is_baby, world.mob_extra.get(&mob.entity_id),
            );
            body_overlaps(bounds, mob.x, mob.y, mob.z, width as f32, height as f32)
        })
        || world.armor_stands.iter().any(|s| {
            !s.marker && overlaps(s.dimension, s.x, s.y, s.z, 0.5, 1.975)
        })
        || world.vehicles.iter().any(|v| {
            let (width, height) = match v.kind {
                VehicleKind::Boat => (1.5, 0.6),
                _ => (0.98, 0.7),
            };
            overlaps(v.dimension, v.x, v.y, v.z, width, height)
        })
        || world.primed_tnts.iter().any(|t| overlaps(t.dimension, t.x, t.y, t.z, 0.98, 0.98))
        || world.falling_blocks.iter().any(|v| overlaps(v.dimension, v.x, v.y, v.z, 0.98, 0.98))
        || world.ender_crystals.iter().any(|v| overlaps(v.dimension, v.x, v.y, v.z, 2., 2.))
}

pub(crate) fn resync_placement_reject(
    conn_id: u64,
    target: BlockPos,
    held_slot_idx: usize,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let dimension = players.get(&conn_id).map(|p| p.dimension).unwrap_or(0);
    let existing = world.get_block_in_dim(dimension, target);
    if let Some(p) = players.get(&conn_id) {
        p.send(pkt_block_change(target, existing));
        p.send(pkt_set_slot(
            0,
            held_slot_idx as i16,
            p.inventory[held_slot_idx].as_ref(),
        ));
    }
}

pub(crate) fn consume_held_item_in_survival(
    conn_id: u64,
    held_slot_idx: usize,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    if let Some(p) = players.get_mut(&conn_id)
        && p.gamemode != 1
        && p.gamemode != 3
        && let Some(stack) = p.inventory[held_slot_idx].as_mut()
    {
        if stack.count <= 1 {
            p.inventory[held_slot_idx] = None;
        } else {
            stack.count -= 1;
        }
        let updated = p.inventory[held_slot_idx].clone();
        p.send(pkt_set_slot(0, held_slot_idx as i16, updated.as_ref()));
    }
}

pub(crate) fn replace_held_item_in_survival(
    conn_id: u64,
    held_slot_idx: usize,
    new_item: ItemStack,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let mut overflow_to_drop: Option<ItemStack> = None;
    if let Some(p) = players.get_mut(&conn_id)
        && p.gamemode != 1
        && p.gamemode != 3
    {
        let current_count = p.inventory[held_slot_idx]
            .as_ref()
            .map(|s| s.count)
            .unwrap_or(0);
        if current_count > 1 {
            // Decrement stacked item (e.g., 16 Empty Buckets) by 1 and insert filled item into inventory (K-P0-13).
            if let Some(st) = p.inventory[held_slot_idx].as_mut() {
                st.count -= 1;
            }
            let updated_held = p.inventory[held_slot_idx].clone();
            p.send(pkt_set_slot(0, held_slot_idx as i16, updated_held.as_ref()));
            let mut to_give = new_item;
            let modified = try_insert_into_player_inventory(p, &mut to_give);
            for si in modified {
                let st = p.inventory[si].clone();
                p.send(pkt_set_slot(0, si as i16, st.as_ref()));
            }
            if to_give.count > 0 {
                overflow_to_drop = Some(to_give);
            }
        } else {
            p.inventory[held_slot_idx] = Some(new_item.clone());
            p.send(pkt_set_slot(0, held_slot_idx as i16, Some(&new_item)));
        }
    }
    if let Some(drop_stack) = overflow_to_drop {
        spawn_dropped_item_from_player(conn_id, drop_stack, world, players, next_entity_id);
    }
}

/// Attempt to activate an interactive or container block at `pos` (`ItemInWorldManager.java:286-291`).
/// Returns `true` if handled (so block placement must NOT proceed).
pub(crate) fn try_activate_block(
    conn_id: u64,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let dimension = players.get(&conn_id).map(|p| p.dimension).unwrap_or(0);
    let dim_i8 = dimension as i8;
    let key = (dim_i8, pos);
    let clicked_state = world.get_block_in_dim(dimension, pos);
    let clicked_id = clicked_state >> 4;
    let clicked_meta = clicked_state & 0x0F;

    match clicked_id {
        // Redstone Ore (`73` unlit & `74` lit): emit 6-face REDSTONE particles & light up on right-click
        // (`BlockRedstoneOre.onBlockActivated`, `BlockRedstoneOre.java:46-50`), returning `false` so block placement still proceeds!
        73 | 74 => {
            activate_redstone_ore_in_dim(dimension, pos, world, players);
            false
        }
        // Wooden Doors (64, 193..=197) — iron door (71) is NOT hand-openable
        64 | 193..=197 => {
            let lower_pos = if (clicked_meta & 8) != 0 {
                BlockPos::new(pos.x, pos.y - 1, pos.z)
            } else {
                pos
            };
            let lower_state = world.get_block_in_dim(dimension, lower_pos);
            if (lower_state >> 4) != clicked_id {
                return true;
            }
            let new_lower_meta = (lower_state & 0x0F) ^ 4;
            let new_lower_state = (clicked_id << 4) | new_lower_meta;
            world.set_block_in_dim(dimension, lower_pos, new_lower_state);
            broadcast_dim(players, dimension, &pkt_block_change(lower_pos, new_lower_state));
            let upper_pos = BlockPos::new(lower_pos.x, lower_pos.y + 1, lower_pos.z);
            let upper_state = world.get_block_in_dim(dimension, upper_pos);
            if (upper_state >> 4) == clicked_id {
                broadcast_dim(players, dimension, &pkt_block_change(upper_pos, upper_state));
            }
            let sfx = if (new_lower_meta & 4) != 0 { 1003 } else { 1006 };
            broadcast_effect_near_except(players, dimension, conn_id, sfx, pos, 0);
            true
        }
        // Iron Door (71) & Iron Trapdoor (167): NOT hand-openable, but consume right-click (`BlockDoor.java:120`, `BlockTrapDoor.java:132`)!
        71 | 167 => true,
        // Wooden Trapdoor (96) — iron trapdoor (167) is NOT hand-openable
        96 => {
            let new_meta = clicked_meta ^ 4;
            let new_state = (96 << 4) | new_meta;
            world.set_block_in_dim(dimension, pos, new_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
            let sfx = if (new_meta & 4) != 0 { 1003 } else { 1006 };
            broadcast_effect_near_except(players, dimension, conn_id, sfx, pos, 0);
            true
        }
        // Fence Gates (107, 183..=187)
        107 | 183..=187 => {
            let is_open = (clicked_meta & 4) != 0;
            let new_meta = if is_open {
                clicked_meta & !4
            } else {
                let yaw = players.get(&conn_id).map(|p| p.yaw).unwrap_or(0.0);
                let player_h = u16::from(player_horizontal_facing(yaw));
                let cur_h = clicked_meta & 3;
                let final_h = if cur_h == ((player_h + 2) & 3) {
                    player_h
                } else {
                    cur_h
                };
                (clicked_meta & 8) | 4 | final_h
            };
            let new_state = (clicked_id << 4) | new_meta;
            world.set_block_in_dim(dimension, pos, new_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
            let sfx = if (new_meta & 4) != 0 { 1003 } else { 1006 };
            broadcast_effect_near_except(players, dimension, conn_id, sfx, pos, 0);
            true
        }
        // Lever (69)
        69 => {
            let new_meta = clicked_meta ^ 8;
            let new_state = (69 << 4) | new_meta;
            world.set_block_in_dim(dimension, pos, new_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
            let pitch = if (new_meta & 8) != 0 { 0.6 } else { 0.5 };
            broadcast_sound_near(
                players,
                dimension,
                "random.click",
                f64::from(pos.x) + 0.5,
                f64::from(pos.y) + 0.5,
                f64::from(pos.z) + 0.5,
                0.3,
                pitch,
            );
            propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
            true
        }
        // Buttons (77=stone 20 ticks, 143=wood 30 ticks)
        77 | 143 => {
            if (clicked_meta & 8) == 0 {
                let pressed_state = (clicked_id << 4) | (clicked_meta | 8);
                let unpressed_state = (clicked_id << 4) | (clicked_meta & 7);
                world.set_block_in_dim(dimension, pos, pressed_state);
                broadcast_dim(players, dimension, &pkt_block_change(pos, pressed_state));
                broadcast_sound_near(
                    players,
                    dimension,
                    "random.click",
                    f64::from(pos.x) + 0.5,
                    f64::from(pos.y) + 0.5,
                    f64::from(pos.z) + 0.5,
                    0.3,
                    0.6,
                );
                let delay = if clicked_id == 143 { 30 } else { 20 };
                world.scheduled_updates.push(ScheduledBlockUpdate {
                    due_tick: world.world_age + delay,
                    priority: 0,
                    dimension: dimension,
                    pos,
                    expected_block_id: clicked_id,
                    new_state: unpressed_state,
                    click_sound: true,
                });
                propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
            }
            true
        }
        // Repeaters (93, 94)
        93 | 94 => {
            let next_delay = ((clicked_meta >> 2) + 1) & 3;
            let new_meta = (clicked_meta & 3) | (next_delay << 2);
            let new_state = (clicked_id << 4) | new_meta;
            world.set_block_in_dim(dimension, pos, new_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
            true
        }
        // Comparators (149, 150) — toggle Compare <-> Subtract mode (`meta ^ 4`) & immediate `onStateChange`!
        149 | 150 => {
            let new_meta = clicked_meta ^ 4;
            let new_state = (clicked_id << 4) | new_meta;
            world.set_block_in_dim(dimension, pos, new_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
            let pitch = if (new_meta & 4) != 0 { 0.55 } else { 0.5 };
            broadcast_sound_near(
                players,
                dimension,
                "random.click",
                f64::from(pos.x) + 0.5,
                f64::from(pos.y) + 0.5,
                f64::from(pos.z) + 0.5,
                0.3,
                pitch,
            );
            // Exact vanilla `BlockRedstoneComparator.java:156-158`: immediate `onStateChange` (no 2-tick delay)!
            let _ = evaluate_comparator_in_dim(dimension, pos, world, players);
            propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
            true
        }
        // Daylight Detectors (151 <-> 178) — toggle normal <-> inverted & recompute celestial power!
        // Vanilla `BlockDaylightDetector.java:67`: requires `playerIn.isAllowEdit()` (blocked in Adventure mode `2`)!
        151 | 178 => {
            if players.get(&conn_id).is_some_and(|p| p.gamemode == 2) {
                return false;
            }
            let other_id = if clicked_id == 151 { 178 } else { 151 };
            let pwr = compute_daylight_power_at_in_dim(dimension, pos, other_id == 178, world);
            let new_state = (other_id << 4) | u16::from(pwr & 0x0F);
            world.set_block_in_dim(dimension, pos, new_state);
            world.daylight_detectors.insert(key);
            broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
            propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
            true
        }
        // Note Block (25) — increment pitch `0..=24` & play instrument sound + note particle!
        25 => {
            world
                .note_pitches
                .entry(key)
                .and_modify(|n| *n = (*n + 1) % 25)
                .or_insert(1);
            world.mark_chunk_dirty_at(dimension as i8, pos);
            play_note_block(dimension, pos, world, players);
            if let Some(p) = players.get_mut(&conn_id) {
                p.add_stat("stat.noteblockTuned", 1);
            }
            true
        }
        // Fences (85, 113, 188..=192): tie player's leashed mobs within ±7.0 blocks (`ItemLead.java:37-44`)
        // to fence (`S1B leash=1` + LeashKnot `S0E type=77`) or untie (no Lead drop in Creative)!
        85 | 113 | 188..=192 => {
            let kx = f64::from(pos.x) + 0.5;
            let ky = f64::from(pos.y) + 0.5;
            let kz = f64::from(pos.z) + 0.5;
            let leashed_indices: Vec<usize> = world
                .mobs
                .iter()
                .enumerate()
                .filter_map(|(i, m)| {
                    (m.dimension == dimension
                        && m.leashed_to_player == Some(conn_id)
                        && (m.x - kx).abs() <= 7.0
                        && (m.y - ky).abs() <= 7.0
                        && (m.z - kz).abs() <= 7.0)
                        .then_some(i)
                })
                .collect();
            if !leashed_indices.is_empty() {
                let knot_eid = if let Some(&existing) = world.leash_knots.get(&key) {
                    existing
                } else {
                    let keid = *next_entity_id;
                    *next_entity_id += 1;
                    world.leash_knots.insert(key, keid);
                    broadcast_dim(
                        players,
                        dimension,
                        &pkt_spawn_object(
                            keid,
                            77, // LeashKnot
                            kx,
                            ky,
                            kz,
                            0.0,
                            0.0,
                            0,
                            0.0,
                            0.0,
                            0.0,
                        ),
                    );
                    keid
                };
                for idx in leashed_indices {
                    let meid = world.mobs[idx].entity_id;
                    world.mobs[idx].leashed_to_player = None;
                    world.mobs[idx].leashed_to_fence = Some((pos, knot_eid));
                    broadcast_dim(players, dimension, &pkt_entity_attach(meid, knot_eid, true));
                }
                return true;
            }
            if let Some(knot_eid) = world.leash_knots.remove(&key) {
                let is_creative = players.get(&conn_id).is_some_and(|p| p.gamemode == 1);
                let mut untied = 0usize;
                for m in &mut world.mobs {
                    if m.dimension == dimension && m.leashed_to_fence == Some((pos, knot_eid)) {
                        m.leashed_to_fence = None;
                        broadcast_dim(players, dimension, &pkt_entity_attach(m.entity_id, -1, true));
                        untied += 1;
                    }
                }
                broadcast_dim(players, dimension, &pkt_destroy_entities(&[knot_eid]));
                if !is_creative {
                    for _ in 0..untied {
                        spawn_dropped_item_at_in_dim(
                            dimension,
                            kx,
                            ky,
                            kz,
                            ItemStack::new(420, 1, 0),
                            10,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                }
                return true;
            }
            false
        }
        // Cake (92) — vanilla `BlockCake.eatCake` calls `player.canEat(false)` (`!disableDamage && needFood()`).
        // Creative (`1`) & Spectator (`3`) have `disableDamage == true` and CANNOT eat Cake!
        92 => {
            eat_cake_slice_in_dim(
                conn_id,
                dimension,
                pos,
                clicked_meta as u8,
                world,
                players,
                next_entity_id,
            );
            true
        }
        // Dragon Egg (122) right-click — teleports to `compute_dragon_egg_teleport` + portal particles (`S2A id=24`)
        122 => {
            try_teleport_dragon_egg(dimension, pos, world, players, next_entity_id);
            true
        }
        // Flower Pot (140) right-click — `flower_pot_meta_for_item` plants item or empty hand pops plant back out!
        140 => {
            let (held_slot_idx, held_item) = match players.get(&conn_id) {
                Some(p) => (36 + (p.held_slot as usize).min(8), p.held_item().cloned()),
                None => return false,
            };
            let is_occupied = clicked_meta > 0 || world.flower_pots.contains_key(&key);
            if !is_occupied {
                if let Some(ref st) = held_item
                    && let Some(pot_meta) = flower_pot_meta_for_item(st.item_id, st.damage)
                {
                    let block_meta = if pot_meta <= 15 {
                        u16::from(pot_meta)
                    } else {
                        1u16
                    };
                    let ns = (140 << 4) | block_meta;
                    world.flower_pots.insert(key, (st.item_id, st.damage));
                    world.mark_chunk_dirty_at(dimension as i8, pos);
                    world.set_block_in_dim(dimension, pos, ns);
                    broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                    let mut nbt = NbtCompound::new();
                    nbt.set_string("id", "FlowerPot");
                    nbt.set_int("x", pos.x);
                    nbt.set_int("y", pos.y);
                    nbt.set_int("z", pos.z);
                    nbt.set_int("Item", i32::from(st.item_id));
                    nbt.set_int("Data", i32::from(st.damage));
                    broadcast_dim(players, dimension, &pkt_update_tile_entity(pos, 5, Some(&nbt)));
                    consume_held_item_in_survival(conn_id, held_slot_idx, players);
                    if let Some(p) = players.get_mut(&conn_id) {
                        p.add_stat("stat.flowerPotted", 1);
                    }
                    return true;
                }
                false
            } else if held_item.is_none() {
                let popped = world
                    .flower_pots
                    .remove(&key)
                    .or_else(|| flower_pot_item_for_meta(clicked_meta));
                let empty_state = 140 << 4;
                world.set_block_in_dim(dimension, pos, empty_state);
                broadcast_dim(players, dimension, &pkt_block_change(pos, empty_state));
                if let Some((pop_id, pop_dmg)) = popped {
                    let mut stack = ItemStack::new(pop_id, 1, pop_dmg);
                    if let Some(p) = players.get_mut(&conn_id) {
                        let changed = try_insert_into_player_inventory(p, &mut stack);
                        for si in changed {
                            let cur = p.inventory[si].clone();
                            p.send(pkt_set_slot(0, si as i16, cur.as_ref()));
                        }
                    }
                    if stack.count > 0 {
                        spawn_dropped_item_at_in_dim(
                            dimension,
                            f64::from(pos.x) + 0.5,
                            f64::from(pos.y) + 0.5,
                            f64::from(pos.z) + 0.5,
                            stack,
                            10,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                }
                true
            } else {
                true
            }
        }
        // Bed (26): set spawn point, enter 100-tick vanilla sleep (`S0A UseBed`),
        // or explode (`power = 5.0`) in Nether (-1) / End (1)!
        26 => {
            let head_pos = if (clicked_meta & 8) != 0 {
                pos
            } else {
                let (hx, hz) = horiz_offset((clicked_meta & 3) as u8);
                BlockPos::new(pos.x + hx, pos.y, pos.z + hz)
            };
            let foot_pos = if (clicked_meta & 8) != 0 {
                let (hx, hz) = horiz_offset((clicked_meta & 3) as u8);
                BlockPos::new(pos.x - hx, pos.y, pos.z - hz)
            } else {
                pos
            };
            let mut head_state = world.get_block_in_dim(dimension, head_pos);
            if (head_state >> 4) != 26 {
                return true;
            }
            // Vanilla `BlockBed.onBlockActivated` (`BlockBed.java:43-65`):
            // explode if `!worldProvider.canRespawnHere()` (Nether/End) OR biome == Hell (`8`) even in Overworld!
            let head_biome_id = biome_info_at_in_dim(dimension, head_pos, world).id;
            if dimension != 0 || head_biome_id == 8 {
                world.set_block_in_dim(dimension, head_pos, block_states::AIR);
                world.set_block_in_dim(dimension, foot_pos, block_states::AIR);
                broadcast_dim(players, dimension, &pkt_block_change(head_pos, block_states::AIR));
                broadcast_dim(players, dimension, &pkt_block_change(foot_pos, block_states::AIR));
                trigger_explosion_ex_in_dim(
                    dimension,
                    f64::from(head_pos.x) + 0.5,
                    f64::from(head_pos.y) + 0.5,
                    f64::from(head_pos.z) + 0.5,
                    5.0,
                    true,
                    true, // Nether/End/Hell-biome Bed explosion is flaming (`BlockBed.java:65`)!
                    world,
                    players,
                    next_entity_id,
                );
                return true;
            }
            // Vanilla `BlockBed.onBlockActivated` (`BlockBed.java:46-55`): if OCCUPIED bit (`meta & 4`) is set,
            // verify an online player is actually sleeping at `head_pos`; if stale, clear bit & proceed!
            if (head_state & 4) != 0 {
                let actually_occupied = players.values().any(|op| {
                    op.dimension == dimension && op.sleeping && op.sleep_bed_pos == Some(head_pos)
                });
                if actually_occupied {
                    if let Some(p) = players.get(&conn_id) {
                        p.send(pkt_chat_text("This bed is occupied", None, 0));
                    }
                    return true;
                }
                head_state &= !4;
                world.set_block_in_dim(dimension, head_pos, head_state);
                broadcast_dim(players, dimension, &pkt_block_change(head_pos, head_state));
            }
            // Vanilla `EntityPlayer.trySleep`: night (`12541..=23458`) OR thunderstorm!
            let daytime = world.time_of_day.rem_euclid(24_000);
            if !(12_541..=23_458).contains(&daytime) && world.weather != WeatherKind::Thunder {
                if let Some(p) = players.get(&conn_id) {
                    p.send(pkt_chat_text("You can only sleep at night", None, 0));
                }
                return true;
            }
            // Vanilla `EntityPlayer.trySleep` (`EntityPlayer.java:1054`): reach `|dx| <= 3, |dy| <= 2, |dz| <= 3`!
            if let Some(p) = players.get(&conn_id) {
                if p.sleeping || p.is_dead {
                    return true;
                }
                if (p.x - f64::from(head_pos.x)).abs() > 3.0
                    || (p.y - f64::from(head_pos.y)).abs() > 2.0
                    || (p.z - f64::from(head_pos.z)).abs() > 3.0
                {
                    return true;
                }
            } else {
                return true;
            }
            // Vanilla 1.8.9 `EntityPlayer.trySleep`: exact `EntityMob` subclasses within ±8 horizontal / ±5 vertical
            // (includes PigZombie `57`, Giant `53`, Wither `64`; excludes Slime `55`, Ghast `56`, MagmaCube `62`)!
            let monsters_nearby = world.mobs.iter().any(|m| {
                m.dimension == dimension
                    && matches!(
                        m.mob_type,
                        50 | 51 | 52 | 53 | 54 | 57 | 58 | 59 | 60 | 61 | 64 | 66 | 67 | 68
                    )
                    && (m.x - (f64::from(head_pos.x) + 0.5)).abs() <= 8.0
                    && (m.z - (f64::from(head_pos.z) + 0.5)).abs() <= 8.0
                    && (m.y - f64::from(head_pos.y)).abs() <= 5.0
            });
            if monsters_nearby {
                if let Some(p) = players.get(&conn_id) {
                    p.send(pkt_chat_text(
                        "You may not rest now, there are monsters nearby",
                        None,
                        0,
                    ));
                }
                return true;
            }
            // Exact vanilla `EntityPlayer.trySleep` (`EntityPlayer.java:1111-1143`):
            // dismount any mount first, mark bed head occupied (`meta | 4`), and position player at bed head!
            if let Some(vid) = players.get(&conn_id).and_then(|p| p.riding_entity_id) {
                dismount_player_from_entity(conn_id, vid, world, players);
            }
            world.set_block_in_dim(dimension, head_pos, head_state | 4);
            let (bed_ox, bed_oz) = match head_state & 3 {
                0 => (0.5, 0.9), // SOUTH (+Z)
                1 => (0.1, 0.5), // WEST (-X)
                2 => (0.5, 0.1), // NORTH (-Z)
                3 => (0.9, 0.5), // EAST (+X)
                _ => (0.5, 0.5),
            };
            let peid = if let Some(p) = players.get_mut(&conn_id) {
                p.sleeping = true;
                p.sleep_timer = 0;
                p.sleep_bed_pos = Some(head_pos);
                p.spawn_point = Some(head_pos);
                p.spawn_forced = false;
                p.x = f64::from(head_pos.x) + bed_ox;
                p.y = f64::from(head_pos.y) + 0.6875;
                p.z = f64::from(head_pos.z) + bed_oz;
                p.send(pkt_player_pos_look(p.x, p.y, p.z, p.yaw, p.pitch, 0));
                Some(p.entity_id)
            } else {
                None
            };
            if let Some(eid) = peid {
                broadcast_dim(players, dimension, &pkt_use_bed(eid, head_pos));
            }
            true
        }
        // Jukebox (84): insert/eject music disc (`2256..=2267`) with `S28(1005)`
        84 => {
            if let Some(disc_id) = world.jukeboxes.remove(&key) {
                let rec_stack = world
                    .jukebox_record_items
                    .remove(&key)
                    .unwrap_or_else(|| ItemStack::new(disc_id, 1, 0));
                let ns = 84 << 4;
                world.set_block_in_dim(dimension, pos, ns);
                world.mark_chunk_dirty_at(dimension as i8, pos);
                broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                broadcast_effect_near(players, dimension, 1005, pos, 0);
                spawn_dropped_item_at_in_dim(
                    dimension,
                    f64::from(pos.x) + 0.5,
                    f64::from(pos.y) + 1.0,
                    f64::from(pos.z) + 0.5,
                    rec_stack,
                    10,
                    world,
                    players,
                    next_entity_id,
                );
                propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
                return true;
            }
            let held_disc = players.get(&conn_id).and_then(|p| {
                let slot_idx = 36 + (p.held_slot as usize).min(8);
                p.held_item()
                    .filter(|s| (2256..=2267).contains(&s.item_id))
                    .map(|s| {
                        let mut one = s.clone();
                        one.count = 1;
                        (slot_idx, one)
                    })
            });
            if let Some((slot_idx, rec_stack)) = held_disc {
                let disc_id = rec_stack.item_id;
                world.jukeboxes.insert(key, disc_id);
                world.jukebox_record_items.insert(key, rec_stack);
                let ns = (84 << 4) | 1;
                world.set_block_in_dim(dimension, pos, ns);
                world.mark_chunk_dirty_at(dimension as i8, pos);
                broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                broadcast_effect_near(players, dimension, 1005, pos, i32::from(disc_id));
                if let Some(p) = players.get_mut(&conn_id) {
                    p.add_stat("stat.recordPlayed", 1);
                }
                consume_held_item_in_survival(conn_id, slot_idx, players);
                propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
                return true;
            }
            false
        }
        // Cauldron (118): exact vanilla 1.8.9 `BlockCauldron.onBlockActivated` (`BlockCauldron.java:77-160`):
        // - Water Bucket (326): fills to level 3 & always returns `true` (never spills water on full cauldron)
        // - Glass Bottle (374): fills Water Bottle (373:0) in Survival/Adventure (dropping overflow at pos+0.5,1.5,0.5)
        //   and lowers level by 1 even in Creative; always returns `true`
        // - Dyed Leather Armor (298..=301): removes `display.color` NBT & lowers level by 1
        // - Patterned Banner (425): pops last `BlockEntityTag.Patterns` layer (lowers level only in Survival/Adventure)
        // (Empty-bucket scoop out of Cauldron was added in 1.9+, NOT 1.8.9 `BlockCauldron.java`!)
        118 => {
            let (is_creative, slot_idx, held_opt) = match players.get(&conn_id) {
                Some(p) => (
                    p.gamemode == 1,
                    36 + (p.held_slot as usize).min(8),
                    p.held_item().cloned(),
                ),
                None => return false,
            };
            let Some(held) = held_opt else {
                return true;
            };
            match held.item_id {
                326 => {
                    if clicked_meta < 3 {
                        let ns = (118 << 4) | 3;
                        world.set_block_in_dim(dimension, pos, ns);
                        broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                        replace_held_item_in_survival(
                            conn_id,
                            slot_idx,
                            ItemStack::new(325, 1, 0),
                            world,
                            players,
                            next_entity_id,
                        );
                        update_comparators_around_in_dim(dimension, pos, world, players);
                        propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
                        if let Some(p) = players.get_mut(&conn_id) {
                            p.add_stat("stat.cauldronFilled", 1);
                        }
                    }
                    true
                }
                374 => {
                    if clicked_meta > 0 {
                        if !is_creative {
                            let mut bottle = ItemStack::new(373, 1, 0);
                            if let Some(p) = players.get_mut(&conn_id) {
                                let changed = try_insert_into_player_inventory(p, &mut bottle);
                                for si in changed {
                                    let st = p.inventory[si].clone();
                                    p.send(pkt_set_slot(0, si as i16, st.as_ref()));
                                }
                            }
                            if bottle.count > 0 {
                                spawn_dropped_item_at_in_dim(
                                    dimension,
                                    f64::from(pos.x) + 0.5,
                                    f64::from(pos.y) + 1.5,
                                    f64::from(pos.z) + 0.5,
                                    bottle,
                                    10,
                                    world,
                                    players,
                                    next_entity_id,
                                );
                            }
                            consume_held_item_in_survival(conn_id, slot_idx, players);
                        }
                        if let Some(p) = players.get_mut(&conn_id) {
                            p.add_stat("stat.cauldronUsed", 1);
                        }
                        let ns = (118 << 4) | (clicked_meta - 1);
                        world.set_block_in_dim(dimension, pos, ns);
                        broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                        update_comparators_around_in_dim(dimension, pos, world, players);
                        propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
                    }
                    true
                }
                298..=301 if clicked_meta > 0 => {
                    let has_color = held
                        .nbt
                        .as_ref()
                        .and_then(|n| n.get_compound("display"))
                        .and_then(|d| d.get_int("color"))
                        .is_some();
                    if has_color {
                        if let Some(p) = players.get_mut(&conn_id) {
                            if let Some(ref mut stack) = p.inventory[slot_idx] {
                                if let Some(ref mut root) = stack.nbt
                                    && let Some(valkyria_nbt::NbtTag::Compound(disp)) =
                                        root.get_mut("display")
                                {
                                    disp.remove("color");
                                }
                                let synced = stack.clone();
                                p.send(pkt_set_slot(0, slot_idx as i16, Some(&synced)));
                            }
                            p.add_stat("stat.armorCleaned", 1);
                        }
                        let ns = (118 << 4) | (clicked_meta - 1);
                        world.set_block_in_dim(dimension, pos, ns);
                        broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                        update_comparators_around_in_dim(dimension, pos, world, players);
                        propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
                        true
                    } else {
                        false
                    }
                }
                425 if clicked_meta > 0 => {
                    let has_patterns = held
                        .nbt
                        .as_ref()
                        .and_then(|n| n.get_compound("BlockEntityTag"))
                        .and_then(|be| be.get_list("Patterns"))
                        .is_some_and(|pats| !pats.is_empty());
                    if has_patterns {
                        let mut washed = held.clone();
                        washed.count = 1;
                        if let Some(ref mut root) = washed.nbt {
                            // Exact vanilla `TileEntityBanner.removeBannerData` (`TileEntityBanner.java:94-108`):
                            // pop the last pattern; when `Patterns` becomes empty, unconditionally remove the
                            // entire `BlockEntityTag` compound (even if `Base` is present), and nullify the root
                            // NBT tag if it becomes empty so washed banners stack with plain banners!
                            let mut remove_be = false;
                            if let Some(valkyria_nbt::NbtTag::Compound(be)) =
                                root.get_mut("BlockEntityTag")
                                && let Some(valkyria_nbt::NbtTag::List(pats)) =
                                    be.get_mut("Patterns")
                            {
                                pats.pop();
                                remove_be = pats.is_empty();
                            }
                            if remove_be {
                                root.remove("BlockEntityTag");
                            }
                            if root.is_empty() {
                                washed.nbt = None;
                            }
                        }
                        if held.count <= 1 && !is_creative {
                            if let Some(p) = players.get_mut(&conn_id) {
                                p.inventory[slot_idx] = Some(washed.clone());
                                p.send(pkt_set_slot(0, slot_idx as i16, Some(&washed)));
                            }
                        } else {
                            let mut to_give = washed;
                            if let Some(p) = players.get_mut(&conn_id) {
                                let changed = try_insert_into_player_inventory(p, &mut to_give);
                                for si in changed {
                                    let st = p.inventory[si].clone();
                                    p.send(pkt_set_slot(0, si as i16, st.as_ref()));
                                }
                            }
                            if to_give.count > 0 {
                                spawn_dropped_item_at_in_dim(
                                    dimension,
                                    f64::from(pos.x) + 0.5,
                                    f64::from(pos.y) + 1.5,
                                    f64::from(pos.z) + 0.5,
                                    to_give,
                                    10,
                                    world,
                                    players,
                                    next_entity_id,
                                );
                            }
                            if !is_creative {
                                consume_held_item_in_survival(conn_id, slot_idx, players);
                            }
                        }
                        if let Some(p) = players.get_mut(&conn_id) {
                            p.add_stat("stat.bannerCleaned", 1);
                        }
                        if !is_creative {
                            let ns = (118 << 4) | (clicked_meta - 1);
                            world.set_block_in_dim(dimension, pos, ns);
                            broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                            update_comparators_around_in_dim(dimension, pos, world, players);
                            propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
                        }
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            }
        }
        // Standing Sign (63) & Wall Sign (68) — exact vanilla `BlockSign.onBlockActivated` -> `TileEntitySign.executeCommand`
        // (`BlockSign.java:72-79`, `TileEntitySign.java:147-210`): execute any `clickEvent` with `"action":"run_command"`.
        63 | 68 => {
            if let Some(lines) = world.sign_lines.get(&key).cloned() {
                let mut found_cmd = false;
                for line in &lines {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(line)
                        && let Some(ce) = val.get("clickEvent")
                        && ce.get("action").and_then(|a| a.as_str()) == Some("run_command")
                        && let Some(cmd) = ce.get("value").and_then(|v| v.as_str())
                        && !cmd.trim().is_empty()
                    {
                        world.pending_sign_commands.push_back((
                            conn_id,
                            dim_i8,
                            pos,
                            cmd.to_string(),
                        ));
                        found_cmd = true;
                    }
                }
                if found_cmd {
                    return true;
                }
            }
            false
        }
        // Container blocks -> allocate window_id + send S2D OpenWindow + S30 WindowItems
        58 | 54 | 146 | 130 | 61 | 62 | 116 | 145 | 117 | 23 | 158 | 154 | 138 => {
            open_container_for_player_with_eid(
                conn_id,
                pos,
                clicked_id,
                world,
                players,
                Some(next_entity_id),
            );
            true
        }
        _ => false,
    }
}

/// Shared vanilla 1.8.9 `BlockCake.eatCake` (`BlockCake.java:66-92`), invoked by both right-click
/// (`onBlockActivated`) and Survival/Adventure left-click (`onBlockClicked`).
fn eat_cake_slice_in_dim(
    conn_id: u64,
    dimension: i32,
    pos: BlockPos,
    current_meta: u8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let can_eat = players
        .get(&conn_id)
        .is_some_and(|p| p.gamemode != 1 && p.gamemode != 3 && p.food < 20);
    if can_eat {
        if let Some(p) = players.get_mut(&conn_id) {
            p.food = (p.food + 2).min(20);
            p.saturation = (p.saturation + 0.4).min(p.food as f32);
            p.add_stat("stat.cakeSlicesEaten", 1);
            p.send(pkt_update_health(p.health, p.food, p.saturation));
        }
        let new_state = match cake_eat_next_meta(current_meta) {
            Some(next_meta) => (92 << 4) | u16::from(next_meta),
            None => block_states::AIR,
        };
        world.set_block_in_dim(dimension, pos, new_state);
        broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
        update_comparators_around_in_dim(dimension, pos, world, players);
        propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
    }
}
