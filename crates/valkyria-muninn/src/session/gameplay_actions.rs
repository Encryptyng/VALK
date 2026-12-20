//! Raycasting, combat/interaction clicks, item use, pick-block, hotbar, dropping, and sleeping camera.


use valkyria_audio::SoundCategory;
use valkyria_core::BlockPos;
use valkyria_entities::{EntityHit, EntityKind, look_dir_from_yaw_pitch};
use valkyria_nbt::{ItemStack, is_sword, is_tool, item_name};
use valkyria_nbt::combat_and_enchants::{
    CreatureAttribute, CritConditions, EnchantmentId, MeleeAttackContext, compute_melee_damage,
    extract_applied_enchantments, extract_enchantments, weapon_enchantment_bonus,
};
use valkyria_physics::projectiles_and_items::{
    HeldItemStack, ItemUseOutput, ItemUsePacket, PlayerUseContext,
};
use valkyria_protocol::ClientPacket;
use valkyria_render::client_extras::{
    InventoryItem, PickBlockOutcome, creative_protocol_slot, pick_block_action,
};
use valkyria_ui::ScaledResolution;
use valkyria_ui::book_and_tooltips::{BookScreenState, vanilla_item_display_name};
use valkyria_ui::extra_containers_ui::CommandBlockScreenState;
use valkyria_ui::menus::{DeathAction, death_action_at_ex, death_hardcore_action_at};
use valkyria_world::{BlockHit, ClientWorld, blocks, raycast_blocks};
use valkyria_world::interactions::{
    BlockInteraction, apply_block_interaction_with_player_state, apply_placement,
    compute_placement_state_with_clicked_pos, is_replaceable_at, placement_collides_entities,
};
use valkyria_world::lighting::relight_at;
use super::GameSession;

use super::caches::*;

impl GameSession {
    pub fn player_use_context(&self) -> PlayerUseContext {
        let has_arrows = self
            .inventory
            .slots
            .iter()
            .flatten()
            .any(|s| s.item_id == 262 && s.count > 0);
        let has_infinity = self.inventory.held_item().is_some_and(|st| {
            extract_enchantments(st)
                .iter()
                .any(|e| e.id == EnchantmentId::Infinity && e.level > 0)
        });
        PlayerUseContext {
            pos: [self.physics.pos_x, self.physics.pos_y, self.physics.pos_z],
            eye_height: if self.physics.sneaking { 1.54 } else { 1.62 },
            yaw: self.physics.yaw,
            pitch: self.physics.pitch,
            food_level: self.food,
            is_creative_mode: self.capabilities.is_creative_mode,
            disable_damage: self.capabilities.disable_damage,
            is_spectator: self.gamemode == 3,
            can_edit_blocks: self.gamemode != 2 && self.gamemode != 3,
            in_nether: self.dimension == -1,
            has_arrows,
            has_infinity,
        }
    }

    pub fn held_item_for_use(&self) -> Option<HeldItemStack> {
        self.inventory.held_item().map(|st| HeldItemStack {
            slot: self.inventory.selected_hotbar,
            item_id: st.item_id,
            damage: st.damage,
            count: st.count.max(0) as u8,
        })
    }

