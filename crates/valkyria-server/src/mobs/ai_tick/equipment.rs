use super::*;

pub(super) fn pick_up_equipment(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    pending: &mut Pending,
    mob_griefing: bool,
    mut has_helmet: bool,
) -> bool {
    // Vanilla `EntityLiving.onLivingUpdate` / `updateEquipmentIfNeeded` (`EntityLiving.java:318-386`):
    // Mobs with `can_pick_up_loot == true` pick up better armor/weapons OR any non-gear item into empty slot 0,
    // equip them (S04), set `drop_chances[slot] = 2.0`, and become persistent!
    let mob_can_pick_up_loot = world.mob_extra.get(&mob.entity_id).is_some_and(|e| e.can_pick_up_loot);
    if mob_griefing
        && mob_can_pick_up_loot
        && matches!(mob.mob_type, MOB_ID_SKELETON | MOB_ID_ZOMBIE | 57)
        && mob.age_ticks.is_multiple_of(4)
        && !world.dropped_items.is_empty()
    {
        let cur_equip = world
            .mob_extra
            .get(&mob.entity_id)
            .map(|e| e.equipment.clone())
            .unwrap_or_default();
        let mut picked_idx: Option<(usize, usize)> = None;
        for (idx, item) in world.dropped_items.iter().enumerate() {
            if item.dimension != mob.dimension
                || item.pickup_delay > 0
                || item.stack.count == 0
                || (item.x - mob.x).abs() > 1.0
                || (item.z - mob.z).abs() > 1.0
                || (item.y - mob.y).abs() > 1.0
            {
                continue;
            }
            let id = item.stack.item_id;
            // Exact vanilla `EntityZombie.updateEquipmentIfNeeded` (`EntityZombie.java:393`):
            // baby zombie riding a chicken never picks up dropped eggs (`344`)!
            if mob.mob_type == MOB_ID_ZOMBIE
                && mob.is_baby
                && id == 344
                && world
                    .mob_extra
                    .get(&mob.entity_id)
                    .and_then(|e| e.riding_mob_id)
                    .is_some()
            {
                continue;
            }
            // Exact `EntityLiving.getArmorPosition` (`EntityLiving.java:613-632`):
            // Pumpkin (`86`) and Skull (`397`) map to helmet slot `4` alongside armor helmets.
            let slot: usize = if is_helmet(id) || id == 86 || id == 397 {
                4
            } else if is_chestplate(id) {
                3
            } else if is_leggings(id) {
                2
            } else if is_boots(id) {
                1
            } else {
                0
            };
            // Exact `EntityLiving.updateEquipmentIfNeeded` (`EntityLiving.java:342-374`).
            let should_equip = match &cur_equip[slot] {
                None => true,
                Some(cur) if slot >= 1 => {
                    let new_is_armor = is_helmet(id) || is_chestplate(id) || is_leggings(id) || is_boots(id);
                    let cur_is_armor = is_helmet(cur.item_id)
                        || is_chestplate(cur.item_id)
                        || is_leggings(cur.item_id)
                        || is_boots(cur.item_id);
                    if new_is_armor && !cur_is_armor {
                        true
                    } else if new_is_armor && cur_is_armor {
                        let new_ap = armor_points(id);
                        let cur_ap = armor_points(cur.item_id);
                        if new_ap != cur_ap {
                            new_ap > cur_ap
                        } else {
                            item.stack.damage > cur.damage || (item.stack.nbt.is_some() && cur.nbt.is_none())
                        }
                    } else {
                        false
                    }
                }
                Some(cur) => {
                    if is_sword(id) && !is_sword(cur.item_id) {
                        true
                    } else if is_sword(id) && is_sword(cur.item_id) {
                        let new_dmg = weapon_damage_bonus(id);
                        let cur_dmg = weapon_damage_bonus(cur.item_id);
                        if (new_dmg - cur_dmg).abs() > f32::EPSILON {
                            new_dmg > cur_dmg
                        } else {
                            item.stack.damage > cur.damage || (item.stack.nbt.is_some() && cur.nbt.is_none())
                        }
                    } else if id == 261 && cur.item_id == 261 {
                        item.stack.nbt.is_some() && cur.nbt.is_none()
                    } else {
                        false
                    }
                }
            };
            if should_equip {
                picked_idx = Some((idx, slot));
                break;
            }
        }
        if let Some((idx, slot)) = picked_idx {
            let (item_eid, picked_stack, remaining) = {
                let di = &mut world.dropped_items[idx];
                let mut one = di.stack.clone();
                one.count = 1;
                di.stack.count = di.stack.count.saturating_sub(1);
                let rem = if di.stack.count == 0 {
                    None
                } else {
                    Some(di.stack.clone())
                };
                (di.entity_id, one, rem)
            };
            // Exact `EntityLiving.updateEquipmentIfNeeded` (`EntityLiving.java:381-386`):
            // picking up a Diamond (`264`) thrown by a player grants `"achievement.diamondsToYou"`!
            if picked_stack.item_id == 264
                && let Some(thrower_name) = world.dropped_item_throwers.get(&item_eid).cloned()
                && let Some(thrower) = players.values_mut().find(|pl| pl.username == thrower_name)
            {
                grant_achievement(thrower, "achievement.diamondsToYou");
            }
            broadcast_dim(players, mob.dimension, &pkt_collect_item(item_eid, mob.entity_id));
            if let Some(rem_stack) = remaining {
                broadcast_dim(players, mob.dimension, &pkt_entity_metadata_item(item_eid, &rem_stack));
            } else {
                world.dropped_items.remove(idx);
                broadcast_dim(players, mob.dimension, &pkt_destroy_entities(&[item_eid]));
            }
            let (old_eq, old_chance) = {
                let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                let prev_chance = mob_extra.drop_chances.map(|dc| dc[slot]).unwrap_or(0.085);
                let dc = mob_extra.drop_chances.get_or_insert([0.085f32; 5]);
                dc[slot] = 2.0;
                (mob_extra.equipment[slot].replace(picked_stack.clone()), prev_chance)
            };
            if let Some(old_item) = old_eq
                && (old_chance > 1.0 || world.rng.next_float() - 0.1 < old_chance)
            {
                pending
                    .item_drops
                    .push((mob.dimension, mob.x, mob.y + 0.5, mob.z, old_item));
            }
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_equipment(mob.entity_id, slot as i16, Some(&picked_stack)),
            );
            mob.persistent = true;
            if slot == 4 {
                has_helmet = true;
            }
        }
    }

    has_helmet
}
