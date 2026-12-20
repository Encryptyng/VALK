//! Common primitives for entity layers, armor and world effects. Counterclockwise
//! corner order determines the normal after transforming the face.
use crate::box_mesh::{BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex};
use crate::held_item_3d::HeldBlockFaceUvs;
use glam::{Mat4, Vec3};

#[allow(clippy::too_many_arguments)]
pub(crate) fn append_quad(
    world_mat: Mat4,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    uv0: [f32; 2],
    uv1: [f32; 2],
    uv2: [f32; 2],
    uv3: [f32; 2],
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let w0 = world_mat.transform_point3(p0);
    let w1 = world_mat.transform_point3(p1);
    let w2 = world_mat.transform_point3(p2);
    let w3 = world_mat.transform_point3(p3);
    let normal = (w1 - w0).cross(w2 - w0).normalize_or_zero().to_array();

    let base = vertices.len() as u32;
    for (point, uv) in [(w0, uv0), (w1, uv1), (w2, uv2), (w3, uv3)] {
        vertices.push(EntityVertex {
            pos: point.to_array(),
            uv,
            normal,
            color,
        });
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Build a six-sided box with an independent UV rectangle per face.
pub(crate) fn append_shaded_box(
    world_mat: Mat4,
    min: Vec3,
    max: Vec3,
    face_uvs: &HeldBlockFaceUvs,
    base_color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    vertices.reserve(BOX_VERTEX_COUNT);
    indices.reserve(BOX_INDEX_COUNT);

    let faces: [([Vec3; 4], [f32; 4]); 6] = [
        // +Y Top
        (
            [
                Vec3::new(min.x, max.y, min.z),
                Vec3::new(min.x, max.y, max.z),
                Vec3::new(max.x, max.y, max.z),
                Vec3::new(max.x, max.y, min.z),
            ],
            face_uvs.top,
        ),
        // -Y Bottom
        (
            [
                Vec3::new(min.x, min.y, max.z),
                Vec3::new(min.x, min.y, min.z),
                Vec3::new(max.x, min.y, min.z),
                Vec3::new(max.x, min.y, max.z),
            ],
            face_uvs.bottom,
        ),
        // -Z North
        (
            [
                Vec3::new(max.x, max.y, min.z),
                Vec3::new(max.x, min.y, min.z),
                Vec3::new(min.x, min.y, min.z),
                Vec3::new(min.x, max.y, min.z),
            ],
            face_uvs.north,
        ),
        // +Z South
        (
            [
                Vec3::new(min.x, max.y, max.z),
                Vec3::new(min.x, min.y, max.z),
                Vec3::new(max.x, min.y, max.z),
                Vec3::new(max.x, max.y, max.z),
            ],
            face_uvs.south,
        ),
        // +X East
        (
            [
                Vec3::new(max.x, max.y, max.z),
                Vec3::new(max.x, min.y, max.z),
                Vec3::new(max.x, min.y, min.z),
                Vec3::new(max.x, max.y, min.z),
            ],
            face_uvs.east,
        ),
        // -X West
        (
            [
                Vec3::new(min.x, max.y, min.z),
                Vec3::new(min.x, min.y, min.z),
                Vec3::new(min.x, min.y, max.z),
                Vec3::new(min.x, max.y, max.z),
            ],
            face_uvs.west,
        ),
    ];

    for (corners, [u0, v0, u1, v1]) in faces {
        append_quad(
            world_mat,
            corners[0],
            corners[1],
            corners[2],
            corners[3],
            [u0, v0],
            [u0, v1],
            [u1, v1],
            [u1, v0],
            base_color,
            vertices,
            indices,
        );
    }
}
