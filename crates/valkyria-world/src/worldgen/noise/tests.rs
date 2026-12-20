use super::*;

fn hash_values(values: &[f64]) -> u64 {
    values.iter().fold(0xcbf29ce484222325_u64, |hash, value| {
        (hash ^ value.to_bits()).wrapping_mul(0x100000001b3)
    })
}

/// Pre-refactor f64 fingerprints exercise the flat path and both sides of
/// the stack-table limits, including samples within the same lattice cell.
#[test]
fn lattice_interpolation_is_bit_exact_for_flat_cached_and_large_regions() {
    let mut rng = WorldGenRng::new(-4025137);
    let improved = NoiseGeneratorImproved::new(&mut rng);
    for (width, height, depth, expected) in [
        (16, 1, 16, 0xdbc9c517eebf3232),
        (5, 33, 5, 0xdcb3a479a8b24b3d),
        (7, 34, 4, 0x84173ed7d6e69ed2),
        (5, 27, 17, 0x8fdfd97f8a69fc23),
    ] {
        let mut values = vec![0.125; width * height * depth];
        improved.populate_noise_array(
            &mut values,
            -11.25,
            4.875,
            -833.0,
            width,
            height,
            depth,
            0.007,
            0.11,
            0.38,
            0.75,
        );
        assert_eq!(hash_values(&values), expected);
    }
    let simplex = NoiseGeneratorPerlin::new(&mut rng, 4);
    let mut values = [0.125; 256];
    simplex.get_region_into(&mut values, -0.75, 4.5, 16, 16, 0.025, 0.05, 0.75);
    assert_eq!(hash_values(&values), 0x9ba7b1476ccaa866);
    assert_eq!(rng.raw_state(), 91451927523272);
}

#[test]
fn region_outputs_keep_their_distinct_buffer_contracts() {
    let noise = NoiseGeneratorPerlin::new(&mut WorldGenRng::new(417), 3);
    let mut slice = [1.0; 24];
    noise.get_region_into(&mut slice, 11., -7., 4, 5, 0.65, 0.6, 0.5);
    let owned = noise.get_region(Some(vec![1.0; 24]), 11., -7., 4, 5, 0.65, 0.6, 0.5);
    assert_eq!(&slice[..20], &owned[..20]);
    assert_eq!(&slice[20..], &[1.; 4]);
    assert_eq!(&owned[20..], &[0.; 4]);
}
