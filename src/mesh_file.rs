//! Reads a Roblox mesh file, the `.mesh` a `MeshPart`'s `MeshContent` names,
//! into its first level of detail (`docs/mapping.md`, Mesh files):
//!
//! - 1.00 to 5.00 through `rbx_mesh`;
//! - 6.00 and 7.00, a list of chunks, here: `COREMESH` 1 holds the vertices
//!   and faces as 2.00 does, and `COREMESH` 2, which every 7.00 Roblox
//!   serves has, a Draco bitstream, which `draco-core` decodes; `LODS` says
//!   which faces are the first level, and `SKINNING` the skin, laid out as
//!   4.00's; `FACS` a dynamic head's face poses (`facs`). The other chunks
//!   (`HSRAVIS`, `LODMETA`, `UVDERIV`) aren't read.
//!
//! A skin (4.00 and up) is a list of bones, each with its name, its parent
//! and its frame at bind, and up to four bones a vertex, whose weights add
//! to 255. A vertex names its bones by their place among its subset's, a run
//! of faces and vertices of at most 26 bones; here each names its bone by
//! its place in the file's list.
//!
//! Each vertex's UV is as the file stores it, `v` running down from the top
//! of the texture.

use anyhow::{Context, bail, ensure};
use std::io::Cursor;

/// A mesh file's first level of detail.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    /// The file's version, as its first line has it (`"7.00"`).
    pub version: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colours: Vec<[u8; 4]>,
    /// The first level's faces, each counter-clockwise seen from the front.
    pub faces: Vec<[u32; 3]>,
    /// Whether the file is skinned to bones.
    pub is_skinned: bool,
    /// Whether the file has FACS data, a dynamic head's face poses: a 5.00
    /// file's FACS section or a `FACS` chunk.
    pub has_facs: bool,
    /// The FACS data, where it reads as the specification lays it out and
    /// writes back to the same bytes (`facs`).
    pub facs: Option<super::facs::Facs>,
    /// Why FACS data the file has isn't read.
    pub facs_error: Option<String>,
    /// The skin of a skinned file, where it reads: `None` for one whose skin
    /// has no bones or doesn't fit its vertices.
    pub skin: Option<Skin>,
    /// The first level's faces left out as a vertex of each isn't a number.
    pub faces_left_out: usize,
}

/// A mesh file's skin: its bones, and each vertex's.
#[derive(Debug, Clone, PartialEq)]
pub struct Skin {
    pub bones: Vec<Bone>,
    /// Each vertex's bones, by their place in `bones`, and their weights,
    /// which add to 255; an unused slot has a weight of 0.
    pub weights: Vec<[(u16, u8); 4]>,
}

/// A bone of a skin.
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: String,
    /// Its parent's place in the skin's bones.
    pub parent: Option<u16>,
    pub cull_distance: f32,
    /// Its frame at bind in the mesh's space, as a `CFrame`'s components:
    /// the rotation by rows, then the position.
    pub cframe: [f32; 12],
}

/// How many bones a subset of a skinned file holds at most: 4.00 lays a
/// subset's bones out as 26 slots.
pub const SUBSET_BONES: usize = 26;

/// The versions read, as the first line of a file names them.
pub const VERSIONS: [&str; 10] = [
    "1.00", "1.01", "2.00", "3.00", "3.01", "4.00", "4.01", "5.00", "6.00", "7.00",
];

/// The version a mesh file's first line names, such as `"4.01"`.
fn version(bytes: &[u8]) -> Option<&str> {
    let line = bytes.split(|&byte| byte == b'\n').next()?;
    let line = std::str::from_utf8(line).ok()?.trim_end_matches('\r');
    line.strip_prefix("version ")
}

