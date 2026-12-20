//! Cinematic still lifes. Texture names refer to the unmodified base archive.
//! Bake light into vertices once; both render backends retain the resulting mesh.
use super::{lighting, model, nightfall, seasons, valley, vanilla};
use glam::{Mat4, Vec3, vec3};
use valkyria_assets::BlockAtlas;
use valkyria_models::{
    EntityVertex, held_item_3d::build_extruded_item_quads_from_rgba,
    tile_entities::build_chest_mesh,
};
use valkyria_render::{
    EntityBatchTexture, ExtraEntityTexture as Tex, FrameExtras, LitEntityBatch, RetainedLitDraw,
    RetainedLitEntityPack,
};
use serde::Deserialize;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Block,
    Plane,
    Item,
    Chest,
}
fn white() -> [f32; 3] {
    [1.; 3]
}
#[derive(Deserialize)]
struct Prop {
    kind: Kind,
    at: [f32; 3],
    size: [f32; 3],
    #[serde(default)]
    rot: [f32; 3],
    #[serde(default = "white")]
    tint: [f32; 3],
    #[serde(default)]
    tex: String,
    #[serde(default)]
    emit: bool,
    #[serde(default)]
    detail: bool,
}
#[derive(Deserialize)]
pub(super) struct Stage {
    props: Vec<Prop>,
    #[serde(default)]
    night: Option<nightfall::Night>,
    #[serde(skip)]
    vanilla: Option<vanilla::Tiles>,
    #[serde(skip)]
    scenery: Vec<FacePatch>,
    lamp: [f32; 3],
    eye: [f32; 3],
    #[serde(skip)]
    cache: Option<Cache>,
    #[serde(skip)]
    reduced: bool,
}
impl Prop {
    fn matrix(&self) -> Mat4 {
        let [x, y, z] = self.rot.map(f32::to_radians);
        Mat4::from_translation(self.at.into())
            * Mat4::from_rotation_z(z)
            * Mat4::from_rotation_y(y)
            * Mat4::from_rotation_x(x)
            * Mat4::from_scale(self.size.into())
    }
}
struct Cache {
    mesh: RetainedLitEntityPack,
    lake: Option<Arc<valkyria_assets::RgbaTexture>>,
}

