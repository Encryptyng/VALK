use std::collections::HashSet;
use std::fs::File;
use std::path::Path;

use valkyria_core::BlockPos;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag, read_gzip_nbt, write_gzip_nbt};
use valkyria_region::anvil_writer::{atomic_write_file, item_stack_from_nbt, item_stack_to_nbt};

use super::mca_io::{
    parse_active_effects, parse_mca_items, parse_villager_offers, serialize_active_effects,
    serialize_tile_items, serialize_villager_offers,
};
use crate::*;

impl ServerWorld {
    /// Load persisted TileEntities (container inventories, furnaces, brewing stands, beacons,
    /// jukeboxes, signs, command blocks, note blocks, daylight detectors, hoppers), scoreboards,
    /// world border, live mobs, hanging entities, and vanilla `<save_dir>/data/map_*.dat` maps.
    pub(crate) fn load_world_extra_state(&mut self) {
        let Some(dir) = self.save_dir.clone() else {
            return;
        };
        // Always load vanilla `<save_dir>/data/idcounts.dat` + `map_<id>.dat` even when `world_state.dat` does not exist!
        self.load_saved_maps(&dir);

        let state_path = dir.join("world_state.dat");
        if !state_path.is_file() {
            return;
        }
        let Ok(file) = File::open(&state_path) else {
            return;
        };
        let Ok(root) = read_gzip_nbt(BufReader::new(file)) else {
            return;
        };

        // 1. Tile inventories (chests, furnaces, hoppers, brewing stands, dispensers, droppers)
        if let Some(invs) = root.get_list("TileInventories") {
            for tag in invs {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                let size = c.get_int("size").unwrap_or(27).clamp(1, 54) as usize;
                let mut slots = vec![None; size];
                if let Some(items) = c.get_list("Items") {
                    for itag in items {
                        let NbtTag::Compound(ic) = itag else { continue };
                        let Some(slot_idx) = ic.get_byte("Slot").map(|b| b as usize) else {
                            continue;
                        };
                        let Some(item_id) = ic.get_short("id") else {
                            continue;
                        };
                        let count = ic.get_byte("Count").unwrap_or(1).max(1) as u8;
                        let damage = ic.get_short("Damage").unwrap_or(0);
                        let nbt = ic.get_compound("tag").cloned();
                        if slot_idx < slots.len() {
                            let mut st = ItemStack::new(item_id, count, damage);
                            st.nbt = nbt;
                            slots[slot_idx] = Some(st);
                        }
                    }
                }
                let key = (dim, BlockPos::new(x, y, z));
                self.tile_inventories.insert(key, slots);
                self.populated_structure_containers.insert(key);
            }
        }

        // 2. Furnaces
        if let Some(list) = root.get_list("Furnaces") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                self.furnaces.insert(
                    (dim, BlockPos::new(x, y, z)),
                    FurnaceState {
                        burn_time: c.get_short("BurnTime").unwrap_or(0),
                        burn_duration: c.get_short("BurnDuration").unwrap_or(0),
                        cook_time: c.get_short("CookTime").unwrap_or(0),
                        total_cook_time: c.get_short("TotalCookTime").unwrap_or(200),
                    },
                );
            }
        }

        // 3. Brewing stands
        if let Some(list) = root.get_list("BrewingStands") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                self.brewing_stands.insert(
                    (dim, BlockPos::new(x, y, z)),
                    BrewingStandState {
                        brew_time: c.get_short("BrewTime").unwrap_or(0),
                        ingredient_id: c.get_short("IngredientId").unwrap_or(0),
                    },
                );
            }
        }

        // 4. Beacons
        if let Some(list) = root.get_list("Beacons") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                self.beacons.insert(
                    (dim, BlockPos::new(x, y, z)),
                    BeaconState {
                        levels: c.get_short("Levels").unwrap_or(0),
                        primary: c.get_int("Primary").unwrap_or(0),
                        secondary: c.get_int("Secondary").unwrap_or(0),
                    },
                );
            }
        }

        // 5. Jukeboxes
        if let Some(list) = root.get_list("Jukeboxes") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z), Some(rec)) = (
                    c.get_int("x"),
                    c.get_int("y"),
                    c.get_int("z"),
                    c.get_short("Record"),
                ) else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                self.jukeboxes.insert((dim, BlockPos::new(x, y, z)), rec);
            }
        }

        // 6. Signs
        if let Some(list) = root.get_list("Signs") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                let lines = [
                    c.get_string("Text1").unwrap_or("").to_string(),
                    c.get_string("Text2").unwrap_or("").to_string(),
                    c.get_string("Text3").unwrap_or("").to_string(),
                    c.get_string("Text4").unwrap_or("").to_string(),
                ];
                self.sign_lines.insert((dim, BlockPos::new(x, y, z)), lines);
            }
        }

        // 7. Command Blocks
        if let Some(list) = root.get_list("CommandBlocks") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                let cmd = c.get_string("Command").unwrap_or("").to_string();
                let track = c.get_bool("TrackOutput").unwrap_or(true);
                self.command_blocks
                    .insert((dim, BlockPos::new(x, y, z)), (cmd, track));
            }
        }

        // 8. Note Blocks
        if let Some(list) = root.get_list("NoteBlocks") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z), Some(note)) = (
                    c.get_int("x"),
                    c.get_int("y"),
                    c.get_int("z"),
                    c.get_byte("Note"),
                ) else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                self.note_pitches
                    .insert((dim, BlockPos::new(x, y, z)), (note as u8) % 25);
            }
        }

        // 9. Hoppers & Daylight Detectors
        if let Some(list) = root.get_list("Hoppers") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                {
                    let dim = c.get_byte("dim").unwrap_or(0);
                    self.hopper_positions.insert((dim, BlockPos::new(x, y, z)));
                }
            }
        }
        if let Some(list) = root.get_list("DaylightDetectors") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                {
                    let dim = c.get_byte("dim").unwrap_or(0);
                    self.daylight_detectors
                        .insert((dim, BlockPos::new(x, y, z)));
                }
            }
        }
        if let Some(spawned) = root.get_bool("EndDragonSpawned") {
            self.end_dragon_spawned = spawned;
        }
        if let Some(ey) = root.get_int("EndExitPortalY") {
            self.end_exit_portal_y = Some(ey);
        }
        if let Some(list) = root.get_list("EnderCrystals") {
            self.ender_crystals.clear();
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let (Some(x), Some(y), Some(z)) =
                    (c.get_double("x"), c.get_double("y"), c.get_double("z"))
                {
                    let eid = c.get_int("entity_id").unwrap_or_else(|| {
                        let base = self.max_loaded_entity_id().max(10_000);
                        base + 1 + self.ender_crystals.len() as i32
                    });
                    let dim = c.get_int("dim").unwrap_or(1);
                    if eid >= MCA_ENTITY_ID_BASE {
                        self.next_mca_entity_id = self.next_mca_entity_id.max(eid.saturating_add(1));
                    }
                    let dim_i8 = match dim {
                        -1 => -1i8,
                        1 => 1i8,
                        _ => 0i8,
                    };
                    self.state_dat_crystal_chunks.insert((
                        dim_i8,
                        (x.floor() as i32) >> 4,
                        (z.floor() as i32) >> 4,
                    ));
                    self.ender_crystals.push(EnderCrystal {
                        entity_id: eid,
                        dimension: dim,
                        x,
                        y,
                        z,
                    });
                }
            }
        }

        // 10. WorldBorder (preserve any extra fields not present in legacy `world_state.dat`)
        if let Some(wb) = root.get_compound("WorldBorder") {
            if let Some(cx) = wb.get_double("CenterX") {
                self.world_border.center_x = cx;
            }
            if let Some(cz) = wb.get_double("CenterZ") {
                self.world_border.center_z = cz;
            }
            let d = wb
                .get_double("Diameter")
                .unwrap_or(self.world_border.diameter)
                .clamp(1.0, 60_000_000.0);
            let lt = wb
                .get_long("LerpTime")
                .unwrap_or(self.world_border.lerp_remaining_ms)
                .max(0);
            let ltarget = wb
                .get_double("LerpTarget")
                .unwrap_or(if lt > 0 { self.world_border.lerp_target_size } else { d });
            self.world_border.set_transition(d, if lt > 0 { ltarget } else { d }, lt);
            if let Some(db) = wb.get_double("DamageBuffer") {
                self.world_border.damage_buffer = db.max(0.0);
            }
            if let Some(dpb) = wb.get_double("DamagePerBlock") {
                self.world_border.damage_per_block = dpb.max(0.0);
            }
            if let Some(wt) = wb.get_int("WarningTime") {
                self.world_border.warning_time = wt;
            }
            if let Some(wbk) = wb.get_int("WarningBlocks") {
                self.world_border.warning_blocks = wbk;
            }
        }

        // 11. Live Mobs (complete entity & MobExtraState round-trip)
        if let Some(mobs_list) = root.get_list("Mobs") {
            let mut next_entity_id = 10_000i32;
            for tag in mobs_list {
                let NbtTag::Compound(c) = tag else { continue };
                let Some(mob_type) = c.get_byte("mob_type").map(|b| b as u8) else {
                    continue;
                };
                let Some(spec) = mob_spec(mob_type) else {
                    continue;
                };
                let count = if mob_type == 63 { 1 + DRAGON_PARTS } else { 1 };
                let eid = if let Some(saved_eid) = c.get_int("entity_id")
                    && saved_eid > 0
                {
                    if saved_eid >= MCA_ENTITY_ID_BASE {
                        self.next_mca_entity_id =
                            self.next_mca_entity_id.max(saved_eid.saturating_add(count));
                    } else {
                        next_entity_id = next_entity_id.max(saved_eid.saturating_add(count));
                    }
                    saved_eid
                } else {
                    let id = next_entity_id;
                    next_entity_id += count;
                    id
                };
                let x = c.get_double("x").unwrap_or(0.0);
                let y = c.get_double("y").unwrap_or(64.0);
                let z = c.get_double("z").unwrap_or(0.0);
                let yaw = c.get_float("yaw").unwrap_or(0.0);
                let pitch = c.get_float("pitch").unwrap_or(0.0);
                let hp = c.get_float("hp").unwrap_or(spec.max_hp).max(1.0);
                let dim = c.get_int("dim").unwrap_or(0);
                let dim_i8 = match dim {
                    -1 => -1i8,
                    1 => 1i8,
                    _ => 0i8,
                };
                self.state_dat_mob_chunks.insert((
                    dim_i8,
                    (x.floor() as i32) >> 4,
                    (z.floor() as i32) >> 4,
                ));
                let sheep_color = c.get_byte("sheep_color").unwrap_or(0) as u8;
                let sheared = c.get_bool("sheared").unwrap_or(false);
                let is_baby = c.get_bool("is_baby").unwrap_or(false);
                let growth_ticks = c.get_int("growth_ticks").unwrap_or(0);
                let breed_cooldown = c
                    .get_int("breed_cooldown")
                    .unwrap_or(0)
                    .clamp(0, i32::from(u16::MAX)) as u16;
                let in_love_ticks = c
                    .get_int("in_love_ticks")
                    .unwrap_or(0)
                    .clamp(0, i32::from(u16::MAX)) as u16;
                let tamed = c.get_bool("tamed").unwrap_or(false);
                let sitting = c.get_bool("sitting").unwrap_or(false);
                let owner_uuid = c
                    .get_string("owner_uuid")
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let collar_color = c.get_byte("collar_color").unwrap_or(14) as u8;
                let custom_name = c
                    .get_string("custom_name")
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let custom_name_visible = c.get_bool("custom_name_visible").unwrap_or(false);
                let persistent = c
                    .get_bool("persistent")
                    .unwrap_or(tamed || custom_name.is_some());
                let saddled = c.get_bool("saddled").unwrap_or(false);
                let cat_type = c.get_byte("cat_type").unwrap_or(0) as u8;
                let rabbit_type = c.get_byte("rabbit_type").unwrap_or(0) as u8;
                let fire_ticks = c.get_short("fire_ticks").unwrap_or(0);
                let air_ticks = c.get_short("air_ticks").unwrap_or(300);

                let leashed_to_fence = if let Some(lc) = c.get_compound("leash_fence")
                    && let (Some(lx), Some(ly), Some(lz)) =
                        (lc.get_int("x"), lc.get_int("y"), lc.get_int("z"))
                {
                    let fpos = BlockPos::new(lx, ly, lz);
                    let knot_entity_id = if let Some(&existing_knot) =
                        self.leash_knots.get(&(dim_i8, fpos))
                    {
                        existing_knot
                    } else {
                        let new_knot = self.allocate_mca_entity_id();
                        self.leash_knots.insert((dim_i8, fpos), new_knot);
                        new_knot
                    };
                    Some((fpos, knot_entity_id))
                } else {
                    None
                };

                let horse_variant = c.get_int("horse_variant").unwrap_or(0);
                let horse_armor = c.get_int("horse_armor").unwrap_or(0);
                let horse_temper = c.get_int("horse_temper").unwrap_or(0);
                let slime_size = c.get_byte("slime_size").unwrap_or(0) as u8;
                let creeper_charged = c.get_bool("creeper_charged").unwrap_or(false);
                let creeper_max_fuse = c.get_short("creeper_max_fuse").unwrap_or(0);
                let creeper_ignited = c.get_bool("creeper_ignited").unwrap_or(false);
                let wolf_angry = c.get_bool("wolf_angry").unwrap_or(false);
                let is_wither_skeleton = c.get_bool("is_wither_skeleton").unwrap_or(false);
                let skeleton_type_explicit = c.get_bool("skeleton_type_explicit").unwrap_or(false);
                let is_zombie_villager = c.get_bool("is_zombie_villager").unwrap_or(false);
                let conversion_ticks = c.get_int("conversion_ticks").unwrap_or(0);
                let is_elder = c.get_bool("is_elder").unwrap_or(false);
                let player_created = c.get_bool("player_created").unwrap_or(false);
                let pigzombie_anger = c.get_int("pigzombie_anger").unwrap_or(0);
                let villager_career_id = c.get_byte("villager_career_id").unwrap_or(0) as u8;
                let villager_career_level = c.get_byte("villager_career_level").unwrap_or(0) as u8;
                let villager_riches = c.get_int("villager_riches").unwrap_or(0);
                let villager_willing = c.get_bool("villager_willing").unwrap_or(false);
                let villager_offers = c
                    .get_compound("villager_offers")
                    .map(parse_villager_offers)
                    .unwrap_or_default();
                let mut equipment: [Option<ItemStack>; 5] = [None, None, None, None, None];
                let mut has_equipment = false;
                if let Some(eq_list) = c.get_list("equipment") {
                    for (idx, etag) in eq_list.iter().enumerate().take(5) {
                        if let NbtTag::Compound(ec) = etag
                            && let Some(st) = item_stack_from_nbt(ec)
                        {
                            equipment[idx] = Some(st);
                            has_equipment = true;
                        }
                    }
                }
                let drop_chances = c.get_list("drop_chances").and_then(|dc_list| {
                    if dc_list.len() < 5 {
                        return None;
                    }
                    let mut dc = [0.085f32; 5];
                    for (idx, tag) in dc_list.iter().enumerate().take(5) {
                        if let Some(v) = nbt_tag_as_f64(tag) {
                            dc[idx] = v as f32;
                        }
                    }
                    Some(dc)
                });
                let active_effects = c
                    .get_list("active_effects")
                    .map(|l| parse_active_effects(l))
                    .unwrap_or_default();
                let absorption_amount = c
                    .get("absorption_amount")
                    .and_then(nbt_tag_as_f64)
                    .unwrap_or(0.0) as f32;
                let can_pick_up_loot = c.get_bool("can_pick_up_loot").unwrap_or(false);
                let can_break_doors = c.get_bool("can_break_doors").unwrap_or(false);
                let enderman_carried_block = c
                    .get_short("enderman_carried_id")
                    .filter(|&id| id > 0)
                    .map(|id| {
                        (
                            id as u16,
                            c.get_byte("enderman_carried_data").unwrap_or(0) as u8 & 0x0F,
                        )
                    });
                let riding_mob_id = c.get_int("riding_mob_id").filter(|&id| id > 0);
                let spider_climbing = c.get_bool("spider_climbing").unwrap_or(false);
                let is_chicken_jockey = c.get_bool("is_chicken_jockey").unwrap_or(false);

                if let Some(hinv_c) = c.get_compound("horse_inventory") {
                    let hlen = hinv_c.get_int("size").unwrap_or(2).clamp(2, 17) as usize;
                    let slots = parse_mca_items(hinv_c, hlen);
                    self.horse_inventories.insert(eid, slots);
                }

                if horse_variant != 0
                    || horse_armor != 0
                    || horse_temper != 0
                    || slime_size != 0
                    || creeper_charged
                    || creeper_max_fuse != 0
                    || creeper_ignited
                    || wolf_angry
                    || is_wither_skeleton
                    || skeleton_type_explicit
                    || is_zombie_villager
                    || conversion_ticks > 0
                    || is_elder
                    || player_created
                    || pigzombie_anger > 0
                    || villager_career_id != 0
                    || villager_career_level != 0
                    || villager_riches != 0
                    || villager_willing
                    || !villager_offers.is_empty()
                    || has_equipment
                    || drop_chances.is_some()
                    || !active_effects.is_empty()
                    || absorption_amount > 0.0
                    || can_pick_up_loot
                    || can_break_doors
                    || enderman_carried_block.is_some()
                    || riding_mob_id.is_some()
                    || spider_climbing
                    || is_chicken_jockey
                    || matches!(mob_type, 100 | 120)
                {
                    let mob_extra = self.mob_extra.entry(eid).or_default();
                    if mob_type == 100 {
                        mob_extra.horse_attributes = Some(Box::new(HorseAttributes::read(c, hp)));
                    }
                    mob_extra.horse_variant = horse_variant;
                    mob_extra.horse_armor = horse_armor;
                    mob_extra.horse_temper = horse_temper;
                    mob_extra.slime_size = slime_size;
                    mob_extra.creeper_charged = creeper_charged;
                    mob_extra.creeper_max_fuse = creeper_max_fuse;
                    mob_extra.creeper_ignited = creeper_ignited;
                    mob_extra.wolf_angry = wolf_angry;
                    mob_extra.is_wither_skeleton = is_wither_skeleton;
                    mob_extra.skeleton_type_explicit = skeleton_type_explicit;
                    mob_extra.is_zombie_villager = is_zombie_villager;
                    mob_extra.conversion_ticks = conversion_ticks;
                    mob_extra.is_elder = is_elder;
                    mob_extra.player_created = player_created;
                    mob_extra.pigzombie_anger = pigzombie_anger;
                    mob_extra.villager_career_id = villager_career_id;
                    mob_extra.villager_career_level = villager_career_level;
                    mob_extra.villager_riches = villager_riches;
                    mob_extra.villager_willing_to_mate = villager_willing;
                    mob_extra.villager_offers = villager_offers;
                    mob_extra.equipment = equipment;
                    mob_extra.drop_chances = drop_chances;
                    mob_extra.effects = active_effects;
                    mob_extra.absorption_amount = absorption_amount;
                    mob_extra.can_pick_up_loot = can_pick_up_loot;
                    mob_extra.can_break_doors = can_break_doors;
                    mob_extra.enderman_carried_block = enderman_carried_block;
                    mob_extra.riding_mob_id = riding_mob_id;
                    mob_extra.spider_climbing = spider_climbing;
                    mob_extra.is_chicken_jockey = is_chicken_jockey;
                }
                self.mobs.push(ServerMob {
                    entity_id: eid,
                    mob_type,
                    kind: spec.kind,
                    dimension: dim,
                    x,
                    y,
                    z,
                    vx: 0.0,
                    vy: 0.0,
                    vz: 0.0,
                    yaw,
                    pitch,
                    head_yaw: yaw,
                    on_ground: true,
                    hp,
                    hurt_ticks: 0,
                    fire_ticks,
                    attack_cooldown: 0,
                    ai_timer: 40,
                    wander_dir: (0.0, 0.0),
                    panic_ticks: 0,
                    creeper_fuse: 0,
                    sheep_color,
                    sheared,
                    is_baby,
                    growth_ticks,
                    in_love_ticks,
                    breed_cooldown,
                    tamed,
                    sitting,
                    owner_conn_id: None,
                    owner_uuid,
                    collar_color,
                    custom_name,
                    custom_name_visible,
                    persistent,
                    saddled,
                    rider_conn_id: None,
                    boost_ticks: 0,
                    leashed_to_player: None,
                    leashed_to_fence,
                    path: Vec::new(),
                    path_recalc_ticks: 0,
                    last_attacker: None,
                    recently_hit_ticks: 0,
                    age_ticks: 0,
                    dragon: DragonState::for_mob(mob_type, self.config.seed, eid, c.get_bool("NoAI").unwrap_or(false)),
                    dragon_death_ticks: 0,
                    air_ticks,
                    enderman_screaming: false,
                    enderman_target: None,
                    cat_type,
                    rabbit_type,
                    burning_synced: false,
                    net_tracker: MobNetTracker::default(),
                });
            }
        }

        // 12. Preserved vanilla TileEntities (FlowerPots, MobSpawners, Banners, Skulls, Comparators)
        if let Some(list) = root.get_list("FlowerPots") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z), Some(item_id)) = (
                    c.get_int("x"),
                    c.get_int("y"),
                    c.get_int("z"),
                    c.get_short("Item"),
                ) else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                let data = c.get_short("Data").unwrap_or(0);
                if item_id > 0 {
                    self.flower_pots
                        .insert((dim, BlockPos::new(x, y, z)), (item_id, data));
                }
            }
        }
        if let Some(list) = root.get_list("MobSpawners") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                self.mob_spawners.insert(
                    (dim, BlockPos::new(x, y, z)),
                    MobSpawnerState {
                        entity_id: c
                            .get_string("EntityId")
                            .filter(|s| !s.is_empty())
                            .unwrap_or("Pig")
                            .to_string(),
                        delay: c.get_short("Delay").unwrap_or(20),
                        min_spawn_delay: c.get_short("MinSpawnDelay").unwrap_or(200),
                        max_spawn_delay: c.get_short("MaxSpawnDelay").unwrap_or(800),
                        spawn_count: c.get_short("SpawnCount").unwrap_or(4),
                        max_nearby_entities: c.get_short("MaxNearbyEntities").unwrap_or(6),
                        required_player_range: c.get_short("RequiredPlayerRange").unwrap_or(16),
                        spawn_range: c.get_short("SpawnRange").unwrap_or(4),
                        spawn_data: c.get_compound("SpawnData").cloned(),
                        spawn_potentials: c.get_list("SpawnPotentials").map(|l| l.to_vec()),
                    },
                );
            }
        }
        if let Some(list) = root.get_list("Banners") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                self.banners.insert(
                    (dim, BlockPos::new(x, y, z)),
                    BannerState {
                        base_color: c.get_int("Base").unwrap_or(0),
                        patterns: c
                            .get_list("Patterns")
                            .map(|l| l.to_vec())
                            .unwrap_or_default(),
                    },
                );
            }
        }
        if let Some(list) = root.get_list("Skulls") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                self.skulls.insert(
                    (dim, BlockPos::new(x, y, z)),
                    SkullState {
                        skull_type: c.get_byte("SkullType").unwrap_or(0),
                        rot: c.get_byte("Rot").unwrap_or(0),
                        owner: c.get_compound("Owner").cloned(),
                        extra_type: c
                            .get_string("ExtraType")
                            .filter(|s| !s.is_empty())
                            .map(str::to_string),
                    },
                );
            }
        }
        if let Some(list) = root.get_list("Comparators") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(x), Some(y), Some(z)) = (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                else {
                    continue;
                };
                let dim = c.get_byte("dim").unwrap_or(0);
                let sig = c.get_int("OutputSignal").unwrap_or(0).clamp(0, 15) as u8;
                self.comparator_outputs
                    .insert((dim, BlockPos::new(x, y, z)), sig);
            }
        }

        // 13. Hanging Entities (ItemFrames & Paintings)
        if let Some(list) = root.get_list("ItemFrames") {
            self.item_frames.clear();
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(tx), Some(ty), Some(tz)) = (
                    c.get_int("TileX"),
                    c.get_int("TileY"),
                    c.get_int("TileZ"),
                ) else {
                    continue;
                };
                let eid = c.get_int("entity_id").unwrap_or_else(|| {
                    let base = self.max_loaded_entity_id().max(10_000);
                    base + 1 + self.item_frames.len() as i32
                });
                let dim = c.get_int("dim").unwrap_or(0);
                if eid >= MCA_ENTITY_ID_BASE {
                    self.next_mca_entity_id =
                        self.next_mca_entity_id.max(eid.saturating_add(1));
                }
                let dim_i8 = match dim {
                    -1 => -1i8,
                    1 => 1i8,
                    _ => 0i8,
                };
                self.state_dat_item_frame_chunks
                    .insert((dim_i8, tx >> 4, tz >> 4));
                let facing = (c.get_byte("Facing").unwrap_or(0) & 3) as u8;
                let item = c.get_compound("Item").and_then(item_stack_from_nbt);
                let rotation = (c.get_byte("ItemRotation").unwrap_or(0) as u8) % 8;
                let item_drop_chance = c.get_float("ItemDropChance").unwrap_or(1.0);
                self.item_frames.push(ServerItemFrame {
                    entity_id: eid,
                    dimension: dim,
                    hanging_pos: BlockPos::new(tx, ty, tz),
                    facing,
                    item,
                    rotation,
                    item_drop_chance,
                    check_ticks: 0,
                });
            }
        }
        if let Some(list) = root.get_list("Paintings") {
            self.paintings.clear();
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let (Some(tx), Some(ty), Some(tz)) = (
                    c.get_int("TileX"),
                    c.get_int("TileY"),
                    c.get_int("TileZ"),
                ) else {
                    continue;
                };
                let eid = c.get_int("entity_id").unwrap_or_else(|| {
                    let base = self.max_loaded_entity_id().max(10_000);
                    base + 1 + self.paintings.len() as i32
                });
                let dim = c.get_int("dim").unwrap_or(0);
                if eid >= MCA_ENTITY_ID_BASE {
                    self.next_mca_entity_id =
                        self.next_mca_entity_id.max(eid.saturating_add(1));
                }
                let dim_i8 = match dim {
                    -1 => -1i8,
                    1 => 1i8,
                    _ => 0i8,
                };
                self.state_dat_painting_chunks
                    .insert((dim_i8, tx >> 4, tz >> 4));
                let facing = (c.get_byte("Facing").unwrap_or(0) & 3) as u8;
                let raw_motive = c.get_string("Motive").unwrap_or("Kebab");
                let motive = if VANILLA_PAINTING_MOTIVES.contains(&raw_motive) {
                    raw_motive.to_string()
                } else {
                    "Kebab".to_string()
                };
                self.paintings.push(ServerPainting {
                    entity_id: eid,
                    dimension: dim,
                    hanging_pos: BlockPos::new(tx, ty, tz),
                    facing,
                    motive,
                    check_ticks: 0,
                });
            }
        }

        // 14. TE CustomNames, Locks, CommandBlockMeta, JukeboxRecordItems
        if let Some(list) = root.get_list("TileCustomNames") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let (Some(x), Some(y), Some(z), Some(name)) = (
                    c.get_int("x"),
                    c.get_int("y"),
                    c.get_int("z"),
                    c.get_string("CustomName"),
                ) {
                    let dim = c.get_byte("dim").unwrap_or(0);
                    if !name.is_empty() {
                        self.tile_custom_names
                            .insert((dim, BlockPos::new(x, y, z)), name.to_string());
                    }
                }
            }
        }
        if let Some(list) = root.get_list("TileLocks") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let (Some(x), Some(y), Some(z), Some(lock)) = (
                    c.get_int("x"),
                    c.get_int("y"),
                    c.get_int("z"),
                    c.get_string("Lock"),
                ) {
                    let dim = c.get_byte("dim").unwrap_or(0);
                    if !lock.is_empty() {
                        self.tile_locks
                            .insert((dim, BlockPos::new(x, y, z)), lock.to_string());
                    }
                }
            }
        }
        if let Some(list) = root.get_list("CommandBlockMeta") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let (Some(x), Some(y), Some(z)) =
                    (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                {
                    let dim = c.get_byte("dim").unwrap_or(0);
                    let sc = c.get_int("SuccessCount").unwrap_or(0);
                    let lo = c.get_string("LastOutput").unwrap_or("").to_string();
                    self.command_block_meta
                        .insert((dim, BlockPos::new(x, y, z)), (sc, lo));
                }
            }
        }
        if let Some(list) = root.get_list("JukeboxRecordItems") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let (Some(x), Some(y), Some(z)) =
                    (c.get_int("x"), c.get_int("y"), c.get_int("z"))
                    && let Some(rc) = c.get_compound("RecordItem")
                    && let Some(st) = item_stack_from_nbt(rc)
                {
                    let dim = c.get_byte("dim").unwrap_or(0);
                    let key = (dim, BlockPos::new(x, y, z));
                    self.jukeboxes.entry(key).or_insert(st.item_id);
                    self.jukebox_record_items.insert(key, st);
                }
            }
        }

        // 15. Scoreboards & Teams
        if let Some(list) = root.get_list("ScoreboardObjectives") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let Some(name) = c.get_string("Name").filter(|s| !s.is_empty()) {
                    let criteria = c.get_string("Criteria").unwrap_or("dummy").to_string();
                    let display_name = c.get_string("DisplayName").unwrap_or(name).to_string();
                    self.objectives.insert(
                        name.to_string(),
                        ScoreboardObjective {
                            name: name.to_string(),
                            criteria,
                            display_name,
                        },
                    );
                }
            }
        }
        if let Some(list) = root.get_list("ScoreboardScores") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let (Some(entry), Some(obj), Some(val)) = (
                    c.get_string("Entry"),
                    c.get_string("Objective"),
                    c.get_int("Score"),
                ) {
                    self.scores
                        .insert((entry.to_string(), obj.to_string()), val);
                }
            }
        }
        if let Some(ds) = root.get_compound("ScoreboardDisplaySlots") {
            for idx in 0..19 {
                let k = format!("Slot{idx}");
                self.display_slots[idx] = ds
                    .get_string(&k)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
        }
        if let Some(list) = root.get_list("ScoreboardTeams") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                let Some(tname) = c.get_string("Name").filter(|s| !s.is_empty()) else {
                    continue;
                };
                let mut members = HashSet::new();
                if let Some(mlist) = c.get_list("Members") {
                    for mt in mlist {
                        if let NbtTag::String(ms) = mt {
                            members.insert(ms.clone());
                        }
                    }
                }
                self.teams.insert(
                    tname.to_string(),
                    ScoreboardTeam {
                        display_name: c.get_string("DisplayName").unwrap_or(tname).to_string(),
                        prefix: c.get_string("Prefix").unwrap_or("").to_string(),
                        suffix: c.get_string("Suffix").unwrap_or("").to_string(),
                        friendly_fire: c.get_bool("FriendlyFire").unwrap_or(true),
                        see_friendly_invisibles: c
                            .get_bool("SeeFriendlyInvisibles")
                            .unwrap_or(true),
                        name_tag_visibility: c
                            .get_string("NameTagVisibility")
                            .unwrap_or("always")
                            .to_string(),
                        death_message_visibility: c
                            .get_string("DeathMessageVisibility")
                            .unwrap_or("always")
                            .to_string(),
                        color: c.get_byte("Color").unwrap_or(-1),
                        members,
                    },
                );
            }
        }
        if let Some(list) = root.get_list("ScoreboardTriggers") {
            for tag in list {
                let NbtTag::Compound(c) = tag else { continue };
                if let (Some(player), Some(obj)) =
                    (c.get_string("Player"), c.get_string("Objective"))
                {
                    self.enabled_triggers
                        .insert((player.to_string(), obj.to_string()));
                }
            }
        }
        self.reserve_loaded_dragon_parts();
    }

    /// Old Valk saves assigned the first crystal the ID directly after its
    /// dragon. Protocol 47 now uses those seven IDs for the parts. Move only
    /// a conflicting dragon to a free contiguous range, before tracking starts.
    pub(crate) fn reserve_loaded_dragon_parts(&mut self) {
        if !self.mobs.iter().any(|m| m.dragon.is_some()) {
            return;
        }
        let occupied: HashSet<i32> = self
            .mobs
            .iter()
            .map(|m| m.entity_id)
            .chain(self.ender_crystals.iter().map(|c| c.entity_id))
            .chain(self.item_frames.iter().map(|f| f.entity_id))
            .chain(self.paintings.iter().map(|p| p.entity_id))
            .chain(self.vehicles.iter().map(|v| v.entity_id))
            .chain(self.armor_stands.iter().map(|a| a.entity_id))
            .chain(self.leash_knots.values().copied())
            .collect();
        for mob in &mut self.mobs {
            let old = mob.entity_id;
            if mob.dragon.is_none() || !(1..=DRAGON_PARTS).any(|n| occupied.contains(&old.saturating_add(n))) {
                continue;
            }
            let new = self.next_mca_entity_id;
            self.next_mca_entity_id = new.saturating_add(1 + DRAGON_PARTS);
            mob.entity_id = new;
            if let Some(extra) = self.mob_extra.remove(&old) {
                self.mob_extra.insert(new, extra);
            }
            for other in self.mob_extra.values_mut() {
                if other.riding_mob_id == Some(old) {
                    other.riding_mob_id = Some(new);
                }
            }
        }
    }
}

