//! The meshes the library makes for parts that have no mesh file of their
//! own (`docs/mapping.md`, Parts): a `Part` of each `Shape`, a `WedgePart`,
//! a `CornerWedgePart`, a `TrussPart`, a `VehicleSeat` (a `BasePart` with no
//! `Shape`, drawn as a block), and the placeholder box of a `MeshPart`, each
//! filling its `Size`, a ball and a cylinder as far as they are round. And the hash a mesh node carries, by which an edit to
//! its geometry is seen (Mesh hashes).

use super::{
    geometry,
    math::{self, Vec3},
    mesh, schema, unions,
};
use rbx_dom_weak::{Instance, types::Variant};
use rbx_reflection::ReflectionDatabase;
use sha2::{Digest, Sha256};

/// Segments around a ball and a cylinder.
const SEGMENTS: usize = 32;
/// Rings from a ball's top to its bottom.
const RINGS: usize = 16;

/// The shape of a mesh the library makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Block,
    /// A sphere, round whatever the box it is in: its diameter is the
    /// box's smallest side.
    Ball,
    /// A sphere stretched to fill its box, as a `SpecialMesh` of `MeshType`
    /// `Sphere` is.
    Ellipsoid,
    /// Along X, round: its length is the box's X, its diameter the smaller
    /// of its Y and Z.
    Cylinder,
    /// A box whose top face is cut from the top back edge (+Z) to the bottom
    /// front edge (-Z).
    Wedge,
    /// A pyramid on the bottom face, its peak over the right front corner
    /// (+X, -Z).
    CornerWedge,
    /// A triangle along Z, its ridge along X over the middle of the top: the
    /// shape of a `SpecialMesh` of `MeshType` `Prism` (inferred).
    Prism,
    /// A square pyramid on the bottom face, its peak over the middle (a
    /// `SpecialMesh` of `MeshType` `Pyramid`; inferred).
    Pyramid,
}

/// The mesh the library makes for a part, and whether it is a `MeshPart`'s
/// placeholder or a union's solved shape (`unions`), which `shape` isn't.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Made {
    pub shape: Shape,
    pub is_placeholder: bool,
    pub is_union: bool,
}

/// The classes whose geometry the library makes and ignores coming back.
pub const SHAPE_CLASSES: [&str; 4] = ["Part", "WedgePart", "CornerWedgePart", "TrussPart"];

/// The mesh the library makes for an instance, `None` for one that isn't a
/// part with a mesh: a union whose solved shape can't be read, or `Terrain`,
/// stays an empty.
pub fn of(database: &ReflectionDatabase, instance: &Instance) -> Option<Made> {
    let class = instance.class.as_str();
    let made = |shape| {
        Some(Made {
            shape,
            is_placeholder: false,
            is_union: false,
        })
    };
    if schema::is_a(database, class, "MeshPart") {
        return Some(Made {
            shape: Shape::Block,
            is_placeholder: true,
            is_union: false,
        });
    }
    if unions::is_union(database, class) {
        return unions::of(database, instance).map(|_| Made {
            shape: Shape::Block,
            is_placeholder: false,
            is_union: true,
        });
    }
    if schema::is_a(database, class, "WedgePart") {
        return made(Shape::Wedge);
    }
    if schema::is_a(database, class, "CornerWedgePart") {
        return made(Shape::CornerWedge);
    }
    if schema::is_a(database, class, "TrussPart") || schema::is_a(database, class, "VehicleSeat") {
        return made(Shape::Block);
    }
    if schema::is_a(database, class, "Part") {
        let value = match instance.properties.get(&"Shape".into()) {
            Some(Variant::Enum(value)) => value.to_u32(),
            _ => 1,
        };
        return made(match value {
            0 => Shape::Ball,
            2 => Shape::Cylinder,
            3 => Shape::Wedge,
            4 => Shape::CornerWedge,
            _ => Shape::Block,
        });
    }
    None
}

