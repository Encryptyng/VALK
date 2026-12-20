use valkyria_core::BlockPos;
use valkyria_entities::mob_ai::{
    MOB_ID_CHICKEN, MOB_ID_CREEPER, MOB_ID_ENDERMAN, MOB_ID_PIG, MOB_ID_SHEEP, MOB_ID_SKELETON,
    MOB_ID_SPIDER, MOB_ID_VILLAGER, MOB_ID_ZOMBIE,
};
use valkyria_nbt::combat_and_enchants::DamageSourceKind;

use super::LiveMobAiCtx;
use crate::*;

impl<'a, 'e> LiveMobAiCtx<'a, 'e> {
    /// Resolve coordinates & metadata of the current `VanillaAiTarget` (Player or Mob).
    pub(super) fn resolve_target(&self, target: VanillaAiTarget) -> Option<(f64, f64, f64, f64, i32, Option<&AiPlayerSnap>)> {
        match target {
            VanillaAiTarget::Player(cid) => self.player_snaps.iter().find_map(|p| {
                if p.conn_id == cid
                    && p.dim == self.mob.dimension
                    && !p.is_dead
                    && (p.gamemode == 0 || p.gamemode == 2)
                {
                    Some((p.x, p.y, p.z, p.eye_height, p.entity_id, Some(p)))
                } else {
                    None
                }
            }),
            VanillaAiTarget::Mob(eid) => self.mob_snaps.iter().find_map(|m| {
                if m.entity_id == eid && m.dim == self.mob.dimension {
                    Some((m.x, m.y, m.z, m.eye_h, m.entity_id, None))
                } else {
                    None
                }
            }),
        }
    }

    pub(super) fn is_target_valid(&self, target: VanillaAiTarget) -> bool {
        let Some((tx, ty, tz, _, _, _)) = self.resolve_target(target) else {
            return false;
        };
        if self.difficulty == 0 && self.spec.hostile && matches!(target, VanillaAiTarget::Player(_)) {
            return false;
        }
        let follow = mob_follow_range(self.mob.mob_type);
        let distance_sq = (tx - self.mob.x).powi(2) + (ty - self.mob.y).powi(2) + (tz - self.mob.z).powi(2);
        distance_sq <= follow * follow
    }

    /// Exact vanilla 1.8.9 `EntityAINearestAttackableTarget.java:48-57` player detection range:
    /// scales by `* 0.8` when sneaking and `* 0.7 * max(armor_visibility, 0.1)` when invisible!
    #[inline]
    pub(super) fn player_detect_range(&self, player: &AiPlayerSnap, base_follow: f64) -> f64 {
        let mut range = base_follow;
        if player.sneaking {
            range *= 0.800000011920929;
        }
        if player.is_invisible {
            let visibility = (player.armor_visibility as f32).max(0.1);
            range *= f64::from(0.7_f32 * visibility);
        }
        range
    }

    /// EntityAINearestAttackableTarget and EntityAIFindEntityNearestPlayer
    /// apply the vertical search box and visibility before choosing a nearest
    /// victim. A closer player behind a wall must not hide a farther one.
    fn nearest_visible_attack_target(&mut self) -> Option<VanillaAiTarget> {
        let mob = &*self.mob;
        let follow = mob_follow_range(mob.mob_type);
        let (width, height) = mob_hitbox_size_for_mob(
            mob.mob_type, mob.is_baby, self.world.mob_extra.get(&mob.entity_id),
        );
        let eyes = [mob.x, mob.y + self.eye_h, mob.z];
        let guardian = mob.mob_type == 68;
        let mut nearest = f64::INFINITY;
        let mut target = None;
        for p in self.player_snaps {
            if p.dim != mob.dimension || p.is_dead || !matches!(p.gamemode, 0 | 2)
                || p.y >= mob.y + height + 4.0 || p.y + f64::from(1.8_f32) <= mob.y - 4.0
            {
                continue;
            }
            let d2 = (p.x - mob.x).powi(2) + (p.y - mob.y).powi(2) + (p.z - mob.z).powi(2);
            if d2 >= nearest || (guardian && d2 <= 9.0)
                || f64::from(d2.sqrt() as f32) > self.player_detect_range(p, follow)
            {
                continue;
            }
            if has_line_of_sight_in_dim(self.world, mob.dimension, eyes, [p.x, p.y + p.eye_height, p.z]) {
                nearest = d2;
                target = Some(VanillaAiTarget::Player(p.conn_id));
            }
        }
        // Guardians use a single selector for players and squid.
        if guardian {
            for other in self.mob_snaps {
                if other.dim != mob.dimension || other.mob_type != 94
                    || other.y >= mob.y + height + 4.0 || other.y + 0.95 <= mob.y - 4.0
                    || (other.x - mob.x).abs() >= follow + (width + other.width) * 0.5
                    || (other.z - mob.z).abs() >= follow + (width + other.width) * 0.5
                {
                    continue;
                }
                let d2 = (other.x - mob.x).powi(2) + (other.y - mob.y).powi(2) + (other.z - mob.z).powi(2);
                if d2 > 9.0 && d2 < nearest
                    && has_line_of_sight_in_dim(self.world, mob.dimension, eyes,
                                                [other.x, other.y + other.eye_h, other.z])
                {
                    nearest = d2;
                    target = Some(VanillaAiTarget::Mob(other.entity_id));
                }
            }
        }
        target
    }

    /// Width of target entity for exact `EntityAIAttackOnCollide.func_179512_a` melee reach.
    #[inline]
    pub(super) fn target_width(&self, target: VanillaAiTarget) -> f64 {
        match target {
            VanillaAiTarget::Player(_) => 0.6,
            VanillaAiTarget::Mob(eid) => self
                .mob_snaps
                .iter()
                .find(|m| m.entity_id == eid)
                .map(|m| m.width)
                .unwrap_or(0.6),
        }
    }

    /// Exact vanilla `EntityAISit.shouldExecute` (`EntityAISit.java:16-31`):
    /// pets do NOT sit while in water, off-ground, or when their owner was hurt within 12 blocks!
    pub(super) fn should_sit_execute(&self) -> bool {
        if !self.mob.tamed || self.in_water || !self.mob.on_ground {
            return false;
        }
        if let Some(owner) = self.find_owner_snap() {
            let distance_sq = (owner.x - self.mob.x).powi(2)
                + (owner.y - self.mob.y).powi(2)
                + (owner.z - self.mob.z).powi(2);
            if distance_sq < 144.0 && self.world.player_last_hurt_by_mob.contains_key(&owner.conn_id) {
                return false;
            }
        }
        self.mob.sitting
    }

    /// World.getClosestPlayerToEntity checks the radius strictly. Tempt and
    /// Beg inspect the hand of that one player only after this selection.
    fn nearest_player_within(&self, radius: f64) -> Option<(f64, &AiPlayerSnap)> {
        self.player_snaps.iter()
            .filter(|p| p.dim == self.mob.dimension && !p.is_dead && p.gamemode != 3)
            .filter_map(|p| {
                let d2 = (p.x - self.mob.x).powi(2)
                    + (p.y - self.mob.y).powi(2) + (p.z - self.mob.z).powi(2);
                (d2 < radius * radius).then_some((d2, p))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.conn_id.cmp(&b.1.conn_id)))
    }

    pub(super) fn find_beg_player(&self, min_dist: f64) -> Option<&AiPlayerSnap> {
        let (_, player) = self.nearest_player_within(min_dist)?;
        player.held_item_id.is_some_and(|id| {
            (!self.mob.tamed && id == 352) || is_breeding_food(95, id)
        }).then_some(player)
    }

    /// Find player currently trading with this Villager (`EntityAITradePlayer.java:16-43`).
    pub(super) fn find_trading_customer(&self) -> Option<&AiPlayerSnap> {
        self.player_snaps.iter().find(|p| {
            p.dim == self.mob.dimension
                && !p.is_dead
                && p.trading_villager_eid == Some(self.mob.entity_id)
                && (p.x - self.mob.x).powi(2)
                    + (p.y - self.mob.y).powi(2)
                    + (p.z - self.mob.z).powi(2)
                    <= 256.0
        })
    }

    /// Sync Ocelot `EntityAIOcelotSit` perched sit pose (`DW 16 bit 0x01`) without clobbering manual `mob.sitting`.
    pub(super) fn set_cat_perch_sitting(&mut self, perched: bool) {
        if self.ai.cat_perch_sitting != perched {
            self.ai.cat_perch_sitting = perched;
            let dw16 = (if self.mob.sitting || perched { 0x01u8 } else { 0 })
                | (if self.mob.tamed { 0x04u8 } else { 0 });
            broadcast_dim(
                self.players,
                self.mob.dimension,
                &pkt_entity_metadata_byte(self.mob.entity_id, 16, dw16),
            );
        }
    }