pub(crate) fn save_world_extra_state(dir: &Path, world: &ServerWorld) {
    let mut root = NbtCompound::new();

    // 1. TileInventories
    let mut invs_list = Vec::with_capacity(world.tile_inventories.len());
    for (&(dim, pos), slots) in &world.tile_inventories {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_int("size", slots.len() as i32);
        let mut items_list = Vec::new();
        for (idx, slot) in slots.iter().enumerate() {
            if let Some(st) = slot {
                let mut item_tag = NbtCompound::new();
                item_tag.set_byte("Slot", idx as i8);
                item_tag.set_short("id", st.item_id);
                item_tag.set_byte("Count", st.count as i8);
                item_tag.set_short("Damage", st.damage);
                if let Some(ref tag) = st.nbt {
                    item_tag.set_compound("tag", tag.clone());
                }
                items_list.push(NbtTag::Compound(item_tag));
            }
        }
        compound.set_list("Items", items_list);
        invs_list.push(NbtTag::Compound(compound));
    }
    root.set_list("TileInventories", invs_list);

    // 2. Furnaces
    let mut furn_list = Vec::with_capacity(world.furnaces.len());
    for (&(dim, pos), fst) in &world.furnaces {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_short("BurnTime", fst.burn_time);
        compound.set_short("BurnDuration", fst.burn_duration);
        compound.set_short("CookTime", fst.cook_time);
        compound.set_short("TotalCookTime", fst.total_cook_time);
        furn_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Furnaces", furn_list);

    // 3. BrewingStands
    let mut brew_list = Vec::with_capacity(world.brewing_stands.len());
    for (&(dim, pos), bst) in &world.brewing_stands {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_short("BrewTime", bst.brew_time);
        compound.set_short("IngredientId", bst.ingredient_id);
        brew_list.push(NbtTag::Compound(compound));
    }
    root.set_list("BrewingStands", brew_list);

    // 4. Beacons
    let mut beacon_list = Vec::with_capacity(world.beacons.len());
    for (&(dim, pos), bst) in &world.beacons {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_short("Levels", bst.levels);
        compound.set_int("Primary", bst.primary);
        compound.set_int("Secondary", bst.secondary);
        beacon_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Beacons", beacon_list);

    // 5. Jukeboxes
    let mut juke_list = Vec::with_capacity(world.jukeboxes.len());
    for (&(dim, pos), &rec) in &world.jukeboxes {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_short("Record", rec);
        juke_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Jukeboxes", juke_list);

    // 6. Signs
    let mut sign_list = Vec::with_capacity(world.sign_lines.len());
    for (&(dim, pos), lines) in &world.sign_lines {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_string("Text1", &lines[0]);
        compound.set_string("Text2", &lines[1]);
        compound.set_string("Text3", &lines[2]);
        compound.set_string("Text4", &lines[3]);
        sign_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Signs", sign_list);

    // 7. CommandBlocks
    let mut cmd_list = Vec::with_capacity(world.command_blocks.len());
    for (&(dim, pos), (cmd, track)) in &world.command_blocks {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_string("Command", cmd);
        compound.set_bool("TrackOutput", *track);
        cmd_list.push(NbtTag::Compound(compound));
    }
    root.set_list("CommandBlocks", cmd_list);

    // 8. NoteBlocks
    let mut note_list = Vec::with_capacity(world.note_pitches.len());
    for (&(dim, pos), &note) in &world.note_pitches {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_byte("Note", note as i8);
        note_list.push(NbtTag::Compound(compound));
    }
    root.set_list("NoteBlocks", note_list);

    // 9. Hoppers & DaylightDetectors
    let mut hop_list = Vec::with_capacity(world.hopper_positions.len());
    for &(dim, pos) in &world.hopper_positions {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        hop_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Hoppers", hop_list);

    let mut dd_list = Vec::with_capacity(world.daylight_detectors.len());
    for &(dim, pos) in &world.daylight_detectors {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        dd_list.push(NbtTag::Compound(compound));
    }
    root.set_list("DaylightDetectors", dd_list);
    root.set_bool("EndDragonSpawned", world.end_dragon_spawned);
    if let Some(ey) = world.end_exit_portal_y {
        root.set_int("EndExitPortalY", ey);
    }
    let mut ec_list = Vec::with_capacity(world.ender_crystals.len());
    for ec in &world.ender_crystals {
        let mut compound = NbtCompound::new();
        compound.set_int("entity_id", ec.entity_id);
        compound.set_int("dim", ec.dimension);
        compound.set_double("x", ec.x);
        compound.set_double("y", ec.y);
        compound.set_double("z", ec.z);
        ec_list.push(NbtTag::Compound(compound));
    }
    root.set_list("EnderCrystals", ec_list);

    // 10. WorldBorder
    let mut wb = NbtCompound::new();
    wb.set_double("CenterX", world.world_border.center_x);
    wb.set_double("CenterZ", world.world_border.center_z);
    wb.set_double("Diameter", world.world_border.current_diameter());
    wb.set_long("LerpTime", world.world_border.lerp_remaining_ms);
    wb.set_double("LerpTarget", world.world_border.target_diameter());
    wb.set_double("DamageBuffer", world.world_border.damage_buffer);
    wb.set_double("DamagePerBlock", world.world_border.damage_per_block);
    wb.set_int("WarningTime", world.world_border.warning_time);
    wb.set_int("WarningBlocks", world.world_border.warning_blocks);
    root.set_compound("WorldBorder", wb);

    // 11. Live Mobs (complete entity & MobExtraState round-trip)
    let mut mobs_list = Vec::with_capacity(world.mobs.len());
    for m in &world.mobs {
        let mut compound = NbtCompound::new();
        compound.set_int("entity_id", m.entity_id);
        compound.set_byte("mob_type", m.mob_type as i8);
        compound.set_int("dim", m.dimension);
        compound.set_double("x", m.x);
        compound.set_double("y", m.y);
        compound.set_double("z", m.z);
        compound.set_float("yaw", m.yaw);
        compound.set_float("pitch", m.pitch);
        compound.set_float("hp", m.hp);
        compound.set_byte("sheep_color", m.sheep_color as i8);
        compound.set_bool("sheared", m.sheared);
        compound.set_bool("is_baby", m.is_baby);
        compound.set_int("growth_ticks", m.growth_ticks);
        compound.set_int("breed_cooldown", i32::from(m.breed_cooldown));
        compound.set_int("in_love_ticks", i32::from(m.in_love_ticks));
        compound.set_bool("tamed", m.tamed);
        compound.set_bool("sitting", m.sitting);
        if let Some(ref uuid) = m.owner_uuid {
            compound.set_string("owner_uuid", uuid);
        }
        compound.set_byte("collar_color", m.collar_color as i8);
        if let Some(ref cname) = m.custom_name {
            compound.set_string("custom_name", cname);
        }
        compound.set_bool("custom_name_visible", m.custom_name_visible);
        compound.set_bool("persistent", m.persistent);
        if m.dragon.as_ref().is_some_and(|d| d.no_ai) {
            compound.set_bool("NoAI", true);
        }
        compound.set_bool("saddled", m.saddled);
        compound.set_byte("cat_type", m.cat_type as i8);
        compound.set_byte("rabbit_type", m.rabbit_type as i8);
        compound.set_short("fire_ticks", m.fire_ticks);
        compound.set_short("air_ticks", m.air_ticks);
        if let Some((fpos, _)) = m.leashed_to_fence {
            let mut lc = NbtCompound::new();
            lc.set_int("x", fpos.x);
            lc.set_int("y", fpos.y);
            lc.set_int("z", fpos.z);
            compound.set_compound("leash_fence", lc);
        }
        if let Some(hinv) = world.horse_inventories.get(&m.entity_id) {
            let mut hinv_c = NbtCompound::new();
            hinv_c.set_int("size", hinv.len() as i32);
            hinv_c.set_list("Items", serialize_tile_items(hinv));
            compound.set_compound("horse_inventory", hinv_c);
        }
        if let Some(ex) = world.mob_extra.get(&m.entity_id) {
            if let Some(stats) = ex.horse_attributes.as_deref() {
                stats.write(&mut compound);
            }
            compound.set_int("horse_variant", ex.horse_variant);
            compound.set_int("horse_armor", ex.horse_armor);
            compound.set_int("horse_temper", ex.horse_temper);
            compound.set_byte("slime_size", ex.slime_size as i8);
            compound.set_bool("creeper_charged", ex.creeper_charged);
            compound.set_short("creeper_max_fuse", ex.creeper_max_fuse);
            compound.set_bool("creeper_ignited", ex.creeper_ignited);
            compound.set_bool("wolf_angry", ex.wolf_angry);
            compound.set_bool("is_wither_skeleton", ex.is_wither_skeleton);
            if ex.skeleton_type_explicit {
                compound.set_bool("skeleton_type_explicit", true);
            }
            compound.set_bool("is_zombie_villager", ex.is_zombie_villager);
            compound.set_int("conversion_ticks", ex.conversion_ticks);
            compound.set_bool("is_elder", ex.is_elder);
            compound.set_bool("player_created", ex.player_created);
            compound.set_int("pigzombie_anger", ex.pigzombie_anger);
            compound.set_byte("villager_career_id", ex.villager_career_id as i8);
            compound.set_byte("villager_career_level", ex.villager_career_level as i8);
            compound.set_int("villager_riches", ex.villager_riches);
            compound.set_bool("villager_willing", ex.villager_willing_to_mate);
            if !ex.villager_offers.is_empty() {
                compound.set_compound("villager_offers", serialize_villager_offers(&ex.villager_offers));
            }
            if ex.equipment.iter().any(Option::is_some) {
                let mut eq_list = Vec::with_capacity(5);
                for slot in &ex.equipment {
                    if let Some(st) = slot {
                        eq_list.push(NbtTag::Compound(item_stack_to_nbt(st)));
                    } else {
                        eq_list.push(NbtTag::Compound(NbtCompound::new()));
                    }
                }
                compound.set_list("equipment", eq_list);
            }
            if let Some(dc) = ex.drop_chances {
                compound.set_list(
                    "drop_chances",
                    dc.iter().map(|&v| NbtTag::Float(v)).collect(),
                );
            }
            if !ex.effects.is_empty() {
                compound.set_list("active_effects", serialize_active_effects(&ex.effects));
            }
            if ex.absorption_amount > 0.0 {
                compound.set_float("absorption_amount", ex.absorption_amount);
            }
            if ex.can_pick_up_loot {
                compound.set_bool("can_pick_up_loot", true);
            }
            if ex.can_break_doors {
                compound.set_bool("can_break_doors", true);
            }
            if ex.is_chicken_jockey {
                compound.set_bool("is_chicken_jockey", true);
            }
            if let Some((block_id, meta)) = ex.enderman_carried_block {
                compound.set_short("enderman_carried_id", block_id as i16);
                compound.set_byte("enderman_carried_data", (meta & 0x0F) as i8);
            }
            if let Some(mount_eid) = ex.riding_mob_id {
                compound.set_int("riding_mob_id", mount_eid);
            }
            if ex.spider_climbing {
                compound.set_bool("spider_climbing", true);
            }
        }
        mobs_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Mobs", mobs_list);

    // 12. Preserved vanilla TileEntities (FlowerPots, MobSpawners, Banners, Skulls, Comparators)
    let mut fp_list = Vec::with_capacity(world.flower_pots.len());
    for (&(dim, pos), &(item_id, data)) in &world.flower_pots {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_short("Item", item_id);
        compound.set_short("Data", data);
        fp_list.push(NbtTag::Compound(compound));
    }
    root.set_list("FlowerPots", fp_list);

    let mut sp_list = Vec::with_capacity(world.mob_spawners.len());
    for (&(dim, pos), sp) in &world.mob_spawners {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_string("EntityId", &sp.entity_id);
        compound.set_short("Delay", sp.delay);
        compound.set_short("MinSpawnDelay", sp.min_spawn_delay);
        compound.set_short("MaxSpawnDelay", sp.max_spawn_delay);
        compound.set_short("SpawnCount", sp.spawn_count);
        compound.set_short("MaxNearbyEntities", sp.max_nearby_entities);
        compound.set_short("RequiredPlayerRange", sp.required_player_range);
        compound.set_short("SpawnRange", sp.spawn_range);
        if let Some(ref sd) = sp.spawn_data {
            compound.set_compound("SpawnData", sd.clone());
        }
        if let Some(ref pots) = sp.spawn_potentials {
            compound.set_list("SpawnPotentials", pots.clone());
        }
        sp_list.push(NbtTag::Compound(compound));
    }
    root.set_list("MobSpawners", sp_list);

    let mut ban_list = Vec::with_capacity(world.banners.len());
    for (&(dim, pos), b) in &world.banners {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_int("Base", b.base_color);
        compound.set_list("Patterns", b.patterns.clone());
        ban_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Banners", ban_list);

    let mut skull_list = Vec::with_capacity(world.skulls.len());
    for (&(dim, pos), s) in &world.skulls {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_byte("SkullType", s.skull_type);
        compound.set_byte("Rot", s.rot);
        if let Some(ref owner) = s.owner {
            compound.set_compound("Owner", owner.clone());
        } else if let Some(ref et) = s.extra_type {
            compound.set_string("ExtraType", et);
        }
        skull_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Skulls", skull_list);

    let mut cmp_list = Vec::with_capacity(world.comparator_outputs.len());
    for (&(dim, pos), &sig) in &world.comparator_outputs {
        let mut compound = NbtCompound::new();
        compound.set_byte("dim", dim);
        compound.set_int("x", pos.x);
        compound.set_int("y", pos.y);
        compound.set_int("z", pos.z);
        compound.set_int("OutputSignal", i32::from(sig));
        cmp_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Comparators", cmp_list);

    // 13. Hanging Entities (ItemFrames & Paintings)
    let mut frame_list = Vec::with_capacity(world.item_frames.len());
    for f in &world.item_frames {
        let mut compound = NbtCompound::new();
        compound.set_int("entity_id", f.entity_id);
        compound.set_int("dim", f.dimension);
        compound.set_int("TileX", f.hanging_pos.x);
        compound.set_int("TileY", f.hanging_pos.y);
        compound.set_int("TileZ", f.hanging_pos.z);
        compound.set_byte("Facing", (f.facing & 3) as i8);
        if let Some(ref st) = f.item {
            compound.set_compound("Item", item_stack_to_nbt(st));
            compound.set_byte("ItemRotation", (f.rotation % 8) as i8);
            compound.set_float("ItemDropChance", f.item_drop_chance);
        }
        frame_list.push(NbtTag::Compound(compound));
    }
    root.set_list("ItemFrames", frame_list);

    let mut painting_list = Vec::with_capacity(world.paintings.len());
    for p in &world.paintings {
        let mut compound = NbtCompound::new();
        compound.set_int("entity_id", p.entity_id);
        compound.set_int("dim", p.dimension);
        compound.set_int("TileX", p.hanging_pos.x);
        compound.set_int("TileY", p.hanging_pos.y);
        compound.set_int("TileZ", p.hanging_pos.z);
        compound.set_byte("Facing", (p.facing & 3) as i8);
        compound.set_string("Motive", &p.motive);
        painting_list.push(NbtTag::Compound(compound));
    }
    root.set_list("Paintings", painting_list);

    // 14. TE CustomNames, Locks, CommandBlockMeta, JukeboxRecordItems
    if !world.tile_custom_names.is_empty() {
        let mut list = Vec::with_capacity(world.tile_custom_names.len());
        for (&(dim, pos), name) in &world.tile_custom_names {
            let mut compound = NbtCompound::new();
            compound.set_byte("dim", dim);
            compound.set_int("x", pos.x);
            compound.set_int("y", pos.y);
            compound.set_int("z", pos.z);
            compound.set_string("CustomName", name);
            list.push(NbtTag::Compound(compound));
        }
        root.set_list("TileCustomNames", list);
    }
    if !world.tile_locks.is_empty() {
        let mut list = Vec::with_capacity(world.tile_locks.len());
        for (&(dim, pos), lock) in &world.tile_locks {
            let mut compound = NbtCompound::new();
            compound.set_byte("dim", dim);
            compound.set_int("x", pos.x);
            compound.set_int("y", pos.y);
            compound.set_int("z", pos.z);
            compound.set_string("Lock", lock);
            list.push(NbtTag::Compound(compound));
        }
        root.set_list("TileLocks", list);
    }
    if !world.command_block_meta.is_empty() {
        let mut list = Vec::with_capacity(world.command_block_meta.len());
        for (&(dim, pos), (sc, lo)) in &world.command_block_meta {
            let mut compound = NbtCompound::new();
            compound.set_byte("dim", dim);
            compound.set_int("x", pos.x);
            compound.set_int("y", pos.y);
            compound.set_int("z", pos.z);
            compound.set_int("SuccessCount", *sc);
            compound.set_string("LastOutput", lo);
            list.push(NbtTag::Compound(compound));
        }
        root.set_list("CommandBlockMeta", list);
    }
    if !world.jukebox_record_items.is_empty() {
        let mut list = Vec::with_capacity(world.jukebox_record_items.len());
        for (&(dim, pos), st) in &world.jukebox_record_items {
            let mut compound = NbtCompound::new();
            compound.set_byte("dim", dim);
            compound.set_int("x", pos.x);
            compound.set_int("y", pos.y);
            compound.set_int("z", pos.z);
            compound.set_compound("RecordItem", item_stack_to_nbt(st));
            list.push(NbtTag::Compound(compound));
        }
        root.set_list("JukeboxRecordItems", list);
    }

    // 15. Scoreboards & Teams
    if !world.objectives.is_empty() {
        let mut list = Vec::with_capacity(world.objectives.len());
        for obj in world.objectives.values() {
            let mut compound = NbtCompound::new();
            compound.set_string("Name", &obj.name);
            compound.set_string("Criteria", &obj.criteria);
            compound.set_string("DisplayName", &obj.display_name);
            list.push(NbtTag::Compound(compound));
        }
        root.set_list("ScoreboardObjectives", list);
    }
    if !world.scores.is_empty() {
        let mut list = Vec::with_capacity(world.scores.len());
        for ((entry, obj), &val) in &world.scores {
            let mut compound = NbtCompound::new();
            compound.set_string("Entry", entry);
            compound.set_string("Objective", obj);
            compound.set_int("Score", val);
            list.push(NbtTag::Compound(compound));
        }
        root.set_list("ScoreboardScores", list);
    }
    if world.display_slots.iter().any(Option::is_some) {
        let mut ds = NbtCompound::new();
        for idx in 0..19 {
            if let Some(ref name) = world.display_slots[idx] {
                ds.set_string(format!("Slot{idx}"), name);
            }
        }
        root.set_compound("ScoreboardDisplaySlots", ds);
    }
    if !world.teams.is_empty() {
        let mut list = Vec::with_capacity(world.teams.len());
        for (tname, team) in &world.teams {
            let mut compound = NbtCompound::new();
            compound.set_string("Name", tname);
            compound.set_string("DisplayName", &team.display_name);
            compound.set_string("Prefix", &team.prefix);
            compound.set_string("Suffix", &team.suffix);
            compound.set_bool("FriendlyFire", team.friendly_fire);
            compound.set_bool("SeeFriendlyInvisibles", team.see_friendly_invisibles);
            compound.set_string("NameTagVisibility", &team.name_tag_visibility);
            compound.set_string("DeathMessageVisibility", &team.death_message_visibility);
            compound.set_byte("Color", team.color);
            let members: Vec<NbtTag> = team
                .members
                .iter()
                .map(|m| NbtTag::String(m.clone()))
                .collect();
            compound.set_list("Members", members);
            list.push(NbtTag::Compound(compound));
        }
        root.set_list("ScoreboardTeams", list);
    }
    if !world.enabled_triggers.is_empty() {
        let mut list = Vec::with_capacity(world.enabled_triggers.len());
        for (player, obj) in &world.enabled_triggers {
            let mut compound = NbtCompound::new();
            compound.set_string("Player", player);
            compound.set_string("Objective", obj);
            list.push(NbtTag::Compound(compound));
        }
        root.set_list("ScoreboardTriggers", list);
    }

    let _ = std::fs::create_dir_all(dir);
    let mut gz_bytes = Vec::new();
    if write_gzip_nbt(&mut gz_bytes, &root).is_ok() {
        let _ = atomic_write_file(&dir.join("world_state.dat"), &gz_bytes);
    }
}

