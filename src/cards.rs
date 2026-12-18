//! Cards (`docs/mapping.md`, Cards): the flat meshes the library makes for
//! instances that have images and no shape of their own, so that Blender
//! shows and keeps their images, and a `FileMesh`'s mesh. A card's node is
//! at its parent's place; its geometry is in the node's space, in
//! Blender's object axes as a part's is (`native::geometry`).

use super::{
    looks,
    math::{self, Frame, Vec3},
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
    /// A `ParticleEmitter`, or a `Beam` or `Trail` whose attachments aren't
    /// both in the tree: a quad a stud across.
    Effect,
    /// A `Beam`: a ribbon from `Attachment0` to `Attachment1`.
    Beam,
    /// A `Trail`: a quad between its two attachments, a stud back.
    Trail,
    /// A `FileMesh`, or a `SpecialMesh` of `MeshType` `FileMesh`: its mesh
    /// file, scaled by `Scale` and moved by `Offset`.
    FileMesh,
    /// A `SpecialMesh` of a generated `MeshType`, a `BlockMesh` or a
    /// `CylinderMesh`: the shape, filling the part's `Size` times `Scale`
    /// (`primitive_bounds`).
    Primitive { shape: Shape, is_along_y: bool },
    /// A `CharacterMesh`: its mesh file, with the textures of its two
    /// `Content`s, on the R6 part its `BodyPart` names.
    CharacterMesh,
}

/// `Enum.MeshType.FileMesh`.
const FILE_MESH_TYPE: u32 = 5;

/// The shape of each `Enum.MeshType` the library makes: Head, Torso, Wedge,
/// Sphere, Cylinder, FileMesh, Brick, Prism, Pyramid, ParallelRamp,
/// RightAngleRamp, CornerWedge, and whether it runs along Y. A `Head` is
/// round along Y, a `Cylinder` round along X, as a `Cylinder` part is, and a
/// `Sphere` an ellipsoid filling its box (run, in Studio); the rest, whose
/// Roblox meshes aren't read, are the nearest shape (inferred).
fn mesh_type_shape(mesh_type: u32) -> Option<(Shape, bool)> {
    Some(match mesh_type {
        0 => (Shape::Cylinder, true),
        4 => (Shape::Cylinder, false),
        1 | 6 => (Shape::Block, false),
        2 | 10 => (Shape::Wedge, false),
        3 => (Shape::Ellipsoid, false),
        7 | 9 => (Shape::Prism, false),
        8 => (Shape::Pyramid, false),
        11 => (Shape::CornerWedge, false),
        _ => return None,
    })
}

/// The box a primitive's mesh fills in its part's space, for a `size` of the
/// part times the primitive's `Scale`: a round shape is round across the
/// smaller of the sides it is round across (the Y and Z of a cylinder along
/// X, the X and Z of one along Y).
pub fn primitive_bounds(shape: Shape, is_along_y: bool, size: [f32; 3]) -> [f32; 3] {
    if is_along_y {
        let [along, across, depth] = shapes::bounds(shape, [size[1], size[0], size[2]]);
        [across, along, depth]
    } else {
        shapes::bounds(shape, size)
    }
}