const BASE: Vec3 = vec3(0., 65., 0.);
impl Stage {
    pub fn validate(&self) -> Result<(), String> {
        if self.props.is_empty()
            || self.props.len() > 2048
            || self.props.iter().filter(|p| p.kind == Kind::Item).count() > 32
        {
            return Err("Invalid prop count".into());
        }
        let good = |p: &[f32; 3]| p.iter().all(|v| v.abs() <= 64.);
        if !good(&self.lamp) || !good(&self.eye) {
            return Err("Invalid camera or lamp".into());
        }
        for p in &self.props {
            if !good(&p.at)
                || !p.size.iter().all(|&x| (0.0001..=64.).contains(&x))
                || !p.tint.iter().all(|&x| (0.0..=6.).contains(&x))
                || !p.rot.iter().all(|v| v.abs() <= 3600.)
                || p.tex.len() > 128
                || (p.kind != Kind::Chest && p.tex.is_empty())
            {
                return Err("Invalid Studio prop".into());
            }
        }
        if let Some(n) = &self.night {
            n.validate()?;
        }
        Ok(())
    }
    pub fn load_base(
        &mut self,
        jar: &std::path::Path,
        blocks: &[(i32, i32, i32, u16)],
        world: &valkyria_world::ClientWorld,
    ) -> Result<(), String> {
        use valkyria_world::block_registry::{block_props, face_texture_and_tint};
        let mut keys = std::collections::BTreeSet::new();
        let mut chest = false;
        for prop in &self.props {
            if prop.kind == Kind::Chest {
                chest = true;
            } else {
                keys.insert((prop.kind == Kind::Item, prop.tex.as_str()));
            }
        }
        let mut scenery = vec![];
        for &(x, y, z, st) in blocks {
            let thin =
                self.night.is_some() && matches!(st >> 4, 31 | 37 | 38 | 50 | 64 | 102 | 106);
            let mut add_part = |lo: [i32; 3], hi: [i32; 3]| {
                let min = Vec3::from_array(lo.map(|u| u as f32 / 16.));
                let max = Vec3::from_array(hi.map(|u| u as f32 / 16.));
                let extent = max - min;
                let origin = vec3(x as f32, y as f32, z as f32);
                for face in valkyria_core::Face::ALL {
                    let [dx, dy, dz] = face.normal();
                    if thin && dz != 1 {
                        continue;
                    }
                    let n = vec3(dx as f32, dy as f32, dz as f32);
                    let edge = (min + max + n * extent) * 0.5;
                    if !thin && (edge.dot(n) == 1. || edge.dot(n) == 0.) {
                        let adjacent = world.get_block(x + dx, y + dy, z + dz);
                        if (adjacent == st && extent == Vec3::ONE) || block_props(adjacent).opaque {
                            continue;
                        }
                    }
                    let (name, tint) = face_texture_and_tint(st, face);
                    keys.insert((false, name));
                    if thin && name == "torch_on" {
                        keys.insert((false, "coal_block"));
                    }
                    let at = origin + if thin { Vec3::splat(0.5) } else { edge };
                    let artificial = self.night.as_ref().map_or([Vec3::ZERO; 4], |night| {
                        night.bake_face(world, at, n, extent)
                    });
                    let sky_access = if self.night.is_some()
                        && !thin
                        && at.z < -15.
                        && at.z > -74.
                        && at.x.abs() < 29.
                        && extent == Vec3::ONE
                        && block_props(st).opaque
                    {
                        nightfall::Night::sky_access(world, at, n)
                    } else {
                        [1.; 4]
                    };
                    scenery.push(FacePatch {
                        sky_access,
                        artificial,
                        at,
                        extent,
                        face,
                        name,
                        tint,
                    });
                }
            };
            if self.night.is_none() || !block_parts(world, [x, y, z], st, &mut add_part) {
                add_part([0; 3], [16; 3]);
            }
            if scenery.len() > 90000 {
                return Err("Too many visible stage faces".into());
            }
        }
        self.vanilla = Some(vanilla::load(jar, keys, chest)?);
        if self.night.is_some() {
            // Coarse front-to-back order helps early depth rejection. Keep the
            // original order for coplanar details in the same block layer.
            scenery.sort_by_key(|f| -(f.at.z.floor() as i32));
        }
        self.scenery = scenery;
        self.cache = None;
        Ok(())
    }
    pub fn has_player(&self) -> bool {
        self.night.is_some()
    }
    pub fn prepare(&mut self, reduced: bool, hide_player: bool) {
        if let Some(night) = &mut self.night
            && night.hide_player != hide_player
        {
            // The local lighting cache contains the silhouette and contact shadow.
            night.hide_player = hide_player;
            self.cache = None;
        }
        if self.cache.is_some() && self.reduced == reduced {
            return;
        }
        let Some(tiles) = &self.vanilla else { return };
        let (blocks, items) = (&tiles.blocks, &tiles.items);
        self.reduced = reduced;
        let mut verts = vec![];
        let mut indices = vec![];
        let mut grids = vec![];

        let visibility = self.night.as_ref().map(|night| {
            let mut mask = night.visibility(self.lamp.into(), reduced);
            let mut q = Vec::new();
            let mut ix = Vec::new();
            for prop in &self.props {
                let p = Vec3::from_array(prop.at);
                if prop.emit
                    || (prop.detail && reduced)
                    || p.distance_squared(self.lamp.into()) > 16.
                {
                    continue;
                }
                let atlas = if prop.kind == Kind::Item {
                    items
                } else {
                    blocks
                };
                let Some(tile) = atlas.get_opt(&prop.tex) else {
                    continue;
                };
                let uv = [tile.u0, tile.v0, tile.u1, tile.v1];
                q.clear();
                ix.clear();
                surfaces(
                    prop.matrix(),
                    uv,
                    prop.kind != Kind::Block,
                    false,
                    &mut q,
                    &mut ix,
                );
                let alpha = if prop.kind == Kind::Plane || prop.tex.starts_with("leaves_") {
                    160
                } else {
                    255
                };
                mask.add_quads(&q, Some(&atlas.rgba), alpha);
            }
            mask
        });
        let casters = self
            .props
            .iter()
            .filter(|p| p.kind == Kind::Item || p.kind == Kind::Plane && p.tex == "vine")
            .take(if reduced || self.night.is_some() {
                0
            } else {
                32
            })
            .filter_map(|p| Caster::new(p, if p.kind == Kind::Item { items } else { blocks }))
            .collect::<Vec<_>>();
        for tex in [Tex::BlockAtlas, Tex::DoubleChest, Tex::ItemAtlas] {
            for prop in &self.props {
                if reduced && prop.detail {
                    continue;
                }
                let target = match prop.kind {
                    Kind::Block | Kind::Plane => Tex::BlockAtlas,
                    Kind::Chest => Tex::DoubleChest,
                    Kind::Item => Tex::ItemAtlas,
                };
                if tex != target {
                    continue;
                }
                let at = Vec3::from_array(prop.at);
                let [rx, ry, rz] = prop.rot.map(f32::to_radians);
                let rot = Mat4::from_rotation_z(rz)
                    * Mat4::from_rotation_y(ry)
                    * Mat4::from_rotation_x(rx);
                let mat = Mat4::from_translation(at)
                    * rot
                    * Mat4::from_scale(Vec3::from_array(prop.size));
                grids.clear();
                let start = verts.len();
                let from_index = indices.len();
                if prop.kind == Kind::Chest {
                    build_chest_mesh([-1., 0., -0.5], 3, 0., true, &mut verts, &mut indices);
                    for v in &mut verts[start..] {
                        v.pos = mat.transform_point3(v.pos.into()).to_array();
                        v.normal = rot.transform_vector3(v.normal.into()).to_array();
                        v.uv = [v.uv[0] * 0.5, v.uv[1] * 0.25];
                    }
                } else {
                    let atlas = if tex == Tex::ItemAtlas { items } else { blocks };
                    let Some(tile) = atlas.get_opt(&prop.tex) else {
                        log::warn!("Unknown Studio atlas key {}", prop.tex);
                        continue;
                    };
                    let uv = [tile.u0, tile.v0, tile.u1, tile.v1];
                    if tex == Tex::ItemAtlas {
                        // Extremely large item textures can be pathological when extruded.
                        // Keep the pack's actual surface, using a flat cutout for oversized sprites.
                        if items
                            .tile_rect_px(&prop.tex)
                            .is_some_and(|(_, _, w, h)| w <= 128 && h <= 128)
                            && verts.len() < 150_000
                        {
                            build_extruded_item_quads_from_rgba(
                                &atlas.rgba,
                                atlas.width as usize,
                                atlas.height as usize,
                                uv,
                                mat,
                                [1.; 4],
                                &mut verts,
                                &mut indices,
                            );
                        } else {
                            surfaces(mat, uv, true, false, &mut verts, &mut indices);
                        }
                    } else {
                        surfaces(
                            mat,
                            uv,
                            prop.kind == Kind::Plane,
                            self.night.is_some() && prop.kind == Kind::Block && !prop.emit,
                            &mut verts,
                            &mut indices,
                        );
                    }
                }
                // Refine only shadow receivers close enough to resolve their penumbra.
                let near = visibility.is_some()
                    && prop.tex.starts_with("log_")
                    && at.distance_squared(self.lamp.into()) < 4.2
                    && prop.kind == Kind::Block
                    && !prop.emit;
                if near {
                    // The voxel mask already contains all six faces. Only tessellate
                    // the solid faces that can be seen during the menu camera sway.
                    let eye = Vec3::from_array(self.eye);
                    let mut dst = start;
                    for first in (start..verts.len()).step_by(4) {
                        let n = Vec3::from_array(verts[first].normal);
                        let to_eye = eye - Vec3::from_array(verts[first].pos);
                        if n.dot(to_eye) + n.z.max(0.) * 2.1 < -0.18 {
                            continue;
                        }
                        verts.copy_within(first..first + 4, dst);
                        dst += 4;
                    }
                    verts.truncate(dst);
                    indices.truncate(from_index);
                    for i in (start as u32..dst as u32).step_by(4) {
                        indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
                    }
                }
                if start < 54000
                    && (near
                        || (visibility.is_none()
                            && !reduced
                            && (prop.kind == Kind::Chest
                                || prop.kind == Kind::Item
                                || at.z > -1.6 && prop.kind == Kind::Block)))
                {
                    let rate = if near {
                        if reduced { 9. } else { 20. }
                    } else if prop.kind == Kind::Chest {
                        21.
                    } else if prop.kind == Kind::Item {
                        10.
                    } else {
                        6.
                    };
                    refine(
                        &mut verts,
                        &mut indices,
                        start,
                        from_index,
                        rate,
                        &mut grids,
                    );
                }
                for v in &mut verts[start..] {
                    let p = Vec3::from_array(v.pos);
                    let n = Vec3::from_array(v.normal).normalize_or_zero();
                    let tint = Vec3::from_array(prop.tint);
                    if let (Some(night), Some(mask)) = (&self.night, &visibility) {
                        if prop.emit {
                            let local = at.z > -8.;
                            v.normal = (tint * 0.86).to_array();
                            v.color = tint
                                .extend(if local { 0. } else { 1. + lighting::zone(at) })
                                .to_array();
                        } else {
                            let plane = prop.kind == Kind::Plane;
                            mask.shade(v, p, n, night.paint(p, n, plane), tint, plane);
                        }
                    } else {
                        let light = if prop.emit {
                            Vec3::ONE
                        } else {
                            bake(p, n, self.lamp.into(), prop.kind, &casters)
                        };
                        v.color = (light * tint).extend(1.).to_array();
                    }
                    v.pos = (p + BASE).to_array()
                }
                if near {
                    for &(first, end, width) in &grids {
                        lighting::soften(&mut verts[first..end], width);
                    }
                }
            }
        }
        for f in &self.scenery {
            if self.night.is_some() && f.at.z < -12. && (reduced || !f.name.starts_with("leaves_"))
            {
                // Both the eye and the reflected eye remain in a narrow strip
                // on the positive-Z side. Omit opaque faces hidden from both.
                let normal = Vec3::from_array(f.face.normal().map(|x| x as f32));
                let eye = Vec3::from_array(self.eye) + BASE;
                if normal.z < 0.
                    || (normal.x != 0. && (eye.x - f.at.x) * normal.x < -0.5)
                    || (normal.y > 0. && f.at.y > eye.y + 0.5)
                    || (normal.y < 0. && f.at.y < BASE.y - 4.)
                {
                    continue;
                }
            }
            let start = verts.len();
            let base = indices.len();
            f.append(
                blocks,
                &mut verts,
                &mut indices,
                self.night.as_ref(),
                visibility.as_ref(),
            );
            if let (Some(mask), Some(night)) = (&visibility, &self.night)
                && f.at.distance_squared(BASE + Vec3::from_array(self.lamp)) < 3.9
                && f.face == valkyria_core::Face::Up
                && f.name == "grass_top"
            {
                grids.clear();
                refine(
                    &mut verts,
                    &mut indices,
                    start,
                    base,
                    if reduced { 7. } else { 17. },
                    &mut grids,
                );
                for v in &mut verts[start..] {
                    let p = Vec3::from_array(v.pos) - BASE;
                    mask.shade(
                        v,
                        p,
                        Vec3::Y,
                        night.paint(p, Vec3::Y, false),
                        vec3(0.49, 0.82, 0.36),
                        false,
                    );
                }
                for &(first, end, width) in &grids {
                    lighting::soften(&mut verts[first..end], width);
                }
            }
        }
        let draws = vec![RetainedLitDraw {
            texture: EntityBatchTexture::Cinematic,
            block_light: 15,
            sky_light: 15,
            translucent: false,
            additive: false,
            fullbright: true,
            unshaded: true,
            first_index: 0,
            index_count: indices.len() as u32,
            vertex_offset: 0,
        }];
        static NEXT: AtomicU64 = AtomicU64::new(0x5354554400000000);
        #[cfg(test)]
        eprintln!(
            "Studio still life: {} vertices, {} static draws, reduced={reduced}",
            verts.len(),
            draws.len()
        );
        let mesh = RetainedLitEntityPack {
            version: NEXT.fetch_add(1, Ordering::Relaxed),
            verts: Arc::new(verts),
            indices: Arc::new(indices),
            draws: Arc::new(draws),
        };
        let lake = self.night.as_ref().map(|n| {
            Arc::new(n.reflect(self.eye.into(), &mesh.verts, &mesh.indices, &tiles.gpu.rgba))
        });
        self.cache = Some(Cache { mesh, lake });
    }
    pub fn view(
        &self,
        res: valkyria_ui::ScaledResolution,
        time: f32,
        look: [f32; 2],
        pitch: f32,
        title: bool,
    ) -> model::View {
        let w = res.display_width.max(1) as f32;
        let h = res.display_height.max(1) as f32;
        let mx = (look[0] / w - 0.5).clamp(-0.5, 0.5);
        let my = (look[1] / h - 0.5).clamp(-0.5, 0.5);
        if let Some(night) = &self.night {
            let mut view = night.view(
                Vec3::from_array(self.eye) + BASE,
                w / h,
                time,
                mx,
                my,
                pitch,
            );
            if title {
                night.frame_title(&mut view, res);
            }
            return view;
        }
        let dx = 0.041 * (time * 0.173).sin() + mx * 0.047;
        let mut eye = Vec3::from_array(self.eye);
        eye.z *= (1.69 / (w / h)).clamp(1., 1.52);
        eye.x += dx;
        eye.y += 0.014 * (0.26 * time).sin() - my * 0.022;
        model::View {
            eye: eye + BASE,
            pitch: pitch + my * 0.34,
            yaw: 180. - dx * 12.,
        }
    }
    pub fn draw(&self, frame: &mut FrameExtras, t: f32, view: &model::View, slim: bool, parts: u8) {
        frame.cinematic_atlas = self.vanilla.as_ref().map(|a| Arc::clone(&a.gpu));
        if let Some(cache) = &self.cache {
            frame.lake_map = cache.lake.clone();
            frame.retained_lit_entities = Some(cache.mesh.clone())
        }
        if let Some(night) = &self.night {
            night.draw(frame, t, view, slim, parts, self.reduced, self.lamp.into());
            return;
        }
        frame.fog_override = Some(([0.083, 0.135, 0.147], 2.93, 8.86));
        let mut fx = LitEntityBatch::opaque(
            EntityBatchTexture::CachedPlayerSkin(valley::GLOW),
            Vec::with_capacity(if self.reduced { 112 } else { 520 }),
            Vec::with_capacity(if self.reduced { 168 } else { 780 }),
            15,
            15,
        );
        fx.fullbright = true;
        fx.unshaded = true;
        fx.additive = true;
        let light = BASE + Vec3::from_array(self.lamp) + vec3(-0.09, 0.032, 0.219);
        for i in 0..if self.reduced { 0 } else { 5 } {
            let d = i as f32;
            let source = BASE + vec3(1.38 + d * 0.235, 1.97, -1.34);
            let k = 0.073 + 0.024 * (t * 0.65 + d).sin();
            seasons::sprite(
                &mut fx,
                source,
                vec3(0.51, 0.0, 0.),
                vec3(-1.41, -2.36, 1.38),
                [k, k * 1.31, k * 1.14, 1.],
                true,
            );
        }
        seasons::sprite(
            &mut fx,
            BASE + vec3(1.69, 2.25, -0.65),
            Vec3::X * 2.7,
            -Vec3::Y * 2.26,
            [0.286, 0.351, 0.302, 1.],
            true,
        );
        let heat = 0.91 + 0.047 * (t * 3.77).sin() + 0.036 * (t * 7.19).sin();
        for (size, strength) in [(0.884, 0.52), (0.455, 0.53), (0.293, 0.49)] {
            let k = heat * strength;
            seasons::sprite(
                &mut fx,
                light,
                Vec3::X * size,
                -Vec3::Y * size,
                [k, k * 0.49, k * 0.12, 1.],
                true,
            );
        }
        for i in 1..if self.reduced { 25 } else { 119 } {
            let f = i as f32;
            let k = (f * 0.75373).fract();
            let y = (f * 0.56137 + t * (0.014 + k * 0.012)).fract();
            let p = vec3(
                (f * 0.61803).fract() * 4. - 1.61 + 0.083 * (t * 0.39 + f).sin(),
                y * 2.7 - 0.18,
                (f * 0.32137).fract() * 2.89 - 1.42,
            );
            let lum = (0.33 + 0.26 * (f + t * 0.96).cos()) * (1. - (y * 2. - 1.).powi(2));
            let size = 0.0071 + k * 0.0173;
            seasons::sprite(
                &mut fx,
                BASE + p,
                Vec3::X * size,
                -Vec3::Y * size,
                [lum, lum * 0.93, lum * 0.65, 1.],
                true,
            );
        }
        frame.lit_entity_batches.push(fx);
    }
}
fn bake(p: Vec3, n: Vec3, lamp: Vec3, kind: Kind, casters: &[Caster]) -> Vec3 {
    let side = (p.x * 0.67 + 0.46).clamp(0.17, 1.);
    let ambient = vec3(0.44, 0.493, 0.54) * (0.93 + 0.2 * n.y) * side;
    let sun = n.dot(vec3(0.33, 0.79, 0.51)).max(0.);
    let window = vec3(0.84, 0.98, 0.89) * sun * (0.23 + side * 0.36);
    let v = lamp - p;
    let warm = vec3(1., 0.51, 0.144) * (0.25 + 0.75 * n.dot(v.normalize_or_zero()).max(0.))
        / (0.47 + 3.46 * v.length_squared());
    let contact = if kind == Kind::Item {
        1.
    } else {
        0.53 + 0.47 * (p.y * 4.2).clamp(0., 1.)
    };
    let mut shade = 1.;
    if (kind == Kind::Chest || n.y > 0.89 && p.y < 0.03) && p.z > -0.75 {
        let dir = vec3(0.44, 0.83, 0.62);
        let point = p + n * 0.006;
        for caster in casters {
            if caster.blocks(point, dir) {
                shade = 0.28;
                break;
            }
        }
    }
    let damp = if kind == Kind::Chest {
        (0.57 + p.y * 0.6).min(1.)
    } else {
        1.
    };
    let sunpatch = (1. - (p.x - 0.61 * p.y + 0.309).abs() * 1.23)
        .clamp(0., 1.)
        .powi(2);
    let touch = if n.y > 0.89 && p.y < 0.03 {
        0.45 + 0.55 * ((p.z - p.x * 0.24 - 0.15) * 4.6).clamp(0., 1.)
    } else {
        1.
    };
    let shine = if kind == Kind::Item {
        vec3(0.39, 0.42, 0.43) * sunpatch
    } else {
        Vec3::ZERO
    };
    ((ambient * 0.84 + window * (0.78 + sunpatch) * shade + warm * 1.12) * contact * damp + shine)
        * touch
}
fn surfaces(
    m: Mat4,
    uv: [f32; 4],
    plane: bool,
    tile: bool,
    v: &mut Vec<EntityVertex>,
    ix: &mut Vec<u32>,
) {
    let [u0, v0, u1, v1] = uv;
    for (n, right, up) in [
        (Vec3::Z, Vec3::X, Vec3::Y),
        (-Vec3::Z, -Vec3::X, Vec3::Y),
        (Vec3::X, -Vec3::Z, Vec3::Y),
        (-Vec3::X, Vec3::Z, Vec3::Y),
        (Vec3::Y, Vec3::X, -Vec3::Z),
        (-Vec3::Y, Vec3::X, Vec3::Z),
    ] {
        let normal = m.transform_vector3(n).normalize_or_zero().to_array();
        let center = if plane { Vec3::ZERO } else { n * 0.5 };
        // One block per tile, clipping the last partial row and column.
        let extent = |axis| {
            if tile && v.len() < 140_000 {
                m.transform_vector3(axis).length().clamp(0.125, 7.)
            } else {
                1.
            }
        };
        let w = extent(right);
        let h = extent(up);
        for row in 0..h.ceil() as usize {
            for col in 0..w.ceil() as usize {
                let start = v.len() as u32;
                let x = col as f32;
                let y = row as f32;
                for (a, b) in [(0., 0.), (0., 1.), (1., 1.), (1., 0.)] {
                    let u = (w - x).min(a);
                    let t = (h - y).min(b);
                    let pos = m.transform_point3(
                        center + ((x + u) / w - 0.5) * right + (0.5 - (y + t) / h) * up,
                    );
                    v.push(EntityVertex {
                        pos: pos.to_array(),
                        normal,
                        uv: [
                            u0 + (u1 - u0) * (0.001 + 0.998 * u),
                            v0 + (v1 - v0) * (0.001 + 0.998 * t),
                        ],
                        color: [1.; 4],
                    });
                }
                ix.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
            }
        }
        if plane {
            break;
        }
    }
}

