use super::*;

/// A completed cure queues replacement and ends this mob's tick.
pub(super) fn tick_zombie_cure(world: &mut ServerWorld, mob: &mut ServerMob, pending: &mut Pending) -> bool {
    // Tick Zombie Villager Golden Apple curing (`EntityZombie.java:516-543`)!
    if mob.mob_type == MOB_ID_ZOMBIE {
        let conv_rem = world
            .mob_extra
            .get(&mob.entity_id)
            .map(|e| e.conversion_ticks)
            .unwrap_or(0);
        if conv_rem > 0 {
            // Boost chance: 1% per tick, +1 step per nearby Iron Bars (101) or Bed (26) up to 14!
            let mut boost = 1i32;
            if world.rng.next_float() < 0.01 {
                let mut special = 0u8;
                let mx_i = mob.x.floor() as i32;
                let my_i = mob.y.floor() as i32;
                let mz_i = mob.z.floor() as i32;
                'scan: for bx in (mx_i - 4)..(mx_i + 4) {
                    for by in (my_i - 4)..(my_i + 4) {
                        if !(0..256).contains(&by) {
                            return true;
                        }
                        for bz in (mz_i - 4)..(mz_i + 4) {
                            let block_id = world.get_block_in_dim(mob.dimension, BlockPos::new(bx, by, bz)) >> 4;
                            if block_id == 101 || block_id == 26 {
                                if world.rng.next_float() < 0.3 {
                                    boost += 1;
                                }
                                special += 1;
                                if special >= 14 {
                                    break 'scan;
                                }
                            }
                        }
                    }
                }
            }
            let next_conv = (conv_rem - boost).max(0);
            world.mob_extra.entry(mob.entity_id).or_default().conversion_ticks = next_conv;
            if next_conv == 0 {
                pending.villager_cures.push((
                    mob.entity_id,
                    mob.dimension,
                    mob.x,
                    mob.y,
                    mob.z,
                    mob.is_baby,
                    mob.custom_name.clone(),
                    mob.custom_name_visible,
                ));
                return true;
            }
        }
    }
    false
}

pub(super) fn tick_villager_restock(world: &mut ServerWorld, players: &mut Players, mob: &mut ServerMob) {
    // Tick Villager 40-tick post-close trade restock & career tier unlock (`EntityVillager.java:150-258`)!
    if mob.mob_type == MOB_ID_VILLAGER {
        let any_trading = players.values().any(|p| {
            matches!(
                p.open_window.as_ref().map(|w| &w.kind),
                Some(OpenContainerKind::Villager { entity_id, .. }) if *entity_id == mob.entity_id
            )
        });
        if !any_trading {
            let reset_due = {
                let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                if mob_extra.villager_time_until_reset > 0 {
                    mob_extra.villager_time_until_reset -= 1;
                    mob_extra.villager_time_until_reset == 0
                } else {
                    false
                }
            };
            if reset_due {
                let prof = villager_profession(world, mob.entity_id);
                let (did_init, last_buyer) = {
                    let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                    let needs_init = mob_extra.villager_needs_init;
                    if needs_init {
                        // Exact vanilla `EntityVillager.updateAITasks` (`EntityVillager.java:336-352`):
                        // unlock disabled trades, unlock next career tier, and award +1 village reputation!
                        for tr in &mut mob_extra.villager_offers {
                            if tr.uses >= tr.max_uses {
                                let add = (world.rng.next_int(6) + world.rng.next_int(6) + 2) as i32;
                                tr.max_uses = tr.max_uses.saturating_add(add);
                            }
                        }
                        mob_extra.villager_needs_init = false;
                        mob_extra.villager_career_level = mob_extra.villager_career_level.saturating_add(1);
                        let new_trades = villager_trades_for_career(
                            prof,
                            mob_extra.villager_career_id,
                            mob_extra.villager_career_level,
                            &mut world.rng,
                        );
                        mob_extra.villager_offers.extend(new_trades);
                    }
                    // Regeneration I (200t) runs whenever `timeUntilReset` finishes (`EntityVillager.java:353`)!
                    combine_potion_effect(&mut mob_extra.effects, 10, 0, 200);
                    (needs_init, mob_extra.villager_last_buyer.clone())
                };
                if did_init {
                    broadcast_dim(players, mob.dimension, &pkt_entity_status(mob.entity_id, 14));
                    if let Some(buyer) = last_buyer {
                        let vbp = BlockPos::new(mob.x.floor() as i32, mob.y.floor() as i32, mob.z.floor() as i32);
                        world
                            .village_collection
                            .modify_player_reputation(mob.dimension, vbp, &buyer, 1);
                    }
                }
                broadcast_dim(
                    players,
                    mob.dimension,
                    &pkt_entity_effect(mob.entity_id, 10, 0, 200, false),
                );
            }
        }
    }
}

pub(super) fn villager_pickup_food(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    mob_griefing: bool,
) {
    // Vanilla `EntityVillager.updateEquipmentIfNeeded` (`EntityVillager.java:748-763, 797-799`):
    // Villagers pick up Bread (297), Carrots (391), Potatoes (392), Wheat (296), and Wheat Seeds (295)!
    if mob_griefing && mob.mob_type == MOB_ID_VILLAGER && !world.dropped_items.is_empty() {
        let food_idx = world.dropped_items.iter().position(|item| {
            item.dimension == mob.dimension
                && item.pickup_delay == 0
                && item.stack.count > 0
                && matches!(item.stack.item_id, 295 | 296 | 297 | 391 | 392)
                && (item.x - mob.x).abs() <= 1.0
                && (item.z - mob.z).abs() <= 1.0
                && (item.y - mob.y).abs() <= 1.0
        });
        if let Some(idx) = food_idx {
            let di = world.dropped_items.remove(idx);
            let picked_food = matches!(di.stack.item_id, 296 | 297 | 391 | 392);
            broadcast_dim(players, mob.dimension, &pkt_collect_item(di.entity_id, mob.entity_id));
            broadcast_dim(players, mob.dimension, &pkt_destroy_entities(&[di.entity_id]));
            if picked_food {
                let became_willing = {
                    let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                    let was = mob_extra.villager_willing_to_mate;
                    mob_extra.villager_willing_to_mate = true;
                    !was
                };
                if became_willing {
                    broadcast_dim(players, mob.dimension, &pkt_entity_status(mob.entity_id, 18));
                }
            }
        }
    }
}
