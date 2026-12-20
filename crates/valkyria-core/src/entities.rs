//! EntityList names used by saved worlds, spawners and chat. Object spawn
//! packet IDs use a different number space and must not go into this table.

macro_rules! mob_registry {
    ($($key:ident = $id:literal, $name:literal $(, $alias:literal)*;)*) => {
        $(pub const $key: u8 = $id;)*

        pub const MOB_IDS: &[u8] = &[$($key,)*];

        pub const fn mob_name(id: u8) -> Option<&'static str> {
            match id {
                $($key => Some($name),)*
                _ => None,
            }
        }

        /// Spawner names are case-sensitive. Command aliases are handled separately.
        pub fn mob_id(name: &str) -> Option<u8> {
            match name {
                $($name => Some($key),)*
                _ => None,
            }
        }

        /// Server commands and imports also accept legacy alternate spellings.
        pub fn parse_mob_name(raw: &str) -> Option<u8> {
            let input = raw.strip_prefix("minecraft:").unwrap_or(raw);
            $(if input.eq_ignore_ascii_case($name) $(|| input.eq_ignore_ascii_case($alias))* {
                return Some($key);
            })*
            None
        }
    };
}

mob_registry! {
    MOB_ID_CREEPER = 50, "Creeper";
    MOB_ID_SKELETON = 51, "Skeleton";
    MOB_ID_SPIDER = 52, "Spider";
    MOB_ID_GIANT = 53, "Giant";
    MOB_ID_ZOMBIE = 54, "Zombie";
    MOB_ID_SLIME = 55, "Slime";
    MOB_ID_GHAST = 56, "Ghast";
    MOB_ID_PIG_ZOMBIE = 57, "PigZombie", "zombie_pigman";
    MOB_ID_ENDERMAN = 58, "Enderman";
    MOB_ID_CAVE_SPIDER = 59, "CaveSpider", "cave_spider";
    MOB_ID_SILVERFISH = 60, "Silverfish";
    MOB_ID_BLAZE = 61, "Blaze";
    MOB_ID_MAGMA_CUBE = 62, "LavaSlime", "magmacube", "magma_cube";
    MOB_ID_ENDER_DRAGON = 63, "EnderDragon", "ender_dragon";
    MOB_ID_WITHER = 64, "WitherBoss", "wither";
    MOB_ID_BAT = 65, "Bat";
    MOB_ID_WITCH = 66, "Witch";
    MOB_ID_ENDERMITE = 67, "Endermite";
    MOB_ID_GUARDIAN = 68, "Guardian";
    MOB_ID_PIG = 90, "Pig";
    MOB_ID_SHEEP = 91, "Sheep";
    MOB_ID_COW = 92, "Cow";
    MOB_ID_CHICKEN = 93, "Chicken";
    MOB_ID_SQUID = 94, "Squid";
    MOB_ID_WOLF = 95, "Wolf";
    MOB_ID_MOOSHROOM = 96, "MushroomCow", "mooshroom";
    MOB_ID_SNOWMAN = 97, "SnowMan", "snow_golem", "snowgolem";
    MOB_ID_OCELOT = 98, "Ozelot", "ocelot";
    MOB_ID_IRON_GOLEM = 99, "VillagerGolem", "iron_golem", "irongolem";
    MOB_ID_HORSE = 100, "EntityHorse", "horse";
    MOB_ID_RABBIT = 101, "Rabbit";
    MOB_ID_VILLAGER = 120, "Villager";
}

pub fn entity_id(name: &str) -> Option<u8> {
    match name {
        "Item" => Some(1),
        "XPOrb" => Some(2),
        "LeashKnot" => Some(8),
        "Painting" => Some(9),
        "Arrow" => Some(10),
        "Snowball" => Some(11),
        "Fireball" => Some(12),
        "SmallFireball" => Some(13),
        "ThrownEnderpearl" => Some(14),
        "EyeOfEnderSignal" => Some(15),
        "ThrownPotion" => Some(16),
        "ThrownExpBottle" => Some(17),
        "ItemFrame" => Some(18),
        "WitherSkull" => Some(19),
        "PrimedTnt" => Some(20),
        "FallingSand" => Some(21),
        "FireworksRocketEntity" => Some(22),
        "ArmorStand" => Some(30),
        "MinecartCommandBlock" => Some(40),
        "Boat" => Some(41),
        "MinecartRideable" => Some(42),
        "MinecartChest" => Some(43),
        "MinecartFurnace" => Some(44),
        "MinecartTNT" => Some(45),
        "MinecartHopper" => Some(46),
        "MinecartSpawner" => Some(47),
        "Mob" => Some(48),
        "Monster" => Some(49),
        "EnderCrystal" => Some(200),
        _ => mob_id(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mob_ids_and_canonical_names_round_trip() {
        assert_eq!(MOB_IDS.len(), 32);
        for &id in MOB_IDS {
            let name = mob_name(id).unwrap();
            assert_eq!(mob_id(name), Some(id));
            assert_eq!(entity_id(name), Some(id));
            assert_eq!(
                parse_mob_name(&format!("minecraft:{}", name.to_ascii_lowercase())),
                Some(id)
            );
        }
    }

    #[test]
    fn commands_accept_aliases_but_saved_spawners_keep_exact_names() {
        for (alias, id) in [
            ("minecraft:zombie_pigman", 57),
            ("IRON_GOLEM", 99),
            ("horse", 100),
            ("Ocelot", 98),
        ] {
            assert_eq!(parse_mob_name(alias), Some(id));
            assert_eq!(mob_id(alias), None);
        }
        assert_eq!(entity_id("EnderCrystal"), Some(200));
        assert_eq!(mob_id("EnderCrystal"), None);
        assert_eq!(entity_id("unknown"), None);
    }
}