    pub(super) fn nearest_avoid_threat(&self, kind: AvoidKind, radius: f64) -> Option<(f64, f64, f64)> {
        let r2 = radius * radius;
        match kind {
            AvoidKind::Ocelot => self
                .mob_snaps
                .iter()
                .filter(|m| m.entity_id != self.mob.entity_id && m.dim == self.mob.dimension && m.mob_type == 98)
                .filter_map(|m| {
                    let distance_sq = (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2) + (m.z - self.mob.z).powi(2);
                    (distance_sq <= r2).then_some((distance_sq, m.x, m.z))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0)),
            AvoidKind::Zombie => self
                .mob_snaps
                .iter()
                .filter(|m| m.entity_id != self.mob.entity_id && m.dim == self.mob.dimension && m.mob_type == MOB_ID_ZOMBIE)
                .filter_map(|m| {
                    let distance_sq = (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2) + (m.z - self.mob.z).powi(2);
                    (distance_sq <= r2).then_some((distance_sq, m.x, m.z))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0)),
            AvoidKind::PlayerScare => {
                if self.mob.tamed {
                    return None;
                }
                self.player_snaps
                    .iter()
                    .filter(|p| {
                        p.dim == self.mob.dimension
                            && !p.is_dead
                            && p.gamemode != 3
                            && !(p.sneaking && p.held_item_id == Some(349))
                    })
                    .filter_map(|p| {
                        let distance_sq = (p.x - self.mob.x).powi(2) + (p.y - self.mob.y).powi(2) + (p.z - self.mob.z).powi(2);
                        (distance_sq <= r2).then_some((distance_sq, p.x, p.z))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            }
            AvoidKind::Player => self
                .player_snaps
                .iter()
                .filter(|p| {
                    p.dim == self.mob.dimension
                        && !p.is_dead
                        && p.gamemode != 3
                        && !p.held_item_id.is_some_and(|hid| is_breeding_food(self.mob.mob_type, hid))
                })
                .filter_map(|p| {
                    let distance_sq = (p.x - self.mob.x).powi(2) + (p.y - self.mob.y).powi(2) + (p.z - self.mob.z).powi(2);
                    (distance_sq <= r2).then_some((distance_sq, p.x, p.z))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0)),
            AvoidKind::Wolf => self
                .mob_snaps
                .iter()
                .filter(|m| m.entity_id != self.mob.entity_id && m.dim == self.mob.dimension && m.mob_type == 95)
                .filter_map(|m| {
                    let distance_sq = (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2) + (m.z - self.mob.z).powi(2);
                    (distance_sq <= r2).then_some((distance_sq, m.x, m.z))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0)),
            AvoidKind::Hostile => self
                .mob_snaps
                .iter()
                .filter(|m| m.entity_id != self.mob.entity_id && m.dim == self.mob.dimension && m.hostile)
                .filter_map(|m| {
                    let distance_sq = (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2) + (m.z - self.mob.z).powi(2);
                    (distance_sq <= r2).then_some((distance_sq, m.x, m.z))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0)),
        }
    }

    pub(super) fn find_owner_snap(&self) -> Option<&AiPlayerSnap> {
        self.mob
            .owner_conn_id
            .and_then(|cid| self.player_snaps.iter().find(|p| p.conn_id == cid))
            .or_else(|| {
                self.mob.owner_uuid.as_deref().and_then(|u| {
                    self.players
                        .values()
                        .find(|p| p.uuid_str == u)
                        .and_then(|p| self.player_snaps.iter().find(|s| s.conn_id == p.conn_id))
                })
            })
            .filter(|p| p.dim == self.mob.dimension && !p.is_dead && p.gamemode != 3)
    }

    /// Exact vanilla `EntityWolf.shouldAttackEntity` (`EntityWolf.java:422-437`):
    /// excludes Creepers, Ghasts, own tamed pets, tamed Horses, owner itself, and no-friendly-fire teammates!
    pub(super) fn wolf_should_attack(&self, target: VanillaAiTarget, owner_conn: u64) -> bool {
        match target {
            VanillaAiTarget::Mob(eid) => {
                eid != self.mob.entity_id
                    && self.mob_snaps.iter().find(|m| m.entity_id == eid).is_some_and(|m| {
                        m.mob_type != MOB_ID_CREEPER
                            && m.mob_type != 56
                            && !(m.tamed && m.owner_conn_id == Some(owner_conn))
                            && !(m.mob_type == 100 && m.tamed)
                    })
                    && self.is_target_valid(target)
            }
            VanillaAiTarget::Player(pconn) => {
                if pconn == owner_conn || !self.is_target_valid(target) {
                    return false;
                }
                if let (Some(op), Some(tp)) = (self.players.get(&owner_conn), self.players.get(&pconn)) {
                    let same_no_ff = self.world.teams.values().any(|t| {
                        !t.friendly_fire
                            && t.members.contains(&op.username)
                            && t.members.contains(&tp.username)
                    });
                    if same_no_ff {
                        return false;
                    }
                }
                true
            }
        }
    }

    /// Resolve village defender target for `EntityAIDefendVillage` (`EntityAIDefendVillage.java:19-38`).
    pub(super) fn find_village_defender_target(&mut self) -> Option<VanillaAiTarget> {
        if self.mob.mob_type != 99 {
            return None;
        }
        let player_created = self
            .world
            .mob_extra
            .get(&self.mob.entity_id)
            .is_some_and(|e| e.player_created);
        let origin = BlockPos::new(
            self.mob.x.floor() as i32,
            self.mob.y.floor() as i32,
            self.mob.z.floor() as i32,
        );
        let (aggressor, low_rep_player) = {
            let v = self
                .world
                .village_collection
                .nearest_village(self.mob.dimension, origin, 32)?;
            let agg = v.aggressor.map(|(t, _)| t);
            let bad_p = if !player_created {
                self.player_snaps
                    .iter()
                    .filter(|p| {
                        p.dim == self.mob.dimension
                            && !p.is_dead
                            && (p.gamemode == 0 || p.gamemode == 2)
                            && self
                                .players
                                .get(&p.conn_id)
                                .and_then(|cp| v.player_reputation.get(&cp.username))
                                .is_some_and(|&rep| rep <= -15)
                    })
                    .min_by(|a, b| {
                        let da = (a.x - self.mob.x).powi(2) + (a.z - self.mob.z).powi(2);
                        let db = (b.x - self.mob.x).powi(2) + (b.z - self.mob.z).powi(2);
                        da.total_cmp(&db)
                    })
                    .map(|p| VanillaAiTarget::Player(p.conn_id))
            } else {
                None
            };
            (agg, bad_p)
        };
        if let Some(agg) = aggressor {
            let is_creeper = match agg {
                VanillaAiTarget::Mob(eid) => self
                    .mob_snaps
                    .iter()
                    .find(|m| m.entity_id == eid)
                    .is_some_and(|m| m.mob_type == MOB_ID_CREEPER),
                VanillaAiTarget::Player(_) => player_created,
            };
            if !is_creeper && self.is_target_valid(agg) {
                return Some(agg);
            }
        }
        if let Some(bp) = low_rep_player
            && self.is_target_valid(bp)
        {
            return Some(bp);
        }
        None
    }

    /// Check if a normal Skeleton currently holds a Bow (`item_id == 261`) for `EntitySkeleton.setCombatTask()`.
    pub(super) fn skeleton_has_bow(&self) -> bool {
        if self.mob.mob_type != MOB_ID_SKELETON {
            return true;
        }
        if self.is_wither_skel {
            return false;
        }
        self.world
            .mob_extra
            .get(&self.mob.entity_id)
            .and_then(|e| e.equipment[0].as_ref())
            .is_some_and(|st| st.item_id == 261)
    }

    pub(super) fn find_tempting_player(&self) -> Option<(f64, &AiPlayerSnap)> {
        self.nearest_player_within(10.0).filter(|(_, p)| {
            p.held_item_id.is_some_and(|id| {
                is_breeding_food(self.mob.mob_type, id)
                    || (self.mob.mob_type == MOB_ID_PIG && id == 398)
            })
        })
    }

    pub(super) fn find_nearest_parent(&self) -> Option<(f64, &AiMobSnap)> {
        if !self.mob.is_baby {
            return None;
        }
        let (width, height) = mob_hitbox_size(self.mob.mob_type, true, 1);
        let adult_height = mob_hitbox_size(self.mob.mob_type, false, 1).1;
        self.mob_snaps.iter()
            .filter(|m| m.entity_id != self.mob.entity_id && m.dim == self.mob.dimension
                && m.mob_type == self.mob.mob_type && !m.is_baby)
            .filter(|m| {
                if let Some(id) = self.ai.parent_target {
                    return m.entity_id == id;
                }
                let span = 8.0 + (f64::from(width as f32) + f64::from(m.width as f32)) * 0.5;
                (m.x - self.mob.x).abs() < span && (m.z - self.mob.z).abs() < span
                    && m.y < self.mob.y + f64::from(height as f32) + 4.0
                    && self.mob.y < m.y + f64::from(adult_height as f32) + 4.0
            })
            .map(|m| {
                let d2 = (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2)
                    + (m.z - self.mob.z).powi(2);
                (d2, m)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    pub(super) fn find_nearest_love_partner(&self) -> Option<(f64, f64, f64, f64)> {
        let needs_taming = matches!(self.mob.mob_type, 95 | 98 | 100);
        if self.mob.in_love_ticks == 0 || self.mob.is_baby || self.mob.sitting
            || (needs_taming && !self.mob.tamed)
        {
            return None;
        }
        let current = self.world.mob_extra.get(&self.mob.entity_id).and_then(|e| e.mate_id);
        self.mob_snaps.iter()
            .filter(|m| m.entity_id != self.mob.entity_id && m.dim == self.mob.dimension
                && m.mob_type == self.mob.mob_type && m.in_love && !m.is_baby && !m.sitting
                && (!needs_taming || m.tamed))
            .filter(|m| match current {
                Some(id) => m.entity_id == id,
                None => in_mate_search_box(self.mob, m.x, m.y, m.z),
            })
            .map(|m| {
                let d2 = (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2)
                    + (m.z - self.mob.z).powi(2);
                (d2, m.x, m.y, m.z)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    pub(super) fn set_creeper_swelling(&mut self, swelling: bool) {
        let prev = self
            .world
            .mob_extra
            .get(&self.mob.entity_id)
            .is_some_and(|e| e.creeper_swelling);
        if prev != swelling {
            self.world
                .mob_extra
                .entry(self.mob.entity_id)
                .or_default()
                .creeper_swelling = swelling;
            let val: u8 = if swelling { 1 } else { (-1i8) as u8 };
            broadcast_dim(
                self.players,
                self.mob.dimension,
                &pkt_entity_metadata_byte(self.mob.entity_id, 16, val),
            );
        }
    }

    pub(super) fn deal_melee_damage(&mut self, target: VanillaAiTarget, dmg: f32, dx: f64, dz: f64, launch_y: f64) {
        match target {
            VanillaAiTarget::Player(cid) => {
                let name = if self.mob.mob_type == MOB_ID_SKELETON && self.is_wither_skel {
                    "Wither Skeleton"
                } else {
                    self.spec.name
                };
                // Vanilla `EntityZombie.java:250-257`: burning Zombie ignites target ONLY if `!hasHeldItem` and `was_hurt`!
                let zombie_has_hand = self
                    .world
                    .mob_extra
                    .get(&self.mob.entity_id)
                    .is_some_and(|e| e.equipment[0].is_some());
                let on_hit_fire = if self.mob.mob_type == MOB_ID_ZOMBIE
                    && self.mob.fire_ticks > 0
                    && !zombie_has_hand
                    && self.world.rng.next_float() < f32::from(self.difficulty) * 0.3
                {
                    Some(i16::from(self.difficulty) * 40)
                } else {
                    None
                };
                // Vanilla `EntityCaveSpider.java:26-44` & `EntitySkeleton.java:96-105`: applied ONLY if `was_hurt`!
                let on_hit_effect = if self.mob.mob_type == 59 {
                    let dur = match self.difficulty {
                        2 => 140,
                        3 => 300,
                        _ => 0,
                    };
                    (dur > 0).then_some((self.mob.dimension, 19, 0, dur))
                } else if self.mob.mob_type == MOB_ID_SKELETON && self.is_wither_skel {
                    Some((self.mob.dimension, 20, 0, 200))
                } else {
                    None
                };
                let extra_launch = if self.mob.mob_type == 99 { launch_y } else { 0.0 };
                self.effects.pending_player_hits.push(PendingPlayerHit {
                    conn_id: cid,
                    damage: dmg,
                    source: DamageSourceKind::Melee,
                    reason: format!("was slain by {name}"),
                    attacker_eid: Some(self.mob.entity_id),
                    knockback: Some((dx, dz, extra_launch)),
                    on_hit_effect,
                    on_hit_fire,
                });
                self.effects.pending_player_hurt_by.push((cid, self.mob.entity_id));
            }
            VanillaAiTarget::Mob(teid) => {
                let horiz = (dx * dx + dz * dz).sqrt().max(0.01);
                let zombie_has_hand = self
                    .world
                    .mob_extra
                    .get(&self.mob.entity_id)
                    .is_some_and(|e| e.equipment[0].is_some());
                let on_hit_fire = if self.mob.mob_type == MOB_ID_ZOMBIE
                    && self.mob.fire_ticks > 0
                    && !zombie_has_hand
                    && self.world.rng.next_float() < f32::from(self.difficulty) * 0.3
                {
                    i16::from(self.difficulty) * 40
                } else {
                    0
                };
                let on_hit_effect = if self.mob.mob_type == 59 {
                    let dur = match self.difficulty {
                        2 => 140,
                        3 => 300,
                        _ => 0,
                    };
                    (dur > 0).then_some((19u8, 0u8, dur))
                } else if self.mob.mob_type == MOB_ID_SKELETON && self.is_wither_skel {
                    Some((20u8, 0u8, 200))
                } else {
                    None
                };
                // P0-8: Iron Golem (`99`) flings mobs upward at `0.4 + 0.4 = 0.8` (`EntityIronGolem.java:166`)!
                let (kb_y, post_clamp_kb_y) = if self.mob.mob_type == 99 {
                    (0.4, launch_y)
                } else {
                    (launch_y, 0.0)
                };
                self.effects.pending_mob_attacks.push(PendingMobAttack {
                    target_eid: teid,
                    attacker_eid: self.mob.entity_id,
                    attacker_mtype: self.mob.mob_type,
                    dmg,
                    kb: [(dx / horiz) * 0.35, kb_y, (dz / horiz) * 0.35],
                    post_clamp_kb_y,
                    on_hit_fire,
                    on_hit_effect,
                });
            }
        }
    }

    pub(super) fn find_nearby_mature_carrot(&mut self, origin: BlockPos, radius: i32) -> Option<BlockPos> {
        let mut best: Option<(i32, BlockPos)> = None;
        for dx in -radius..=radius {
            let bx = origin.x + dx;
            for dz in -radius..=radius {
                let bz = origin.z + dz;
                if !is_chunk_loaded_in_dim(self.world, self.mob.dimension, bx >> 4, bz >> 4) {
                    continue;
                }
                for dy in -1..=1 {
                    let by = origin.y + dy;
                    if !(1..255).contains(&by) {
                        continue;
                    }
                    let block_pos = BlockPos::new(bx, by, bz);
                    let block_state = self.world.get_block_in_dim(self.mob.dimension, block_pos);
                    if (block_state >> 4) == 141 && (block_state & 0x0F) == 7 {
                        let distance_sq = dx * dx + dy * dy + dz * dz;
                        if best.is_none_or(|(bd2, _)| distance_sq < bd2) {
                            best = Some((distance_sq, block_pos));
                        }
                    }
                }
            }
        }
        best.map(|(_, p)| p)
    }

    pub(super) fn goal_should_execute(&mut self, goal: VanillaAiGoal) -> bool {
        // Avoid unconditionally replacing a target supplied by another
        // action. NearestAttackableTarget normally polls at one in ten.
        // Preserve the server's immediate initial acquisition when idle.
        if self.ai.attack_target.is_some()
            && matches!(goal, VanillaAiGoal::NearestAttackablePlayer
                | VanillaAiGoal::NearestAttackableVillager | VanillaAiGoal::NearestAttackableMob { .. })
            && !matches!(self.mob.mob_type, 55 | 56 | 62)
            && self.world.rng.next_int(10) != 0
        {
            return false;
        }
        match goal {
            // ======================== targetTasks ========================
            VanillaAiGoal::HurtByTarget { .. } => {
                if self.mob.mob_type == 101 && self.mob.rabbit_type != 99 {
                    return false;
                }
                if self.ai.revenge_ticks == 0 {
                    return false;
                }
                let Some(rtgt) = self.ai.revenge_target else {
                    return false;
                };
                // Never attack own tamed owner!
                if let VanillaAiTarget::Player(cid) = rtgt
                    && self.mob.tamed
                    && self.mob.owner_conn_id == Some(cid)
                {
                    return false;
                }
                // Vanilla `EntityIronGolem.java:138-144`: player-created Iron Golems never attack players!
                if self.mob.mob_type == 99
                    && matches!(rtgt, VanillaAiTarget::Player(_))
                    && self
                        .world
                        .mob_extra
                        .get(&self.mob.entity_id)
                        .is_some_and(|e| e.player_created)
                {
                    return false;
                }
                // Never target self
                if rtgt == VanillaAiTarget::Mob(self.mob.entity_id) {
                    return false;
                }
                self.is_target_valid(rtgt)
            }
            VanillaAiGoal::OwnerHurtByTarget => {
                if !self.mob.tamed || self.mob.sitting {
                    return false;
                }
                let Some(owner) = self.find_owner_snap() else {
                    return false;
                };
                let owner_conn = owner.conn_id;
                self.world
                    .player_last_hurt_by_mob
                    .get(&owner_conn)
                    .map(|&(tgt, _)| tgt)
                    .is_some_and(|tgt| self.wolf_should_attack(tgt, owner_conn))
            }
            VanillaAiGoal::OwnerHurtTarget => {
                if !self.mob.tamed || self.mob.sitting {
                    return false;
                }
                let Some(owner) = self.find_owner_snap() else {
                    return false;
                };
                let owner_conn = owner.conn_id;
                self.world
                    .player_last_attacked_mob
                    .get(&owner_conn)
                    .map(|&(tgt, _)| tgt)
                    .is_some_and(|tgt| self.wolf_should_attack(tgt, owner_conn))
            }
            VanillaAiGoal::NearestAttackablePlayer => {
                if self.difficulty == 0 {
                    return false;
                }
                if self.mob.mob_type == 101 && self.mob.rabbit_type != 99 {
                    return false;
                }
                if self.mob.mob_type == MOB_ID_ENDERMAN {
                    return self
                        .mob
                        .enderman_target
                        .is_some_and(|cid| self.is_target_valid(VanillaAiTarget::Player(cid)));
                }
                if self.mob.mob_type == 57 && self.pigzombie_anger <= 0 {
                    return false;
                }
                // P0-6: Exact vanilla `EntitySpider.AISpiderTarget` (`EntitySpider.java:183-188`):
                // applies to BOTH Spider (52) & Cave Spider (59), unconditionally returning `false`
                // whenever `brightness >= 0.5F` (daytime retaliation comes strictly from `HurtByTarget`)!
                if matches!(self.mob.mob_type, MOB_ID_SPIDER | 59) {
                    let block_pos = BlockPos::new(
                        self.mob.x.floor() as i32,
                        self.mob.y.floor() as i32,
                        self.mob.z.floor() as i32,
                    );
                    if mob_brightness_at(self.world, self.mob.dimension, block_pos) >= 0.5 {
                        return false;
                    }
                }
                self.ai.pending_attack_target = self.nearest_visible_attack_target();
                self.ai.pending_attack_target.is_some()
            }
            VanillaAiGoal::NearestAttackableVillager => {
                if self.difficulty == 0 {
                    return false;
                }
                let follow = mob_follow_range(self.mob.mob_type);
                let f2 = follow * follow;
                self.mob_snaps.iter().any(|m| {
                    m.entity_id != self.mob.entity_id
                        && m.dim == self.mob.dimension
                        && m.mob_type == MOB_ID_VILLAGER
                        && (m.x - self.mob.x).powi(2)
                            + (m.y - self.mob.y).powi(2)
                            + (m.z - self.mob.z).powi(2)
                            <= f2
                })
            }
            VanillaAiGoal::NearestAttackableHostile { exclude_creeper } => {
                // P1-16: Both wild AND tamed (non-sitting) Wolves hunt Skeletons anchored on the Wolf (`EntityWolf.java:71`)!
                if self.mob.mob_type == 95 && self.mob.sitting {
                    return false;
                }
                let range2 = if self.mob.mob_type == 97 { 100.0 } else { 256.0 };
                let anchor = (self.mob.x, self.mob.y, self.mob.z);
                self.mob_snaps.iter().any(|m| {
                    m.entity_id != self.mob.entity_id
                        && m.dim == self.mob.dimension
                        && m.is_imob
                        && m.mob_type != 63
                        // Vanilla `EntityWolf.java:71`: wolves proactively target ONLY Skeletons!
                        && (self.mob.mob_type != 95 || m.mob_type == MOB_ID_SKELETON)
                        // Vanilla `EntityIronGolem.java:58`: exclude ONLY Creeper (`50`), NOT Ghast (`56`)!
                        && (!exclude_creeper || m.mob_type != MOB_ID_CREEPER)
                        && (m.x - anchor.0).powi(2) + (m.y - anchor.1).powi(2) + (m.z - anchor.2).powi(2) <= range2
                })
            }
            VanillaAiGoal::DefendVillage => self.find_village_defender_target().is_some(),
            VanillaAiGoal::NearestAttackablePrey => {
                if self.mob.tamed {
                    return false;
                }
                let range2 = if self.mob.mob_type == 98 { 196.0 } else { 256.0 };
                self.mob_snaps.iter().any(|m| {
                    m.entity_id != self.mob.entity_id
                        && m.dim == self.mob.dimension
                        && ((self.mob.mob_type == 95 && matches!(m.mob_type, MOB_ID_SHEEP | 101))
                            || (self.mob.mob_type == 98 && m.mob_type == MOB_ID_CHICKEN))
                        && (m.x - self.mob.x).powi(2)
                            + (m.y - self.mob.y).powi(2)
                            + (m.z - self.mob.z).powi(2)
                            <= range2
                })
            }
            VanillaAiGoal::NearestAttackableMob { mob_type } => {
                if self.difficulty == 0 {
                    return false;
                }
                if self.mob.mob_type == 101 && self.mob.rabbit_type != 99 {
                    return false;
                }
                let follow = mob_follow_range(self.mob.mob_type);
                let f2 = follow * follow;
                self.mob_snaps.iter().any(|m| {
                    m.entity_id != self.mob.entity_id
                        && m.dim == self.mob.dimension
                        && m.mob_type == mob_type
                        && (mob_type != 67
                            || self.mob.mob_type != 58
                            || self
                                .world
                                .mob_extra
                                .get(&m.entity_id)
                                .is_some_and(|e| e.endermite_player_spawned))
                        && (m.x - self.mob.x).powi(2)
                            + (m.y - self.mob.y).powi(2)
                            + (m.z - self.mob.z).powi(2)
                            <= f2
                })
            }
            VanillaAiGoal::NearestAttackableNonUndead => {
                if self.difficulty == 0 {
                    return false;
                }
                let follow = mob_follow_range(self.mob.mob_type);
                let f2 = follow * follow;
                self.mob_snaps.iter().any(|m| {
                    m.entity_id != self.mob.entity_id
                        && m.dim == self.mob.dimension
                        && !matches!(m.mob_type, 51 | 54 | 57 | 64)
                        && (m.x - self.mob.x).powi(2)
                            + (m.y - self.mob.y).powi(2)
                            + (m.z - self.mob.z).powi(2)
                            <= f2
                })
            }

            // ======================== tasks ========================
            VanillaAiGoal::Swim => self.in_water || self.in_lava,
            VanillaAiGoal::Sit => self.should_sit_execute(),
            VanillaAiGoal::Panic { .. } => {
                if self.mob.mob_type == 101 && self.mob.rabbit_type == 99 {
                    return false;
                }
                self.mob.panic_ticks > 0 || self.mob.fire_ticks > 0
            }
            VanillaAiGoal::FleeSun { .. } => {
                self.is_day
                    && self.mob.dimension == 0
                    && self.open_sky
                    && !self.has_helmet
                    && !self.in_water
                    && !self.mob.is_baby
                    && !self.is_wither_skel
                    && self.ai.attack_target.is_none()
            }
            VanillaAiGoal::AvoidEntity { kind, radius, .. } => {
                if self.mob.mob_type == 101 && self.mob.rabbit_type == 99 {
                    return false;
                }
                self.nearest_avoid_threat(kind, radius).is_some()
            }
            VanillaAiGoal::CreeperSwell => {
                self.mob.boost_ticks > 0
                    || self.world.mob_extra.get(&self.mob.entity_id).is_some_and(|e| e.creeper_swelling)
                    || self.ai.attack_target.and_then(|t| self.resolve_target(t))
                        .is_some_and(|(x, y, z, ..)| {
                            (x - self.mob.x).powi(2) + (y - self.mob.y).powi(2)
                                + (z - self.mob.z).powi(2) < 9.0
                        })
            }
            VanillaAiGoal::LeapAtTarget { .. } => {
                if !self.mob.on_ground || self.ai.leap_cooldown > 0 {
                    return false;
                }
                let Some(tgt) = self.ai.attack_target else {
                    return false;
                };
                let Some((tx, ty, tz, _, _, _)) = self.resolve_target(tgt) else {
                    return false;
                };
                let d2 = (tx - self.mob.x).powi(2) + (ty - self.mob.y).powi(2) + (tz - self.mob.z).powi(2);
                (4.0..=16.0).contains(&d2) && self.world.rng.next_int(5) == 0
            }
            VanillaAiGoal::BreakDoor => {
                self.mob_griefing
                    && self.difficulty == 3
                    && self.mob.mob_type == MOB_ID_ZOMBIE
                    && self
                        .world
                        .mob_extra
                        .get(&self.mob.entity_id)
                        .is_some_and(|e| e.can_break_doors)
                    && self.ai.attack_target.is_some()
                    && self.ai.door_break_pos.is_some()
            }
            VanillaAiGoal::AttackOnCollide { .. } => {
                if self.mob.mob_type == 101 && self.mob.rabbit_type != 99 {
                    return false;
                }
                if self.mob.mob_type == MOB_ID_SKELETON && self.skeleton_has_bow() {
                    return false;
                }
                self.ai.attack_target.is_some_and(|t| self.is_target_valid(t))
            }
            VanillaAiGoal::ArrowAttack { .. } => {
                if self.mob.mob_type == MOB_ID_SKELETON && !self.skeleton_has_bow() {
                    return false;
                }
                // A guardian's action only requires a live assigned target.
                // Its separate target-selection task checks follow range.
                if self.mob.mob_type == 68 {
                    return self.ai.attack_target.is_some_and(|t| self.resolve_target(t).is_some());
                }
                self.ai.attack_target.is_some_and(|t| self.is_target_valid(t))
            }
            VanillaAiGoal::Mate { .. } => self.find_nearest_love_partner().is_some(),
            VanillaAiGoal::Tempt { .. } => {
                if self.ai.tempt_delay > 0 {
                    self.ai.tempt_delay -= 1;
                    return false;
                }
                self.mob.panic_ticks == 0 && self.find_tempting_player().is_some()
            }
            VanillaAiGoal::FollowParent { .. } => {
                if !self.mob.is_baby {
                    return false;
                }
                self.find_nearest_parent().is_some_and(|(d2, _)| d2 >= 9.0)
            }
            VanillaAiGoal::FollowOwner { min_dist, .. } => {
                if !self.mob.tamed || self.mob.sitting {
                    return false;
                }
                self.find_owner_snap().is_some_and(|o| {
                    let d2 = (o.x - self.mob.x).powi(2) + (o.y - self.mob.y).powi(2) + (o.z - self.mob.z).powi(2);
                    d2 >= min_dist * min_dist
                })
            }
            VanillaAiGoal::OcelotSit { .. } => {
                if !self.mob.tamed || self.mob.sitting || self.world.rng.next_int(60) != 0 {
                    return false;
                }
                let origin = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                if let Some(sit_pos) =
                    find_cat_sit_block(self.world, self.players, self.mob.dimension, origin)
                {
                    self.ai.cat_sit_target = Some(sit_pos);
                    true
                } else {
                    false
                }
            }
            VanillaAiGoal::MoveIndoors => {
                if self.mob.mob_type != MOB_ID_VILLAGER {
                    return false;
                }
                let seek = self.daytime >= 12_000 || self.is_raining;
                seek && self.open_sky
            }
            VanillaAiGoal::HarvestFarmland { .. } => {
                if !self.mob_griefing
                    || self.mob.mob_type != MOB_ID_VILLAGER
                    || villager_profession(self.world, self.mob.entity_id) != 0
                    || self.daytime >= 12_000
                {
                    return false;
                }
                let origin = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                find_nearby_mature_crop(self.world, self.mob.dimension, origin, 8).is_some()
            }
            VanillaAiGoal::RaidGarden { .. } => {
                if !self.mob_griefing
                    || self.mob.mob_type != 101
                    || self.mob.rabbit_type == 99
                    || self.world.rng.next_int(20) != 0
                {
                    return false;
                }
                let origin = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                self.find_nearby_mature_carrot(origin, 12).is_some()
            }
            VanillaAiGoal::EatGrass => {
                if !self.mob.on_ground || self.mob.panic_ticks > 0 {
                    return false;
                }
                if self.ai.sheep_eat_ticks > 0 {
                    return true;
                }
                let chance = if self.mob.is_baby { 50 } else { 1000 };
                if self.world.rng.next_int(chance) != 0 {
                    return false;
                }
                let sbx = self.mob.x.floor() as i32;
                let sby = self.mob.y.floor() as i32;
                let sbz = self.mob.z.floor() as i32;
                let fst = self.world.get_block_in_dim(self.mob.dimension, BlockPos::new(sbx, sby, sbz));
                let block_state = self.world.get_block_in_dim(self.mob.dimension, BlockPos::new(sbx, sby - 1, sbz));
                ((fst >> 4) == 31 && (fst & 0x0F) == 1) || (block_state >> 4) == 2
            }
            VanillaAiGoal::EndermanBlockCarry => self.mob_griefing && self.mob.mob_type == MOB_ID_ENDERMAN,
            VanillaAiGoal::BatRoost => self.mob.mob_type == 65,
            VanillaAiGoal::SlimeHop => matches!(self.mob.mob_type, 55 | 62),
            VanillaAiGoal::SilverfishSummon => {
                self.mob.mob_type == 60
                    && self
                        .world
                        .mob_extra
                        .get(&self.mob.entity_id)
                        .is_some_and(|e| e.silverfish_summon_ticks > 0)
            }
            VanillaAiGoal::SilverfishHideInStone => {
                self.mob.mob_type == 60
                    && self.ai.attack_target.is_none()
                    && self.mob.path.is_empty()
                    && self.world.rng.next_int(10) == 0
            }
            VanillaAiGoal::Wander { chance, .. } => {
                self.world.rng.next_int(chance.max(1)) == 0
            }
            VanillaAiGoal::Beg { min_dist } => {
                self.mob.mob_type == 95 && self.find_beg_player(min_dist).is_some()
            }
            VanillaAiGoal::TradePlayer => {
                self.mob.mob_type == MOB_ID_VILLAGER
                    && !self.in_water
                    && self.mob.on_ground
                    && self.find_trading_customer().is_some()
            }
            VanillaAiGoal::WatchClosest { max_dist } => {
                if self.world.rng.next_float() >= 0.02 {
                    return false;
                }
                let r2 = max_dist * max_dist;
                self.player_snaps.iter().any(|p| {
                    p.dim == self.mob.dimension
                        && !p.is_dead
                        && p.gamemode != 3
                        && (p.x - self.mob.x).powi(2)
                            + (p.y - self.mob.y).powi(2)
                            + (p.z - self.mob.z).powi(2)
                            <= r2
                })
            }
            VanillaAiGoal::LookIdle => self.world.rng.next_float() < 0.02,
        }
    }

    pub(super) fn goal_continue_executing(&mut self, goal: VanillaAiGoal) -> bool {
        match goal {
            VanillaAiGoal::HurtByTarget { .. }
            | VanillaAiGoal::OwnerHurtByTarget
            | VanillaAiGoal::OwnerHurtTarget
            | VanillaAiGoal::NearestAttackablePlayer
            | VanillaAiGoal::NearestAttackableVillager
            | VanillaAiGoal::NearestAttackableHostile { .. }
            | VanillaAiGoal::NearestAttackablePrey
            | VanillaAiGoal::NearestAttackableMob { .. }
            | VanillaAiGoal::NearestAttackableNonUndead
            | VanillaAiGoal::DefendVillage => {
                // P1-15: Only gate `NearestAttackablePlayer` on `pigzombie_anger <= 0`, NOT `HurtByTarget`,
                // so Zombie Pigmen can retaliate against non-player mobs (Skeletons, Golems, Wolves)!
                if self.mob.mob_type == 57
                    && matches!(goal, VanillaAiGoal::NearestAttackablePlayer)
                    && self.pigzombie_anger <= 0
                {
                    return false;
                }
                // P0-6: Vanilla `EntitySpider.java:205-207`: applies to BOTH Spider (52) & Cave Spider (59)!
                if matches!(self.mob.mob_type, MOB_ID_SPIDER | 59)
                    && self.world.rng.next_int(100) == 0
                {
                    let block_pos = BlockPos::new(
                        self.mob.x.floor() as i32,
                        self.mob.y.floor() as i32,
                        self.mob.z.floor() as i32,
                    );
                    if mob_brightness_at(self.world, self.mob.dimension, block_pos) >= 0.5 {
                        return false;
                    }
                }
                let Some(tgt) = self.ai.attack_target else {
                    return false;
                };
                if !self.is_target_valid(tgt) {
                    return false;
                }
                // Exact vanilla `EntityAITarget.continueExecuting` (`EntityAITarget.java:46-58`):
                // drop sight-checked targets after `> 60` consecutive unseen ticks!
                if !matches!(self.mob.mob_type, 56 | 58 | 63 | 64)
                    && let Some((tx, ty, tz, te, _, _)) = self.resolve_target(tgt)
                {
                    let can_see = has_line_of_sight(
                        self.world,
                        self.mob.dimension,
                        self.mob.x,
                        self.mob.y + self.eye_h,
                        self.mob.z,
                        tx,
                        ty + te,
                        tz,
                    );
                    if can_see {
                        self.ai.target_unseen_ticks = 0;
                    } else {
                        self.ai.target_unseen_ticks = self.ai.target_unseen_ticks.saturating_add(1);
                        if self.ai.target_unseen_ticks > 60 {
                            return false;
                        }
                    }
                }
                true
            }
            VanillaAiGoal::Swim => self.in_water || self.in_lava,
            VanillaAiGoal::Sit => self.should_sit_execute(),
            VanillaAiGoal::Panic { .. } => {
                (self.mob.panic_ticks > 0 || self.mob.fire_ticks > 0)
                    && self.ai.active_goal_pos.is_some()
                    && self.ai.active_goal_timer > 0
            }
            VanillaAiGoal::FleeSun { .. } => {
                self.is_day
                    && self.open_sky
                    && self.ai.active_goal_pos.is_some()
                    && self.ai.active_goal_timer > 0
            }
            VanillaAiGoal::AvoidEntity { kind, radius, .. } => {
                self.nearest_avoid_threat(kind, radius + 2.0).is_some()
                    && self.ai.active_goal_timer > 0
            }
            VanillaAiGoal::CreeperSwell => self.goal_should_execute(goal),
            VanillaAiGoal::LeapAtTarget { .. } => !self.mob.on_ground,
            VanillaAiGoal::BreakDoor => {
                self.mob_griefing
                    && self.difficulty == 3
                    && self
                        .world
                        .mob_extra
                        .get(&self.mob.entity_id)
                        .is_some_and(|e| e.can_break_doors)
                    && self.ai.attack_target.is_some()
                    && self.ai.door_break_pos.is_some()
            }
            VanillaAiGoal::AttackOnCollide { .. } => {
                if self.mob.mob_type == 101 && self.mob.rabbit_type != 99 {
                    return false;
                }
                if self.mob.mob_type == MOB_ID_SKELETON && self.skeleton_has_bow() {
                    return false;
                }
                if self.mob.mob_type == 98 {
                    // Exact vanilla `EntityAIOcelotAttack.continueExecuting` (`EntityAIOcelotAttack.java:33-38`):
                    // abort chase if target is beyond 15 blocks (`d2 > 225.0`).
                    return self.ai.attack_target.is_some_and(|t| {
                        self.resolve_target(t).is_some_and(|(tx, ty, tz, _, _, _)| {
                            (tx - self.mob.x).powi(2)
                                + (ty - self.mob.y).powi(2)
                                + (tz - self.mob.z).powi(2)
                                <= 225.0
                        })
                    });
                }
                self.ai.attack_target.is_some_and(|t| self.is_target_valid(t))
            }
            VanillaAiGoal::ArrowAttack { .. } => {
                if self.mob.mob_type == MOB_ID_SKELETON && !self.skeleton_has_bow() {
                    return false;
                }
                let Some(tgt) = self.ai.attack_target else { return false };
                if self.mob.mob_type == 68 {
                    let Some((x, y, z, ..)) = self.resolve_target(tgt) else { return false };
                    let too_close = (x - self.mob.x).powi(2)
                        + (y - self.mob.y).powi(2)
                        + (z - self.mob.z).powi(2) <= 9.0;
                    return !too_close || self.world.mob_extra.get(&self.mob.entity_id).is_some_and(|e| e.is_elder);
                }
                self.is_target_valid(tgt)
            }
            VanillaAiGoal::Mate { .. } => self.find_nearest_love_partner().is_some(),
            VanillaAiGoal::Tempt {
                scared_by_movement, ..
            } => {
                if self.mob.panic_ticks > 0 {
                    return false;
                }
                let Some((d2, tp)) = self.find_tempting_player() else {
                    return false;
                };
                if scared_by_movement {
                    let (px, py, pz, pyaw, ppitch) = (tp.x, tp.y, tp.z, tp.yaw, tp.pitch);
                    if d2 < 36.0 {
                        let moved_sq = (px - self.ai.tempt_last_pos[0]).powi(2)
                            + (py - self.ai.tempt_last_pos[1]).powi(2)
                            + (pz - self.ai.tempt_last_pos[2]).powi(2);
                        if moved_sq > 0.010000000000000002 {
                            return false;
                        }
                        if (ppitch - self.ai.tempt_last_rot[1]).abs() > 5.0
                            || (pyaw - self.ai.tempt_last_rot[0]).abs() > 5.0
                        {
                            return false;
                        }
                    } else {
                        self.ai.tempt_last_pos = [px, py, pz];
                    }
                    self.ai.tempt_last_rot = [pyaw, ppitch];
                }
                true
            }
            VanillaAiGoal::FollowParent { .. } => {
                self.find_nearest_parent().is_some_and(|(d2, _)| (9.0..=256.0).contains(&d2))
            }
            VanillaAiGoal::FollowOwner { max_dist, .. } => {
                if !self.mob.tamed || self.mob.sitting {
                    return false;
                }
                self.find_owner_snap().is_some_and(|o| {
                    let d2 = (o.x - self.mob.x).powi(2) + (o.y - self.mob.y).powi(2) + (o.z - self.mob.z).powi(2);
                    d2 > max_dist * max_dist
                })
            }
            VanillaAiGoal::OcelotSit { .. } => {
                if !self.mob.tamed || self.mob.sitting || self.ai.cat_sit_ticks >= 240 {
                    return false;
                }
                let Some(sit_pos) = self.ai.cat_sit_target else {
                    return false;
                };
                let base = BlockPos::new(sit_pos.x, sit_pos.y - 1, sit_pos.z);
                is_valid_cat_sit_base(self.world, self.players, self.mob.dimension, base)
            }
            VanillaAiGoal::MoveIndoors => {
                (self.daytime >= 12_000 || self.is_raining)
                    && self.open_sky
                    && self.ai.active_goal_pos.is_some()
                    && self.ai.active_goal_timer > 0
            }
            VanillaAiGoal::HarvestFarmland { .. } | VanillaAiGoal::RaidGarden { .. } => {
                self.ai.active_goal_pos.is_some() && self.ai.active_goal_timer > 0
            }
            VanillaAiGoal::EatGrass => self.ai.sheep_eat_ticks > 0,
            VanillaAiGoal::EndermanBlockCarry => self.mob_griefing,
            VanillaAiGoal::BatRoost | VanillaAiGoal::SlimeHop => true,
            VanillaAiGoal::SilverfishSummon => self
                .world
                .mob_extra
                .get(&self.mob.entity_id)
                .is_some_and(|e| e.silverfish_summon_ticks > 0),
            VanillaAiGoal::SilverfishHideInStone => {
                self.ai.active_goal_pos.is_some() && self.ai.active_goal_timer > 0
            }
            VanillaAiGoal::Wander { .. } => {
                self.ai.active_goal_pos.is_some() && self.ai.active_goal_timer > 0
            }
            VanillaAiGoal::Beg { min_dist } => {
                self.ai.beg_ticks > 0 && self.find_beg_player(min_dist).is_some()
            }
            VanillaAiGoal::TradePlayer => {
                self.mob.mob_type == MOB_ID_VILLAGER
                    && !self.in_water
                    && self.mob.on_ground
                    && self.find_trading_customer().is_some()
            }
            VanillaAiGoal::WatchClosest { max_dist } => {
                if self.ai.watch_ticks == 0 {
                    return false;
                }
                let r2 = max_dist * max_dist;
                self.player_snaps.iter().any(|p| {
                    p.dim == self.mob.dimension
                        && !p.is_dead
                        && p.gamemode != 3
                        && (p.x - self.mob.x).powi(2)
                            + (p.y - self.mob.y).powi(2)
                            + (p.z - self.mob.z).powi(2)
                            <= r2
                })
            }
            VanillaAiGoal::LookIdle => self.ai.look_idle_ticks > 0,
        }
    }

    pub(super) fn goal_start_executing(&mut self, goal: VanillaAiGoal) {
        match goal {
            VanillaAiGoal::HurtByTarget { call_for_help } => {
                if let Some(rtgt) = self.ai.revenge_target {
                    self.ai.attack_target = Some(rtgt);
                    if call_for_help {
                        self.effects.pending_call_for_help.push((
                            self.mob.mob_type,
                            self.mob.dimension,
                            self.mob.x,
                            self.mob.y,
                            self.mob.z,
                            rtgt,
                        ));
                    }
                }
            }
            VanillaAiGoal::OwnerHurtByTarget => {
                if let Some(owner) = self.find_owner_snap()
                    && let Some(&(tgt, _)) = self.world.player_last_hurt_by_mob.get(&owner.conn_id)
                {
                    self.ai.attack_target = Some(tgt);
                }
            }
            VanillaAiGoal::OwnerHurtTarget => {
                if let Some(owner) = self.find_owner_snap()
                    && let Some(&(tgt, _)) = self.world.player_last_attacked_mob.get(&owner.conn_id)
                {
                    self.ai.attack_target = Some(tgt);
                }
            }
            VanillaAiGoal::DefendVillage => {
                self.ai.attack_target = self.find_village_defender_target();
            }
            VanillaAiGoal::NearestAttackablePlayer => {
                self.ai.target_unseen_ticks = 0;
                if self.mob.mob_type == MOB_ID_ENDERMAN {
                    self.ai.attack_target = self.mob.enderman_target.map(VanillaAiTarget::Player);
                    return;
                }
                self.ai.attack_target = self.ai.pending_attack_target.take();
            }
            VanillaAiGoal::NearestAttackableVillager => {
                let follow = mob_follow_range(self.mob.mob_type);
                let f2 = follow * follow;
                self.ai.attack_target = self
                    .mob_snaps
                    .iter()
                    .filter(|m| {
                        m.entity_id != self.mob.entity_id
                            && m.dim == self.mob.dimension
                            && m.mob_type == MOB_ID_VILLAGER
                    })
                    .filter_map(|m| {
                        let d2 = (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2) + (m.z - self.mob.z).powi(2);
                        (d2 <= f2).then_some((d2, m.entity_id))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, eid)| VanillaAiTarget::Mob(eid));
            }
            VanillaAiGoal::NearestAttackableHostile { exclude_creeper } => {
                let range2 = if self.mob.mob_type == 97 { 100.0 } else { 256.0 };
                let anchor = (self.mob.x, self.mob.y, self.mob.z);
                self.ai.attack_target = self
                    .mob_snaps
                    .iter()
                    .filter(|m| {
                        m.entity_id != self.mob.entity_id
                            && m.dim == self.mob.dimension
                            && m.is_imob
                            && m.mob_type != 63
                            && (self.mob.mob_type != 95 || m.mob_type == MOB_ID_SKELETON)
                            && (!exclude_creeper || m.mob_type != MOB_ID_CREEPER)
                            && (m.x - anchor.0).powi(2) + (m.y - anchor.1).powi(2) + (m.z - anchor.2).powi(2) <= range2
                    })
                    .min_by(|a, b| {
                        let da = (a.x - self.mob.x).powi(2) + (a.z - self.mob.z).powi(2);
                        let db = (b.x - self.mob.x).powi(2) + (b.z - self.mob.z).powi(2);
                        da.total_cmp(&db)
                    })
                    .map(|m| VanillaAiTarget::Mob(m.entity_id));
            }
            VanillaAiGoal::NearestAttackablePrey => {
                let range2 = if self.mob.mob_type == 98 { 196.0 } else { 256.0 };
                self.ai.attack_target = self
                    .mob_snaps
                    .iter()
                    .filter(|m| {
                        m.entity_id != self.mob.entity_id
                            && m.dim == self.mob.dimension
                            && ((self.mob.mob_type == 95 && matches!(m.mob_type, MOB_ID_SHEEP | 101))
                                || (self.mob.mob_type == 98 && m.mob_type == MOB_ID_CHICKEN))
                            && (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2) + (m.z - self.mob.z).powi(2) <= range2
                    })
                    .min_by(|a, b| {
                        let da = (a.x - self.mob.x).powi(2) + (a.z - self.mob.z).powi(2);
                        let db = (b.x - self.mob.x).powi(2) + (b.z - self.mob.z).powi(2);
                        da.total_cmp(&db)
                    })
                    .map(|m| VanillaAiTarget::Mob(m.entity_id));
            }
            VanillaAiGoal::NearestAttackableMob { mob_type } => {
                let follow = mob_follow_range(self.mob.mob_type);
                let f2 = follow * follow;
                self.ai.attack_target = self
                    .mob_snaps
                    .iter()
                    .filter(|m| {
                        m.entity_id != self.mob.entity_id
                            && m.dim == self.mob.dimension
                            && m.mob_type == mob_type
                            && (mob_type != 67
                                || self.mob.mob_type != 58
                                || self
                                    .world
                                    .mob_extra
                                    .get(&m.entity_id)
                                    .is_some_and(|e| e.endermite_player_spawned))
                    })
                    .filter_map(|m| {
                        let d2 = (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2) + (m.z - self.mob.z).powi(2);
                        (d2 <= f2).then_some((d2, m.entity_id))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, eid)| VanillaAiTarget::Mob(eid));
            }
            VanillaAiGoal::NearestAttackableNonUndead => {
                let follow = mob_follow_range(self.mob.mob_type);
                let f2 = follow * follow;
                self.ai.attack_target = self
                    .mob_snaps
                    .iter()
                    .filter(|m| {
                        m.entity_id != self.mob.entity_id
                            && m.dim == self.mob.dimension
                            && !matches!(m.mob_type, 51 | 54 | 57 | 64)
                    })
                    .filter_map(|m| {
                        let d2 = (m.x - self.mob.x).powi(2) + (m.y - self.mob.y).powi(2) + (m.z - self.mob.z).powi(2);
                        (d2 <= f2).then_some((d2, m.entity_id))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, eid)| VanillaAiTarget::Mob(eid));
            }
            VanillaAiGoal::Panic { speed_mult } => {
                let origin = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                let target = if self.mob.fire_ticks > 0 {
                    find_nearest_water_pos(self.world, self.mob.dimension, origin)
                } else {
                    None
                }
                .or_else(|| {
                    random_position_target(
                        self.world,
                        self.mob.dimension,
                        self.mob.x,
                        self.mob.y,
                        self.mob.z,
                        5,
                        4,
                        None,
                        self.can_open_doors,
                    )
                });
                self.ai.active_goal_pos = target;
                self.ai.active_goal_speed = speed_mult;
                self.ai.active_goal_timer = 50;
                self.mob.path.clear();
            }
            VanillaAiGoal::FleeSun { speed_mult } => {
                let origin = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                self.ai.active_goal_pos = find_shade_shelter_pos(self.world, self.mob.dimension, origin);
                self.ai.active_goal_speed = speed_mult;
                self.ai.active_goal_timer = 100;
                self.mob.path.clear();
            }
            VanillaAiGoal::AvoidEntity { kind, radius, far_speed, near_speed } => {
                if let Some((d2, tx, tz)) = self.nearest_avoid_threat(kind, radius) {
                    if self.mob.mob_type == MOB_ID_CREEPER {
                        self.mob.creeper_fuse = 0;
                        self.set_creeper_swelling(false);
                    }
                    let spd = if d2 < 49.0 { near_speed } else { far_speed };
                    self.ai.active_goal_pos = random_position_target(
                        self.world,
                        self.mob.dimension,
                        self.mob.x,
                        self.mob.y,
                        self.mob.z,
                        16,
                        7,
                        Some((tx, tz)),
                        self.can_open_doors,
                    );
                    self.ai.active_goal_speed = spd;
                    self.ai.active_goal_timer = 60;
                    self.mob.path.clear();
                }
            }
            VanillaAiGoal::FollowParent { .. } => {
                self.ai.parent_target = self.find_nearest_parent().map(|(_, p)| p.entity_id);
            }
            VanillaAiGoal::CreeperSwell => self.mob.path.clear(),
            VanillaAiGoal::LeapAtTarget { leap_y } => {
                if let Some(tgt) = self.ai.attack_target
                    && let Some((tx, _, tz, _, _, _)) = self.resolve_target(tgt)
                {
                    let dx = tx - self.mob.x;
                    let dz = tz - self.mob.z;
                    let h = (dx * dx + dz * dz).sqrt().max(0.01);
                    // Exact vanilla `EntityAILeapAtTarget.java:43-44`: additive (`+=`), NOT overwriting!
                    self.mob.vx += (dx / h) * 0.5 * 0.800000011920929 + self.mob.vx * 0.20000000298023224;
                    self.mob.vz += (dz / h) * 0.5 * 0.800000011920929 + self.mob.vz * 0.20000000298023224;
                    self.mob.vy = leap_y;
                    self.mob.on_ground = false;
                    self.ai.leap_cooldown = 20;
                }
            }
            VanillaAiGoal::MoveIndoors => {
                let origin = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                // First query real VillageCollection; fallback to direct door scan
                let goal = self
                    .world
                    .village_collection
                    .nearest_village(self.mob.dimension, origin, 32)
                    .and_then(|v| v.nearest_indoor_pos(origin))
                    .or_else(|| find_villager_shelter_goal(self.world, self.mob.dimension, origin));
                self.ai.active_goal_pos = goal;
                self.ai.active_goal_speed = 0.6;
                self.ai.active_goal_timer = 160;
                self.mob.path.clear();
            }
            VanillaAiGoal::HarvestFarmland { speed_mult } => {
                let origin = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                self.ai.active_goal_pos = find_nearby_mature_crop(self.world, self.mob.dimension, origin, 8);
                self.ai.active_goal_speed = speed_mult;
                self.ai.active_goal_timer = 120;
                self.mob.path.clear();
            }
            VanillaAiGoal::RaidGarden { speed_mult } => {
                let origin = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                self.ai.active_goal_pos = self.find_nearby_mature_carrot(origin, 12);
                self.ai.active_goal_speed = speed_mult;
                self.ai.active_goal_timer = 100;
                self.mob.path.clear();
            }
            VanillaAiGoal::OcelotSit { .. } => {
                self.ai.cat_sit_ticks = 0;
                self.mob.path.clear();
            }
            VanillaAiGoal::Tempt { .. } => {
                if let Some((cid, px, py, pz, pyaw, ppitch)) = self
                    .find_tempting_player()
                    .map(|(_, tp)| (tp.conn_id, tp.x, tp.y, tp.z, tp.yaw, tp.pitch))
                {
                    self.ai.tempt_target_conn = Some(cid);
                    self.ai.tempt_last_pos = [px, py, pz];
                    self.ai.tempt_last_rot = [pyaw, ppitch];
                }
            }
            VanillaAiGoal::Beg { .. } => {
                self.ai.beg_ticks = 40 + self.world.rng.next_int(40) as u16;
                if !self.ai.beg_active {
                    self.ai.beg_active = true;
                    broadcast_dim(
                        self.players,
                        self.mob.dimension,
                        &pkt_entity_metadata_byte(self.mob.entity_id, 19, 1),
                    );
                }
            }
            VanillaAiGoal::TradePlayer => {
                self.mob.path.clear();
                self.ai.move_helper.clear();
            }
            VanillaAiGoal::EatGrass => {
                if self.ai.sheep_eat_ticks == 0 {
                    self.ai.sheep_eat_ticks = 40;
                    self.mob.path.clear();
                    broadcast_dim(
                        self.players,
                        self.mob.dimension,
                        &pkt_entity_status(self.mob.entity_id, 10),
                    );
                }
            }
            VanillaAiGoal::SilverfishHideInStone => {
                // Exact vanilla `EntitySilverfish.AIHideInStone` (`EntitySilverfish.java:149-185`):
                // pick random 6-neighbor at `(posX, posY + 0.5, posZ)`; if Stone(1:0), Cobblestone(4:0),
                // or StoneBrick(98:0..=3), convert to matching Monster Egg (`97:0..=5`), emit explosion
                // particles, and despawn the Silverfish cleanly; else fall back to Wander (speed 1.0)!
                const DIRS: [(i32, i32, i32); 6] = [
                    (0, -1, 0),
                    (0, 1, 0),
                    (0, 0, -1),
                    (0, 0, 1),
                    (-1, 0, 0),
                    (1, 0, 0),
                ];
                let (dx, dy, dz) = DIRS[self.world.rng.next_int(6) as usize];
                let bpos = BlockPos::new(
                    self.mob.x.floor() as i32 + dx,
                    (self.mob.y + 0.5).floor() as i32 + dy,
                    self.mob.z.floor() as i32 + dz,
                );
                let egg_meta: Option<u16> = if (1..255).contains(&bpos.y) {
                    let block_state = self.world.get_block_in_dim(self.mob.dimension, bpos);
                    match (block_state >> 4, block_state & 0x0F) {
                        (1, 0) => Some(0),
                        (4, 0) => Some(1),
                        (98, m @ 0..=3) => Some(2 + m),
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(emeta) = egg_meta {
                    let egg_state = (97 << 4) | emeta;
                    self.world.set_block_in_dim(self.mob.dimension, bpos, egg_state);
                    broadcast_dim(self.players, self.mob.dimension, &pkt_block_change(bpos, egg_state));
                    broadcast_dim(
                        self.players,
                        self.mob.dimension,
                        &pkt_particles(
                            0,
                            false,
                            self.mob.x as f32,
                            (self.mob.y + 0.25) as f32,
                            self.mob.z as f32,
                            0.2,
                            0.2,
                            0.2,
                            0.02,
                            10,
                            &[],
                        ),
                    );
                    self.world.mob_extra.remove(&self.mob.entity_id);
                    broadcast_dim(
                        self.players,
                        self.mob.dimension,
                        &pkt_destroy_entities(&[self.mob.entity_id]),
                    );
                    self.creeper_exploded = true;
                } else {
                    let goal = random_position_target(
                        self.world,
                        self.mob.dimension,
                        self.mob.x,
                        self.mob.y,
                        self.mob.z,
                        10,
                        7,
                        None,
                        self.can_open_doors,
                    );
                    self.ai.active_goal_pos = goal;
                    self.ai.active_goal_speed = 1.0;
                    self.ai.active_goal_timer = 80 + self.world.rng.next_int(60) as u16;
                    self.mob.path.clear();
                }
            }
            VanillaAiGoal::Wander { speed_mult, .. } => {
                let origin = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                // Villagers pulled back toward their Village if wandered outside village radius!
                let mut goal = None;
                if self.mob.mob_type == MOB_ID_VILLAGER
                    && let Some(v) = self
                        .world
                        .village_collection
                        .nearest_village(self.mob.dimension, origin, 64)
                {
                    let dx = origin.x - v.center.x;
                    let dz = origin.z - v.center.z;
                    if dx * dx + dz * dz > v.radius * v.radius {
                        goal = Some(v.center);
                    }
                }
                if goal.is_none() && self.mob.mob_type == 68 && self.in_water {
                    // Guardian underwater random swim target (`EntityGuardian.java:368`)
                    for _ in 0..10 {
                        let gx = origin.x + (self.world.rng.next_int(17) as i32 - 8);
                        let gy = (origin.y + (self.world.rng.next_int(9) as i32 - 4)).clamp(2, 250);
                        let gz = origin.z + (self.world.rng.next_int(17) as i32 - 8);
                        let gp = BlockPos::new(gx, gy, gz);
                        if matches!(self.world.get_block_in_dim(self.mob.dimension, gp) >> 4, 8 | 9) {
                            goal = Some(gp);
                            break;
                        }
                    }
                }
                if goal.is_none() {
                    goal = random_position_target(
                        self.world,
                        self.mob.dimension,
                        self.mob.x,
                        self.mob.y,
                        self.mob.z,
                        10,
                        7,
                        None,
                        self.can_open_doors,
                    );
                }
                self.ai.active_goal_pos = goal;
                self.ai.active_goal_speed = speed_mult;
                self.ai.active_goal_timer = 80 + self.world.rng.next_int(60) as u16;
                self.mob.path.clear();
            }
            VanillaAiGoal::WatchClosest { .. } => {
                self.ai.watch_ticks = 40 + self.world.rng.next_int(40) as u16;
            }
            VanillaAiGoal::LookIdle => {
                let angle = self.world.rng.next_double() * std::f64::consts::TAU;
                self.ai.look_idle_dx = angle.cos();
                self.ai.look_idle_dz = angle.sin();
                self.ai.look_idle_ticks = 20 + self.world.rng.next_int(20) as u16;
            }
            _ => {}
        }
    }

    pub(super) fn goal_reset_task(&mut self, goal: VanillaAiGoal) {
        match goal {
            VanillaAiGoal::HurtByTarget { .. }
            | VanillaAiGoal::OwnerHurtByTarget
            | VanillaAiGoal::OwnerHurtTarget
            | VanillaAiGoal::NearestAttackablePlayer
            | VanillaAiGoal::NearestAttackableVillager
            | VanillaAiGoal::NearestAttackableHostile { .. }
            | VanillaAiGoal::NearestAttackablePrey
            | VanillaAiGoal::NearestAttackableMob { .. }
            | VanillaAiGoal::NearestAttackableNonUndead
            | VanillaAiGoal::DefendVillage => {
                self.ai.attack_target = None;
                self.ai.target_unseen_ticks = 0;
            }
            VanillaAiGoal::CreeperSwell => {
                self.set_creeper_swelling(false);
            }
            VanillaAiGoal::AttackOnCollide { .. } => {
                self.ai.last_melee_target_pos = None;
                self.ai.melee_repath_delay = 0;
                self.mob.path.clear();
            }
            VanillaAiGoal::FollowParent { .. } => self.ai.parent_target = None,
            VanillaAiGoal::OcelotSit { .. } => {
                self.set_cat_perch_sitting(false);
                self.ai.cat_sit_target = None;
                self.ai.cat_sit_ticks = 0;
            }
            VanillaAiGoal::Tempt { .. } => {
                self.ai.tempt_target_conn = None;
                self.ai.tempt_delay = 100;
                self.mob.path.clear();
            }
            VanillaAiGoal::Beg { .. } => {
                self.ai.beg_ticks = 0;
                if self.ai.beg_active {
                    self.ai.beg_active = false;
                    broadcast_dim(
                        self.players,
                        self.mob.dimension,
                        &pkt_entity_metadata_byte(self.mob.entity_id, 19, 0),
                    );
                }
            }
            VanillaAiGoal::EatGrass => {
                self.ai.sheep_eat_ticks = 0;
            }
            VanillaAiGoal::Panic { .. }
            | VanillaAiGoal::FleeSun { .. }
            | VanillaAiGoal::AvoidEntity { .. }
            | VanillaAiGoal::MoveIndoors
            | VanillaAiGoal::HarvestFarmland { .. }
            | VanillaAiGoal::RaidGarden { .. }
            | VanillaAiGoal::SilverfishHideInStone
            | VanillaAiGoal::Wander { .. } => {
                self.ai.active_goal_pos = None;
                self.ai.active_goal_timer = 0;
                self.mob.path.clear();
            }
            VanillaAiGoal::ArrowAttack { .. } => {
                self.ai.ranged_attack_time = -1;
                self.ai.last_nav_start = None;
                self.ai.strafe_timer = 0;
                if self.mob.mob_type == MOB_ID_SKELETON {
                    self.world
                        .mob_extra
                        .entry(self.mob.entity_id)
                        .or_default()
                        .skeleton_draw_initialized = false;
                } else if self.mob.mob_type == 68 {
                    let extra = self.world.mob_extra.entry(self.mob.entity_id).or_default();
                    if std::mem::take(&mut extra.guardian_beam_ticks) >= 10 {
                        broadcast_dim(self.players, self.mob.dimension, &pkt_md_int(self.mob.entity_id, 17, 0));
                    }
                    self.ai.attack_target = None;
                } else if self.mob.mob_type == 61 {
                    // Vanilla `EntityBlaze.java:192-194`: reset fire flag `DW 16 = 0` & burst state on resetTask!
                    let extra = self.world.mob_extra.entry(self.mob.entity_id).or_default();
                    let was_active = extra.blaze_charge_ticks > 0 || extra.blaze_burst_left > 0;
                    extra.blaze_charge_ticks = 0;
                    extra.blaze_burst_left = 0;
                    if was_active {
                        broadcast_dim(
                            self.players,
                            self.mob.dimension,
                            &pkt_entity_metadata_byte(self.mob.entity_id, 16, 0),
                        );
                    }
                } else if self.mob.mob_type == 56 {
                    let extra = self.world.mob_extra.entry(self.mob.entity_id).or_default();
                    if std::mem::take(&mut extra.ghast_charge_ticks) > 10 {
                        broadcast_dim(
                            self.players,
                            self.mob.dimension,
                            &pkt_entity_metadata_byte(self.mob.entity_id, 16, 0),
                        );
                    }
                }
            }
            VanillaAiGoal::BreakDoor => {
                if let Some(dpos) = self.ai.door_break_pos {
                    broadcast_dim_near(
                        self.players,
                        self.mob.dimension,
                        f64::from(dpos.x),
                        f64::from(dpos.y),
                        f64::from(dpos.z),
                        32.0,
                        &pkt_block_break_anim(self.mob.entity_id, dpos, -1),
                    );
                }
                self.ai.door_break_pos = None;
                self.ai.door_break_ticks = 0;
            }
            _ => {}
        }
    }
}