struct Caster<'a> {
    inverse: Mat4,
    atlas: &'a BlockAtlas,
    rect: (u32, u32, u32, u32),
}
impl<'a> Caster<'a> {
    fn new(prop: &Prop, atlas: &'a BlockAtlas) -> Option<Self> {
        let m = prop.matrix();
        let rect = atlas.tile_rect_px(&prop.tex)?;
        if rect.2 == 0 || rect.3 == 0 {
            return None;
        }
        Some(Self {
            inverse: m.inverse(),
            atlas,
            rect,
        })
    }
    fn blocks(&self, p: Vec3, dir: Vec3) -> bool {
        let o = self.inverse.transform_point3(p);
        let d = self.inverse.transform_vector3(dir);
        if d.z.abs() < 1e-6 {
            return false;
        }
        let t = -o.z / d.z;
        if !(0.005..1.45).contains(&t) {
            return false;
        }
        let uv = o + t * d;
        if uv.x.abs() >= 0.5 || uv.y.abs() >= 0.5 {
            return false;
        }
        let (x, y, w, h) = self.rect;
        let i = x + (((uv.x + 0.5) * w as f32) as u32).min(w - 1);
        let j = y + (((0.5 - uv.y) * h as f32) as u32).min(h - 1);
        self.atlas
            .rgba
            .get(((j * self.atlas.width + i) * 4 + 3) as usize)
            .is_some_and(|a| *a > 70)
    }
}
fn refine(
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
    start: usize,
    base: usize,
    rate: f32,
    grids: &mut Vec<(usize, usize, usize)>,
) {
    let faces = &verts[start..];
    if faces.len() % 4 != 0 || indices.len() - base != faces.len() / 4 * 6 || faces.len() > 8192 {
        return;
    }
    let old = verts.split_off(start);
    indices.truncate(base);
    for quad in old.chunks_exact(4) {
        let first = verts.len() as u32;
        let p = Vec3::from_array(quad[0].pos);
        let u = Vec3::from_array(quad[1].pos) - p;
        let v = Vec3::from_array(quad[3].pos) - p;
        let count = |d: f32| (d * rate).ceil().clamp(1., 42.) as u32;
        let (w, h) = if u.length().min(v.length()) < 0.102 || verts.len() > 54_000 && old.len() > 4
        {
            (1, 1)
        } else {
            (count(u.length()), count(v.length()))
        };
        grids.push((
            first as usize,
            first as usize + ((w + 1) * (h + 1)) as usize,
            (w + 1) as usize,
        ));
        for j in 0..=h {
            for i in 0..=w {
                let (a, b) = (i as f32 / w as f32, j as f32 / h as f32);
                let mut q = quad[0];
                q.pos = (p + a * u + b * v).to_array();
                for k in 0..2 {
                    q.uv[k] +=
                        a * (quad[1].uv[k] - quad[0].uv[k]) + b * (quad[3].uv[k] - quad[0].uv[k]);
                }
                verts.push(q);
                if i < w && j < h {
                    let t = first + j * (w + 1) + i;
                    indices.extend([t, t + 1, t + w + 2, t, t + w + 2, t + w + 1]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Stage {
        serde_json::from_str(
            r#"{"props":[
        {"kind":"item","tex":"diamond_pickaxe","at":[0.5,0.8,0.6],"size":[1,1,1]},
        {"kind":"chest","at":[0.7,0,0],"size":[1,1,1]},
        {"kind":"block","tex":"stone","at":[0,-0.5,0],"size":[1,1,1]}],
        "eye":[0,1.3,2.7],"lamp":[1,0.3,0.55]}"#,
        )
        .unwrap()
    }
    #[test]
    fn long_log_repeats_square_texels_and_clips_the_last_row() {
        let mut v = vec![];
        let mut ix = vec![];
        let m = Mat4::from_scale(vec3(0.5, 2.4, 0.5));
        surfaces(m, [0., 0., 1., 1.], false, true, &mut v, &mut ix);
        assert_eq!(v.len(), (4 * 3 + 2) * 4);
        for (i, h) in [1., 1., 0.4].into_iter().enumerate() {
            let q = &v[i * 4..i * 4 + 4];
            assert!((q[0].pos[1] - q[1].pos[1] - h).abs() < 0.0001);
            assert!((q[1].uv[1] - q[0].uv[1] - 0.998 * h).abs() < 0.0001);
            assert!((q[3].uv[0] - q[0].uv[0] - 0.499).abs() < 0.0001);
        }
    }

    #[test]
    fn retained_geometry_uses_base_tiles_and_only_rebuilds_on_quality_change() {
        let mut stage = example();
        stage.validate().unwrap();
        let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
        if !jar.is_file() {
            return;
        }
        stage
            .load_base(&jar, &[], &valkyria_world::ClientWorld::new())
            .unwrap();
        stage.prepare(false, false);
        let before = stage.cache.as_ref().unwrap().mesh.clone();
        assert_eq!(before.draws.len(), 1);
        assert_eq!(before.draws[0].texture, EntityBatchTexture::Cinematic);
        assert!(
            before
                .indices
                .iter()
                .all(|i| (*i as usize) < before.verts.len())
        );
        stage.prepare(false, false);
        assert!(Arc::ptr_eq(
            &before.verts,
            &stage.cache.as_ref().unwrap().mesh.verts
        ));
        stage.prepare(true, false);
        assert_ne!(before.version, stage.cache.as_ref().unwrap().mesh.version);
        assert!(stage.cache.as_ref().unwrap().mesh.verts.len() < before.verts.len());
    }
    #[test]
    fn partial_blocks_keep_vanilla_dimensions_and_fence_connections() {
        let mut world = valkyria_world::ClientWorld::new();
        world.set_block(1, 65, 0, 188 << 4);
        let parts = |id, meta| {
            let mut pieces = Vec::new();
            assert!(block_parts(&world, [0, 65, 0], (id << 4) | meta, |a, b| {
                pieces.push((a, b))
            }));
            pieces
        };
        assert_eq!(parts(126u16, 9u16), vec![([0, 8, 0], [16, 16, 16])]);
        assert_eq!(
            parts(134u16, 3u16),
            vec![([0, 0, 0], [16, 8, 16]), ([0, 8, 0], [16, 16, 8])]
        );
        assert_eq!(
            parts(109u16, 4u16),
            vec![([0, 8, 0], [16, 16, 16]), ([8, 0, 0], [16, 8, 16])]
        );
        assert_eq!(
            parts(188u16, 0u16),
            vec![
                ([6, 0, 6], [10, 16, 10]),
                ([10, 6, 7], [16, 9, 9]),
                ([10, 12, 7], [16, 15, 9])
            ]
        );
    }
    #[test]
    fn bad_prop_sizes_and_unbounded_sprite_counts_are_rejected() {
        let mut s = example();
        s.props[0].size[2] = 0.;
        assert!(s.validate().is_err());
        let mut s = example();
        for _ in 0..32 {
            s.props.push(example().props.remove(0))
        }
        assert!(s.validate().is_err());
    }
}

// Smaller pieces keep the world texture density. Bounds are sixteenths of
// the parent cell, so a slab uses exactly half of the vertical texture.
fn block_parts(
    world: &valkyria_world::ClientWorld,
    cell: [i32; 3],
    state: u16,
    mut emit: impl FnMut([i32; 3], [i32; 3]),
) -> bool {
    use valkyria_world::block_registry::block_props;
    let [x, y, z] = cell;
    let id = state >> 4;
    let meta = state & 15;
    match id {
        44 | 126 => {
            let lo = if meta & 8 == 0 { 0 } else { 8 };
            emit([0, lo, 0], [16, lo + 8, 16]);
        }
        53 | 67 | 109 | 134 | 135 | 136 | 163 | 164 => {
            let bottom = if meta & 4 == 0 { 0 } else { 8 };
            emit([0, bottom, 0], [16, bottom + 8, 16]);
            let (mut lo, mut hi) = ([0, 8 - bottom, 0], [16, 16 - bottom, 16]);
            let axis = if meta & 2 == 0 { 0 } else { 2 };
            if meta & 1 == 0 {
                lo[axis] = 8
            } else {
                hi[axis] = 8
            }
            emit(lo, hi);
        }
        85 | 188..=192 => {
            emit([6, 0, 6], [10, 16, 10]);
            for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let other = world.get_block(x + dx, y, z + dz);
                if !block_props(other).opaque && !matches!(other >> 4, 85 | 188..=192) {
                    continue;
                }
                for h in [6, 12] {
                    let span = |d| match d {
                        -1 => (0, 6),
                        1 => (10, 16),
                        _ => (7, 9),
                    };
                    let (u, u1) = span(dx);
                    let (v, v1) = span(dz);
                    emit([u, h, v], [u1, h + 3, v1]);
                }
            }
        }
        171 => emit([0, 0, 0], [16, 1, 16]),
        96 if meta & 4 != 0 => match meta & 3 {
            0 => emit([0, 0, 13], [16, 16, 16]),
            1 => emit([0, 0, 0], [16, 16, 3]),
            2 => emit([13, 0, 0], [16, 16, 16]),
            _ => emit([0, 0, 0], [3, 16, 16]),
        },
        _ => return false,
    }
    true
}

struct FacePatch {
    sky_access: [f32; 4],
    extent: Vec3,
    artificial: [Vec3; 4],
    at: Vec3,
    face: valkyria_core::Face,
    name: &'static str,
    tint: valkyria_world::block_registry::TintKind,
}
impl FacePatch {
    fn append(
        &self,
        atlas: &BlockAtlas,
        verts: &mut Vec<EntityVertex>,
        ix: &mut Vec<u32>,
        night: Option<&nightfall::Night>,
        mask: Option<&lighting::Visibility>,
    ) {
        use valkyria_world::block_registry::TintKind;
        let n = Vec3::from_array(self.face.normal().map(|x| x as f32));
        let up = if n.y != 0. { -n.y * Vec3::Z } else { Vec3::Y };
        let right = up.cross(n);
        let tile = atlas.get(self.name);
        if self.name == "torch_on" && night.is_some() && verts.len() < 220_000 {
            // A small metal lantern around the standing torch, inside one cell.
            let metal = atlas.get("coal_block");
            let uv = [metal.u0, metal.v0, metal.u1, metal.v1];
            let pivot = self.at;
            let mut frame = |offset: Vec3, size: Vec3| {
                let first = verts.len();
                let mat = Mat4::from_translation(pivot + offset) * Mat4::from_scale(size);
                surfaces(mat, uv, false, true, verts, ix);
                for v in &mut verts[first..] {
                    let k = if v.normal[1] > 0. { 1.8 } else { 0.91 };
                    v.color = [k, k * 0.74, k * 0.52, 1.];
                    v.normal = [0.; 3];
                }
            };
            frame(vec3(0., -0.395, 0.), vec3(0.54, 0.21, 0.54));
            frame(vec3(0., 0.289, 0.), vec3(0.62, 0.126, 0.62));
            frame(vec3(0., 0.387, 0.), vec3(0.36, 0.08, 0.36));
            for x in [-0.216, 0.216] {
                for z in [-0.216, 0.216] {
                    frame(vec3(x, -0.032, z), vec3(0.063, 0.532, 0.063));
                }
            }
        }
        let tint = match self.tint {
            _ if night.is_some() && self.name == "leaves_birch" => vec3(1.14, 0.59, 0.85),
            _ if night.is_some() && self.name.starts_with("flower_") => vec3(1.5, 1.48, 1.33),
            TintKind::Grass | TintKind::Foliage => vec3(0.39, 0.66, 0.29),
            TintKind::Water => vec3(0.16, 0.42, 0.71),
            _ => Vec3::ONE,
        };
        let start = verts.len() as u32;
        for (i, (u, v)) in [(0., 0.), (0., 1.), (1., 1.), (1., 0.)]
            .into_iter()
            .enumerate()
        {
            let plane = (right * (u - 0.5) + up * (0.5 - v)) * self.extent;
            let pos = self.at + plane;
            let local = pos - self.at.floor() - Vec3::splat(0.5);
            let u = 0.5 + local.dot(right);
            let v = 0.5 - local.dot(up);
            let rgb = tint
                * night.map_or(Vec3::splat(0.53 + n.y * 0.25), |s| match self.name {
                    "redstone_lamp_on" => vec3(2.42, 1.15, 0.44),
                    "glowstone" => vec3(2.14, 1.05, 0.31),
                    "torch_on" => vec3(1.69, 1.22, 0.68),
                    "glass" => vec3(0.39, 0.265, 0.15) + self.artificial[i] * 0.22,
                    _ => {
                        s.paint(pos - BASE, n, false) * self.sky_access[i]
                            + if self.name == "leaves_birch" {
                                self.artificial[i].min(vec3(0.77, 0.61, 0.74))
                            } else {
                                self.artificial[i]
                            }
                    }
                });
            let mut vertex = EntityVertex {
                pos: pos.to_array(),
                normal: n.to_array(),
                color: rgb.extend(1.).to_array(),
                uv: [
                    tile.u0 + (tile.u1 - tile.u0) * (0.001 + 0.998 * u),
                    tile.v0 + (tile.v1 - tile.v0) * (0.001 + 0.998 * v),
                ],
            };
            if let Some(mask) = mask {
                let p = pos - BASE;
                if p.z > -8. {
                    mask.shade(&mut vertex, p, n, rgb, Vec3::ONE, false);
                } else {
                    vertex.normal = if self.name == "torch_on" {
                        rgb.to_array()
                    } else {
                        (self.artificial[i] * tint).min(rgb).to_array()
                    };
                    vertex.color[3] = 1. + lighting::zone(p);
                }
            }
            verts.push(vertex);
        }
        ix.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
    }
}