pub fn read(bytes: &[u8]) -> anyhow::Result<Mesh> {
    let Some(version) = version(bytes) else {
        bail!("The file isn't a Roblox mesh: it doesn't start with a version line");
    };
    let version = version.to_owned();
    if !VERSIONS.contains(&version.as_str()) {
        bail!("The mesh is version {version}, which rbx-fbx doesn't read");
    }
    let mut mesh = match version.as_str() {
        "6.00" | "7.00" => read_chunks(bytes, &version)?,
        _ => read_plain(bytes, &version)?,
    };
    for face in &mesh.faces {
        for &index in face {
            ensure!(
                (index as usize) < mesh.positions.len(),
                "A face uses vertex {index} of {}",
                mesh.positions.len()
            );
        }
    }
    // A face whose vertex isn't a number, which a few old files hold, is
    // left out, as Roblox can't draw it.
    let count = mesh.faces.len();
    let positions = &mesh.positions;
    mesh.faces.retain(|face| {
        face.iter().all(|&index| {
            positions[index as usize]
                .iter()
                .all(|value| value.is_finite())
        })
    });
    mesh.faces_left_out = count - mesh.faces.len();
    ensure!(!mesh.faces.is_empty(), "The mesh has no faces");
    // Some old files hold a normal or a UV that isn't a number: a normal is
    // then the face's own, and a UV 0.
    for normal in &mut mesh.normals {
        if !normal.iter().all(|value| value.is_finite()) {
            *normal = [0.0; 3];
        }
    }
    for uv in mesh.uvs.iter_mut().flatten() {
        if !uv.is_finite() {
            *uv = 0.0;
        }
    }
    mesh.version = version;
    if mesh.has_facs {
        match read_facs(bytes) {
            Ok(facs) => mesh.facs = Some(facs),
            Err(error) => mesh.facs_error = Some(format!("{error:#}")),
        }
    }
    Ok(mesh)
}

/// A file's FACS data, read and checked to write back to its bytes.
fn read_facs(bytes: &[u8]) -> anyhow::Result<super::facs::Facs> {
    let blob = super::facs::of_file(bytes).context("The mesh's FACS data can't be found")??;
    let facs = super::facs::read(blob)?;
    ensure!(
        super::facs::write(&facs) == blob,
        "The mesh's FACS data doesn't write back to its bytes"
    );
    Ok(facs)
}

/// The faces of the first level of detail: those from the first offset to
/// the second, or every face where there are fewer than two or they mark
/// none, as a 7.00 file of no levels has `0, 0`.
fn first_level<T: Clone>(faces: &[T], offsets: &[u32]) -> anyhow::Result<Vec<T>> {
    let [start, end, ..] = offsets else {
        return Ok(faces.to_vec());
    };
    let (start, end) = (*start as usize, *end as usize);
    if start == end {
        return Ok(faces.to_vec());
    }
    ensure!(
        start <= end && end <= faces.len(),
        "The first level of detail runs from face {start} to {end} of {}",
        faces.len()
    );
    Ok(faces[start..end].to_vec())
}

fn read_plain(bytes: &[u8], version: &str) -> anyhow::Result<Mesh> {
    use rbx_mesh::mesh::Mesh as Versioned;

    let read = rbx_mesh::read_mesh_versioned(Cursor::new(bytes))
        .with_context(|| format!("Failed to read the version {version} mesh"))?;
    let mut mesh = empty();
    let faces = |faces: &[rbx_mesh::mesh::Face2]| -> Vec<[u32; 3]> {
        faces
            .iter()
            .map(|face| [face.0[0].0, face.0[1].0, face.0[2].0])
            .collect()
    };
    match read {
        Versioned::V1(read) => {
            // Each face has three vertices of its own.
            for vertex in &read.vertices {
                mesh.positions.push(vertex.pos);
                mesh.normals.push(vertex.norm);
                mesh.uvs.push([vertex.tex[0], vertex.tex[1]]);
                mesh.colours.push([255; 4]);
            }
            mesh.faces = (0..read.vertices.len() as u32 / 3)
                .map(|face| [face * 3, face * 3 + 1, face * 3 + 2])
                .collect();
        }
        Versioned::V2(read) => {
            push_vertices2(&mut mesh, &read.vertices);
            mesh.faces = faces(&read.faces);
        }
        Versioned::V3(read) => {
            push_vertices2(&mut mesh, &read.vertices);
            let lods: Vec<u32> = read.lods.iter().map(|lod| lod.0).collect();
            mesh.faces = first_level(&faces(&read.faces), &lods)?;
        }
        Versioned::V4(read) => {
            push_full(&mut mesh, &read.vertices);
            let lods: Vec<u32> = read.lods.iter().map(|lod| lod.0).collect();
            mesh.faces = first_level(&faces(&read.faces), &lods)?;
            mesh.is_skinned = !read.bones.is_empty();
            mesh.skin = plain_skin(&Plain {
                bones: &read.bones,
                names: &read.bone_names,
                subsets: &read.subsets,
                envelopes: &read.envelopes,
                vertex_count: read.vertices.len(),
            });
        }
        Versioned::V5(read) => {
            mesh.has_facs = read.sizeof_facs > 0;
            push_full(&mut mesh, &read.vertices);
            let lods: Vec<u32> = read.lods.iter().map(|lod| lod.0).collect();
            mesh.faces = first_level(&faces(&read.faces), &lods)?;
            mesh.is_skinned = !read.bones.is_empty();
            mesh.skin = plain_skin(&Plain {
                bones: &read.bones,
                names: &read.bone_names,
                subsets: &read.subsets,
                envelopes: &read.envelopes,
                vertex_count: read.vertices.len(),
            });
        }
    }
    Ok(mesh)
}

