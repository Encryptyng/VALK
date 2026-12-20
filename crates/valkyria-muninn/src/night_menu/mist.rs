//! Low drifting fog, depth-tested against the bridge, cliffs or lake shore.
use glam::Vec3;
use valkyria_models::EntityVertex;
use valkyria_render::{EntityBatchTexture, FrameExtras, LitEntityBatch};

struct Bank {
    z: f32,
    span: f32,
    // Vertical profile as (height, opacity) pairs, from the ground up.
    profile: [(f32, f32); 4],
    amplitude: f32,
    drift: f32,
}

const CASTLE: [Bank; 3] = [
    Bank {
        z: -49.,
        span: 90.,
        profile: [(24., 0.9), (47., 0.59), (54., 0.27), (65., 0.)],
        amplitude: 3.6,
        drift: 0.38,
    },
    Bank {
        z: -30.,
        span: 60.,
        profile: [(22., 0.65), (35., 0.3), (41., 0.17), (49., 0.)],
        amplitude: 3.,
        drift: 0.51,
    },
    Bank {
        z: -21.,
        span: 46.,
        profile: [(37., 0.), (41., 0.055), (43., 0.125), (48., 0.)],
        amplitude: 1.55,
        drift: 0.67,
    },
];
const LAKE: [Bank; 2] = [
    Bank {
        z: -1.,
        span: 22.,
        profile: [(61., 0.07), (62.95, 0.22), (63.45, 0.105), (64.55, 0.)],
        amplitude: 0.38,
        drift: 0.32,
    },
    Bank {
        z: 4.7,
        span: 16.,
        profile: [(62.5, 0.), (62.95, 0.11), (63.18, 0.065), (63.92, 0.)],
        amplitude: 0.18,
        drift: 0.54,
    },
];

pub(super) fn draw(frame_extras: &mut FrameExtras, elapsed_secs: f32, castle: bool) {
    let (banks, [r, g, b]): (&[Bank], [f32; 3]) = if castle {
        (&CASTLE, [0.44, 0.47, 0.51])
    } else {
        (&LAKE, [0.51, 0.62, 0.77])
    };
    const SECTIONS: u32 = 48;
    let mut batch = LitEntityBatch::translucent(
        EntityBatchTexture::CachedPlayerSkin(super::valley::GLOW),
        Vec::with_capacity(banks.len() * 4 * (SECTIONS as usize + 1)),
        Vec::with_capacity(banks.len() * 18 * SECTIONS as usize),
        15,
        15,
        true,
    );
    batch.no_fog = true;
    for bank in banks {
        for col in 0..=SECTIONS {
            let u = col as f32 / SECTIONS as f32 * 2. - 1.;
            let a = u * 13. - elapsed_secs * bank.drift + bank.z;
            let ripple = (a * 2.7 + elapsed_secs * 0.19).sin();
            let height = bank.amplitude * (a.sin() + 0.42 * ripple);
            let density = (0.79 + 0.19 * (a * 1.6).cos() + 0.08 * ripple) * (1. - u.abs().powi(6));
            for (row, (y, alpha)) in bank.profile.into_iter().enumerate() {
                let i = batch.verts.len() as u32;
                batch.verts.push(EntityVertex {
                    pos: [u * bank.span, y + height * (row as f32 / 3.), bank.z],
                    uv: [0.5; 2],
                    normal: Vec3::Z.to_array(),
                    color: [r, g, b, (alpha * density).min(1.)],
                });
                if col > 0 && row > 0 {
                    batch.indices.extend([i - 5, i - 1, i - 4, i - 4, i - 1, i]);
                }
            }
        }
    }
    frame_extras.lit_entity_batches.push(batch);
}
