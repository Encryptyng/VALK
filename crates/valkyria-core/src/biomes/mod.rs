//! Shared biome identity and climate for world generation, weather, the UI and the server.
//! Terrain, surface blocks and decoration belong to the world generator.

mod climate;
mod registry;

pub use climate::{BiomePrecipitation, biome_precipitation, biome_precipitation_at_height, temperature_with_noise};
pub use registry::{VANILLA_189_BIOME_IDS, ids, layer_ids};

/// Biomes with the same family can meet across a GenLayer boundary.
/// Mesa plateaus also have a directional exception in the generator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiomeClass {
    Ocean,
    Plains,
    Desert,
    Hills,
    Forest,
    Taiga,
    Swamp,
    River,
    Hell,
    End,
    Snow,
    MushroomIsland,
    Beach,
    Jungle,
    StoneBeach,
    Savanna,
    Mesa,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Biome {
    pub id: u8,
    pub name: &'static str,
    pub class: BiomeClass,
    pub temperature: f32,
    pub rainfall: f32,
    pub precipitation: BiomePrecipitation,
}

/// Read a stored biome byte. Unknown IDs use Plains, including its ID.
#[inline]
pub const fn biome(id: u8) -> &'static Biome {
    &registry::BY_ID[id as usize]
}

/// GenLayer needs to distinguish an unassigned ID from an actual Plains cell.
#[inline]
pub const fn find_biome(id: i32) -> Option<&'static Biome> {
    let entry = biome(id as u8);
    if entry.id as i32 == id { Some(entry) } else { None }
}

pub const fn biome_name(id: u8) -> &'static str {
    biome(id).name
}

/// Parse a flat-world preset name, accepting mixed case and surrounding whitespace.
pub fn biome_id_by_name(name: &str) -> u8 {
    let name = name.trim();
    VANILLA_189_BIOME_IDS
        .into_iter()
        .find(|&id| biome_name(id).eq_ignore_ascii_case(name))
        .unwrap_or(ids::PLAINS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_round_trips_all_valid_ids_and_rejects_layer_sentinels() {
        assert!(VANILLA_189_BIOME_IDS.windows(2).all(|pair| pair[0] < pair[1]));
        for id in 0..=u8::MAX {
            let entry = biome(id);
            if VANILLA_189_BIOME_IDS.contains(&id) {
                assert_eq!(find_biome(id.into()), Some(entry));
                assert_eq!(entry.id, id);
                assert_eq!(biome_id_by_name(entry.name), id);
            } else {
                assert_eq!(find_biome(id.into()), None);
                assert_eq!(entry, biome(ids::PLAINS));
            }
        }
        for id in [-256, -1, 256, 257, 0x1000] {
            assert_eq!(find_biome(id), None);
        }
        assert_eq!(biome_id_by_name("  fLoWer fOreSt "), ids::FLOWER_FOREST);
        assert_eq!(biome_id_by_name("unknown"), ids::PLAINS);
    }
}