/// The axes of its part a primitive is round across, as `primitive_bounds`
/// makes one size.
pub fn primitive_round_axes(shape: Shape, is_along_y: bool) -> Vec<usize> {
    shapes::round_axes(shape)
        .iter()
        .map(|&axis| match (is_along_y, axis) {
            (true, 0) => 1,
            (true, 1) => 0,
            _ => axis,
        })
        .collect()
}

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
    if is_a("Beam") {
        return Some(Card::Beam);
    }
    if is_a("Trail") {
        return Some(Card::Trail);
    }
    if is_a("ParticleEmitter") {
        return Some(Card::Effect);
    }
    if is_a("CharacterMesh") {
        return Some(Card::CharacterMesh);
    }
    if !is_on_part {
        return None;
    }
    if is_a("BlockMesh") {
        return Some(Card::Primitive {
            shape: Shape::Block,
            is_along_y: false,
        });
    }
    if is_a("CylinderMesh") {
        return Some(Card::Primitive {
            shape: Shape::Cylinder,
            is_along_y: true,
        });
    }
    if is_a("FileMesh") {
        if !is_a("SpecialMesh") {
            return Some(Card::FileMesh);
        }
        let mesh_type = looks::enum_of(database, instance, "MeshType");
        return match mesh_type_shape(mesh_type) {
            Some((shape, is_along_y)) => Some(Card::Primitive { shape, is_along_y }),
            None if mesh_type == FILE_MESH_TYPE => Some(Card::FileMesh),
            None => None,
        };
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
        "BlockMesh",
        "CylinderMesh",
        "CharacterMesh",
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

/// Where a card's node and a ribbon's attachments are in Roblox's world.
pub struct Surroundings {
    pub node: Frame,
    /// `Attachment0`'s and `Attachment1`'s, where both are in the tree.
    pub ends: Option<[Frame; 2]>,
}

/// A beam's or trail's quad between its attachments, as a bend of a
/// cubic Bézier: the ends and the two control points in the card's part
/// space.
struct Ends {
    start: Vec3,
    finish: Vec3,
    start_axis: Vec3,
    finish_axis: Vec3,
    back: Vec3,
    up: Vec3,
}

fn ends_of(surroundings: &Surroundings) -> Option<Ends> {
    let [start, finish] = surroundings.ends?;
    let to_part = math::transpose(&surroundings.node.rotation);
    let place = |frame: &Frame| {
        math::mul_vec(
            &to_part,
            &math::sub(&frame.position, &surroundings.node.position),
        )
    };
    let axis =
        |frame: &Frame, axis: Vec3| math::mul_vec(&to_part, &math::mul_vec(&frame.rotation, &axis));
    Some(Ends {
        start: place(&start),
        finish: place(&finish),
        start_axis: axis(&start, [1.0, 0.0, 0.0]),
        finish_axis: axis(&finish, [1.0, 0.0, 0.0]),
        back: axis(&start, [0.0, 0.0, 1.0]),
        up: math::mul_vec(&to_part, &[0.0, 1.0, 0.0]),
    })
}

/// The most segments a `Beam`'s ribbon has.
const MOST_SEGMENTS: usize = 64;
/// How far back a `Trail`'s quad goes, in studs.
const TRAIL_LENGTH: f64 = 1.0;

/// A beam's ribbon: rings of two points, `Width0` wide at the first and
/// `Width1` at the last, along the curve from the start to the finish,
/// bent by the two control points `CurveSize0` and `CurveSize1` from
/// their attachments' X axes. Its UVs run 0 to 1 across and along.
fn ribbon(instance: &Instance, ends: &Ends) -> shapes::Mesh {
    let segments = match instance.properties.get(&"Segments".into()) {
        Some(Variant::Int32(value)) => usize::try_from(*value).unwrap_or(1),
        _ => 10,
    }
    .clamp(1, MOST_SEGMENTS);
    let widths = [
        number(instance, "Width0", 1.0),
        number(instance, "Width1", 1.0),
    ];
    let curves = [
        number(instance, "CurveSize0", 0.0),
        number(instance, "CurveSize1", 0.0),
    ];
    let first = math::add(&ends.start, &math::scale(&ends.start_axis, curves[0]));
    let second = math::add(&ends.finish, &math::scale(&ends.finish_axis, curves[1]));
    let chord = math::sub(&ends.finish, &ends.start);
    let side = math::normalize3(&math::cross(&chord, &ends.up))
        .or_else(|| math::normalize3(&math::cross(&chord, &ends.start_axis)))
        .unwrap_or([1.0, 0.0, 0.0]);
    let at = |t: f64| -> Vec3 {
        let u = 1.0 - t;
        [0, 1, 2].map(|axis| {
            u * u * u * ends.start[axis]
                + 3.0 * u * u * t * first[axis]
                + 3.0 * u * t * t * second[axis]
                + t * t * t * ends.finish[axis]
        })
    };
    let mut positions = Vec::new();
    for ring in 0..=segments {
        let t = ring as f64 / segments as f64;
        let half = (widths[0] + (widths[1] - widths[0]) * t).abs().max(0.001) / 2.0;
        let centre = at(t);
        for sign in [-1.0, 1.0] {
            positions.push(math::add(&centre, &math::scale(&side, sign * half)).map(shapes::exact));
        }
    }
    let mut mesh = shapes::Mesh {
        positions,
        ..shapes::Mesh::default()
    };
    for ring in 0..segments {
        let (a, b) = (2 * ring, 2 * ring + 2);
        let corners = [a, a + 1, b + 1, b];
        let points: Vec<Vec3> = corners.iter().map(|&at| mesh.positions[at]).collect();
        let normal = math::normalize3(&math::cross(
            &math::sub(&points[1], &points[0]),
            &math::sub(&points[3], &points[0]),
        ))
        .unwrap_or([0.0, 1.0, 0.0]);
        let (v0, v1) = (
            ring as f64 / segments as f64,
            (ring + 1) as f64 / segments as f64,
        );
        mesh.polygons.push(corners.to_vec());
        mesh.normals.push(vec![normal; 4]);
        mesh.uvs
            .push(vec![[0.0, v0], [1.0, v0], [1.0, v1], [0.0, v1]]);
    }
    mesh
}

/// The hash of a ribbon's centreline: the middles of its rings, in order.
/// A ribbon's widths are edited natively, so its mesh hash leaves them out
/// and sees an edit to where it runs.
pub fn ribbon_hash(positions: &[Vec3]) -> String {
    let middles: Vec<Vec3> = positions
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[first, second]| math::scale(&math::add(first, second), 0.5))
        .collect();
    let triangles: Vec<[(Vec3, [f64; 2]); 3]> = middles
        .windows(2)
        .map(|pair| {
            [
                (pair[0], [0.0; 2]),
                (pair[1], [0.0; 2]),
                (pair[1], [0.0; 2]),
            ]
        })
        .collect();
    shapes::hash(&triangles)
}

