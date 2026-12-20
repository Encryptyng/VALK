//! Chest minecarts are entities, so place them only on the fresh chunk path.
//! Reuse the normal vehicle initialization and let chunk sync announce them.
use super::*;
use valkyria_inventory::advanced_containers::JavaRandom as EnchantRandom;

impl ServerWorld {
    pub(super) fn spawn_generated_minecarts(&mut self, cx: i32, cz: i32, chunk: &ChunkColumnData) {
        let carts = self.overworld_gen().mineshaft_chest_minecarts(cx, cz);
        // unload_distant_chunks evicts columns but retains live entities. A
        // subsequent Anvil load must not import their just-saved copies.
        if carts.is_empty() || !self.mca_entities_imported_chunks.insert((0, cx, cz)) {
            return;
        }
        for cart in carts {
            let [x, y, z] = cart.rail;
            if chunk.get_block((x & 15) as usize, y as usize, (z & 15) as usize) >> 4 != 66 {
                continue;
            }
            let [wx, wy, wz] = cart.rail.map(|v| f64::from(v) + 0.5);
            if self.vehicles.iter().any(|v| {
                v.dimension == 0
                    && v.kind == VehicleKind::ChestMinecart
                    && v.x == wx
                    && v.y == wy
                    && v.z == wz
            }) {
                continue;
            }
            let mut id = self.allocate_mca_entity_id();
            spawn_server_vehicle(
                VehicleKind::ChestMinecart,
                0,
                wx,
                wy,
                wz,
                0.0,
                self,
                &HashMap::new(),
                &mut id,
            );
            let inventory = &mut self
                .vehicles
                .last_mut()
                .expect("new chest minecart")
                .inventory;
            for entry in cart.items {
                let mut stack = ItemStack::new(entry.item_id, entry.count, entry.damage);
                if let Some(level) = entry.enchant_level {
                    let mut rng = EnchantRandom::new(cart.book_seed);
                    stack.nbt = Some(structure_book_tag(&mut rng, i32::from(level)));
                }
                inventory[usize::from(entry.slot)] = Some(stack);
            }
            // Persist the source chunk even when the cart leaves before the first save.
            self.dirty_chunks.insert((0, cx, cz));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_mineshaft_cart_survives_anvil_and_does_not_respawn() {
        let seed = 2026189;
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/vanilla-20261219/structures")
            .join(format!(
                "cart_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&dir).unwrap();
        let open = || {
            ServerWorld::new(
                IntegratedServerConfig {
                    seed,
                    superflat: false,
                    ..Default::default()
                },
                Arc::new(DefaultOverworldChunkProvider::new(seed)),
                Some(dir.clone()),
            )
        };
        let target = |v: &&ServerVehicle| {
            v.kind == VehicleKind::ChestMinecart
                && v.dimension == 0
                && (v.x, v.y, v.z) == (170.5, 22.5, 531.5)
        };
        let inventory = {
            let mut world = open();
            let col = world.get_or_generate_chunk(10, 33);
            assert_eq!(col.get_block(10, 22, 3) >> 4, 66);
            let cart = world
                .vehicles
                .iter()
                .find(target)
                .expect("Java chest minecart at rail (170,22,531)");
            let inv = cart.inventory.clone();
            let items = inv
                .iter()
                .enumerate()
                .filter_map(|(slot, stack)| stack.as_ref().map(|s| (slot, s.item_id, s.count)))
                .collect::<Vec<_>>();
            assert_eq!(items, [(3, 329, 1), (6, 265, 2), (19, 331, 8)]);
            let original_id = cart.entity_id;
            world.unload_distant_chunks(&HashMap::new());
            assert!(!world.chunks.contains_key(&(10, 33)));
            world.get_or_generate_chunk(10, 33);
            assert_eq!(world.vehicles.iter().filter(target).count(), 1);
            let restored = world.vehicles.iter().find(target).unwrap();
            assert_eq!(restored.entity_id, original_id);
            assert_eq!(restored.inventory, inv);
            save_world_state(&mut world, &HashMap::new(), None);
            inv
        };
        {
            let mut world = open();
            world.pregenerate_chunks_parallel(0, &[(10, 33), (10, 32), (11, 32)]);
            world.get_or_generate_chunk(10, 33);
            assert_eq!(world.vehicles.iter().filter(target).count(), 1);
            let cart = world.vehicles.iter_mut().find(|v| target(&&**v)).unwrap();
            assert_eq!(cart.inventory, inventory);
            cart.inventory.fill(None);
            save_world_state(&mut world, &HashMap::new(), None);
        }
        {
            let mut world = open();
            world.get_or_generate_chunk(10, 33);
            assert_eq!(world.vehicles.iter().filter(target).count(), 1);
            assert!(
                world
                    .vehicles
                    .iter()
                    .find(target)
                    .unwrap()
                    .inventory
                    .iter()
                    .all(Option::is_none)
            );
            let cart_id = world.vehicles.iter().find(target).unwrap().entity_id;
            world.vehicles.retain(|v| v.entity_id != cart_id);
            world.vehicle_extra.remove(&cart_id);
            world.mark_chunk_dirty_at(0, BlockPos::new(170, 22, 531));
            save_world_state(&mut world, &HashMap::new(), None);
        }
        {
            let mut world = open();
            world.get_or_generate_chunk(10, 33);
            assert_eq!(
                world.vehicles.iter().filter(target).count(),
                0,
                "removed cart respawned"
            );
        }
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/vanilla-20261219/structures")
            .canonicalize()
            .unwrap();
        let dir = dir.canonicalize().unwrap();
        assert_eq!(dir.parent(), Some(base.as_path()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
