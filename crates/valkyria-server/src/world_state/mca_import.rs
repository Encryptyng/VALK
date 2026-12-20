use valkyria_core::BlockPos;
use valkyria_nbt::{NbtCompound, NbtTag};
use valkyria_region::anvil_writer::item_stack_from_nbt;

use super::mca_io::{
    parse_active_effects, parse_display_tile_id, parse_mca_items, parse_pose_vec3,
    parse_villager_offers, read_mca_motion, read_mca_pos, read_mca_rotation,
};
use crate::*;

impl ServerWorld {
    /// Import TileEntities extracted from a newly-loaded `.mca` chunk into `(dim, BlockPos)` maps
    /// so imported vanilla chests/furnaces/signs/command blocks/hoppers/flower pots/spawners/
    /// banners/skulls/jukeboxes/daylight detectors/comparators preserve real NBT data
    /// and never get overwritten by defaults or random loot tables (K-P0-12).
    pub(crate) fn import_mca_tile_entities(&mut self, dim: i8, tile_entities: &[NbtCompound]) {
        for te in tile_entities {
            let Some(te_id) = te.get_string("id") else {
                continue;
            };
            let (Some(x), Some(y), Some(z)) = (te.get_int("x"), te.get_int("y"), te.get_int("z"))
            else {
                continue;
            };
            let pos = BlockPos::new(x, y, z);
            let key = (dim, pos);

            // Preserve vanilla `CustomName` and `Lock` across lockable/named TileEntities.
            if matches!(
                te_id,
                "Chest"
                    | "Trap"
                    | "Dropper"
                    | "Hopper"
                    | "Furnace"
                    | "Cauldron"
                    | "Beacon"
                    | "EnchantTable"
                    | "Control"
            ) {
                if let Some(cname) = te.get_string("CustomName").filter(|s| !s.is_empty()) {
                    if te_id != "Control" || cname != "@" {
                        self.tile_custom_names
                            .entry(key)
                            .or_insert_with(|| cname.to_string());
                    }
                }
            }
            if matches!(
                te_id,
                "Chest" | "Trap" | "Dropper" | "Hopper" | "Furnace" | "Cauldron" | "Beacon"
            ) {
                if let Some(lock) = te.get_string("Lock").filter(|s| !s.is_empty()) {
                    self.tile_locks
                        .entry(key)
                        .or_insert_with(|| lock.to_string());
                }
            }

            match te_id {
                "Chest" => {
                    self.populated_structure_containers.insert(key);
                    self.tile_inventories
                        .entry(key)
                        .or_insert_with(|| parse_mca_items(te, 27));
                }
                "Trap" | "Dropper" => {
                    self.populated_structure_containers.insert(key);
                    self.tile_inventories
                        .entry(key)
                        .or_insert_with(|| parse_mca_items(te, 9));
                }
                "Hopper" => {
                    self.hopper_positions.insert(key);
                    let cd = te
                        .get("TransferCooldown")
                        .and_then(NbtTag::as_i32_lossy)
                        .unwrap_or(0)
                        .clamp(0, 255) as u8;
                    if cd > 0 {
                        self.hopper_cooldowns.entry(key).or_insert(cd);
                    }
                    self.tile_inventories
                        .entry(key)
                        .or_insert_with(|| parse_mca_items(te, 5));
                }
                "Furnace" => {
                    let slots = self
                        .tile_inventories
                        .entry(key)
                        .or_insert_with(|| parse_mca_items(te, 3));
                    let burn_time = te
                        .get("BurnTime")
                        .and_then(NbtTag::as_i16_lossy)
                        .unwrap_or(0);
                    // Vanilla `TileEntityFurnace.java:126`: compute `currentItemBurnTime` from
                    // fuel slot `furnaceItemStacks[1]`, falling back to `BurnTime` when empty.
                    let fuel_burn = slots
                        .get(1)
                        .and_then(|s| s.as_ref())
                        .map(|st| furnace_fuel_burn_time(st.item_id))
                        .unwrap_or(0);
                    let burn_duration = if fuel_burn > 0 { fuel_burn } else { burn_time };
                    let cook_time = te
                        .get("CookTime")
                        .and_then(NbtTag::as_i16_lossy)
                        .unwrap_or(0);
                    let total_cook_time = te
                        .get("CookTimeTotal")
                        .and_then(NbtTag::as_i16_lossy)
                        .unwrap_or(200)
                        .max(1);
                    self.furnaces.entry(key).or_insert(FurnaceState {
                        burn_time,
                        burn_duration,
                        cook_time,
                        total_cook_time,
                    });
                }
                "Cauldron" => {
                    // Vanilla 1.8.9 Brewing Stand TileEntity ID is "Cauldron"
                    let slots = self
                        .tile_inventories
                        .entry(key)
                        .or_insert_with(|| parse_mca_items(te, 4));
                    let brew_time = te.get_short("BrewTime").unwrap_or(0);
                    // Restore packed `(item_id << 4) | (damage & 0x0F)` from slot 3 so mid-brew
                    // `tick_brewing` never sees `ingredient_id == 0 != ing_id` and resets `brew_time`!
                    let ingredient_id = if brew_time > 0 {
                        slots
                            .get(3)
                            .and_then(|s| s.as_ref())
                            .map(|s| (s.item_id << 4) | (s.damage & 0x0F))
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    self.brewing_stands.entry(key).or_insert(BrewingStandState {
                        brew_time,
                        ingredient_id,
                    });
                }
                "Sign" => {
                    self.sign_lines.entry(key).or_insert_with(|| {
                        [
                            te.get_string("Text1").unwrap_or("").to_string(),
                            te.get_string("Text2").unwrap_or("").to_string(),
                            te.get_string("Text3").unwrap_or("").to_string(),
                            te.get_string("Text4").unwrap_or("").to_string(),
                        ]
                    });
                }
                "Control" => {
                    self.command_blocks.entry(key).or_insert_with(|| {
                        (
                            te.get_string("Command").unwrap_or("").to_string(),
                            te.get_bool("TrackOutput").unwrap_or(true),
                        )
                    });
                    let success_count = te
                        .get("SuccessCount")
                        .and_then(NbtTag::as_i32_lossy)
                        .unwrap_or(0);
                    let last_output = te.get_string("LastOutput").unwrap_or("").to_string();
                    if success_count != 0 || !last_output.is_empty() {
                        self.command_block_meta
                            .entry(key)
                            .or_insert((success_count, last_output));
                    }
                }
                "Beacon" => {
                    self.beacons.entry(key).or_insert_with(|| BeaconState {
                        levels: te.get_int("Levels").unwrap_or(0) as i16,
                        primary: te.get_int("Primary").unwrap_or(0),
                        secondary: te.get_int("Secondary").unwrap_or(0),
                    });
                }
                "RecordPlayer" => {
                    // Vanilla `BlockJukebox.TileEntityJukebox.readFromNBT` (`BlockJukebox.java:134-141`):
                    // check `RecordItem` compound first (preserving full ItemStack NBT!), then legacy int `Record`.
                    if let Some(rec_compound) = te.get_compound("RecordItem")
                        && let Some(rec_stack) = item_stack_from_nbt(rec_compound)
                    {
                        if rec_stack.item_id > 0 {
                            self.jukeboxes.entry(key).or_insert(rec_stack.item_id);
                            self.jukebox_record_items.entry(key).or_insert(rec_stack);
                        }
                    } else if let Some(rec) = te
                        .get_compound("RecordItem")
                        .and_then(nbt_item_id_from_compound)
                        .or_else(|| {
                            te.get("Record")
                                .and_then(NbtTag::as_i32_lossy)
                                .filter(|&r| r > 0)
                                .map(|r| r as i16)
                        })
                        && rec > 0
                    {
                        self.jukeboxes.entry(key).or_insert(rec);
                    }
                }
                "Music" => {
                    if let Some(note) = te.get_byte("note") {
                        self.note_pitches.entry(key).or_insert((note as u8) % 25);
                    }
                }
                "FlowerPot" => {
                    // Vanilla `TileEntityFlowerPot.readFromNBT` (`TileEntityFlowerPot.java:30-39`):
                    // string resource ID or legacy numeric int `"Item"`, plus int `"Data"`.
                    let item_id = match te.get("Item") {
                        Some(NbtTag::String(s)) if !s.is_empty() => parse_item_id(s).unwrap_or(0),
                        Some(other) => other.as_i16_lossy().unwrap_or(0),
                        None => 0,
                    };
                    let data = te
                        .get("Data")
                        .and_then(NbtTag::as_i16_lossy)
                        .unwrap_or(0);
                    if item_id > 0 {
                        self.flower_pots.entry(key).or_insert((item_id, data));
                    }
                }
                "MobSpawner" => {
                    // Vanilla `TileEntityMobSpawner.readFromNBT` + `MobSpawnerBaseLogic.java:190-226`.
                    self.mob_spawners.entry(key).or_insert_with(|| {
                        let mut st = MobSpawnerState {
                            entity_id: te
                                .get_string("EntityId")
                                .filter(|s| !s.is_empty())
                                .unwrap_or("Pig")
                                .to_string(),
                            delay: te
                                .get("Delay")
                                .and_then(NbtTag::as_i16_lossy)
                                .unwrap_or(20),
                            spawn_data: te.get_compound("SpawnData").cloned(),
                            spawn_potentials: te.get_list("SpawnPotentials").map(|l| l.to_vec()),
                            ..MobSpawnerState::default()
                        };
                        if let Some(min_d) = te.get("MinSpawnDelay").and_then(NbtTag::as_i16_lossy)
                        {
                            st.min_spawn_delay = min_d;
                            st.max_spawn_delay = te
                                .get("MaxSpawnDelay")
                                .and_then(NbtTag::as_i16_lossy)
                                .unwrap_or(800);
                            st.spawn_count = te
                                .get("SpawnCount")
                                .and_then(NbtTag::as_i16_lossy)
                                .unwrap_or(4);
                        }
                        if let Some(max_n) =
                            te.get("MaxNearbyEntities").and_then(NbtTag::as_i16_lossy)
                        {
                            st.max_nearby_entities = max_n;
                            st.required_player_range = te
                                .get("RequiredPlayerRange")
                                .and_then(NbtTag::as_i16_lossy)
                                .unwrap_or(16);
                        }
                        if let Some(sr) = te.get("SpawnRange").and_then(NbtTag::as_i16_lossy) {
                            st.spawn_range = sr;
                        }
                        st
                    });
                }
                "Banner" => {
                    // Vanilla `TileEntityBanner.readFromNBT` (`TileEntityBanner.java:60-68`).
                    self.banners.entry(key).or_insert_with(|| BannerState {
                        base_color: te
                            .get("Base")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(0),
                        patterns: te
                            .get_list("Patterns")
                            .map(|l| l.to_vec())
                            .unwrap_or_default(),
                    });
                }
                "Skull" => {
                    // Vanilla `TileEntitySkull.readFromNBT` (`TileEntitySkull.java:31-46`).
                    self.skulls.entry(key).or_insert_with(|| SkullState {
                        skull_type: te
                            .get("SkullType")
                            .and_then(NbtTag::as_i16_lossy)
                            .unwrap_or(0) as i8,
                        rot: te
                            .get("Rot")
                            .and_then(NbtTag::as_i16_lossy)
                            .unwrap_or(0) as i8,
                        owner: te.get_compound("Owner").cloned(),
                        extra_type: te
                            .get_string("ExtraType")
                            .filter(|s| !s.is_empty())
                            .map(str::to_string),
                    });
                }
                "DLDetector" => {
                    self.daylight_detectors.insert(key);
                }
                "Comparator" => {
                    // Vanilla `TileEntityComparator.readFromNBT` (`TileEntityComparator.java:15-18`).
                    let sig = te
                        .get("OutputSignal")
                        .and_then(NbtTag::as_i32_lossy)
                        .unwrap_or(0)
                        .clamp(0, 15) as u8;
                    self.comparator_outputs.entry(key).or_insert(sig);
                }
                _ => {}
            }
        }
    }

    /// Import `Level.Entities` compounds extracted from a newly-loaded vanilla `.mca` chunk
    /// (`AnvilChunkLoader.java:323-344`). Guarded per `(dim, chunk_x, chunk_z)` so each chunk's
    /// `.mca` entities are imported at most once and never duplicate mobs/crystals already restored
    /// from `world_state.dat` for that chunk.
    pub(crate) fn import_mca_entities(
        &mut self,
        dim: i8,
        chunk_x: i32,
        chunk_z: i32,
        entities: &[NbtCompound],
    ) {
        if !self.mca_entities_imported_chunks.insert((dim, chunk_x, chunk_z)) {
            return;
        }
        for ent in entities {
            self.import_single_mca_entity(dim, chunk_x, chunk_z, ent);
        }
    }

    fn import_single_mca_entity(
        &mut self,
        dim: i8,
        chunk_x: i32,
        chunk_z: i32,
        entity: &NbtCompound,
    ) {
        let dim_i32 = i32::from(dim);
        let mut cur_opt = Some(entity);
        let mut depth = 0usize;
        let mut prev_rider_mob_eid: Option<i32> = None;
        while let Some(c) = cur_opt
            && depth < 16
        {
            depth += 1;
            cur_opt = c.get_compound("Riding");

            let Some(raw_id) = c.get_string("id") else {
                prev_rider_mob_eid = None;
                continue;
            };
            let entity_id_str = if raw_id == "Minecart" {
                match c.get("Type").and_then(NbtTag::as_i32_lossy).unwrap_or(0) {
                    1 => "MinecartChest",
                    2 => "MinecartFurnace",
                    3 => "MinecartTNT",
                    5 => "MinecartHopper",
                    _ => "MinecartRideable",
                }
            } else {
                raw_id
            };
            let Some((x, y, z)) = read_mca_pos(c) else {
                prev_rider_mob_eid = None;
                continue;
            };
            let (vx, vy, vz) = read_mca_motion(c);
            let (yaw, pitch) = read_mca_rotation(c);

            match entity_id_str {
                "Item" => {
                    prev_rider_mob_eid = None;
                    let stack = c.get_compound("Item").and_then(parse_mca_item_stack);
                    if let Some(stack) = stack {
                        let entity_id = self.allocate_mca_entity_id();
                        let age_ticks = c
                            .get("Age")
                            .and_then(NbtTag::as_i16_lossy)
                            .unwrap_or(0)
                            .max(0) as u16;
                        let pickup_delay = c
                            .get("PickupDelay")
                            .and_then(NbtTag::as_i16_lossy)
                            .unwrap_or(0)
                            .max(0) as u16;
                        self.dropped_items.push(DroppedItem {
                            health: c.get("Health").and_then(NbtTag::as_i16_lossy).unwrap_or(5) as u8,
                            entity_id: entity_id,
                            dimension: dim_i32,
                            stack,
                            x,
                            y,
                            z,
                            vx,
                            vy,
                            vz,
                            pickup_delay,
                            age_ticks,
                        });
                    }
                }
                "XPOrb" => {
                    prev_rider_mob_eid = None;
                    let entity_id = self.allocate_mca_entity_id();
                    let value = c
                        .get("Value")
                        .and_then(NbtTag::as_i16_lossy)
                        .unwrap_or(1)
                        .max(1);
                    let age_ticks = c
                        .get("Age")
                        .and_then(NbtTag::as_i16_lossy)
                        .unwrap_or(0)
                        .max(0) as u16;
                    self.xp_orbs.push(XpOrb {
                        entity_id: entity_id,
                        dimension: dim_i32,
                        x,
                        y,
                        z,
                        vx,
                        vy,
                        vz,
                        value,
                        age_ticks,
                    });
                }
                "EnderCrystal" => {
                    prev_rider_mob_eid = None;
                    if !self.state_dat_crystal_chunks.contains(&(dim, chunk_x, chunk_z)) {
                        let entity_id = self.allocate_mca_entity_id();
                        self.ender_crystals.push(EnderCrystal {
                            entity_id: entity_id,
                            dimension: dim_i32,
                            x,
                            y,
                            z,
                        });
                    }
                }
                "ArmorStand" => {
                    prev_rider_mob_eid = None;
                    let entity_id = self.allocate_mca_entity_id();
                    let mut stand = ServerArmorStand::new(entity_id, dim_i32, x, y, z, yaw);
                    if let Some(eq_list) = c.get_list("Equipment") {
                        for (idx, tag) in eq_list.iter().enumerate().take(5) {
                            if let NbtTag::Compound(ec) = tag
                                && let Some(st) = item_stack_from_nbt(ec)
                            {
                                stand.equipment[idx] = Some(st);
                            }
                        }
                    }
                    if let Some(pose) = c.get_compound("Pose") {
                        stand.head_pose = parse_pose_vec3(pose, "Head", stand.head_pose);
                        stand.body_pose = parse_pose_vec3(pose, "Body", stand.body_pose);
                        stand.left_arm_pose =
                            parse_pose_vec3(pose, "LeftArm", stand.left_arm_pose);
                        stand.right_arm_pose =
                            parse_pose_vec3(pose, "RightArm", stand.right_arm_pose);
                        stand.left_leg_pose =
                            parse_pose_vec3(pose, "LeftLeg", stand.left_leg_pose);
                        stand.right_leg_pose =
                            parse_pose_vec3(pose, "RightLeg", stand.right_leg_pose);
                    }
                    stand.small = c.get_bool("Small").unwrap_or(false);
                    stand.show_arms = c.get_bool("ShowArms").unwrap_or(false);
                    stand.no_base_plate = c.get_bool("NoBasePlate").unwrap_or(false);
                    stand.marker = c.get_bool("Marker").unwrap_or(false);
                    stand.invisible = c.get_bool("Invisible").unwrap_or(false);
                    stand.no_gravity = c.get_bool("NoGravity").unwrap_or(false);
                    stand.disabled_slots = c
                        .get("DisabledSlots")
                        .and_then(NbtTag::as_i32_lossy)
                        .unwrap_or(0);
                    self.armor_stands.push(stand);
                }
                "ItemFrame" => {
                    prev_rider_mob_eid = None;
                    if !self
                        .state_dat_item_frame_chunks
                        .contains(&(dim, chunk_x, chunk_z))
                    {
                        let mut hanging_pos = BlockPos::new(
                            c.get_int("TileX").unwrap_or_else(|| x.floor() as i32),
                            c.get_int("TileY").unwrap_or_else(|| y.floor() as i32),
                            c.get_int("TileZ").unwrap_or_else(|| z.floor() as i32),
                        );
                        let has_legacy_dir = c.get("Direction").and_then(NbtTag::as_i32_lossy);
                        let facing = if let Some(d) = has_legacy_dir {
                            let f = (d & 3) as u8;
                            let (fx, fz) = horiz_offset(f);
                            hanging_pos = BlockPos::new(
                                hanging_pos.x + fx,
                                hanging_pos.y,
                                hanging_pos.z + fz,
                            );
                            f
                        } else if let Some(f) = c.get("Facing").and_then(NbtTag::as_i32_lossy) {
                            (f & 3) as u8
                        } else if let Some(f) = c.get("Dir").and_then(NbtTag::as_i32_lossy) {
                            (f & 3) as u8
                        } else {
                            0
                        };
                        let item = c.get_compound("Item").and_then(item_stack_from_nbt);
                        let mut rotation = c
                            .get("ItemRotation")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(0)
                            .rem_euclid(8) as u8;
                        if has_legacy_dir.is_some() && item.is_some() {
                            rotation = (rotation * 2) % 8;
                        }
                        let item_drop_chance = c
                            .get("ItemDropChance")
                            .and_then(|t| match t {
                                NbtTag::Float(f) => Some(*f),
                                NbtTag::Double(d) => Some(*d as f32),
                                _ => None,
                            })
                            .unwrap_or(1.0);
                        let entity_id = self.allocate_mca_entity_id();
                        self.item_frames.push(ServerItemFrame {
                            entity_id: entity_id,
                            dimension: dim_i32,
                            hanging_pos,
                            facing,
                            item,
                            rotation,
                            item_drop_chance,
                            check_ticks: 0,
                        });
                    }
                }
                "Painting" => {
                    prev_rider_mob_eid = None;
                    if !self
                        .state_dat_painting_chunks
                        .contains(&(dim, chunk_x, chunk_z))
                    {
                        let mut hanging_pos = BlockPos::new(
                            c.get_int("TileX").unwrap_or_else(|| x.floor() as i32),
                            c.get_int("TileY").unwrap_or_else(|| y.floor() as i32),
                            c.get_int("TileZ").unwrap_or_else(|| z.floor() as i32),
                        );
                        let facing =
                            if let Some(d) = c.get("Direction").and_then(NbtTag::as_i32_lossy) {
                                let f = (d & 3) as u8;
                                let (fx, fz) = horiz_offset(f);
                                hanging_pos = BlockPos::new(
                                    hanging_pos.x + fx,
                                    hanging_pos.y,
                                    hanging_pos.z + fz,
                                );
                                f
                            } else if let Some(f) = c.get("Facing").and_then(NbtTag::as_i32_lossy) {
                                (f & 3) as u8
                            } else if let Some(f) = c.get("Dir").and_then(NbtTag::as_i32_lossy) {
                                (f & 3) as u8
                            } else {
                                0
                            };
                        let raw_motive = c.get_string("Motive").unwrap_or("Kebab");
                        let motive = if VANILLA_PAINTING_MOTIVES.contains(&raw_motive) {
                            raw_motive.to_string()
                        } else {
                            "Kebab".to_string()
                        };
                        let entity_id = self.allocate_mca_entity_id();
                        self.paintings.push(ServerPainting {
                            entity_id: entity_id,
                            dimension: dim_i32,
                            hanging_pos,
                            facing,
                            motive,
                            check_ticks: 0,
                        });
                    }
                }
                "Boat"
                | "MinecartRideable"
                | "MinecartChest"
                | "MinecartFurnace"
                | "MinecartTNT"
                | "MinecartHopper"
                | "MinecartCommandBlock" => {
                    let kind = match entity_id_str {
                        "Boat" => VehicleKind::Boat,
                        "MinecartChest" => VehicleKind::ChestMinecart,
                        "MinecartFurnace" => VehicleKind::FurnaceMinecart,
                        "MinecartTNT" => VehicleKind::TntMinecart,
                        "MinecartHopper" => VehicleKind::HopperMinecart,
                        "MinecartCommandBlock" => VehicleKind::CommandBlockMinecart,
                        _ => VehicleKind::Minecart,
                    };
                    let inventory = match kind {
                        VehicleKind::ChestMinecart => parse_mca_items(c, 27),
                        VehicleKind::HopperMinecart => parse_mca_items(c, 5),
                        _ => Vec::new(),
                    };
                    let fuel_ticks = if kind == VehicleKind::FurnaceMinecart {
                        c.get("Fuel")
                            .and_then(NbtTag::as_i16_lossy)
                            .unwrap_or(0)
                            .max(0) as u16
                    } else {
                        0
                    };
                    let tnt_fuse = if kind == VehicleKind::TntMinecart {
                        c.get("TNTFuse")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(-1) as i16
                    } else {
                        -1
                    };
                    let hopper_cooldown = if kind == VehicleKind::HopperMinecart {
                        c.get("TransferCooldown")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(0)
                            .clamp(0, 255) as u8
                    } else {
                        0
                    };
                    let push_x = if kind == VehicleKind::FurnaceMinecart {
                        c.get("PushX").and_then(nbt_tag_as_f64).unwrap_or(0.0)
                    } else {
                        0.0
                    };
                    let push_z = if kind == VehicleKind::FurnaceMinecart {
                        c.get("PushZ").and_then(nbt_tag_as_f64).unwrap_or(0.0)
                    } else {
                        0.0
                    };
                    let custom_display_tile = c.get_bool("CustomDisplayTile").unwrap_or(false);
                    let display_tile = if custom_display_tile {
                        parse_display_tile_id(c)
                    } else {
                        0
                    };
                    let display_data = if custom_display_tile {
                        c.get("DisplayData")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    let display_offset = if custom_display_tile {
                        c.get("DisplayOffset")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(6)
                    } else {
                        0
                    };
                    let custom_name = c
                        .get_string("CustomName")
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let cmd_str = if kind == VehicleKind::CommandBlockMinecart {
                        c.get_string("Command").unwrap_or("").to_string()
                    } else {
                        String::new()
                    };
                    let cmd_success = if kind == VehicleKind::CommandBlockMinecart {
                        c.get("SuccessCount")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    let cmd_track = if kind == VehicleKind::CommandBlockMinecart {
                        c.get_bool("TrackOutput").unwrap_or(true)
                    } else {
                        false
                    };
                    let cmd_last_out = if kind == VehicleKind::CommandBlockMinecart {
                        c.get_string("LastOutput").unwrap_or("").to_string()
                    } else {
                        String::new()
                    };
                    let entity_id = self.allocate_mca_entity_id();
                    if push_x != 0.0
                        || push_z != 0.0
                        || fuel_ticks > 0
                        || custom_display_tile
                        || custom_name.is_some()
                        || kind == VehicleKind::CommandBlockMinecart
                        || !cmd_str.is_empty()
                        || cmd_success != 0
                    {
                        let vex = self.vehicle_extra.entry(entity_id).or_default();
                        vex.push_x = push_x;
                        vex.push_z = push_z;
                        vex.furnace_powered = fuel_ticks > 0;
                        vex.custom_display_tile = custom_display_tile;
                        vex.display_tile = display_tile;
                        vex.display_data = display_data;
                        vex.display_offset = display_offset;
                        vex.custom_name = custom_name;
                        vex.command_block_command = cmd_str;
                        vex.command_block_track_output = cmd_track;
                        vex.command_block_success_count = cmd_success;
                        vex.command_block_last_output = cmd_last_out;
                    }
                    let rider_mob = prev_rider_mob_eid.take();
                    self.vehicles.push(ServerVehicle {
                        entity_id: entity_id,
                        kind,
                        dimension: dim_i32,
                        x,
                        y,
                        z,
                        vx,
                        vy,
                        vz,
                        yaw,
                        rider_conn_id: None,
                        rider_mob_id: rider_mob,
                        inventory,
                        fuel_ticks,
                        tnt_fuse,
                        fall_distance: 0.0,
                        hopper_cooldown,
                    });
                }
                "PrimedTnt" => {
                    prev_rider_mob_eid = None;
                    let entity_id = self.allocate_mca_entity_id();
                    let fuse = c
                        .get("Fuse")
                        .and_then(NbtTag::as_i16_lossy)
                        .unwrap_or(80)
                        .max(1);
                    self.primed_tnts.push(PrimedTnt {
                        entity_id: entity_id,
                        dimension: dim_i32,
                        x,
                        y,
                        z,
                        vx,
                        vy,
                        vz,
                        fuse,
                    });
                }
                "Arrow"
                | "Snowball"
                | "ThrownEgg"
                | "ThrownEnderpearl"
                | "ThrownPotion"
                | "ThrownExpBottle"
                | "EyeOfEnderSignal"
                | "Fireball"
                | "WitherSkull"
                | "FireworksRocketEntity" => {
                    prev_rider_mob_eid = None;
                    let (kind, gravity, drag) = match entity_id_str {
                        "Arrow" => (ProjectileKind::Arrow, 0.05, 0.99),
                        "Snowball" => (ProjectileKind::Snowball, 0.03, 0.99),
                        "ThrownEgg" => (ProjectileKind::Egg, 0.03, 0.99),
                        "ThrownEnderpearl" => (ProjectileKind::EnderPearl, 0.03, 0.99),
                        "ThrownPotion" => (ProjectileKind::SplashPotion, 0.05, 0.99),
                        "ThrownExpBottle" => (ProjectileKind::ExpBottle, 0.07, 0.99),
                        "EyeOfEnderSignal" => (ProjectileKind::EyeOfEnder, 0.0, 1.0),
                        "Fireball" => (ProjectileKind::Fireball, 0.0, 0.95),
                        "WitherSkull" => (ProjectileKind::WitherSkull, 0.0, 0.95),
                        _ => (ProjectileKind::Firework, 0.0, 1.0),
                    };
                    let entity_id = self.allocate_mca_entity_id();
                    let in_ground = c.get_bool("inGround").unwrap_or(false);
                    let stuck_block = if in_ground {
                        let tx = c.get("xTile").and_then(NbtTag::as_i32_lossy).unwrap_or(-1);
                        let ty = c.get("yTile").and_then(NbtTag::as_i32_lossy).unwrap_or(-1);
                        let tz = c.get("zTile").and_then(NbtTag::as_i32_lossy).unwrap_or(-1);
                        if ty >= 0 {
                            Some(BlockPos::new(tx, ty, tz))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    let can_pickup = c
                        .get("pickup")
                        .and_then(NbtTag::as_i32_lossy)
                        .unwrap_or(0)
                        == 1;
                    let ticks_in_ground = c
                        .get("life")
                        .and_then(NbtTag::as_i16_lossy)
                        .unwrap_or(0)
                        .max(0) as u16;
                    let potion_damage = if kind == ProjectileKind::SplashPotion {
                        c.get_compound("Potion")
                            .and_then(|pc| pc.get("Damage").and_then(NbtTag::as_i16_lossy))
                            .or_else(|| c.get("potionValue").and_then(NbtTag::as_i16_lossy))
                            .unwrap_or(16384)
                    } else {
                        0
                    };
                    let damage = c.get("damage").and_then(nbt_tag_as_f64).unwrap_or(2.0);
                    // Exact inverse of `ItemBow.java:42-44`: Power > 0 sets `damage = 2.0 + power * 0.5 + 0.5`.
                    let bow_power = if kind == ProjectileKind::Arrow && damage > 2.5 - 1e-6 {
                        (((damage - 2.5) * 2.0).round() as i32).clamp(1, 10) as u8
                    } else {
                        0
                    };
                    let bow_punch = c
                        .get("punch")
                        .and_then(NbtTag::as_i32_lossy)
                        .unwrap_or(0)
                        .clamp(0, 10) as u8;
                    let bow_flame = c
                        .get("Fire")
                        .and_then(NbtTag::as_i16_lossy)
                        .unwrap_or(-1)
                        > 0;
                    if kind == ProjectileKind::Arrow && c.get_bool("crit").unwrap_or(false) {
                        self.projectile_critical.insert(entity_id);
                    }
                    self.projectiles.push(ActiveProjectile {
                        entity_id: entity_id,
                        kind,
                        owner_conn_id: 0,
                        dimension: dim_i32,
                        x,
                        y,
                        z,
                        vx,
                        vy,
                        vz,
                        yaw,
                        pitch,
                        gravity,
                        drag,
                        age_ticks: 0,
                        potion_damage,
                        bow_power,
                        bow_punch,
                        bow_flame,
                        eye_target_x: x,
                        eye_target_y: y,
                        eye_target_z: z,
                        eye_drop_on_despawn: true,
                        in_ground,
                        stuck_block,
                        can_pickup,
                        ticks_in_ground,
                    });
                }
                other => {
                    if self.state_dat_mob_chunks.contains(&(dim, chunk_x, chunk_z)) {
                        // Even if the mob itself was already restored from `world_state.dat`,
                        // link it as a mount for any `prev_rider_mob_eid` AND carry it forward
                        // so nested `Riding` mobs/vehicles still reattach cleanly (`AnvilChunkLoader.java:333-341`)!
                        let existing_entity_id = self
                            .mobs
                            .iter()
                            .find(|m| {
                                m.dimension == dim_i32
                                    && (m.x - x).abs() < 0.25
                                    && (m.y - y).abs() < 0.5
                                    && (m.z - z).abs() < 0.25
                            })
                            .map(|m| m.entity_id);
                        if let (Some(rider_eid), Some(mount_eid)) =
                            (prev_rider_mob_eid.take(), existing_entity_id)
                            && rider_eid != mount_eid
                        {
                            self.mob_extra.entry(rider_eid).or_default().riding_mob_id =
                                Some(mount_eid);
                        }
                        prev_rider_mob_eid = existing_entity_id;
                        continue;
                    }
                    let Some(mob_type) = parse_mob_type_name(other) else {
                        prev_rider_mob_eid = None;
                        continue;
                    };
                    let Some(spec) = mob_spec(mob_type) else {
                        prev_rider_mob_eid = None;
                        continue;
                    };
                    let entity_id = self.allocate_mca_entity_id();
                    if mob_type == 63 {
                        self.next_mca_entity_id = self.next_mca_entity_id.saturating_add(DRAGON_PARTS);
                    }
                    if let Some(rider_eid) = prev_rider_mob_eid.take()
                        && rider_eid != entity_id
                    {
                        self.mob_extra.entry(rider_eid).or_default().riding_mob_id = Some(entity_id);
                    }
                    prev_rider_mob_eid = Some(entity_id);
                    let hp = c
                        .get_float("HealF")
                        .or_else(|| {
                            c.get("Health").and_then(|t| match *t {
                                NbtTag::Float(f) => Some(f),
                                _ => t.as_i16_lossy().map(f32::from),
                            })
                        })
                        .unwrap_or(spec.max_hp)
                        .max(1.0);
                    let on_ground = c.get_bool("OnGround").unwrap_or(true);
                    let fire_ticks = c.get("Fire").and_then(NbtTag::as_i16_lossy).unwrap_or(0);
                    let air_ticks = c.get("Air").and_then(NbtTag::as_i16_lossy).unwrap_or(300);
                    let custom_name = c
                        .get_string("CustomName")
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let custom_name_visible = c.get_bool("CustomNameVisible").unwrap_or(false);
                    let raw_age = c.get("Age").and_then(NbtTag::as_i32_lossy).unwrap_or(0);
                    let is_baby = raw_age < 0 || c.get_bool("IsBaby").unwrap_or(false);
                    let growth_ticks = if raw_age < 0 { raw_age } else { 0 };
                    let breed_cooldown = if !is_baby && raw_age > 0 {
                        raw_age.min(i32::from(u16::MAX)) as u16
                    } else {
                        0
                    };
                    let in_love_ticks = c
                        .get("InLove")
                        .and_then(NbtTag::as_i32_lossy)
                        .unwrap_or(0)
                        .clamp(0, i32::from(u16::MAX)) as u16;
                    let sheep_color = if mob_type == 91 {
                        (c.get_byte("Color").unwrap_or(0) as u8) & 0x0F
                    } else {
                        0
                    };
                    let sheared = if mob_type == 91 {
                        c.get_bool("Sheared").unwrap_or(false)
                    } else {
                        false
                    };
                    let owner_uuid = c
                        .get_string("OwnerUUID")
                        .filter(|s| !s.is_empty())
                        .or_else(|| c.get_string("Owner").filter(|s| !s.is_empty()))
                        .map(str::to_string);
                    let tamed = if mob_type == 100 {
                        c.get_bool("Tame").unwrap_or(false)
                    } else {
                        owner_uuid.is_some()
                    };
                    let sitting = c.get_bool("Sitting").unwrap_or(false);
                    let collar_color = if mob_type == 95 {
                        c.get_byte("CollarColor")
                            .map(|b| (b as u8) & 0x0F)
                            .unwrap_or(14)
                    } else {
                        14
                    };
                    let saddled = if mob_type == 90 {
                        c.get_bool("Saddle").unwrap_or(false)
                    } else if mob_type == 100 {
                        c.get_compound("SaddleItem").is_some()
                            || c.get_bool("Saddle").unwrap_or(false)
                    } else {
                        false
                    };
                    let cat_type = if mob_type == 98 {
                        c.get("CatType")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(0)
                            .clamp(0, 3) as u8
                    } else if mob_type == 100 {
                        c.get("Type")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(0)
                            .clamp(0, 4) as u8
                    } else {
                        0
                    };
                    let rabbit_type = if mob_type == 101 {
                        c.get("RabbitType")
                            .and_then(NbtTag::as_i32_lossy)
                            .unwrap_or(0)
                            .clamp(0, 99) as u8
                    } else {
                        0
                    };
                    let mut persistent = c.get_bool("PersistenceRequired").unwrap_or(false)
                        || tamed
                        || custom_name.is_some();

                    let leashed_to_fence = if c.get_bool("Leashed").unwrap_or(false)
                        && let Some(leash_c) = c.get_compound("Leash")
                        && let (Some(lx), Some(ly), Some(lz)) = (
                            leash_c.get_int("X"),
                            leash_c.get_int("Y"),
                            leash_c.get_int("Z"),
                        )
                    {
                        let fpos = BlockPos::new(lx, ly, lz);
                        let knot_entity_id = if let Some(&existing_knot) =
                            self.leash_knots.get(&(dim, fpos))
                        {
                            existing_knot
                        } else {
                            let new_knot = self.allocate_mca_entity_id();
                            self.leash_knots.insert((dim, fpos), new_knot);
                            new_knot
                        };
                        Some((fpos, knot_entity_id))
                    } else {
                        None
                    };

                    let mut extra = MobExtraState::default();
                    let mut has_extra = false;
                    match mob_type {
                        120 => {
                            extra.horse_variant = c
                                .get("Profession")
                                .and_then(NbtTag::as_i32_lossy)
                                .unwrap_or(0)
                                .rem_euclid(5);
                            extra.villager_career_id = c
                                .get("Career")
                                .and_then(NbtTag::as_i32_lossy)
                                .unwrap_or(0)
                                .clamp(0, 255) as u8;
                            extra.villager_career_level = c
                                .get("CareerLevel")
                                .and_then(NbtTag::as_i32_lossy)
                                .unwrap_or(0)
                                .clamp(0, 255) as u8;
                            extra.villager_riches = c
                                .get("Riches")
                                .and_then(NbtTag::as_i32_lossy)
                                .unwrap_or(0);
                            extra.villager_willing_to_mate = c.get_bool("Willing").unwrap_or(false);
                            if let Some(offers_c) = c.get_compound("Offers") {
                                extra.villager_offers = parse_villager_offers(offers_c);
                            }
                            has_extra = true;
                        }
                        100 => {
                            extra.horse_attributes = Some(Box::new(HorseAttributes::read(c, hp)));
                            extra.horse_variant =
                                c.get("Variant").and_then(NbtTag::as_i32_lossy).unwrap_or(0);
                            extra.horse_temper =
                                c.get("Temper").and_then(NbtTag::as_i32_lossy).unwrap_or(0);
                            let saddle_item =
                                c.get_compound("SaddleItem").and_then(item_stack_from_nbt);
                            let armor_item =
                                c.get_compound("ArmorItem").and_then(item_stack_from_nbt);
                            if let Some(ref arm) = armor_item {
                                extra.horse_armor = match arm.item_id {
                                    417 => 1,
                                    418 => 2,
                                    419 => 3,
                                    _ => 0,
                                };
                            } else if let Some(armor_c) = c.get_compound("ArmorItem")
                                && let Some(aid) = nbt_item_id_from_compound(armor_c)
                            {
                                extra.horse_armor = match aid {
                                    417 => 1,
                                    418 => 2,
                                    419 => 3,
                                    _ => 0,
                                };
                            }
                            let chested = c.get_bool("ChestedHorse").unwrap_or(false);
                            let has_items_list = c.get_list("Items").is_some();
                            if chested
                                || has_items_list
                                || saddle_item.is_some()
                                || armor_item.is_some()
                            {
                                let inv_len = if chested { 17 } else { 2 };
                                let mut hinv = vec![None; inv_len];
                                hinv[0] = saddle_item;
                                hinv[1] = armor_item;
                                if chested && let Some(items) = c.get_list("Items") {
                                    for tag in items {
                                        let NbtTag::Compound(ic) = tag else { continue };
                                        let Some(slot_idx) =
                                            ic.get_byte("Slot").map(|b| b as u8 as usize)
                                        else {
                                            continue;
                                        };
                                        if slot_idx >= 2
                                            && slot_idx < hinv.len()
                                            && let Some(st) = item_stack_from_nbt(ic)
                                        {
                                            hinv[slot_idx] = Some(st);
                                        }
                                    }
                                }
                                self.horse_inventories.insert(entity_id, hinv);
                            }
                            has_extra = true;
                        }
                        95 => {
                            if c.get_bool("Angry").unwrap_or(false) {
                                extra.wolf_angry = true;
                                has_extra = true;
                            }
                        }
                        54 => {
                            if c.get_bool("IsVillager").unwrap_or(false) {
                                extra.is_zombie_villager = true;
                                has_extra = true;
                            }
                            if let Some(ct) = c.get("ConversionTime").and_then(NbtTag::as_i32_lossy)
                                && ct > -1
                            {
                                extra.conversion_ticks = ct;
                                has_extra = true;
                            }
                            if c.get_bool("CanBreakDoors").unwrap_or(false) {
                                extra.can_break_doors = true;
                                has_extra = true;
                            }
                        }
                        58 => {
                            let carried_id = c
                                .get("carried")
                                .and_then(NbtTag::as_i16_lossy)
                                .unwrap_or(0)
                                .max(0) as u16;
                            if carried_id > 0 {
                                let carried_meta = c
                                    .get("carriedData")
                                    .and_then(NbtTag::as_i16_lossy)
                                    .unwrap_or(0)
                                    .clamp(0, 15) as u8;
                                extra.enderman_carried_block = Some((carried_id, carried_meta));
                                has_extra = true;
                            }
                        }
                        51 => {
                            if let Some(kind) = c.get("SkeletonType").and_then(NbtTag::as_i16_lossy) {
                                extra.is_wither_skeleton = kind == 1;
                                extra.skeleton_type_explicit = true;
                                has_extra = true;
                            }
                        }
                        50 => {
                            if c.get_bool("powered").unwrap_or(false) {
                                extra.creeper_charged = true;
                                has_extra = true;
                            }
                            if let Some(fuse) = c.get("Fuse").and_then(NbtTag::as_i16_lossy)
                                && fuse != 30
                            {
                                extra.creeper_max_fuse = fuse.max(1);
                                has_extra = true;
                            }
                            if c.get_bool("ignited").unwrap_or(false) {
                                extra.creeper_ignited = true;
                                has_extra = true;
                            }
                        }
                        55 | 62 => {
                            if let Some(sz) = c.get("Size").and_then(NbtTag::as_i32_lossy) {
                                extra.slime_size = (sz.max(0) + 1).min(127) as u8;
                                has_extra = true;
                            }
                        }
                        68 => {
                            if c.get_bool("Elder").unwrap_or(false) {
                                extra.is_elder = true;
                                has_extra = true;
                            }
                        }
                        99 => {
                            if c.get_bool("PlayerCreated").unwrap_or(false) {
                                extra.player_created = true;
                                has_extra = true;
                            }
                        }
                        57 => {
                            if let Some(anger) = c.get("Anger").and_then(NbtTag::as_i32_lossy)
                                && anger > 0
                            {
                                extra.pigzombie_anger = anger;
                                has_extra = true;
                            }
                        }
                        67 => {
                            if c.get_bool("PlayerSpawned").unwrap_or(false) {
                                extra.endermite_player_spawned = true;
                                has_extra = true;
                            }
                        }
                        93 => {
                            if c.get_bool("IsChickenJockey").unwrap_or(false) {
                                extra.is_chicken_jockey = true;
                                has_extra = true;
                            }
                        }
                        _ => {}
                    }
                    if let Some(eq_list) = c.get_list("Equipment") {
                        for (idx, tag) in eq_list.iter().enumerate().take(5) {
                            if let NbtTag::Compound(ec) = tag
                                && let Some(st) = item_stack_from_nbt(ec)
                            {
                                extra.equipment[idx] = Some(st);
                                has_extra = true;
                            }
                        }
                    }
                    if let Some(dc_list) = c.get_list("DropChances")
                        && dc_list.len() >= 5
                    {
                        let mut dc = [0.085f32; 5];
                        for (idx, tag) in dc_list.iter().enumerate().take(5) {
                            if let Some(v) = nbt_tag_as_f64(tag) {
                                dc[idx] = v as f32;
                            }
                        }
                        extra.drop_chances = Some(dc);
                        has_extra = true;
                    }
                    if c.get_bool("CanPickUpLoot").unwrap_or(false) {
                        extra.can_pick_up_loot = true;
                        has_extra = true;
                    }
                    if extra.is_elder {
                        persistent = true;
                    }
                    if let Some(eff_list) = c.get_list("ActiveEffects") {
                        let parsed = parse_active_effects(eff_list);
                        if !parsed.is_empty() {
                            extra.effects = parsed;
                            has_extra = true;
                        }
                    }
                    if has_extra {
                        self.mob_extra.insert(entity_id, extra);
                    }

                    self.mobs.push(ServerMob {
                        entity_id: entity_id,
                        mob_type,
                        kind: spec.kind,
                        dimension: dim_i32,
                        x,
                        y,
                        z,
                        vx,
                        vy,
                        vz,
                        yaw,
                        pitch,
                        head_yaw: yaw,
                        on_ground,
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
                        dragon: DragonState::for_mob(mob_type, self.config.seed, entity_id, c.get_bool("NoAI").unwrap_or(false)),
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
        }
    }
}