/// A mesh in a part's space, centred on it: each polygon's corners, by
/// index, counter-clockwise seen from outside, and a unit normal at each;
/// and, for a mesh from a file, a UV and a colour at each corner.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub polygons: Vec<Vec<usize>>,
    pub normals: Vec<Vec<Vec3>>,
    /// FBX's UVs, `v` up from the bottom of the texture; none for a mesh
    /// the library makes.
    pub uvs: Vec<Vec<[f64; 2]>>,
    /// Each corner's colour, none where every corner's is white.
    pub colours: Vec<Vec<[f64; 4]>>,
}

impl Mesh {
    /// The mesh with each point and normal taken through `turn`, a rotation.
    pub fn turned(&self, turn: &math::Mat3) -> Mesh {
        Mesh {
            positions: self
                .positions
                .iter()
                .map(|position| math::mul_vec(turn, position))
                .collect(),
            polygons: self.polygons.clone(),
            normals: self
                .normals
                .iter()
                .map(|normals| {
                    normals
                        .iter()
                        .map(|normal| math::mul_vec(turn, normal))
                        .collect()
                })
                .collect(),
            uvs: self.uvs.clone(),
            colours: self.colours.clone(),
        }
    }

    /// The triangles the reader cuts the polygons into.
    #[cfg(test)]
    pub fn triangles(&self) -> Vec<[Vec3; 3]> {
        self.triangles_with_uvs()
            .into_iter()
            .map(|triangle| triangle.map(|(position, _)| position))
            .collect()
    }

    /// The triangles the reader cuts the polygons into, with each corner's
    /// UV, 0 where the mesh has none, as the reader takes a mesh's hash.
    pub fn triangles_with_uvs(&self) -> Vec<[(Vec3, [f64; 2]); 3]> {
        let mut triangles = Vec::new();
        for (index, polygon) in self.polygons.iter().enumerate() {
            let points: Vec<Vec3> = polygon.iter().map(|&at| self.positions[at]).collect();
            let uv = |corner: usize| self.uvs.get(index).map_or([0.0, 0.0], |uvs| uvs[corner]);
            for [a, b, c] in geometry::triangulate(&points) {
                triangles.push([(points[a], uv(a)), (points[b], uv(b)), (points[c], uv(c))]);
            }
        }
        triangles
    }
}

/// A float32 value, as the mesh holds every coordinate, so that Blender
/// keeps it as written.
pub fn exact(value: f64) -> f64 {
    f64::from(value as f32)
}

/// A unit normal of an ellipsoid of half sizes `half` at `point`, as the
/// gradient of its surface there.
fn ellipsoid_normal(point: &Vec3, half: &Vec3) -> Vec3 {
    let gradient = [0, 1, 2].map(|axis| {
        if half[axis] > 0.0 {
            point[axis] / (half[axis] * half[axis])
        } else {
            0.0
        }
    });
    math::normalize3(&gradient).unwrap_or([0.0, 1.0, 0.0])
}

/// The box `shape`'s mesh fills when it is made for a box of `size`: a ball
/// and a cylinder are round, so they are no larger than the smallest of the
/// sides they are round across.
pub fn bounds(shape: Shape, size: [f32; 3]) -> [f32; 3] {
    match shape {
        Shape::Ball => [size[0].min(size[1]).min(size[2]); 3],
        Shape::Cylinder => {
            let diameter = size[1].min(size[2]);
            [size[0], diameter, diameter]
        }
        _ => size,
    }
}

/// The axes a shape is round across, which `bounds` makes one size: all three
/// for a ball, Y and Z for a cylinder along X, none for the rest.
pub fn round_axes(shape: Shape) -> &'static [usize] {
    match shape {
        Shape::Ball => &[0, 1, 2],
        Shape::Cylinder => &[1, 2],
        _ => &[],
    }
}

