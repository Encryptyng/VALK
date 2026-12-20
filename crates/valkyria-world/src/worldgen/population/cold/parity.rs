//! Java fixtures from tools/parity/ColdPopulationOracle.java. Set VALK_COLD_ORACLE
//! to the directory containing cold.txt and cold.bin to compare each changed block.
use super::*;

fn terrain(ice: bool, test: i32, x: i32, y: i32, z: i32) -> u16 {
    use gen_blocks::*;
    let top = match test {
        1 => 54 + ((x * 5 + z * 13) & 15),
        2 => {
            return match y {
                64 => SNOW_LAYER,
                63 if ice => SNOW_BLOCK,
                63 => SAND,
                _ => AIR,
            };
        }
        3 => 2,
        4 => 253,
        5 => 133,
        6 => 66,
        7 => return AIR,
        _ => 64,
    };
    if y == top {
        if test == 1 && (x + z) & 3 == 0 {
            return if ice { ICE } else { PODZOL };
        }
        return if ice { SNOW_BLOCK } else { GRASS };
    }
    if test == 5 {
        return match y {
            130 => PACKED_ICE,
            50 => STONE,
            _ => AIR,
        };
    }
    if test == 6 && y == top + 1 {
        return match (x + z) & 7 {
            0 => WATER,
            1 => OAK_LOG,
            _ => AIR,
        };
    }
    if (top - 3..top).contains(&y) {
        return DIRT | ((x + z) % 3) as u16;
    }
    if y == top - 4 { GRANITE } else { AIR }
}

fn base(g: &OverworldGenerator, ice: bool, test: i32) -> [Arc<BaseColumn>; 4] {
    let mut inputs = Patch::empty(g).input;
    for (i, col) in inputs.iter_mut().enumerate() {
        let c = &mut Arc::get_mut(col).unwrap().chunk;
        for x in 0..16 {
            for z in 0..16 {
                let wx = (x + (i & 1) * 16) as i32;
                let wz = (z + (i >> 1) * 16) as i32;
                for y in 0..256 {
                    let state = terrain(ice, test, wx, y, wz);
                    if state != gen_blocks::AIR {
                        c.set_block(x, y as usize, z, state);
                    }
                }
            }
        }
    }
    inputs
}

#[test]
fn ice_spikes_paths_and_taiga_boulders_match_biome_decorate() {
    let dir = std::env::var_os("VALK_COLD_ORACLE").map(std::path::PathBuf::from);
    let text = dir
        .as_ref()
        .map(|p| std::fs::read_to_string(p.join("cold.txt")).unwrap());
    let raw = dir
        .as_ref()
        .map(|p| std::fs::read(p.join("cold.bin")).unwrap());
    let g = OverworldGenerator::new(0);
    let mut fixtures = HashMap::new();
    let mut index = 0;
    let mut cases = 0;
    let mut changed = [0; 2];
    let mut crossed = [false; 2];
    for line in text
        .as_deref()
        .unwrap_or(include_str!("reference.txt"))
        .lines()
    {
        let v = line.split_whitespace().collect::<Vec<_>>();
        let ice = v[0] == "140";
        let case: i32 = v[1].parse().unwrap();
        let seed: i64 = v[2].parse().unwrap();
        let inputs = fixtures
            .entry((ice, case))
            .or_insert_with(|| base(&g, ice, case));
        let mut patch = Patch::new(&g, inputs.clone());
        let mut rng = WorldGenRng::new(seed);
        if ice {
            patch.ice_spikes(&mut rng);
        } else {
            patch.taiga_boulders(&mut rng);
        }
        assert_eq!(
            rng.next_i32(),
            v[3].parse::<i32>().unwrap(),
            "after decorate: {line}"
        );
        let mut edits = Vec::new();
        let mut touched = [false; 4];
        for (&key, &state) in &patch.edits {
            let (x, y, z) = (
                (key & 31) as i32,
                (key >> 10) as i32,
                ((key >> 5) & 31) as i32,
            );
            if terrain(ice, case, x, y, z) != state {
                edits.push((key, state));
                touched[((x >> 4) + 2 * (z >> 4)) as usize] = true;
            }
        }
        crossed[usize::from(ice)] |= touched.iter().filter(|&&b| b).count() > 1;
        changed[usize::from(ice)] += edits.len();
        assert_eq!(
            edits.len(),
            v[4].parse::<usize>().unwrap(),
            "changed count: {line}"
        );
        edits.sort_unstable();
        let mut hash = 0xcbf29ce484222325_u64;
        for (key, state) in edits {
            hash = (hash ^ u64::from(key)).wrapping_mul(0x100000001b3);
            hash = (hash ^ u64::from(state)).wrapping_mul(0x100000001b3);
            if let Some(bytes) = &raw {
                let expected_key = u32::from_be_bytes(bytes[index..index + 4].try_into().unwrap());
                let expected_state =
                    u16::from_be_bytes(bytes[index + 4..index + 6].try_into().unwrap());
                assert_eq!(
                    (key, state),
                    (expected_key, expected_state),
                    "block: {line}"
                );
            }
            index += 6;
        }
        assert_eq!(hash, u64::from_str_radix(v[5], 16).unwrap(), "{line}");
        cases += 1;
    }
    assert!(cases >= 40);
    assert_eq!(crossed, [true, true]);
    if let Some(bytes) = raw {
        assert_eq!(index, bytes.len());
        println!(
            "{cases} runs, {} packed ice and {} mossy cobblestone changes",
            changed[1], changed[0]
        );
    }
}