/// A 4.00 or 5.00 file's skin, as `rbx_mesh` reads it.
struct Plain<'a> {
    bones: &'a [rbx_mesh::mesh::Bone4],
    names: &'a [u8],
    subsets: &'a [rbx_mesh::mesh::Subset4],
    envelopes: &'a [rbx_mesh::mesh::Envelope4],
    vertex_count: usize,
}

fn plain_skin(plain: &Plain) -> Option<Skin> {
    let bones: Vec<RawBone> = plain
        .bones
        .iter()
        .map(|bone| {
            let cframe = &bone.cframe;
            RawBone {
                name_at: bone.bone_name_pos,
                parent: bone.parent.get(),
                cull_distance: bone.cull_distance,
                cframe: [
                    cframe.r00, cframe.r01, cframe.r02, cframe.r10, cframe.r11, cframe.r12,
                    cframe.r20, cframe.r21, cframe.r22, cframe.x, cframe.y, cframe.z,
                ],
            }
        })
        .collect();
    let subsets: Vec<RawSubset> = plain
        .subsets
        .iter()
        .map(|subset| RawSubset {
            vertices_offset: subset.vertices_offset,
            vertices_len: subset.vertices_len,
            bone_count: subset.bone_count,
            bones: std::array::from_fn(|at| subset.bones[at].get()),
        })
        .collect();
    let envelopes: Vec<([u8; 4], [u8; 4])> = plain
        .envelopes
        .iter()
        .map(|envelope| (envelope.bones, envelope.weights))
        .collect();
    skin_of(
        &bones,
        plain.names,
        &subsets,
        &envelopes,
        plain.vertex_count,
    )
}

/// A bone as a file lays it out.
struct RawBone {
    name_at: u32,
    parent: Option<u16>,
    cull_distance: f32,
    cframe: [f32; 12],
}

/// A subset as a file lays it out: its vertices and its bones.
struct RawSubset {
    vertices_offset: u32,
    vertices_len: u32,
    bone_count: u32,
    bones: [Option<u16>; SUBSET_BONES],
}