/// The mesh of `shape` for a box of `size`, filling its `bounds`.
pub fn make(shape: Shape, size: [f32; 3]) -> Mesh {
    let half: Vec3 = bounds(shape, size).map(|value| f64::from(value) / 2.0);
    let [x, y, z] = half;
    let mut builder = Builder::default();
    match shape {
        Shape::Block => {
            let corners = [
                [-x, -y, -z],
                [x, -y, -z],
                [x, -y, z],
                [-x, -y, z],
                [-x, y, -z],
                [x, y, -z],
                [x, y, z],
                [-x, y, z],
            ];
            let first = builder.points(&corners);
            for face in [
                [0, 1, 2, 3],
                [4, 7, 6, 5],
                [0, 4, 5, 1],
                [1, 5, 6, 2],
                [2, 6, 7, 3],
                [3, 7, 4, 0],
            ] {
                builder.flat(face.iter().map(|corner| first + corner).collect());
            }
        }
        Shape::Wedge => {
            let first = builder.points(&[
                [-x, -y, -z],
                [x, -y, -z],
                [x, -y, z],
                [-x, -y, z],
                [x, y, z],
                [-x, y, z],
            ]);
            for face in [
                &[0, 1, 2, 3][..],
                &[3, 2, 4, 5],
                &[0, 5, 4, 1],
                &[0, 3, 5],
                &[1, 4, 2],
            ] {
                builder.flat(face.iter().map(|corner| first + corner).collect());
            }
        }
        Shape::CornerWedge => {
            let first = builder.points(&[
                [-x, -y, -z],
                [x, -y, -z],
                [x, -y, z],
                [-x, -y, z],
                [x, y, -z],
            ]);
            for face in [
                &[0, 1, 2, 3][..],
                &[1, 4, 2],
                &[0, 4, 1],
                &[0, 3, 4],
                &[3, 2, 4],
            ] {
                builder.flat(face.iter().map(|corner| first + corner).collect());
            }
        }
        Shape::Prism => {
            let first = builder.points(&[
                [-x, -y, -z],
                [-x, -y, z],
                [-x, y, 0.0],
                [x, -y, -z],
                [x, -y, z],
                [x, y, 0.0],
            ]);
            for face in [
                &[0, 3, 4, 1][..],
                &[0, 2, 5, 3],
                &[1, 4, 5, 2],
                &[0, 1, 2],
                &[3, 5, 4],
            ] {
                builder.flat(face.iter().map(|corner| first + corner).collect());
            }
        }
        Shape::Pyramid => {
            let first = builder.points(&[
                [-x, -y, -z],
                [x, -y, -z],
                [x, -y, z],
                [-x, -y, z],
                [0.0, y, 0.0],
            ]);
            for face in [
                &[0, 1, 2, 3][..],
                &[0, 4, 1],
                &[1, 4, 2],
                &[2, 4, 3],
                &[3, 4, 0],
            ] {
                builder.flat(face.iter().map(|corner| first + corner).collect());
            }
        }
        Shape::Ball | Shape::Ellipsoid => {
            let angle = std::f64::consts::PI / RINGS as f64;
            let around = 2.0 * std::f64::consts::PI / SEGMENTS as f64;
            let top = builder.points(&[[0.0, y, 0.0]]);
            let bottom = builder.points(&[[0.0, -y, 0.0]]);
            let mut rings = Vec::with_capacity(RINGS - 1);
            for ring in 1..RINGS {
                let (sine, cosine) = (ring as f64 * angle).sin_cos();
                let points: Vec<Vec3> = (0..SEGMENTS)
                    .map(|segment| {
                        let (around_sine, around_cosine) = (segment as f64 * around).sin_cos();
                        [x * sine * around_cosine, y * cosine, z * sine * around_sine]
                    })
                    .collect();
                rings.push(builder.points(&points));
            }
            let at = |ring: usize, segment: usize| rings[ring] + segment % SEGMENTS;
            for segment in 0..SEGMENTS {
                builder.smooth(vec![top, at(0, segment), at(0, segment + 1)], &half);
                for ring in 0..RINGS - 2 {
                    builder.smooth(
                        vec![
                            at(ring, segment),
                            at(ring + 1, segment),
                            at(ring + 1, segment + 1),
                            at(ring, segment + 1),
                        ],
                        &half,
                    );
                }
                builder.smooth(
                    vec![bottom, at(RINGS - 2, segment + 1), at(RINGS - 2, segment)],
                    &half,
                );
            }
        }
        Shape::Cylinder => {
            let angle = 2.0 * std::f64::consts::PI / SEGMENTS as f64;
            let circle = |side: f64| -> Vec<Vec3> {
                (0..SEGMENTS)
                    .map(|segment| {
                        let (sine, cosine) = (segment as f64 * angle).sin_cos();
                        [side, y * cosine, z * sine]
                    })
                    .collect()
            };
            let left = builder.points(&circle(-x));
            let right = builder.points(&circle(x));
            builder.flat((0..SEGMENTS).map(|segment| left + segment).collect());
            builder.flat((0..SEGMENTS).map(|segment| right + segment).collect());
            let side = [0.0, y, z];
            for segment in 0..SEGMENTS {
                let next = (segment + 1) % SEGMENTS;
                builder.smooth(
                    vec![left + segment, right + segment, right + next, left + next],
                    &side,
                );
            }
        }
    }
    builder.mesh
}