/// A trail's quad: the two attachments and the points a stud behind them
/// along the first's Z axis.
fn trail(ends: &Ends) -> shapes::Mesh {
    let behind = math::scale(
        &math::normalize3(&ends.back).unwrap_or([0.0, 0.0, 1.0]),
        TRAIL_LENGTH,
    );
    let points = [
        ends.start,
        ends.finish,
        math::add(&ends.finish, &behind),
        math::add(&ends.start, &behind),
    ];
    let normal = math::normalize3(&math::cross(
        &math::sub(&points[1], &points[0]),
        &math::sub(&points[3], &points[0]),
    ))
    .unwrap_or([0.0, 1.0, 0.0]);
    shapes::Mesh {
        positions: points.map(|point| point.map(shapes::exact)).to_vec(),
        polygons: vec![vec![0, 1, 2, 3]],
        normals: vec![vec![normal; 4]],
        uvs: vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]],
        colours: Vec::new(),
    }
}

/// A card's geometry, in its node's space, and whether it is a placeholder
/// (a file mesh whose file wasn't given). `parent` is the instance its node
/// is on, `file` a file mesh's mesh file, and `surroundings` where the node
/// and a ribbon's attachments are.
pub fn geometry(
    card: Card,
    database: &ReflectionDatabase,
    instance: &Instance,
    parent: Option<&Instance>,
    file: Option<&mesh_file::Mesh>,
    surroundings: &Surroundings,
) -> (shapes::Mesh, bool) {
    let to_node = math::transpose(&BLENDER_TO_ROBLOX);
    match card {
        Card::Beam | Card::Trail => {
            let ends = ends_of(surroundings);
            let mesh = match (card, &ends) {
                (Card::Beam, Some(ends)) => ribbon(instance, ends),
                (_, Some(ends)) => trail(ends),
                (_, None) => quad([0.0; 3], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 1.0, 1.0),
            };
            (mesh.turned(&to_node), false)
        }
        Card::Primitive { shape, is_along_y } => {
            let parent_size = parent.map_or([1.0; 3], |parent| native::size(database, parent));
            let scale = vector3(instance, "Scale", Vector3::new(1.0, 1.0, 1.0));
            let scale = [scale.x, scale.y, scale.z];
            let size: [f32; 3] =
                std::array::from_fn(|axis| (parent_size[axis] * scale[axis]).abs().max(0.001));
            let mut mesh = if is_along_y {
                let along_x = shapes::make(shape, [size[1], size[0], size[2]]);
                along_x.turned(&[[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]])
            } else {
                shapes::make(shape, size)
            };
            let offset = vector3(instance, "Offset", Vector3::new(0.0, 0.0, 0.0));
            let offset = [offset.x, offset.y, offset.z].map(f64::from);
            for position in &mut mesh.positions {
                *position = math::add(position, &offset).map(shapes::exact);
            }
            (mesh.turned(&to_node), false)
        }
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
        Card::FileMesh | Card::CharacterMesh => {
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
                            is_union: false,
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
