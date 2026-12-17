//! Cards (`docs/mapping.md`, Cards): the flat meshes the library makes for
//! instances that have images and no shape of their own, so that Blender
//! shows and keeps their images, and a `FileMesh`'s mesh. A card's node is
//! at its parent's place; its geometry is in the node's space, in
//! Blender's object axes as a part's is (`native::geometry`).

use super::{
    math::{self, Vec3},
    mesh_file, native, schema,
    shapes::{self, Shape},
    to_model::BLENDER_TO_ROBLOX,
};
use rbx_dom_weak::{
    Instance,
    types::{Variant, Vector3},
};
use rbx_reflection::ReflectionDatabase;

/// The kinds of card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    /// A `Decal` or a `Texture`: a quad on its part's `Face`, filling it.
    Face,
    /// A `MaterialVariant` or a `TerrainDetail`: a quad of `StudsPerTile`.
    Tile,
    /// A `ParticleEmitter`, `Beam` or `Trail`: a quad a stud across.
    Effect,
    /// A `FileMesh`, or a `SpecialMesh` of `MeshType` `FileMesh`: its mesh
    /// file, scaled by `Scale` and moved by `Offset`.
    FileMesh,
}

/// `Enum.MeshType.FileMesh`.
const FILE_MESH_TYPE: u32 = 5;

/// How far a face card stands off its face, so that Blender doesn't draw
/// the two in one plane.
const STAND_OFF: f64 = 0.001;

/// The card an instance is, its parent given with whether its node is a
/// part's mesh: a `Decal`, `Texture` and file mesh only on a part.
pub fn of(database: &ReflectionDatabase, instance: &Instance, is_on_part: bool) -> Option<Card> {
    let class = instance.class.as_str();
    let is_a = |ancestor: &str| schema::is_a(database, class, ancestor);
    if is_a("Decal") {
        return is_on_part.then_some(Card::Face);
    }
    if is_a("MaterialVariant") || is_a("TerrainDetail") {
        return Some(Card::Tile);
    }
    if is_a("ParticleEmitter") || is_a("Beam") || is_a("Trail") {
        return Some(Card::Effect);
    }
    if is_a("FileMesh") {
        let is_file = !is_a("SpecialMesh")
            || matches!(
                instance.properties.get(&"MeshType".into()),
                Some(Variant::Enum(value)) if value.to_u32() == FILE_MESH_TYPE
            );
        return (is_file && is_on_part).then_some(Card::FileMesh);
    }
    None
}

/// Whether a class's instances can be cards.
pub fn is_card_class(database: &ReflectionDatabase, class: &str) -> bool {
    [
        "Decal",
        "MaterialVariant",
        "TerrainDetail",
        "ParticleEmitter",
        "Beam",
        "Trail",
        "FileMesh",
    ]
    .iter()
    .any(|ancestor| schema::is_a(database, class, ancestor))
}

fn number(instance: &Instance, name: &str, default: f64) -> f64 {
    match instance.properties.get(&name.into()) {
        Some(Variant::Float32(value)) if value.is_finite() => f64::from(*value),
        _ => default,
    }
}

fn vector2(instance: &Instance, name: &str, default: [f64; 2]) -> [f64; 2] {
    match instance.properties.get(&name.into()) {
        Some(Variant::Vector2(value)) if value.x.is_finite() && value.y.is_finite() => {
            [f64::from(value.x), f64::from(value.y)]
        }
        _ => default,
    }
}

pub fn vector3(instance: &Instance, name: &str, default: Vector3) -> Vector3 {
    match instance.properties.get(&name.into()) {
        Some(Variant::Vector3(value))
            if value.x.is_finite() && value.y.is_finite() && value.z.is_finite() =>
        {
            *value
        }
        _ => default,
    }
}

/// A quad centred at `centre`, `width` along `right` and `height` along
/// `up`, facing `right` cross `up`, in a part's space, with each corner's
/// UV from its place on the quad, 0 to 1 from the bottom left.
fn quad(centre: Vec3, right: Vec3, up: Vec3, width: f64, height: f64) -> shapes::Mesh {
    let normal = math::cross(&right, &up);
    let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    shapes::Mesh {
        positions: corners
            .iter()
            .map(|[u, v]| {
                let along = math::add(
                    &math::scale(&right, u * width / 2.0),
                    &math::scale(&up, v * height / 2.0),
                );
                math::add(&centre, &along).map(shapes::exact)
            })
            .collect(),
        polygons: vec![vec![0, 1, 2, 3]],
        normals: vec![vec![normal; 4]],
        uvs: vec![
            corners
                .iter()
                .map(|[u, v]| [(u + 1.0) / 2.0, (v + 1.0) / 2.0])
                .collect(),
        ],
        colours: Vec::new(),
    }
}