#[derive(Default)]
struct Builder {
    mesh: Mesh,
}

impl Builder {
    /// Adds points, each coordinate a float32, and gives the first's index.
    fn points(&mut self, points: &[Vec3]) -> usize {
        let first = self.mesh.positions.len();
        self.mesh
            .positions
            .extend(points.iter().map(|point| point.map(exact)));
        first
    }

    /// The polygon turned to face away from the middle of the mesh's points,
    /// which every shape here holds inside it.
    fn outward(&self, mut polygon: Vec<usize>) -> Vec<usize> {
        let points: Vec<Vec3> = polygon.iter().map(|&at| self.mesh.positions[at]).collect();
        let middle = math::scale(
            &self
                .mesh
                .positions
                .iter()
                .fold([0.0; 3], |sum, point| math::add(&sum, point)),
            1.0 / self.mesh.positions.len() as f64,
        );
        let centre = math::scale(
            &points
                .iter()
                .fold([0.0; 3], |sum, point| math::add(&sum, point)),
            1.0 / points.len() as f64,
        );
        if math::dot3(&newell(&points), &math::sub(&centre, &middle)) < 0.0 {
            polygon.reverse();
        }
        polygon
    }

    /// A flat polygon, its normal its own.
    fn flat(&mut self, polygon: Vec<usize>) {
        let polygon = self.outward(polygon);
        let points: Vec<Vec3> = polygon.iter().map(|&at| self.mesh.positions[at]).collect();
        let normal = math::normalize3(&newell(&points)).unwrap_or([0.0, 1.0, 0.0]);
        self.mesh.normals.push(vec![normal; polygon.len()]);
        self.mesh.polygons.push(polygon);
    }

    /// A polygon of a curved surface, an ellipsoid of half sizes `half`
    /// (0 on an axis it doesn't curve along), its normals the surface's.
    fn smooth(&mut self, polygon: Vec<usize>, half: &Vec3) {
        let polygon = self.outward(polygon);
        self.mesh.normals.push(
            polygon
                .iter()
                .map(|&at| ellipsoid_normal(&self.mesh.positions[at], half))
                .collect(),
        );
        self.mesh.polygons.push(polygon);
    }
}