/// The skin of a file's bones, names, subsets and envelopes; `None` where it
/// has no bones or doesn't fit its vertices.
fn skin_of(
    bones: &[RawBone],
    names: &[u8],
    subsets: &[RawSubset],
    envelopes: &[([u8; 4], [u8; 4])],
    vertex_count: usize,
) -> Option<Skin> {
    if bones.is_empty() || envelopes.len() != vertex_count {
        return None;
    }
    let bone_count = bones.len();
    let bones = bones
        .iter()
        .map(|bone| {
            let name = names.get(bone.name_at as usize..)?;
            let name = name.split(|&byte| byte == 0).next()?;
            Some(Bone {
                name: String::from_utf8_lossy(name).into_owned(),
                parent: bone
                    .parent
                    .filter(|&parent| usize::from(parent) < bone_count),
                cull_distance: bone.cull_distance,
                cframe: bone.cframe,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let mut weights = vec![[(0u16, 0u8); 4]; vertex_count];
    for subset in subsets {
        let start = subset.vertices_offset as usize;
        let end = start
            .checked_add(subset.vertices_len as usize)?
            .min(vertex_count);
        let used = (subset.bone_count as usize).min(SUBSET_BONES);
        for vertex in start..end {
            let (slots, amounts) = envelopes[vertex];
            for slot in 0..4 {
                if amounts[slot] == 0 {
                    continue;
                }
                let bone = subset.bones[..used]
                    .get(usize::from(slots[slot]))
                    .copied()
                    .flatten()
                    .filter(|&bone| usize::from(bone) < bone_count)?;
                weights[vertex][slot] = (bone, amounts[slot]);
            }
        }
    }
    Some(Skin { bones, weights })
}

/// A `SKINNING` chunk: 4.00's skin, each part after its count.
fn read_skinning(data: &[u8], vertex_count: usize) -> anyhow::Result<Option<Skin>> {
    let mut reader = Bytes { bytes: data, at: 0 };
    let envelope_count = reader.u32()? as usize;
    let envelopes = (0..envelope_count)
        .map(|_| {
            let bytes = reader.take(8)?;
            Ok((
                bytes[..4].try_into().unwrap(),
                bytes[4..].try_into().unwrap(),
            ))
        })
        .collect::<anyhow::Result<Vec<([u8; 4], [u8; 4])>>>()?;
    let bone_count = reader.u32()? as usize;
    let bones = (0..bone_count)
        .map(|_| {
            let name_at = reader.u32()?;
            let ids = reader.take(4)?;
            let parent = u16::from_le_bytes([ids[0], ids[1]]);
            let cull_distance = reader.f32()?;
            let mut cframe = [0.0f32; 12];
            for value in &mut cframe {
                *value = reader.f32()?;
            }
            Ok(RawBone {
                name_at,
                parent: (parent != u16::MAX).then_some(parent),
                cull_distance,
                cframe,
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let names_len = reader.u32()? as usize;
    let names = reader.take(names_len)?;
    let subset_count = reader.u32()? as usize;
    let subsets = (0..subset_count)
        .map(|_| {
            // The subset's faces.
            reader.take(8)?;
            let vertices_offset = reader.u32()?;
            let vertices_len = reader.u32()?;
            let bone_count = reader.u32()?;
            let ids = reader.take(2 * SUBSET_BONES)?;
            Ok(RawSubset {
                vertices_offset,
                vertices_len,
                bone_count,
                bones: std::array::from_fn(|at| {
                    let id = u16::from_le_bytes([ids[2 * at], ids[2 * at + 1]]);
                    (id != u16::MAX).then_some(id)
                }),
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(skin_of(&bones, names, &subsets, &envelopes, vertex_count))
}

fn push_full(mesh: &mut Mesh, vertices: &[rbx_mesh::mesh::Vertex2]) {
    for vertex in vertices {
        mesh.positions.push(vertex.pos);
        mesh.normals.push(vertex.norm);
        mesh.uvs.push(vertex.tex);
        mesh.colours.push(vertex.color);
    }
}

/// The vertices of a 2.00 or 3.00 file, whose 36-byte ones have no colour.
fn push_vertices2(mesh: &mut Mesh, vertices: &rbx_mesh::mesh::Vertices2) {
    match vertices {
        rbx_mesh::mesh::Vertices2::Full(vertices) => push_full(mesh, vertices),
        rbx_mesh::mesh::Vertices2::Truncated(vertices) => {
            for vertex in vertices {
                mesh.positions.push(vertex.pos);
                mesh.normals.push(vertex.norm);
                mesh.uvs.push(vertex.tex);
                mesh.colours.push([255; 4]);
            }
        }
    }
}

/// A little-endian reader of a chunk's bytes.
struct Bytes<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> anyhow::Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len())
            .context("The mesh ends early")?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn u32(&mut self) -> anyhow::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn f32(&mut self) -> anyhow::Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

/// A 6.00 or 7.00 file: after its version line, chunks of an 8-byte name,
/// a version and a size.
fn read_chunks(bytes: &[u8], version: &str) -> anyhow::Result<Mesh> {
    let header = format!("version {version}\n");
    let mut reader = Bytes {
        bytes,
        at: header.len(),
    };
    let mut core = None;
    let mut offsets: Vec<u32> = Vec::new();
    let mut is_skinned = false;
    let mut skinning = None;
    let mut mesh_has_facs = false;
    while reader.at < bytes.len() {
        let name = reader.take(8)?;
        let name = String::from_utf8_lossy(name)
            .trim_end_matches('\0')
            .to_owned();
        let chunk_version = reader.u32()?;
        let size = reader.u32()? as usize;
        let data = reader.take(size)?;
        match name.as_str() {
            "COREMESH" => core = Some((chunk_version, data)),
            "LODS" if chunk_version == 1 => {
                let mut lods = Bytes { bytes: data, at: 0 };
                lods.take(3)?;
                let count = lods.u32()?;
                offsets = (0..count).map(|_| lods.u32()).collect::<Result<_, _>>()?;
            }
            "FACS" => mesh_has_facs = true,
            "SKINNING" => {
                is_skinned = true;
                if chunk_version == 1 {
                    skinning = Some(data);
                }
            }
            _ => {}
        }
    }
    let Some((chunk_version, data)) = core else {
        bail!("The version {version} mesh has no COREMESH chunk");
    };
    let mut mesh = match chunk_version {
        1 => read_core(data)?,
        2 => read_draco(data)?,
        other => bail!("The mesh's COREMESH chunk is version {other}, which rbx-fbx doesn't read"),
    };
    mesh.faces = first_level(&mesh.faces, &offsets)?;
    mesh.is_skinned = is_skinned;
    mesh.has_facs = mesh_has_facs;
    // A skin that doesn't read leaves the mesh skinned with no skin held.
    mesh.skin = match skinning {
        Some(data) => read_skinning(data, mesh.positions.len()).ok().flatten(),
        None => None,
    };
    Ok(mesh)
}

/// `COREMESH` 1: a count of 40-byte vertices as 2.00 has them, and a count
/// of faces.
fn read_core(data: &[u8]) -> anyhow::Result<Mesh> {
    let mut reader = Bytes { bytes: data, at: 0 };
    let mut mesh = empty();
    let vertex_count = reader.u32()?;
    for _ in 0..vertex_count {
        let mut floats = [0.0f32; 8];
        for value in &mut floats {
            *value = reader.f32()?;
        }
        reader.take(4)?;
        let colour: [u8; 4] = reader.take(4)?.try_into().unwrap();
        mesh.positions.push([floats[0], floats[1], floats[2]]);
        mesh.normals.push([floats[3], floats[4], floats[5]]);
        mesh.uvs.push([floats[6], floats[7]]);
        mesh.colours.push(colour);
    }
    let face_count = reader.u32()?;
    for _ in 0..face_count {
        mesh.faces
            .push([reader.u32()?, reader.u32()?, reader.u32()?]);
    }
    Ok(mesh)
}

fn empty() -> Mesh {
    Mesh {
        version: String::new(),
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        colours: Vec::new(),
        faces: Vec::new(),
        is_skinned: false,
        has_facs: false,
        facs: None,
        facs_error: None,
        skin: None,
        faces_left_out: 0,
    }
}

/// `COREMESH` 2: the length of a Draco bitstream, and the bitstream, whose
/// attributes by unique id are the position (0), the normal (1, a generic
/// one), the UV (2), the tangent (3) and the colour (4).
fn read_draco(data: &[u8]) -> anyhow::Result<Mesh> {
    use draco_core::{DecoderBuffer, GeometryAttributeType, MeshDecoder, PointIndex};

    let mut reader = Bytes { bytes: data, at: 0 };
    let length = reader.u32()? as usize;
    let stream = reader.take(length)?;
    let mut buffer = DecoderBuffer::new(stream);
    let mut decoded = draco_core::Mesh::new();
    MeshDecoder::new()
        .decode(&mut buffer, &mut decoded)
        .map_err(|error| {
            anyhow::anyhow!("Failed to decode the mesh's Draco bitstream: {error:?}")
        })?;

    let points = decoded.num_points();
    let floats = |unique_id: u32, kind: GeometryAttributeType, width: usize| {
        let attribute = decoded
            .attribute_by_unique_id(unique_id)
            .filter(|attribute| {
                attribute.attribute_type() == kind && attribute.num_components() as usize == width
            })
            .with_context(|| format!("The Draco mesh has no attribute {unique_id} of {kind:?}"))?;
        let values: Vec<f32> = attribute
            .read_values(points)
            .map_err(|error| anyhow::anyhow!("Failed to read attribute {unique_id}: {error:?}"))?;
        ensure!(
            values.len() == points * width,
            "Attribute {unique_id} runs short"
        );
        Ok(values)
    };
    let positions = floats(0, GeometryAttributeType::Position, 3)?;
    let normals = floats(1, GeometryAttributeType::Generic, 3)?;
    let uvs = floats(2, GeometryAttributeType::TexCoord, 2)?;
    let colours: Vec<[u8; 4]> = match decoded.attribute_by_unique_id(4) {
        Some(attribute)
            if attribute.attribute_type() == GeometryAttributeType::Color
                && attribute.num_components() == 4 =>
        {
            (0..points)
                .map(|point| {
                    attribute
                        .value_bytes(PointIndex(point as u32))
                        .and_then(|bytes| bytes.get(..4))
                        .and_then(|bytes| bytes.try_into().ok())
                        .unwrap_or([255; 4])
                })
                .collect()
        }
        _ => vec![[255; 4]; points],
    };

    let mut mesh = empty();
    mesh.positions = positions.as_chunks::<3>().0.to_vec();
    mesh.normals = normals.as_chunks::<3>().0.to_vec();
    mesh.uvs = uvs.as_chunks::<2>().0.to_vec();
    mesh.colours = colours;
    mesh.faces = decoded
        .faces()
        .iter()
        .map(|face| face.map(|point| point.0))
        .collect();
    Ok(mesh)
}