    pub fn apply_item_use_output(&mut self, out: ItemUseOutput) {
        if !out.packets.is_empty() {
            self.sync_current_play_item();
        }
        let mut swung = false;
        let held_nbt = self.inventory.held_item().and_then(|s| s.nbt.clone());
        for pkt in out.packets {
            match pkt {
                ItemUsePacket::UseItem {
                    item_id,
                    damage,
                    count,
                    ..
                } => {
                    let _ = self.client.send(ClientPacket::PlayerBlockPlacementStack {
                        pos: BlockPos::new(-1, -1, -1),
                        face: -1,
                        held_item: Some(ItemStack {
                            item_id,
                            count,
                            damage,
                            nbt: held_nbt.clone(),
                        }),
                        cursor_x: 0,
                        cursor_y: 0,
                        cursor_z: 0,
                    });
                }
                ItemUsePacket::UseItemOnBlock {
                    pos,
                    face,
                    cursor,
                    item_id,
                    damage,
                    count,
                    ..
                } => {
                    let _ = self.client.send(ClientPacket::PlayerBlockPlacementStack {
                        pos: BlockPos::new(pos[0], pos[1], pos[2]),
                        face: face as i8,
                        held_item: Some(ItemStack {
                            item_id,
                            count,
                            damage,
                            nbt: held_nbt.clone(),
                        }),
                        cursor_x: (cursor[0] * 16.0).clamp(0.0, 16.0) as u8,
                        cursor_y: (cursor[1] * 16.0).clamp(0.0, 16.0) as u8,
                        cursor_z: (cursor[2] * 16.0).clamp(0.0, 16.0) as u8,
                    });
                }
                ItemUsePacket::ReleaseUseItem { .. } => {
                    let _ = self.client.send(ClientPacket::PlayerDigging {
                        status: 5,
                        pos: BlockPos::new(0, 0, 0),
                        face: 0,
                    });
                }
                ItemUsePacket::SwingArm => {
                    if !swung {
                        self.trigger_arm_swing();
                        swung = true;
                    }
                }
            }
        }
        if out.swing_arm && !swung {
            self.trigger_arm_swing();
        }
        // Apply local stack consumption / replacement in Survival (authoritative server resyncs via S2F)
        if self.gamemode != 1 {
            let hb_idx = 36 + (self.inventory.selected_hotbar.min(8) as usize);
            if out.consumed_arrow {
                // Vanilla `ItemBow.onPlayerStoppedUsing`: consume 1 arrow (262) from inventory, NEVER the bow itself!
                for slot_idx in 9..=44usize {
                    if let Some(Some(st)) = self.inventory.slots.get_mut(slot_idx)
                        && st.item_id == 262
                    {
                        if st.count > 1 {
                            st.count -= 1;
                        } else if let Some(slot) = self.inventory.slots.get_mut(slot_idx) {
                            *slot = None;
                        }
                        break;
                    }
                }
            } else if let Some(rep) = out.replacement_item {
                // Stacked empty buckets (325, count > 1): decrement stack instead of wiping all 16 buckets!
                let is_stacked_bucket = self
                    .inventory
                    .slots
                    .get(hb_idx)
                    .and_then(|s| s.as_ref())
                    .is_some_and(|st| st.item_id == 325 && st.count > 1);
                if is_stacked_bucket {
                    if let Some(Some(st)) = self.inventory.slots.get_mut(hb_idx) {
                        st.count -= 1;
                    }
                } else if let Some(slot) = self.inventory.slots.get_mut(hb_idx) {
                    *slot = Some(ItemStack {
                        item_id: rep.item_id,
                        count: rep.count.max(1),
                        damage: rep.damage,
                        nbt: None,
                    });
                }
            } else if out.consumed_one {
                if let Some(slot) = self.inventory.slots.get_mut(hb_idx)
                    && let Some(st) = slot
                {
                    if st.count > 1 {
                        st.count -= 1;
                    } else {
                        *slot = None;
                    }
                }
            }
        }
        // Vanilla `Minecraft.rightClickMouse` (`Minecraft.java:1232, 1241-1243`): reset equipped progress
        // whenever `sendUseItem` replaced/consumed the active stack OR executed a throw/bucket/boat action
        // (including Creative mode where stackSize stays unchanged).
        if out.replacement_item.is_some()
            || out.consumed_one
            || out.spawned_projectile.is_some()
            || out.bucket_action.is_some()
            || out.placed_boat.is_some()
        {
            self.equip_progress = 0.0;
        }
        for s in out.sounds {
            // Vanilla servers (and Wave 6-S1) broadcast `"random.bow"` and `"random.burp"` via
            // `S29` to ALL players, including the shooter/eater — skip local duplicate playback!
            if matches!(s.name, "random.bow" | "random.burp") {
                continue;
            }
            self.audio.play_sound_event(
                s.name,
                SoundCategory::Players,
                s.position,
                s.volume,
                s.pitch,
            );
        }
        for p in out.particles {
            if !self.should_spawn_ambient_particle() {
                continue;
            }
            let mut extra = vec![p.item_id as i32];
            if let Some(m) = p.metadata {
                extra.push(m as i32);
            }
            self.vanilla_particles.handle_s2a_packet(
                36, // ITEM_CRACK
                false,
                [p.pos[0] as f32, p.pos[1] as f32, p.pos[2] as f32],
                [
                    p.velocity[0] as f32,
                    p.velocity[1] as f32,
                    p.velocity[2] as f32,
                ],
                1.0,
                0,
                &extra,
            );
        }
    }
    pub fn handle_middle_click_pick_block(&mut self, world: &ClientWorld, block_hit: Option<&BlockHit>) {
        let Some(hit) = block_hit else {
            return;
        };
        let state = world.get_block(hit.pos.x, hit.pos.y, hit.pos.z);
        // Build vanilla main inventory view (0..9 = hotbar 36..45, 9..36 = bag 9..36)
        let mut inv_items: [Option<InventoryItem>; 36] = [None; 36];
        for i in 0..9 {
            inv_items[i] = self.inventory.slots[36 + i].as_ref().map(|st| {
                InventoryItem::new(st.item_id, st.damage, st.count.max(0) as u8)
            });
        }
        for i in 9..36 {
            inv_items[i] = self.inventory.slots[i].as_ref().map(|st| {
                InventoryItem::new(st.item_id, st.damage, st.count.max(0) as u8)
            });
        }
        match pick_block_action(state, self.gamemode, &inv_items, self.inventory.selected_hotbar) {
            PickBlockOutcome::None => {}
            PickBlockOutcome::SelectHotbar(slot) => {
                self.select_hotbar(slot);
            }
            PickBlockOutcome::SwapFromInventory {
                inv_slot: _,
                target_hotbar: _,
            } => {
                // Vanilla 1.8.9 `InventoryPlayer.setCurrentItem`: Survival pick-block ONLY selects hotbar items
                // (sending C0E with no GUI open was added in 1.9 and flags 1.8.9 anticheats!).
            }
            PickBlockOutcome::CreativeSetSlot {
                hotbar_slot,
                item_id,
                damage,
            } => {
                // Exact vanilla `InventoryPlayer.setCurrentItem` (`InventoryPlayer.java:85-109`):
                // check if a matching stack already exists in main inventory (`9..36`) and swap it
                // into the target hotbar slot before synthesizing a fresh stack!
                let proto_slot = creative_protocol_slot(hotbar_slot);
                let hb_idx = usize::try_from(proto_slot).ok();
                let existing_inv_slot = (9..36usize).find(|&i| {
                    self.inventory.slots[i]
                        .as_ref()
                        .is_some_and(|st| st.item_id == item_id && st.damage == damage)
                });
                if let (Some(src_idx), Some(dst_idx)) = (existing_inv_slot, hb_idx)
                    && dst_idx < self.inventory.slots.len()
                {
                    self.inventory.slots.swap(src_idx, dst_idx);
                    let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                        slot: src_idx as i16,
                        item: self.inventory.slots[src_idx].clone(),
                    });
                    let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                        slot: proto_slot,
                        item: self.inventory.slots[dst_idx].clone(),
                    });
                } else {
                    let stack = ItemStack {
                        item_id,
                        count: 1,
                        damage,
                        nbt: None,
                    };
                    if let Some(dst) = hb_idx.and_then(|i| self.inventory.slots.get_mut(i)) {
                        *dst = Some(stack.clone());
                    }
                    let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                        slot: proto_slot,
                        item: Some(stack),
                    });
                }
                self.select_hotbar(hotbar_slot);
            }
        }
    }

    /// Exact vanilla `PlayerControllerMP.onPlayerDestroyBlock` (`PlayerControllerMP.java:111-119`):
    /// predicts Survival held tool durability wear on non-instant blocks (`hardness > 0.0`) when
    /// `!is_unbreakable()` and `Unbreaking == 0`, clearing the slot if it exceeds max durability.
    pub(super) fn predict_tool_wear_on_break(&mut self, block_state: u16) {
        if self.gamemode == 1 {
            return;
        }
        let hardness = valkyria_world::mining::mining_props(block_state).hardness;
        if hardness <= 0.0 {
            return;
        }
        let hb_idx = 36 + (self.inventory.selected_hotbar.min(8) as usize);
        let Some(slot) = self.inventory.slots.get_mut(hb_idx) else {
            return;
        };
        let Some(st) = slot.as_mut() else {
            return;
        };
        if st.is_unbreakable() {
            return;
        }
        let max_d: i16 = match st.item_id {
            268 | 269 | 270 | 271 | 290 => 59,
            283 | 284 | 285 | 286 | 294 => 32,
            272 | 273 | 274 | 275 | 291 => 131,
            267 | 256 | 257 | 258 | 292 => 250,
            276 | 277 | 278 | 279 | 293 => 1561,
            359 => 238,
            _ => 0,
        };
        if max_d <= 0 {
            return;
        }
        let unbreaking = extract_applied_enchantments(st)
            .into_iter()
            .find(|e| e.id == EnchantmentId::Unbreaking)
            .map(|e| e.level)
            .unwrap_or(0);
        if unbreaking > 0 {
            return;
        }
        let dur_loss: i16 = if is_sword(st.item_id) {
            2
        } else if is_tool(st.item_id) && !matches!(st.item_id, 259 | 290..=294 | 346) {
            1
        } else {
            0
        };
        if dur_loss > 0 {
            st.damage = st.damage.saturating_add(dur_loss);
            if st.damage > max_d {
                *slot = None;
            }
        }
    }

    pub fn raycast_target_ex(
        &self,
        world: &ClientWorld,
        eye_pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
    ) -> (Option<BlockHit>, Option<EntityHit>) {
        let mounted_vehicle = self.riding.mounted_vehicle_id();
        let entities_pos_ver = self.entities.pos_version();
        let rc_key = CachedRaycastKey {
            world_ptr: world as *const ClientWorld as usize,
            content_version: world.content_version,
            chunks_len: world.chunks.len(),
            entities_pos_ver,
            gamemode: self.gamemode,
            self_entity_id: self.self_entity_id,
            mounted_vehicle,
            eye_bits: [eye_pos[0].to_bits(), eye_pos[1].to_bits(), eye_pos[2].to_bits()],
            yaw_bits: yaw_deg.to_bits(),
            pitch_bits: pitch_deg.to_bits(),
        };
        let mut rc = self.caches.raycast.borrow_mut();
        if rc.last_key == Some(rc_key) {
            return rc.last_result;
        }
        let dir = look_dir_from_yaw_pitch(yaw_deg, pitch_deg);
        let reach_blocks = if self.gamemode == 1 { 5.0 } else { 4.5 };
        let max_entity_reach = if self.gamemode == 1 { 6.0 } else { reach_blocks };
        let block_hit = raycast_blocks(world, eye_pos, dir, reach_blocks);
        // Exact vanilla `EntityRenderer.getMouseOver` (`EntityRenderer.java:324-386`):
        // strict `< 6.0` in Creative when no block is hit, and `ridingEntity` handled per lines 375-380.
        let block_dist = block_hit
            .as_ref()
            .map(|b| b.distance)
            .unwrap_or(max_entity_reach);
        let entity_hit = if self.entities.len() <= 32 {
            valkyria_entities::raycast_entities_with_riding(
                eye_pos,
                dir,
                max_entity_reach,
                block_dist,
                &self.entities,
                self.self_entity_id,
                mounted_vehicle,
            )
        } else {
            if rc.grid_pos_ver != entities_pos_ver {
                if rc.grid_buckets.len() > 128 {
                    rc.grid_buckets.clear();
                } else {
                    for v in rc.grid_buckets.values_mut() {
                        v.clear();
                    }
                }
                let mut max_half_w = 0.5_f64;
                for (idx, ent) in self.entities.dense_slice().iter().enumerate() {
                    if !ent.is_raycast_candidate() {
                        continue;
                    }
                    let hw = f64::from(ent.width) * 0.5;
                    if hw > max_half_w {
                        max_half_w = hw;
                    }
                    let cx = (ent.x.floor() as i32) >> 4;
                    let cz = (ent.z.floor() as i32) >> 4;
                    rc.grid_buckets.entry((cx, cz)).or_default().push(idx as u32);
                }
                rc.max_half_w = max_half_w;
                rc.grid_pos_ver = entities_pos_ver;
            }
            let margin = max_entity_reach + rc.max_half_w + 1.0;
            let min_cx = ((eye_pos[0] - margin).floor() as i32) >> 4;
            let max_cx = ((eye_pos[0] + margin).floor() as i32) >> 4;
            let min_cz = ((eye_pos[2] - margin).floor() as i32) >> 4;
            let max_cz = ((eye_pos[2] + margin).floor() as i32) >> 4;
            let rc_ref = &mut *rc;
            rc_ref.candidates_scratch.clear();
            for cz in min_cz..=max_cz {
                for cx in min_cx..=max_cx {
                    if let Some(bucket) = rc_ref.grid_buckets.get(&(cx, cz))
                        && !bucket.is_empty()
                    {
                        rc_ref.candidates_scratch.extend_from_slice(bucket);
                    }
                }
            }
            if rc_ref.candidates_scratch.is_empty() {
                None
            } else {
                valkyria_entities::raycast_entities_with_riding_candidates(
                    eye_pos,
                    dir,
                    max_entity_reach,
                    block_dist,
                    &self.entities,
                    &rc_ref.candidates_scratch,
                    self.self_entity_id,
                    mounted_vehicle,
                )
            }
        };
        // Vanilla EntityRenderer.getMouseOver: single union (ENTITY replaces BLOCK); Survival entity > 3.0m occludes block
        let result = if let Some(eh) = entity_hit {
            if self.gamemode != 1 && eh.distance > 3.0 {
                (None, None)
            } else {
                (None, Some(eh))
            }
        } else {
            (block_hit, None)
        };
        rc.last_key = Some(rc_key);
        rc.last_result = result;
        result
    }

    pub fn raycast_target(
        &self,
        world: &ClientWorld,
        eye_pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
    ) -> (Option<BlockHit>, Option<i32>) {
        let (bh, eh) = self.raycast_target_ex(world, eye_pos, yaw_deg, pitch_deg);
        (bh, eh.map(|e| e.entity_id))
    }

    pub fn handle_left_click_entity(&mut self, target_id: i32) {
        if self.usable_items.is_using_item() {
            return;
        }
        // Vanilla `Minecraft.clickMouse()` (`1173`): ALWAYS swing (`C0A`), including Spectators
        // before sending `C02 ATTACK` so the server can attach spectator camera (`S43`)!
        self.trigger_arm_swing();
        self.sync_current_play_item();
        if self.gamemode == 3 {
            let _ = self.client.send(ClientPacket::UseEntity {
                target_id,
                action: 1,
            });
            return;
        }
        let _ = self.client.send(ClientPacket::UseEntity {
            target_id,
            action: 1,
        });
        // Track exact eye-to-target-AABB hit reach and live combo streak for the PvP HUD overlay.
        if let Some(ent) = self.entities.get(target_id) {
            let eye_h = f64::from(self.physics.eye_height());
            let ex = self.physics.pos_x;
            let ey = self.physics.pos_y + eye_h;
            let ez = self.physics.pos_z;
            let bb = ent.bounding_box();
            let cx = ex.clamp(bb.min_x, bb.max_x);
            let cy = ey.clamp(bb.min_y, bb.max_y);
            let cz = ez.clamp(bb.min_z, bb.max_z);
            let dist = ((ex - cx).powi(2) + (ey - cy).powi(2) + (ez - cz).powi(2)).sqrt() as f32;
            self.overlay_last_reach_blocks = dist;
            if self.overlay_combo_target == Some(target_id)
                && (self.elapsed_secs - self.overlay_last_reach_secs) <= 3.0
            {
                self.overlay_combo_count = self.overlay_combo_count.saturating_add(1);
            } else {
                self.overlay_combo_target = Some(target_id);
                self.overlay_combo_count = 1;
            }
            self.overlay_last_reach_secs = self.elapsed_secs;
        }
        let held_opt = self.inventory.held_item().cloned();
        let kb_lvl = held_opt
            .as_ref()
            .and_then(|st| {
                extract_applied_enchantments(st)
                    .into_iter()
                    .find(|e| e.id == EnchantmentId::Knockback)
                    .map(|e| e.level)
            })
            .unwrap_or(0);
        // Vanilla `EntityPlayer.attackTargetEntityWithCurrentItem` (`EntityPlayer.java:942-956`):
        // evaluate full `SharedMonsterAttributes.attackDamage` (including custom `AttributeModifiers` NBT
        // and server `S20 generic.attackDamage`) + Undead Zombie/Skeleton Horses!
        let target_attr = self
            .entities
            .get(target_id)
            .map(|e| match e.kind {
                EntityKind::Mob(51 | 54 | 57 | 64) => CreatureAttribute::Undead,
                EntityKind::Mob(100)
                    if self
                        .extended_entities
                        .state(target_id)
                        .and_then(|s| s.horse())
                        .is_some_and(|h| h.is_undead()) =>
                {
                    CreatureAttribute::Undead
                }
                EntityKind::Mob(52 | 59 | 60 | 67) => CreatureAttribute::Arthropod,
                _ => CreatureAttribute::Undefined,
            })
            .unwrap_or(CreatureAttribute::Undefined);
        let magic_bonus = held_opt
            .as_ref()
            .map_or(0.0, |st| weapon_enchantment_bonus(st, target_attr));
        let str_lvl = self.potions.effect_level_signed(5);
        let weak_lvl = self.potions.effect_level_signed(18);
        let est_attack_dmg = if let Some(server_attr) = self.self_attack_damage_attr {
            server_attr
        } else {
            let ctx = MeleeAttackContext {
                weapon: held_opt.as_ref(),
                target_attribute: target_attr,
                crit: CritConditions::grounded(),
                strength_level: str_lvl,
                weakness_level: weak_lvl,
                is_sprinting: self.physics.sprinting,
                attacker_yaw_deg: self.physics.yaw,
            };
            compute_melee_damage(&ctx).attribute_damage
        };
        let can_deal_damage = est_attack_dmg > 0.0 || magic_bonus > 0.0;

        // Vanilla `EntityPlayer.attackTargetEntityWithCurrentItem`: client-side sprint reset runs whenever
        // `target.attackEntityFrom` returns true on client (Players, Boats, Minecarts, EndCrystals, LargeFireballs)!
        let target_triggers_sprint_reset = can_deal_damage
            && self.entities.get(target_id).is_some_and(|e| {
                matches!(
                    e.kind,
                    EntityKind::Player { .. } | EntityKind::Object(1 | 10 | 51 | 63)
                )
            });
        // Client-side crit particles only fire when `attackEntityFrom` returns true on client (`EntityOtherPlayerMP`),
        // NOT on mobs where the server sends `S0B` 4/5 (preventing double crit bursts on mobs!).
        let target_is_client_player = can_deal_damage
            && self
                .entities
                .get(target_id)
                .is_some_and(|e| matches!(e.kind, EntityKind::Player { .. }));
        if target_triggers_sprint_reset && (self.physics.sprinting || kb_lvl > 0) {
            self.physics.apply_attack_sprint_reset();
        }
        let crit = target_is_client_player
            && CritConditions {
                fall_distance: self.physics.fall_distance,
                on_ground: self.physics.on_ground,
                on_ladder: self.on_ladder_cached,
                in_water: self.physics.in_water,
                blinded: self.potions.has_blindness(),
                riding: self.riding.is_riding(),
            }
            .is_critical();
        let magic_crit = target_is_client_player && magic_bonus > 0.0;
        if let Some(ent) = self.entities.get_mut(target_id) {
            let p = [ent.x as f32, ent.y as f32, ent.z as f32];
            if crit {
                self.particles
                    .spawn_crit_burst_box(p, ent.width, ent.height, false);
            }
            if magic_crit {
                self.particles
                    .spawn_crit_burst_box(p, ent.width, ent.height, true);
            }
        }
    }

    #[allow(dead_code)]
    pub fn handle_right_click(
        &mut self,
        world: &mut ClientWorld,
        block_hit: Option<&BlockHit>,
        entity_hit: Option<i32>,
    ) {
        let synth_hit = entity_hit.map(|eid| {
            let hp = self
                .entities
                .get(eid)
                .map(|e| [e.x, e.y + f64::from(e.height) * 0.5, e.z])
                .unwrap_or([0.0, 0.5, 0.0]);
            EntityHit {
                entity_id: eid,
                hit_pos: hp,
                distance: 0.0,
            }
        });
        self.handle_right_click_ex(world, block_hit, synth_hit.as_ref());
    }

    pub fn handle_right_click_ex(
        &mut self,
        world: &mut ClientWorld,
        block_hit: Option<&BlockHit>,
        entity_hit: Option<&EntityHit>,
    ) {
        // Vanilla `PlayerControllerMP` (`L296-298`, `L347-358`): Spectators send `C02` on entities
        // (to inspect Chest/Hopper Minecarts) AND `C08` on blocks inside the world border (containers).
        if self.gamemode == 3 {
            self.sync_current_play_item();
            self.right_click_delay = 4;
            if let Some(eh) = entity_hit {
                let eid = eh.entity_id;
                let (hit_dx, hit_dy, hit_dz) = if let Some(ent) = self.entities.get(eid) {
                    (
                        (eh.hit_pos[0] - ent.x) as f32,
                        (eh.hit_pos[1] - ent.y) as f32,
                        (eh.hit_pos[2] - ent.z) as f32,
                    )
                } else {
                    (0.0, 0.5, 0.0)
                };
                let _ = self.client.send(ClientPacket::UseEntityAt {
                    target_id: eid,
                    hit_x: hit_dx,
                    hit_y: hit_dy,
                    hit_z: hit_dz,
                });
                let _ = self.client.send(ClientPacket::UseEntity {
                    target_id: eid,
                    action: 0,
                });
            } else if let Some(hit) = block_hit
                && self.world_border_contains_block(hit.pos)
            {
                let hit_fx = (hit.hit_pos[0] - hit.pos.x as f64).clamp(0.0, 1.0) as f32;
                let hit_fy = (hit.hit_pos[1] - hit.pos.y as f64).clamp(0.0, 1.0) as f32;
                let hit_fz = (hit.hit_pos[2] - hit.pos.z as f64).clamp(0.0, 1.0) as f32;
                let _ = self.client.send(ClientPacket::PlayerBlockPlacementStack {
                    pos: hit.pos,
                    face: hit.face as i8,
                    held_item: None,
                    cursor_x: (hit_fx * 16.0).clamp(0.0, 16.0) as u8,
                    cursor_y: (hit_fy * 16.0).clamp(0.0, 16.0) as u8,
                    cursor_z: (hit_fz * 16.0).clamp(0.0, 16.0) as u8,
                });
            }
            return;
        }
        self.sync_current_play_item();
        self.right_click_delay = 4;

        let held_id_pre = self
            .inventory
            .held_item()
            .map(|s| s.item_id)
            .unwrap_or(-1);

        // 1. Entity right-click (`Minecraft.rightClickMouse`: C02 INTERACT_AT=2 with exact ray hit offset;
        //    ArmorStand consumes `INTERACT_AT` alone; other entities follow with `C02 INTERACT=0`,
        //    only consuming the click for genuinely interactive mobs/vehicles/items so swords/rods/food
        //    fall through on Squid, IronGolem, SnowMan, and unsaddled passive animals!)
        if let Some(eh) = entity_hit {
            let eid = eh.entity_id;
            let (hit_dx, hit_dy, hit_dz, is_armor_stand, consumes_click, cmd_minecart_pos) =
                if let Some(ent) = self.entities.get(eid) {
                    let ext_click = self.extended_entities.state(eid);
                    let is_as = matches!(ent.kind, EntityKind::Object(78));
                    let cmd_mc = (matches!(ent.kind, EntityKind::Object(10))
                        && ent.object_data == 6
                        && self.gamemode == 1)
                        .then(|| {
                            BlockPos::new(
                                ent.x.floor() as i32,
                                ent.y.floor() as i32,
                                ent.z.floor() as i32,
                            )
                        });
                    let is_interactive = (matches!(ent.kind, EntityKind::Mob(_))
                        && (matches!(held_id_pre, 420 | 421)
                            || self.leashed_entities.get(&eid) == Some(&self.self_entity_id)))
                        || match ent.kind {
                            EntityKind::Mob(120)
                            | EntityKind::Object(1 | 71 | 77 | 78) => true,
                            // Vanilla 1.8.9 `EntityMinecart`: TNT (`3`) & Spawner (`4`) do NOT override
                            // `interactFirst` (return false), whereas Rideable/Chest/Furnace/Hopper/CommandBlock do!
                            EntityKind::Object(10) => !matches!(ent.object_data, 3 | 4),
                            EntityKind::Mob(54) => held_id_pre == 322,
                            EntityKind::Mob(95) => {
                                if let Some(w) = ext_click.and_then(|s| s.wolf()) {
                                    if w.tamed {
                                        self.matches_local_owner(w.owner.as_deref())
                                            || matches!(
                                                held_id_pre,
                                                319 | 320 | 351 | 363..=367 | 411..=413 | 423 | 424
                                            )
                                    } else {
                                        held_id_pre == 352 // Bone
                                    }
                                } else {
                                    true
                                }
                            }
                            EntityKind::Mob(98) => {
                                if let Some(o) = ext_click.and_then(|s| s.ocelot()) {
                                    if o.tamed {
                                        self.matches_local_owner(o.owner.as_deref())
                                            || held_id_pre == 349
                                    } else {
                                        held_id_pre == 349 // Raw fish
                                    }
                                } else {
                                    true
                                }
                            }
                            EntityKind::Mob(100) => {
                                if let Some(h) = ext_click.and_then(|s| s.horse()) {
                                    h.is_tamed()
                                        || self.matches_local_owner(h.owner.as_deref())
                                        || !ent.is_baby
                                        || matches!(
                                            held_id_pre,
                                            54 | 170
                                                | 260
                                                | 296
                                                | 322
                                                | 329
                                                | 353
                                                | 396
                                                | 417..=420
                                        )
                                } else {
                                    true
                                }
                            }
                            EntityKind::Mob(90) => {
                                ext_click
                                    .and_then(|s| s.pig())
                                    .is_some_and(|p| p.saddled)
                                    || self.saddled_pigs.contains(&eid)
                                    || matches!(held_id_pre, 329 | 391)
                            }
                            EntityKind::Mob(91) => matches!(held_id_pre, 296 | 351 | 359),
                            EntityKind::Mob(92) => matches!(held_id_pre, 296 | 325),
                            EntityKind::Mob(96) => matches!(held_id_pre, 281 | 296 | 325 | 359),
                            EntityKind::Mob(93) => matches!(held_id_pre, 295 | 361 | 362 | 372),
                            EntityKind::Mob(101) => matches!(held_id_pre, 37 | 391 | 396),
                            _ => false,
                        };
                    (
                        (eh.hit_pos[0] - ent.x) as f32,
                        (eh.hit_pos[1] - ent.y) as f32,
                        (eh.hit_pos[2] - ent.z) as f32,
                        is_as,
                        is_interactive,
                        cmd_mc,
                    )
                } else {
                    (0.0, 0.5, 0.0, false, false, None)
                };
            let _ = self.client.send(ClientPacket::UseEntityAt {
                target_id: eid,
                hit_x: hit_dx,
                hit_y: hit_dy,
                hit_z: hit_dz,
            });
            if !is_armor_stand {
                let _ = self.client.send(ClientPacket::UseEntity {
                    target_id: eid,
                    action: 0, // INTERACT
                });
            }
            if let Some(mc_pos) = cmd_minecart_pos {
                let mut cmd_state = CommandBlockScreenState::default();
                if let Some(mc) = self.extended_entities.state(eid).and_then(|s| s.minecart()) {
                    cmd_state.command_field.set_text(&mc.command);
                    cmd_state.previous_output = mc.last_output.clone();
                }
                self.command_block_screen = Some((mc_pos, cmd_state));
            }
            if consumes_click {
                return;
            }
        }

        let held_id = self
            .inventory
            .held_item()
            .map(|s| s.item_id)
            .unwrap_or(-1);

        // Placeable items exclude Water/Lava Buckets (326/327), Boat (333), and Lily Pad (111), which use C08(face=255) onItemRightClick!
        let is_placeable_item = ((1..=255).contains(&held_id) && held_id != 111)
            || matches!(
                held_id,
                259 | 287
                    | 290..=295
                    | 321
                    | 323
                    | 324
                    | 328
                    | 330
                    | 331
                    | 338
                    | 342
                    | 343
                    | 351
                    | 354
                    | 355
                    | 356
                    | 361
                    | 362
                    | 372
                    | 379
                    | 380
                    | 383
                    | 385
                    | 389
                    | 390
                    | 391
                    | 392
                    | 397
                    | 401
                    | 404
                    | 407
                    | 408
                    | 416
                    | 420
                    | 422
                    | 425
                    | 427..=431
            );

        let mut handled_block = false;
        if let Some(hit) = block_hit
            && self.world_border_contains_block(hit.pos)
        {
            // Vanilla 1.8.9 Creative Command Block (`137`) right-click opens `GuiCommandBlock` (preserving saved command!)
            let hit_block_id = blocks::block_id(world.get_block(hit.pos.x, hit.pos.y, hit.pos.z));
            if hit_block_id == 137 && self.gamemode == 1 && !(self.physics.sneaking && held_id > 0) {
                let mut cmd_state = CommandBlockScreenState::default();
                if let Some(existing) = self.tile_entities.get_command_block(hit.pos) {
                    cmd_state.command_field.set_text(&existing.command);
                    cmd_state.previous_output = existing.last_output.clone();
                    cmd_state.track_output = existing.track_output;
                }
                self.command_block_screen = Some((hit.pos, cmd_state));
                let cx = (((hit.hit_pos[0] - hit.pos.x as f64).clamp(0.0, 1.0) * 16.0) as i32)
                    .clamp(0, 16) as u8;
                let cy = (((hit.hit_pos[1] - hit.pos.y as f64).clamp(0.0, 1.0) * 16.0) as i32)
                    .clamp(0, 16) as u8;
                let cz = (((hit.hit_pos[2] - hit.pos.z as f64).clamp(0.0, 1.0) * 16.0) as i32)
                    .clamp(0, 16) as u8;
                let _ = self.client.send(ClientPacket::PlayerBlockPlacementStack {
                    pos: hit.pos,
                    face: hit.face as i8,
                    held_item: self.inventory.held_item().cloned(),
                    cursor_x: cx,
                    cursor_y: cy,
                    cursor_z: cz,
                });
                self.trigger_arm_swing();
                return;
            }
            let can_eat_cake = self.food < 20 && self.gamemode != 1;
            let held_dmg_interact = self.inventory.held_item().map(|s| s.damage).unwrap_or(0);
            let interact = apply_block_interaction_with_player_state(
                world,
                hit.pos,
                self.physics.sneaking,
                held_id,
                held_dmg_interact,
                self.physics.yaw,
                can_eat_cake,
            );
            // Exact vanilla `BlockDoor`/`BlockTrapDoor`/`BlockFenceGate`: server sends `S28`
            // `1003`/`1006` via `allNearExcept(actor)`, so the actor plays the door sound locally!
            if matches!(
                interact,
                BlockInteraction::ToggleDoor
                    | BlockInteraction::ToggleTrapdoor
                    | BlockInteraction::ToggleFenceGate
            ) {
                let check_pos = if matches!(interact, BlockInteraction::ToggleDoor)
                    && (blocks::meta(world.get_block(hit.pos.x, hit.pos.y, hit.pos.z)) & 0x08) != 0
                {
                    BlockPos::new(hit.pos.x, hit.pos.y - 1, hit.pos.z)
                } else {
                    hit.pos
                };
                let now_open =
                    (blocks::meta(world.get_block(check_pos.x, check_pos.y, check_pos.z)) & 0x04)
                        != 0;
                let sound_ev = if now_open {
                    "random.door_open"
                } else {
                    "random.door_close"
                };
                let pitch = self.world_event_rng.next_float() * 0.1 + 0.9;
                self.audio.play_sound_event(
                    sound_ev,
                    SoundCategory::Blocks,
                    Some([
                        hit.pos.x as f64 + 0.5,
                        hit.pos.y as f64 + 0.5,
                        hit.pos.z as f64 + 0.5,
                    ]),
                    1.0,
                    pitch,
                );
            }
            let is_block_activation = !matches!(interact, BlockInteraction::PlaceBlock);
            if is_block_activation || is_placeable_item {
                let hit_fx = (hit.hit_pos[0] - hit.pos.x as f64).clamp(0.0, 1.0) as f32;
                let hit_fy = (hit.hit_pos[1] - hit.pos.y as f64).clamp(0.0, 1.0) as f32;
                let hit_fz = (hit.hit_pos[2] - hit.pos.z as f64).clamp(0.0, 1.0) as f32;
                // Vanilla `C08PacketPlayerBlockPlacement.writePacketData`: `(int)(facing * 16.0F)` (`0..=16`)!
                let cx = (hit_fx * 16.0).clamp(0.0, 16.0) as u8;
                let cy = (hit_fy * 16.0).clamp(0.0, 16.0) as u8;
                let cz = (hit_fz * 16.0).clamp(0.0, 16.0) as u8;
                let n = hit.face.normal();
                let hit_replaceable = is_replaceable_at(world, hit.pos);
                let target_bpos = if hit_replaceable {
                    hit.pos
                } else {
                    BlockPos::new(hit.pos.x + n[0], hit.pos.y + n[1], hit.pos.z + n[2])
                };

                let mut predicted_place = None;
                let mut skip_block_place = false;

                // Vanilla `ItemBlock.onItemUse`: only `ItemBlock` (`1..=255`, excluding LilyPad `111`) aborts
                // placement before sending `C08` on replaceability/entity-collision/Adventure-CanPlaceOn failure,
                // and falls through to `sendUseItem` (`skip_block_place = true`) rather than returning early!
                let is_item_block = (1..=255).contains(&held_id) && held_id != 111;
                let can_place_here = self.capabilities.allow_edit
                    || self
                        .inventory
                        .held_item()
                        .is_some_and(|st| st.can_place_on_block(hit_block_id));
                if !is_block_activation && is_placeable_item && !can_place_here {
                    if is_item_block {
                        skip_block_place = true;
                    }
                } else if !is_block_activation && is_placeable_item {
                    let held_dmg = self.inventory.held_item().map(|s| s.damage).unwrap_or(0);
                    let eye_h = if self.physics.is_sneaking() { 1.54 } else { 1.62 };
                    let eye_pos = [
                        self.physics.pos_x,
                        self.physics.pos_y + eye_h,
                        self.physics.pos_z,
                    ];
                    if let Some(placed) = compute_placement_state_with_clicked_pos(
                        held_id,
                        held_dmg,
                        hit.face,
                        [hit_fx, hit_fy, hit_fz],
                        self.physics.yaw,
                        self.physics.pitch,
                        Some(eye_pos),
                        world,
                        hit.pos,
                        target_bpos,
                    ) {
                        // Verify target position is replaceable unless merging double-slab/snow onto hit.pos or target_bpos,
                        // or placing an Anvil (145) onto a `Material.circuits` block (`World.java:2043-2045`).
                        let target_existing = world.get_block(
                            placed.primary.pos.x,
                            placed.primary.pos.y,
                            placed.primary.pos.z,
                        );
                        let merging_in_place = (placed.primary.pos == hit.pos && !hit_replaceable)
                            || (matches!(blocks::block_id(placed.primary.state), 43 | 78 | 125 | 181)
                                && matches!(
                                    blocks::block_id(target_existing),
                                    44 | 78 | 126 | 182
                                ));
                        let anvil_on_circuits = blocks::block_id(placed.primary.state) == 145
                            && valkyria_world::interactions::is_material_circuits(target_existing);
                        if !merging_in_place
                            && !anvil_on_circuits
                            && !is_replaceable_at(world, placed.primary.pos)
                        {
                            if is_item_block {
                                skip_block_place = true;
                            }
                        } else {
                            let ppos = placed.primary.pos;
                            let pstate = placed.primary.state;
                            let pbid = blocks::block_id(pstate);
                            // Vanilla: ItemDoor & ItemBed do NOT run entity AABB collision check
                            let check_entity_col = !matches!(pbid, 26 | 64 | 71 | 193..=197);
                            let mut blocked_by_entity = false;
                            if check_entity_col {
                                let mut entity_aabbs = Vec::with_capacity(1 + self.entities.len());
                                entity_aabbs.push((
                                    [
                                        self.physics.pos_x - 0.3,
                                        self.physics.pos_y,
                                        self.physics.pos_z - 0.3,
                                    ],
                                    [
                                        self.physics.pos_x + 0.3,
                                        self.physics.pos_y + 1.8,
                                        self.physics.pos_z + 0.3,
                                    ],
                                ));
                                for (_, ent) in self.entities.iter() {
                                    if ent.id == self.self_entity_id {
                                        continue;
                                    }
                                    if matches!(
                                        ent.kind,
                                        EntityKind::Player { .. }
                                            | EntityKind::Mob(_)
                                            | EntityKind::Object(1 | 10 | 50 | 51 | 78)
                                    ) {
                                        let hw = (ent.width * 0.5) as f64;
                                        entity_aabbs.push((
                                            [ent.x - hw, ent.y, ent.z - hw],
                                            [ent.x + hw, ent.y + ent.height as f64, ent.z + hw],
                                        ));
                                    }
                                }
                                if placement_collides_entities(
                                    ppos,
                                    pbid,
                                    blocks::meta(pstate),
                                    world,
                                    &entity_aabbs,
                                ) {
                                    blocked_by_entity = true;
                                }
                            }
                            if blocked_by_entity {
                                if is_item_block {
                                    skip_block_place = true;
                                }
                            } else {
                                predicted_place = Some(placed);
                            }
                        }
                    } else if is_item_block {
                        // Exact vanilla `PlayerControllerMP.java:288-310`: only `ItemBlock` aborts
                        // before sending `C08`; `ItemSeedFood` (Carrot 391 / Potato 392) sends
                        // `C08(hitPos, face)` first and then falls through to `sendUseItem`!
                        skip_block_place = true;
                    }
                }

                if !skip_block_place {
                    // Block placement sound is broadcast by the server via `S29` to all players —
                    // do not double-play `play_block_place` locally!
                    // CRITICAL: Clone `held_stack` BEFORE Survival decrement so the last block in a stack
                    // still sends `Some(held_stack)` on C08 instead of `None`!
                    let held_stack = self.inventory.held_item().cloned();
                    // Client-side immediate block prediction (`apply_placement`) for zero-latency pillaring/speedbridging!
                    if let Some(ref placed) = predicted_place {
                        apply_placement(world, placed);
                        relight_at(
                            world,
                            placed.primary.pos.x,
                            placed.primary.pos.y,
                            placed.primary.pos.z,
                        );
                        if let Some(sec) = placed.secondary {
                            relight_at(world, sec.pos.x, sec.pos.y, sec.pos.z);
                        }
                        if self.gamemode != 1 {
                            let hb_idx = 36 + (self.inventory.selected_hotbar.min(8) as usize);
                            if let Some(slot) = self.inventory.slots.get_mut(hb_idx)
                                && let Some(st) = slot
                            {
                                if st.count > 1 {
                                    st.count -= 1;
                                } else {
                                    *slot = None;
                                }
                            }
                        }
                    } else if matches!(interact, BlockInteraction::InsertEnderEye) {
                        relight_at(world, hit.pos.x, hit.pos.y, hit.pos.z);
                        if self.gamemode != 1 {
                            let hb_idx = 36 + (self.inventory.selected_hotbar.min(8) as usize);
                            if let Some(slot) = self.inventory.slots.get_mut(hb_idx)
                                && let Some(st) = slot
                            {
                                if st.count > 1 {
                                    st.count -= 1;
                                } else {
                                    *slot = None;
                                }
                            }
                        }
                    }
                    // Vanilla `Minecraft.rightClickMouse` (`Minecraft.java:1220-1234`): send C08 FIRST,
                    // then swing ONLY if block activation or `onItemUse` actually succeeded (never on failed
                    // Stone right-clicks with Seeds/Carrot/Potato/Hoe/Dye!), and reset `equip_progress` on placement.
                    let _ = self.client.send(ClientPacket::PlayerBlockPlacementStack {
                        pos: hit.pos,
                        face: hit.face as i8,
                        held_item: held_stack,
                        cursor_x: cx,
                        cursor_y: cy,
                        cursor_z: cz,
                    });
                    let server_only_use_succeeded = predicted_place.is_none()
                        && match held_id {
                            259 | 385 => true, // flint_and_steel / fire_charge
                            290..=294 => matches!(hit_block_id, 2 | 3), // hoe on grass/dirt
                            351 => {
                                let dmg = self.inventory.held_item().map(|s| s.damage).unwrap_or(0);
                                dmg == 15 // bone_meal
                            }
                            321 | 383 | 389 | 401 | 416 => true, // painting, spawn egg, item frame, firework, armor stand
                            328 | 342 | 343 | 407 | 408 | 422 => {
                                matches!(hit_block_id, 27 | 28 | 66 | 157)
                            }
                            420 => matches!(hit_block_id, 85 | 113 | 188..=192), // lead on fence
                            _ => false,
                        };
                    let right_click_succeeded = (is_block_activation
                        && !matches!(interact, BlockInteraction::Blocked))
                        || predicted_place.is_some()
                        || server_only_use_succeeded;
                    if right_click_succeeded {
                        self.trigger_arm_swing();
                    }
                    if predicted_place.is_some()
                        || matches!(interact, BlockInteraction::InsertEnderEye)
                        || (self.gamemode == 1 && right_click_succeeded && held_id > 0)
                    {
                        self.equip_progress = 0.0;
                    }
                    // Carrot/Potato (391/392) when not placed on farmland falls through to eating!
                    handled_block = !(matches!(held_id, 391 | 392) && predicted_place.is_none());
                }
            } else {
                // Exact vanilla `PlayerControllerMP.onPlayerRightClick` (`PlayerControllerMP.java:296`):
                // ALWAYS send `C08` on non-interactive blocks (Signs, Stone, server NPC/clickable blocks),
                // then fall through (`handled_block = false`) to item right-click!
                let hit_fx = (hit.hit_pos[0] - hit.pos.x as f64).clamp(0.0, 1.0) as f32;
                let hit_fy = (hit.hit_pos[1] - hit.pos.y as f64).clamp(0.0, 1.0) as f32;
                let hit_fz = (hit.hit_pos[2] - hit.pos.z as f64).clamp(0.0, 1.0) as f32;
                let cx = (hit_fx * 16.0).clamp(0.0, 16.0) as u8;
                let cy = (hit_fy * 16.0).clamp(0.0, 16.0) as u8;
                let cz = (hit_fz * 16.0).clamp(0.0, 16.0) as u8;
                let _ = self.client.send(ClientPacket::PlayerBlockPlacementStack {
                    pos: hit.pos,
                    face: hit.face as i8,
                    held_item: self.inventory.held_item().cloned(),
                    cursor_x: cx,
                    cursor_y: cy,
                    cursor_z: cz,
                });
                // Exact vanilla `Minecraft.rightClickMouse` (`Minecraft.java:1232-1234`):
                // right-clicking a block in Creative mode with any held item (Water/Lava Bucket,
                // Splash Potion, Snowball, Egg, etc.) triggers `itemRenderer.resetEquippedProgress()`!
                if self.gamemode == 1 && held_id > 0 {
                    self.equip_progress = 0.0;
                }
            }
        }

        // 2. Fall through to item right-click (food, potions, bow, sword block, snowballs, eggs,
        //    ender pearls, splash potions, XP bottles, fishing rod, buckets, boats, lily pads, books) even when aiming at a block!
        if !handled_block
            && let Some(held_use) = self.held_item_for_use()
        {
            // Exact vanilla 1.8.9 `ItemEnderEye.onItemRightClick` (`ItemEnderEye.java:109-134`):
            // Throw Eye of Ender toward nearest Stronghold: send ONLY `C08(-1,-1,-1, face=-1)` —
            // server validates Stronghold existence, spawns `S0E(72)`, plays `random.bow`, and syncs `S2F`!
            if held_use.item_id == 381 {
                let held_stack = self.inventory.held_item().cloned();
                let _ = self.client.send(ClientPacket::PlayerBlockPlacementStack {
                    pos: BlockPos::new(-1, -1, -1),
                    face: -1,
                    held_item: held_stack,
                    cursor_x: 0,
                    cursor_y: 0,
                    cursor_z: 0,
                });
                self.equip_progress = 0.0;
                return;
            }
            if held_use.item_id == 386 || held_use.item_id == 387 {
                // Exact vanilla `PlayerControllerMP.sendUseItem` (`319`) + `ItemWritableBook.java:15-19`:
                // ALWAYS send `C08(-1,-1,-1, face=-1)` for BOTH Book & Quill (`386`) and Written Book (`387`)!
                let _ = self.client.send(ClientPacket::PlayerBlockPlacementStack {
                    pos: BlockPos::new(-1, -1, -1),
                    face: -1,
                    held_item: self.inventory.held_item().cloned(),
                    cursor_x: 0,
                    cursor_y: 0,
                    cursor_z: 0,
                });
                let held_nbt = self.inventory.held_item().and_then(|s| s.nbt.as_ref());
                let pages: Vec<String> = held_nbt
                    .and_then(|c| c.get("pages"))
                    .and_then(|t| match t {
                        valkyria_nbt::NbtTag::List(items) => Some(
                            items
                                .iter()
                                .filter_map(|it| match it {
                                    valkyria_nbt::NbtTag::String(s) => Some(s.clone()),
                                    _ => None,
                                })
                                .collect(),
                        ),
                        _ => None,
                    })
                    .unwrap_or_default();
                if held_use.item_id == 386 {
                    self.book_screen = Some(BookScreenState::new_unsigned(
                        self.username.clone(),
                        pages,
                    ));
                } else {
                    let title = held_nbt
                        .and_then(|c| c.get("title"))
                        .and_then(|t| match t {
                            valkyria_nbt::NbtTag::String(s) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| "Written Book".to_owned());
                    let author = held_nbt
                        .and_then(|c| c.get("author"))
                        .and_then(|t| match t {
                            valkyria_nbt::NbtTag::String(s) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| self.username.clone());
                    self.book_screen = Some(BookScreenState::open_written_json(
                        title,
                        author,
                        &pages,
                    ));
                }
                return;
            }
            let ctx = self.player_use_context();
            let ray_world = ClientWorldRaycast(world);
            let out = self
                .usable_items
                .on_right_click_item(held_use, &ctx, &ray_world);
            if out.packets.is_empty() {
                let held_stack = self.inventory.held_item().cloned();
                let _ = self.client.send(ClientPacket::PlayerBlockPlacementStack {
                    pos: BlockPos::new(-1, -1, -1),
                    face: -1,
                    held_item: held_stack,
                    cursor_x: 0,
                    cursor_y: 0,
                    cursor_z: 0,
                });
            } else {
                self.apply_item_use_output(out);
            }
        }
    }

    pub fn refresh_held_item_tooltip(&mut self) {
        if let Some(st) = self.inventory.held_item() {
            let label = st
                .display_name()
                .map(|s| format!("§o{s}"))
                .or_else(|| {
                    vanilla_item_display_name(st.item_id.max(0) as u16, st.damage.max(0) as u16)
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| item_name(st.item_id).to_owned());
            self.titles.show_held_item(label);
        } else {
            // Exact GuiIngame.java:782: switching to an empty hand immediately clears remainingHighlightTicks = 0.
            self.titles.show_held_item("");
        }
    }

    /// Exact vanilla `PlayerControllerMP.syncCurrentPlayItem()`: emits `C09PacketHeldItemChange`
    /// only once per tick or immediately before an interaction packet when the selected hotbar differs.
    pub fn sync_current_play_item(&mut self) {
        let cur = self.inventory.selected_hotbar.min(8);
        if cur != self.last_synced_hotbar {
            self.last_synced_hotbar = cur;
            let _ = self.client.send(ClientPacket::HeldItemChange(cur as i16));
        }
    }

    pub fn select_hotbar(&mut self, slot: u8) {
        let s = slot.min(8);
        if self.inventory.selected_hotbar != s {
            self.inventory.select_hotbar(s);
            // The input tick must still see the previous item's use state.
            if self.inventory.held_item().is_none_or(|st| st.item_id != 346) {
                self.local_fishing_bobber_id = None;
                self.usable_items.set_fishing_bobber_active(false);
            }
            self.refresh_held_item_tooltip();
        }
    }

    pub fn scroll_hotbar(&mut self, delta: i32) {
        if delta != 0 {
            self.inventory.scroll_hotbar(delta);
            // The input tick must still see the previous item's use state.
            if self.inventory.held_item().is_none_or(|st| st.item_id != 346) {
                self.local_fishing_bobber_id = None;
                self.usable_items.set_fishing_bobber_active(false);
            }
            self.refresh_held_item_tooltip();
        }
    }

    /// Exact vanilla 1.8.9 `EntityRenderer.orientCamera` sleeping branch (`EntityRenderer.java:491-505, 555-565`):
    /// `eyeHeight` (`0.2`) + `1.0` minus `translate(0, +0.3, 0)` places the camera at `posY + 0.9`,
    /// cancels player yaw/pitch rotations, and rotates solely by `BlockBed.FACING.getHorizontalIndex() * 90°`.
    pub fn sleeping_camera_pose(&self, world: &ClientWorld, sp: [f64; 3]) -> ([f64; 3], f32, f32) {
        let cam_pos = [sp[0], sp[1] + 0.9, sp[2]];
        let feet_pos = BlockPos::new(
            sp[0].floor() as i32,
            sp[1].floor() as i32,
            sp[2].floor() as i32,
        );
        let state = {
            let s = world.get_block(feet_pos.x, feet_pos.y, feet_pos.z);
            if blocks::block_id(s) == 26 {
                s
            } else if let Some(bed_pos) = self.sleep_bed_pos {
                world.get_block(bed_pos.x, bed_pos.y, bed_pos.z)
            } else {
                0
            }
        };
        let horiz = if blocks::block_id(state) == 26 {
            (state & 3) as f32
        } else {
            0.0
        };
        (cam_pos, horiz * 90.0 - 180.0, 0.0)
    }

    pub fn drop_held_item(&mut self, drop_stack: bool) {
        if self.gamemode == 3 || self.usable_items.is_using_item() {
            return;
        }
        self.sync_current_play_item();
        let status = if drop_stack { 3 } else { 4 };
        let _ = self.client.send(ClientPacket::PlayerDigging {
            status,
            pos: BlockPos::new(0, 0, 0),
            face: 0,
        });
    }

    pub fn handle_death_click(&mut self, resolution: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) {
        if self.is_hardcore {
            // Exact vanilla `GuiGameOver.java:14-19`: single Hardcore button at `(sw/2 - 100, sh/4 + 96, 200, 20)`.
            if death_hardcore_action_at(resolution, self.death_screen_ticks, mouse_x_px, mouse_y_px).is_some() {
                self.audio.play_ui_click();
                if self.is_singleplayer {
                    self.delete_world_requested = true;
                }
                self.quit_requested = true;
            }
            return;
        }
        if let Some(action) = death_action_at_ex(resolution, self.death_screen_ticks, mouse_x_px, mouse_y_px) {
            self.audio.play_ui_click();
            match action {
                DeathAction::Respawn => {
                    let _ = self.client.send(ClientPacket::ClientStatus(0));
                    self.dead_screen = false;
                    self.death_screen_ticks = 0;
                    self.death_message = None;
                }
                DeathAction::TitleScreen => {
                    self.quit_requested = true;
                }
            }
        }
    }

}