/// A polygon's normal by Newell's method, its length twice its area.
fn newell(points: &[Vec3]) -> Vec3 {
    let mut normal = [0.0; 3];
    for (index, a) in points.iter().enumerate() {
        let b = &points[(index + 1) % points.len()];
        normal[0] += (a[1] - b[1]) * (a[2] + b[2]);
        normal[1] += (a[2] - b[2]) * (a[0] + b[0]);
        normal[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    normal
}

/// A mesh's `roblox_mesh_hash`: the SHA-256, in hex, of the `.mesh` built
/// from its triangles and UVs in its node's space, the positions scaled on
/// each axis to fit a box of 1 stud centred on the origin, an axis with no
/// extent left at 0, and the normals the faces' own.
pub fn hash(triangles: &[[(Vec3, [f64; 2]); 3]]) -> String {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for (position, _) in triangles.iter().flatten() {
        for axis in 0..3 {
            low[axis] = low[axis].min(position[axis]);
            high[axis] = high[axis].max(position[axis]);
        }
    }
    let normalised = |position: &Vec3| {
        [0, 1, 2].map(|axis| {
            let extent = high[axis] - low[axis];
            if extent > 0.0 {
                (position[axis] - (low[axis] + high[axis]) / 2.0) / extent
            } else {
                0.0
            }
        })
    };
    let corners: Vec<[mesh::Corner; 3]> = triangles
        .iter()
        .map(|triangle| {
            triangle.map(|(position, uv)| mesh::Corner {
                position: normalised(&position),
                normal: None,
                uv,
                colour: [1.0; 4],
            })
        })
        .collect();
    Sha256::digest(mesh::write(&corners))
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPES: [Shape; 8] = [
        Shape::Block,
        Shape::Ball,
        Shape::Ellipsoid,
        Shape::Cylinder,
        Shape::Wedge,
        Shape::CornerWedge,
        Shape::Prism,
        Shape::Pyramid,
    ];

    fn extent(mesh: &Mesh) -> (Vec3, Vec3) {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for point in &mesh.positions {
            for axis in 0..3 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        (low, high)
    }

    #[test]
    fn each_shape_fills_its_size() {
        let size = [2.0, 3.5, 0.75];
        for shape in SHAPES {
            let mesh = make(shape, size);
            let (low, high) = extent(&mesh);
            let filled = bounds(shape, size);
            for axis in 0..3 {
                assert_eq!(high[axis], f64::from(filled[axis]) / 2.0, "{shape:?}");
                assert_eq!(low[axis], -f64::from(filled[axis]) / 2.0, "{shape:?}");
            }
            for point in &mesh.positions {
                for value in point {
                    assert_eq!(*value, f64::from(*value as f32), "{shape:?}");
                }
            }
        }
    }

    #[test]
    fn a_ball_and_a_cylinder_are_round_and_an_ellipsoid_is_not() {
        let size = [2.0, 3.5, 0.75];
        assert_eq!(bounds(Shape::Ball, size), [0.75; 3]);
        assert_eq!(bounds(Shape::Cylinder, size), [2.0, 0.75, 0.75]);
        assert_eq!(bounds(Shape::Ellipsoid, size), size);
        assert_eq!(bounds(Shape::Block, size), size);
        assert_eq!(bounds(Shape::Wedge, size), size);
        // Every point of the ball is as far from its middle as any other,
        // the cylinder's side as far from its axis.
        for point in &make(Shape::Ball, size).positions {
            assert!((math::length(point) - 0.375).abs() < 1e-6, "{point:?}");
        }
        for point in &make(Shape::Cylinder, size).positions {
            assert!((point[1].hypot(point[2]) - 0.375).abs() < 1e-6, "{point:?}");
        }
        let (low, high) = extent(&make(Shape::Ellipsoid, size));
        assert_eq!([high[0] - low[0], high[1] - low[1]], [2.0, 3.5]);
    }

    /// The volume the polygons close, by the divergence theorem: positive
    /// only where every face is wound counter-clockwise from outside.
    fn volume(mesh: &Mesh) -> f64 {
        mesh.triangles()
            .iter()
            .map(|[a, b, c]| math::dot3(a, &math::cross(b, c)) / 6.0)
            .sum()
    }

    #[test]
    fn each_shape_is_closed_and_faces_out() {
        let size = [2.0, 4.0, 6.0];
        let box_volume = 48.0;
        for (shape, expected) in [
            (Shape::Block, box_volume),
            (Shape::Wedge, box_volume / 2.0),
            (Shape::CornerWedge, box_volume / 3.0),
        ] {
            let volume = volume(&make(shape, size));
            assert!((volume - expected).abs() < 1e-9, "{shape:?}: {volume}");
        }
        // A ball, an ellipsoid and a cylinder of 32 segments hold a little
        // less than the round ones.
        let ball = volume(&make(Shape::Ball, size));
        let round = 4.0 / 3.0 * std::f64::consts::PI;
        assert!(ball < round && ball > round * 0.97, "{ball}");
        let ellipsoid = volume(&make(Shape::Ellipsoid, size));
        let round = 4.0 / 3.0 * std::f64::consts::PI * 1.0 * 2.0 * 3.0;
        assert!(ellipsoid < round && ellipsoid > round * 0.97, "{ellipsoid}");
        let cylinder = volume(&make(Shape::Cylinder, size));
        let round = std::f64::consts::PI * 2.0 * 2.0 * 2.0;
        assert!(cylinder < round && cylinder > round * 0.99, "{cylinder}");

        // Each face's corners turn the way its own normals point.
        for shape in SHAPES {
            let mesh = make(shape, size);
            for (polygon, normals) in mesh.polygons.iter().zip(&mesh.normals) {
                let points: Vec<Vec3> = polygon.iter().map(|&at| mesh.positions[at]).collect();
                let face = newell(&points);
                for normal in normals {
                    assert!(
                        (math::length(normal) - 1.0).abs() < 1e-12,
                        "{shape:?}: {normal:?}"
                    );
                    assert!(math::dot3(normal, &face) > 0.0, "{shape:?}: {polygon:?}");
                }
            }
        }
    }

    #[test]
    fn the_wedges_slope_where_roblox_draws_them() {
        let wedge = make(Shape::Wedge, [2.0, 2.0, 2.0]);
        // The top is the back edge.
        assert!(
            wedge
                .positions
                .iter()
                .filter(|point| point[1] > 0.0)
                .all(|point| point[2] > 0.0)
        );
        // The slope faces up and to the front.
        let slope = wedge
            .normals
            .iter()
            .map(|normals| normals[0])
            .find(|normal| normal[1] > 0.0)
            .unwrap();
        assert!(slope[2] < 0.0, "{slope:?}");

        let corner = make(Shape::CornerWedge, [2.0, 2.0, 2.0]);
        let top: Vec<&Vec3> = corner
            .positions
            .iter()
            .filter(|point| point[1] > 0.0)
            .collect();
        assert_eq!(top, [&[1.0, 1.0, -1.0]]);
    }

    #[test]
    fn a_ball_s_normals_point_out_from_its_middle() {
        let mesh = make(Shape::Ball, [2.0, 2.0, 2.0]);
        for (polygon, normals) in mesh.polygons.iter().zip(&mesh.normals) {
            for (&at, normal) in polygon.iter().zip(normals) {
                let point = mesh.positions[at];
                assert!(
                    math::length(&math::sub(normal, &point)) < 1e-6,
                    "{point:?} {normal:?}"
                );
            }
        }
    }

    #[test]
    fn the_hash_is_the_same_at_any_size() {
        let triangles = |size| {
            make(Shape::Wedge, size)
                .triangles()
                .into_iter()
                .map(|triangle| triangle.map(|point| (point, [0.0, 0.0])))
                .collect::<Vec<_>>()
        };
        let small = hash(&triangles([1.0, 2.0, 3.0]));
        assert_eq!(small, hash(&triangles([4.0, 0.5, 30.0])));
        assert_ne!(
            small,
            hash(
                &make(Shape::Block, [1.0, 2.0, 3.0])
                    .triangles()
                    .into_iter()
                    .map(|triangle| triangle.map(|point| (point, [0.0, 0.0])))
                    .collect::<Vec<_>>()
            )
        );
        // A flat mesh keeps its flat axis at 0.
        let flat = [[
            ([0.0, 0.0, 0.0], [0.0, 0.0]),
            ([2.0, 0.0, 0.0], [0.0, 0.0]),
            ([0.0, 0.0, 2.0], [0.0, 0.0]),
        ]];
        assert_eq!(hash(&flat).len(), 64);
    }
}
