//! Writes a Roblox mesh file, version 2.00: the line `version 2.00`, a
//! 12-byte header, then 40-byte vertices and 12-byte faces, little-endian.
//! (<https://devforum.roblox.com/t/roblox-mesh-format/326114>)
//!
//! ```text
//! header: u16 header size (12), u8 vertex size (40), u8 face size (12),
//!         u32 vertex count, u32 face count
//! vertex: f32 position[3], f32 normal[3], f32 uv[2],
//!         i8 tangent[4] (the last the bitangent's sign), u8 rgba[4]
//! face:   u32 vertex[3], counter-clockwise seen from the front
//! ```

use super::math::{self, Vec3};
use std::collections::HashMap;

pub const VERSION: &[u8] = b"version 2.00\n";
const HEADER_SIZE: u16 = 12;
const VERTEX_SIZE: u8 = 40;
const FACE_SIZE: u8 = 12;

/// A triangle corner in the part's space, ready to write.
#[derive(Debug, Clone, Copy)]
pub struct Corner {
    pub position: Vec3,
    /// A unit normal; the face's own when `None`.
    pub normal: Option<Vec3>,
    /// FBX's UV, `v` up from the bottom of the texture.
    pub uv: [f64; 2],
    pub colour: [f64; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    colour: [u8; 4],
}

impl Vertex {
    fn key(&self) -> [u32; 9] {
        let [x, y, z] = self.position.map(f32::to_bits);
        let [nx, ny, nz] = self.normal.map(f32::to_bits);
        let [u, v] = self.uv.map(f32::to_bits);
        [x, y, z, nx, ny, nz, u, v, u32::from_le_bytes(self.colour)]
    }
}

fn channel(value: f64) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The mesh file of the triangles, each vertex written once.
pub fn write(triangles: &[[Corner; 3]]) -> Vec<u8> {
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut index_of: HashMap<[u32; 9], u32> = HashMap::new();
    let mut faces: Vec<[u32; 3]> = Vec::with_capacity(triangles.len());
    for triangle in triangles {
        let [a, b, c] = triangle.map(|corner| corner.position);
        let face_normal = math::normalize3(&math::cross(&math::sub(&b, &a), &math::sub(&c, &a)))
            .unwrap_or([0.0, 1.0, 0.0]);
        let face = triangle.map(|corner| {
            let vertex = Vertex {
                position: corner.position.map(|value| value as f32),
                normal: corner
                    .normal
                    .unwrap_or(face_normal)
                    .map(|value| value as f32),
                // Roblox's v runs down from the top of the texture.
                uv: [corner.uv[0] as f32, (1.0 - corner.uv[1]) as f32],
                colour: corner.colour.map(channel),
            };
            *index_of.entry(vertex.key()).or_insert_with(|| {
                vertices.push(vertex);
                (vertices.len() - 1) as u32
            })
        });
        faces.push(face);
    }
    let tangents = tangents(&vertices, &faces);

    let mut bytes = Vec::with_capacity(
        VERSION.len()
            + usize::from(HEADER_SIZE)
            + vertices.len() * usize::from(VERTEX_SIZE)
            + faces.len() * usize::from(FACE_SIZE),
    );
    bytes.extend_from_slice(VERSION);
    bytes.extend_from_slice(&HEADER_SIZE.to_le_bytes());
    bytes.push(VERTEX_SIZE);
    bytes.push(FACE_SIZE);
    bytes.extend_from_slice(&(vertices.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&(faces.len() as u32).to_le_bytes());
    for (vertex, tangent) in vertices.iter().zip(&tangents) {
        for value in vertex
            .position
            .iter()
            .chain(&vertex.normal)
            .chain(&vertex.uv)
        {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend(tangent.map(|value| value as u8));
        bytes.extend_from_slice(&vertex.colour);
    }
    for face in &faces {
        for index in face {
            bytes.extend_from_slice(&index.to_le_bytes());
        }
    }
    bytes
}

/// Each vertex's tangent, along which its texture's u grows, square to its
/// normal, as signed bytes with the bitangent's sign last. A vertex whose
/// faces' UVs give no direction gets a tangent square to its normal.
fn tangents(vertices: &[Vertex], faces: &[[u32; 3]]) -> Vec<[i8; 4]> {
    let mut sums = vec![([0.0f64; 3], [0.0f64; 3]); vertices.len()];
    for face in faces {
        let [a, b, c] = face.map(|index| &vertices[index as usize]);
        let position = |vertex: &Vertex| vertex.position.map(f64::from);
        let edge1 = math::sub(&position(b), &position(a));
        let edge2 = math::sub(&position(c), &position(a));
        let du1 = f64::from(b.uv[0] - a.uv[0]);
        // The stored v runs down; the bitangent is along v running up, as
        // it is for a texture that isn't mirrored.
        let dv1 = f64::from(a.uv[1] - b.uv[1]);
        let du2 = f64::from(c.uv[0] - a.uv[0]);
        let dv2 = f64::from(a.uv[1] - c.uv[1]);
        let determinant = du1 * dv2 - du2 * dv1;
        if determinant.abs() < 1e-12 {
            continue;
        }
        let tangent = math::scale(
            &math::sub(&math::scale(&edge1, dv2), &math::scale(&edge2, dv1)),
            1.0 / determinant,
        );
        let bitangent = math::scale(
            &math::sub(&math::scale(&edge2, du1), &math::scale(&edge1, du2)),
            1.0 / determinant,
        );
        for index in face {
            let sum = &mut sums[*index as usize];
            sum.0 = math::add(&sum.0, &tangent);
            sum.1 = math::add(&sum.1, &bitangent);
        }
    }

    let byte = |value: f64| (value * 127.0).round().clamp(-127.0, 127.0) as i8;
    vertices
        .iter()
        .zip(&sums)
        .map(|(vertex, (tangent, bitangent))| {
            let normal = vertex.normal.map(f64::from);
            let along = math::sub(tangent, &math::scale(&normal, math::dot3(&normal, tangent)));
            let tangent = math::normalize3(&along).unwrap_or_else(|| any_square_to(&normal));
            let sign = if math::dot3(&math::cross(&normal, &tangent), bitangent) < 0.0 {
                -1.0
            } else {
                1.0
            };
            [
                byte(tangent[0]),
                byte(tangent[1]),
                byte(tangent[2]),
                byte(sign),
            ]
        })
        .collect()
}

/// A unit vector square to `normal`.
fn any_square_to(normal: &Vec3) -> Vec3 {
    let axis = if normal[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    math::normalize3(&math::cross(&math::cross(normal, &axis), normal)).unwrap_or(axis)
}

/// A mesh file read back, for tests.
#[cfg(test)]
#[derive(Debug)]
pub struct Read {
    pub vertex_size: u8,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f64; 2]>,
    pub tangents: Vec<[i8; 4]>,
    pub colours: Vec<[u8; 4]>,
    pub faces: Vec<[usize; 3]>,
}

#[cfg(test)]
pub fn read(bytes: &[u8]) -> Read {
    assert!(bytes.starts_with(VERSION), "not a version 2.00 mesh");
    let header = &bytes[VERSION.len()..];
    assert_eq!(u16::from_le_bytes([header[0], header[1]]), HEADER_SIZE);
    let vertex_size = header[2];
    assert_eq!(header[3], FACE_SIZE);
    let vertex_count = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
    let face_count = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
    let body = &header[usize::from(HEADER_SIZE)..];
    let vertices_end = vertex_count * usize::from(vertex_size);
    assert_eq!(
        body.len(),
        vertices_end + face_count * usize::from(FACE_SIZE),
        "the file is not as long as its counts say"
    );
    let float = |at: &[u8], index: usize| {
        f64::from(f32::from_le_bytes(
            at[index * 4..index * 4 + 4].try_into().unwrap(),
        ))
    };
    let mut read = Read {
        vertex_size,
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        tangents: Vec::new(),
        colours: Vec::new(),
        faces: Vec::new(),
    };
    for vertex in body[..vertices_end].chunks_exact(usize::from(vertex_size)) {
        read.positions
            .push([float(vertex, 0), float(vertex, 1), float(vertex, 2)]);
        read.normals
            .push([float(vertex, 3), float(vertex, 4), float(vertex, 5)]);
        read.uvs.push([float(vertex, 6), float(vertex, 7)]);
        read.tangents
            .push([32, 33, 34, 35].map(|index| vertex[index] as i8));
        if vertex_size == 40 {
            read.colours.push(vertex[36..40].try_into().unwrap());
        }
    }
    for face in body[vertices_end..].chunks_exact(usize::from(FACE_SIZE)) {
        read.faces.push([0, 1, 2].map(|index| {
            u32::from_le_bytes(face[index * 4..index * 4 + 4].try_into().unwrap()) as usize
        }));
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner(position: Vec3, uv: [f64; 2]) -> Corner {
        Corner {
            position,
            normal: None,
            uv,
            colour: [1.0, 0.5, 0.0, 1.0],
        }
    }

    #[test]
    fn a_quad_shares_its_two_corners() {
        let a = corner([0.0, 0.0, 0.0], [0.0, 0.0]);
        let b = corner([1.0, 0.0, 0.0], [1.0, 0.0]);
        let c = corner([1.0, 1.0, 0.0], [1.0, 1.0]);
        let d = corner([0.0, 1.0, 0.0], [0.0, 1.0]);
        let mesh = read(&write(&[[a, b, c], [a, c, d]]));

        assert_eq!(mesh.vertex_size, 40);
        assert_eq!(mesh.positions.len(), 4);
        assert_eq!(mesh.faces, [[0, 1, 2], [0, 2, 3]]);
        // The face's own normal, as it winds counter-clockwise seen from +Z.
        assert_eq!(mesh.normals[0], [0.0, 0.0, 1.0]);
        // v is flipped, and u grows along +X.
        assert_eq!(mesh.uvs[0], [0.0, 1.0]);
        assert_eq!(mesh.uvs[2], [1.0, 0.0]);
        assert_eq!(mesh.tangents[0], [127, 0, 0, 127]);
        assert_eq!(mesh.colours[0], [255, 128, 0, 255]);
    }
}
