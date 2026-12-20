//! Biome climate rules shared by terrain, rendering and server block updates.

use super::{Biome, biome};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BiomePrecipitation {
    None,
    Rain,
    Snow,
}

impl Biome {
    /// Server block updates check rainfall and snow. The End has positive
    /// rainfall but a disabled weather renderer, so this differs from the mesh.
    #[inline]
    pub const fn can_rain(&self) -> bool {
        !matches!(self.precipitation, BiomePrecipitation::Snow) && self.rainfall > 0.0
    }

    #[inline]
    pub const fn is_high_humidity(&self) -> bool {
        self.rainfall > 0.85
    }

    /// Server block updates use the height alone, without sampling column noise.
    #[inline]
    pub fn temperature_at_height(&self, y: i32) -> f32 {
        if y > 64 {
            self.temperature - (y - 64) as f32 * 0.05 / 30.0
        } else {
            self.temperature
        }
    }
}

/// Terrain and foliage sample column noise at (x/8, z/8), multiplied by 4.
/// Keep the original f32 operation order so snow lines do not move.
#[inline]
pub fn temperature_with_noise(base: f32, y: i32, noise_offset: f32) -> f32 {
    if y > 64 {
        base - (noise_offset + y as f32 - 64.0) * 0.05 / 30.0
    } else {
        base
    }
}

#[inline]
pub const fn biome_precipitation(id: u8) -> BiomePrecipitation {
    biome(id).precipitation
}

/// The weather mesh uses the low-temperature bands that can freeze within
/// build height. Warmer rain biomes use the historical 0.8 approximation.
/// Preserve this and the pre-divided lapse rate at the rain/snow boundary.
#[inline]
pub fn biome_precipitation_at_height(id: u8, y: i32) -> BiomePrecipitation {
    let entry = biome(id);
    if y <= 64 || entry.precipitation != BiomePrecipitation::Rain {
        return entry.precipitation;
    }
    let base = if entry.temperature <= 0.30 {
        entry.temperature
    } else {
        0.80
    };
    let temp = base - (y - 64) as f32 * (0.05 / 30.0);
    if temp < 0.15 {
        BiomePrecipitation::Snow
    } else {
        BiomePrecipitation::Rain
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biomes::ids;

    #[test]
    fn dry_cold_and_rainy_biomes_keep_their_precipitation_bands() {
        use BiomePrecipitation::*;
        assert!(biome(ids::SKY).can_rain());
        assert_eq!(biome(ids::SKY).precipitation, None);
        for id in 0..=u8::MAX {
            let base = match id {
                2 | 8 | 9 | 17 | 35..=39 | 130 | 163..=167 => None,
                10..=13 | 26 | 30 | 31 | 140 | 158 => Snow,
                _ => Rain,
            };
            assert_eq!(biome_precipitation(id), base);
            let temp = match id {
                3 | 20 | 25 | 34 | 131 | 162 => 0.20,
                5 | 19 | 133 | 160 | 161 => 0.25,
                32 | 33 => 0.30,
                _ => 0.80,
            };
            for y in -1..=512 {
                let cold = temp - (y - 64) as f32 * (0.05 / 30.0) < 0.15;
                let expected = if base == Rain && cold { Snow } else { base };
                assert_eq!(biome_precipitation_at_height(id, y), expected, "id={id}, y={y}");
            }
        }
    }

    #[test]
    fn only_terrain_uses_column_noise_above_sea_level() {
        let hills = biome(ids::EXTREME_HILLS);
        assert_eq!(temperature_with_noise(hills.temperature, 64, 4.), hills.temperature);
        let plain = hills.temperature_at_height(94);
        assert_eq!(temperature_with_noise(hills.temperature, 94, 0.), plain);
        assert!(temperature_with_noise(hills.temperature, 94, 4.) < plain);
        assert!(temperature_with_noise(hills.temperature, 94, -4.) > plain);
    }
}