/// A face's normal, and the axes a decal's right and up run along on it, as
/// they are seen from outside, in a part's space. `Enum.NormalId`: Right,
/// Top, Back, Left, Bottom, Front.
fn face_axes(face: u32) -> (Vec3, Vec3, Vec3) {
    match face {
        0 => ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        1 => ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        2 => ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        3 => ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        4 => ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        _ => ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    }
}

/// A card's geometry, in its node's space, and whether it is a placeholder
/// (a file mesh whose file wasn't given). `parent` is the instance its node
/// is on, and `file` a file mesh's mesh file.
pub fn geometry(
    card: Card,
    database: &ReflectionDatabase,
    instance: &Instance,
    parent: Option<&Instance>,
    file: Option<&mesh_file::Mesh>,
) -> (shapes::Mesh, bool) {
    let to_node = math::transpose(&BLENDER_TO_ROBLOX);
    match card {
        Card::Face => {
            let size = parent.map_or([1.0; 3], |parent| native::size(database, parent));
            let face = match instance.properties.get(&"Face".into()) {
                Some(Variant::Enum(value)) => value.to_u32(),
                _ => 5,
            };
            let (normal, right, up) = face_axes(face);
            let extent = |axis: &Vec3| {
                axis.iter()
                    .zip(size)
                    .map(|(component, size)| component.abs() * f64::from(size))
                    .sum::<f64>()
            };
            let (width, height) = (extent(&right), extent(&up));
            let centre = math::scale(&normal, extent(&normal) / 2.0 + STAND_OFF);
            let mut mesh = quad(centre, right, up, width, height);
            let is_tiled = schema::is_a(database, &instance.class, "Texture");
            let tile = [
                number(instance, "StudsPerTileU", 2.0),
                number(instance, "StudsPerTileV", 2.0),
            ];
            let tile_offset = [
                number(instance, "OffsetStudsU", 0.0),
                number(instance, "OffsetStudsV", 0.0),
            ];
            let scale = vector2(instance, "UVScale", [1.0, 1.0]);
            let offset = vector2(instance, "UVOffset", [0.0, 0.0]);
            let (sine, cosine) = number(instance, "Rotation", 0.0).to_radians().sin_cos();
            for uv in mesh.uvs.iter_mut().flatten() {
                let mut at = *uv;
                if is_tiled {
                    let studs = [at[0] * width, at[1] * height];
                    at = [0, 1].map(|axis| {
                        if tile[axis] == 0.0 {
                            at[axis]
                        } else {
                            (studs[axis] - tile_offset[axis]) / tile[axis]
                        }
                    });
                }
                let [u, v] = [at[0] - 0.5, at[1] - 0.5];
                let turned = [cosine * u - sine * v + 0.5, sine * u + cosine * v + 0.5];
                *uv = [0, 1].map(|axis| shapes::exact(turned[axis] * scale[axis] + offset[axis]));
            }
            (mesh.turned(&to_node), false)
        }
        Card::Tile => {
            let studs = number(instance, "StudsPerTile", 10.0).abs().max(0.001);
            let mesh = quad([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], studs, studs);
            (mesh.turned(&to_node), false)
        }
        Card::Effect => {
            let mesh = quad([0.0; 3], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 1.0, 1.0);
            (mesh.turned(&to_node), false)
        }
        Card::FileMesh => {
            let scale = vector3(instance, "Scale", Vector3::new(1.0, 1.0, 1.0));
            let scale = [scale.x, scale.y, scale.z].map(f64::from);
            let offset = vector3(instance, "Offset", Vector3::new(0.0, 0.0, 0.0));
            let offset = math::mul_vec(&to_node, &[offset.x, offset.y, offset.z].map(f64::from));
            let (mut mesh, is_placeholder) = match file {
                Some(file) => {
                    let extent = native::file_extent(file);
                    let size = [0, 1, 2].map(|axis| (extent[axis] * scale[axis]).abs() as f32);
                    (native::file_geometry(file, size), false)
                }
                None => (
                    native::geometry(
                        shapes::Made {
                            shape: Shape::Block,
                            is_placeholder: true,
                        },
                        scale.map(|value| value.abs().max(0.001) as f32),
                    ),
                    true,
                ),
            };
            for position in &mut mesh.positions {
                *position = math::add(position, &offset).map(shapes::exact);
            }
            (mesh, is_placeholder)
        }
    }
}
