//! Roblox mesh files of every version `mesh_file` reads: small ones made
//! here in each version's layout, and, with `RBX_FBX_MESHES` set, every
//! `.mesh` file in that folder, such as the ones Roblox serves.

use super::{mesh, mesh_file};
use binrw::BinWrite;
use rbx_mesh::mesh::{
    Face2, Lod3, LodType4, Mesh3, Mesh4, Mesh5, Revision3, Revision4, Revision5, Vertex2,
    VertexId2, Vertices2,
};
use std::io::Cursor;

/// Four vertices: a quad of two faces, the first level of detail, and a
/// third face, the second level.
const POSITIONS: [[f32; 3]; 4] = [
    [-1.0, -0.5, 0.0],
    [1.0, -0.5, 0.0],
    [1.0, 0.5, 0.25],
    [-1.0, 0.5, 0.25],
];
const UVS: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
const COLOURS: [[u8; 4]; 4] = [
    [255, 0, 0, 255],
    [0, 255, 0, 255],
    [0, 0, 255, 255],
    [255, 255, 255, 128],
];
const FACES: [[u32; 3]; 3] = [[0, 1, 2], [0, 2, 3], [0, 1, 3]];
const NORMAL: [f32; 3] = [0.0, -0.24253564, 0.97014254];

fn vertices() -> Vec<Vertex2> {
    (0..4)
        .map(|at| Vertex2 {
            pos: POSITIONS[at],
            norm: NORMAL,
            tex: UVS[at],
            tangent: [127, 0, 0, 127],
            color: COLOURS[at],
        })
        .collect()
}

fn faces() -> Vec<Face2> {
    FACES
        .iter()
        .map(|face| Face2(face.map(VertexId2)))
        .collect()
}

fn lods() -> Vec<Lod3> {
    vec![Lod3(0), Lod3(2), Lod3(3)]
}

fn written(value: &impl for<'a> BinWrite<Args<'a> = ()>) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    value.write_le(&mut cursor).unwrap();
    cursor.into_inner()
}

/// That a file read back as the quad, the first level only.
fn assert_quad(mesh: &mesh_file::Mesh, version: &str, has_colours: bool) {
    assert_eq!(mesh.version, version);
    assert_eq!(mesh.positions, POSITIONS);
    assert_eq!(mesh.normals, [NORMAL; 4]);
    assert_eq!(mesh.uvs, UVS);
    if has_colours {
        assert_eq!(mesh.colours, COLOURS);
    } else {
        assert_eq!(mesh.colours, [[255; 4]; 4]);
    }
    assert_eq!(mesh.faces, FACES[..2]);
    assert!(!mesh.is_skinned);
}

#[test]
fn version_1_is_text_and_1_00_is_twice_the_size() {
    // Each face's three vertices, position, normal and UV with v up.
    let text = |version: &str, scale: f32| {
        let mut text = format!("version {version}\n2\n");
        for face in &FACES[..2] {
            for &at in face {
                let [x, y, z] = POSITIONS[at as usize].map(|value| value * scale);
                let [u, v] = UVS[at as usize];
                let [nx, ny, nz] = NORMAL;
                text.push_str(&format!("[{x},{y},{z}][{nx},{ny},{nz}][{u},{},0]", 1.0 - v));
            }
        }
        text
    };
    for (version, scale) in [("1.00", 2.0), ("1.01", 1.0)] {
        let mesh = mesh_file::read(text(version, scale).as_bytes()).unwrap();
        assert_eq!(mesh.version, version);
        assert_eq!(mesh.faces, [[0, 1, 2], [3, 4, 5]]);
        let corners: Vec<usize> = FACES[..2].iter().flatten().map(|&at| at as usize).collect();
        for (vertex, &at) in corners.iter().enumerate() {
            assert_eq!(mesh.positions[vertex], POSITIONS[at], "{version}");
            assert_eq!(mesh.uvs[vertex], UVS[at], "{version}");
        }
    }
}

#[test]
fn version_2_00_is_read_as_rbx_fbx_writes_it_and_without_colours() {
    let corners = |face: &[u32; 3]| {
        face.map(|at| mesh::Corner {
            position: POSITIONS[at as usize].map(f64::from),
            normal: Some(NORMAL.map(f64::from)),
            uv: [
                f64::from(UVS[at as usize][0]),
                1.0 - f64::from(UVS[at as usize][1]),
            ],
            colour: COLOURS[at as usize].map(|channel| f64::from(channel) / 255.0),
        })
    };
    let bytes = mesh::write(&FACES[..2].iter().map(corners).collect::<Vec<_>>());
    let read = mesh_file::read(&bytes).unwrap();
    assert_quad(&read, "2.00", true);

    // The 36-byte vertex, with no colour.
    let mut bytes = b"version 2.00\n".to_vec();
    bytes.extend_from_slice(&12u16.to_le_bytes());
    bytes.extend_from_slice(&[36, 12]);
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    for vertex in vertices() {
        for value in vertex.pos.iter().chain(&vertex.norm).chain(&vertex.tex) {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend(vertex.tangent.map(|value| value as u8));
    }
    for face in &FACES[..2] {
        for index in face {
            bytes.extend_from_slice(&index.to_le_bytes());
        }
    }
    assert_quad(&mesh_file::read(&bytes).unwrap(), "2.00", false);
}

#[test]
fn versions_3_to_5_keep_the_first_level_of_detail() {
    for (revision, version) in [
        (Revision3::Version300, "3.00"),
        (Revision3::Version301, "3.01"),
    ] {
        let bytes = written(&Mesh3 {
            revision,
            vertices: Vertices2::Full(vertices()),
            faces: faces(),
            lods: lods(),
        });
        assert_quad(&mesh_file::read(&bytes).unwrap(), version, true);
    }
    for (revision, version) in [
        (Revision4::Version400, "4.00"),
        (Revision4::Version401, "4.01"),
    ] {
        let bytes = written(&Mesh4 {
            revision,
            lod_type: LodType4::ZeuxMeshOptimizer,
            lod_hq_count: 1,
            _padding: 0,
            vertices: vertices(),
            envelopes: Vec::new(),
            faces: faces(),
            lods: lods(),
            bones: Vec::new(),
            bone_names: Vec::new(),
            subsets: Vec::new(),
        });
        assert_quad(&mesh_file::read(&bytes).unwrap(), version, true);
    }
    let matrix = || rbx_mesh::mesh::QuantizedMatrix5::Raw {
        x: 0,
        y: 0,
        matrix: Vec::new(),
    };
    let bytes = written(&Mesh5 {
        revision: Revision5::Version500,
        lod_type: LodType4::ZeuxMeshOptimizer,
        lod_hq_count: 1,
        facs_format: rbx_mesh::mesh::FacsFormat5::Format1,
        // The six empty matrices of the FACS data, and its five lengths.
        sizeof_facs: 6 * 10 + 4 + 4 + 8 + 4 + 4,
        vertices: vertices(),
        envelopes: Vec::new(),
        faces: faces(),
        lods: lods(),
        bones: Vec::new(),
        bone_names: Vec::new(),
        subsets: Vec::new(),
        facs: rbx_mesh::mesh::Facs5 {
            face_bone_names: Vec::new(),
            face_control_names: Vec::new(),
            quantized_transforms: rbx_mesh::mesh::QuantizedTransforms5 {
                px: matrix(),
                py: matrix(),
                pz: matrix(),
                rx: matrix(),
                ry: matrix(),
                rz: matrix(),
            },
            two_pose_correctives: Vec::new(),
            three_pose_correctives: Vec::new(),
        },
    });
    let mesh = mesh_file::read(&bytes).unwrap();
    assert_quad(&mesh, "5.00", true);
    // Its FACS section, empty as it is, is FACS data the mesh has.
    assert!(mesh.has_facs);
}

fn chunk(name: &str, version: u32, data: &[u8]) -> Vec<u8> {
    let mut bytes = name.as_bytes().to_vec();
    bytes.resize(8, 0);
    bytes.extend_from_slice(&version.to_le_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
}

/// A `LODS` chunk of the quad's two levels.
fn lods_chunk() -> Vec<u8> {
    let mut data = 3u16.to_le_bytes().to_vec();
    data.push(1);
    data.extend_from_slice(&3u32.to_le_bytes());
    for offset in [0u32, 2, 3] {
        data.extend_from_slice(&offset.to_le_bytes());
    }
    chunk("LODS", 1, &data)
}

#[test]
fn version_6_00_holds_its_vertices_in_a_core_mesh_chunk() {
    let mut core = 4u32.to_le_bytes().to_vec();
    for vertex in vertices() {
        for value in vertex.pos.iter().chain(&vertex.norm).chain(&vertex.tex) {
            core.extend_from_slice(&value.to_le_bytes());
        }
        core.extend(vertex.tangent.map(|value| value as u8));
        core.extend_from_slice(&vertex.color);
    }
    core.extend_from_slice(&3u32.to_le_bytes());
    for face in FACES {
        for index in face {
            core.extend_from_slice(&index.to_le_bytes());
        }
    }
    let mut bytes = b"version 6.00\n".to_vec();
    bytes.extend(chunk("COREMESH", 1, &core));
    bytes.extend(lods_chunk());
    bytes.extend(chunk("HSRAVIS", 1, &[0, 0, 0, 0]));
    assert_quad(&mesh_file::read(&bytes).unwrap(), "6.00", true);
}

/// The quad as Roblox's 7.00 files hold it: a Draco mesh, sequentially
/// encoded, of the five attributes by unique id.
fn draco_quad() -> Vec<u8> {
    use draco_core::{
        DataType, EncoderBuffer, EncoderOptions, FaceIndex, GeometryAttributeType, Mesh,
        MeshEncoder, PointAttribute, PointIndex,
    };
    let mut quad = Mesh::new();
    let mut add = |kind: GeometryAttributeType, width: u8, data_type: DataType, values: Vec<u8>| {
        let mut attribute = PointAttribute::new();
        attribute.init(kind, width, data_type, false, 4);
        attribute.buffer_mut().write(0, &values);
        quad.add_attribute(attribute);
    };
    let floats = |values: &[f32]| {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    };
    add(
        GeometryAttributeType::Position,
        3,
        DataType::Float32,
        floats(POSITIONS.as_flattened()),
    );
    add(
        GeometryAttributeType::Generic,
        3,
        DataType::Float32,
        floats([NORMAL; 4].as_flattened()),
    );
    add(
        GeometryAttributeType::TexCoord,
        2,
        DataType::Float32,
        floats(UVS.as_flattened()),
    );
    add(
        GeometryAttributeType::Generic,
        4,
        DataType::Uint8,
        [[254, 127, 127, 254]; 4].as_flattened().to_vec(),
    );
    add(
        GeometryAttributeType::Color,
        4,
        DataType::Uint8,
        COLOURS.as_flattened().to_vec(),
    );
    quad.set_num_faces(3);
    for (at, face) in FACES.iter().enumerate() {
        quad.set_face(FaceIndex(at as u32), face.map(PointIndex));
    }
    let mut encoder = MeshEncoder::new();
    encoder.set_mesh(quad);
    let mut options = EncoderOptions::new();
    options.set_encoding_method(0);
    let mut out = EncoderBuffer::new();
    encoder.encode(&options, &mut out).unwrap();
    out.data().to_vec()
}

/// The quad as a 7.00 file, its two levels of detail in a `LODS` chunk.
pub(super) fn quad_7_00() -> Vec<u8> {
    let stream = draco_quad();
    let mut core = (stream.len() as u32).to_le_bytes().to_vec();
    core.extend_from_slice(&stream);
    let mut bytes = b"version 7.00\n".to_vec();
    bytes.extend(chunk("COREMESH", 2, &core));
    bytes.extend(lods_chunk());
    bytes
}

#[test]
fn version_7_00_holds_a_draco_mesh() {
    let mut bytes = quad_7_00();
    let mesh = mesh_file::read(&bytes).unwrap();
    assert_quad(&mesh, "7.00", true);

    // A skinned one says so.
    bytes.extend(chunk("SKINNING", 1, &[0; 16]));
    assert!(mesh_file::read(&bytes).unwrap().is_skinned);
}

/// Two bones, the second the first's child, for a skin of the quad.
fn skin_bones() -> Vec<mesh_file::Bone> {
    vec![
        mesh_file::Bone {
            name: "Root".to_owned(),
            parent: None,
            cull_distance: 2.5,
            cframe: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, -0.5, 0.0],
        },
        mesh_file::Bone {
            name: "Tip".to_owned(),
            parent: Some(0),
            cull_distance: 1.25,
            cframe: [0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5, 0.25],
        },
    ]
}

/// The quad's two faces, each corner with its envelope: the bottom on the
/// root, the top shared.
fn skinned_quad() -> (Vec<[mesh::Corner; 3]>, Vec<[mesh::Envelope; 3]>) {
    let corner = |at: usize| mesh::Corner {
        position: POSITIONS[at].map(f64::from),
        normal: Some(NORMAL.map(f64::from)),
        uv: [f64::from(UVS[at][0]), 1.0 - f64::from(UVS[at][1])],
        colour: [1.0; 4],
    };
    let envelope = |at: usize| match at {
        0 | 1 => [(0, 255), (0, 0), (0, 0), (0, 0)],
        _ => [(1, 191), (0, 64), (0, 0), (0, 0)],
    };
    let triangles = FACES[..2]
        .iter()
        .map(|face| face.map(|at| corner(at as usize)))
        .collect();
    let envelopes = FACES[..2]
        .iter()
        .map(|face| face.map(|at| envelope(at as usize)))
        .collect();
    (triangles, envelopes)
}

#[test]
fn a_skinned_4_00_file_reads_back_as_written() {
    let (triangles, envelopes) = skinned_quad();
    let bytes = mesh::write_skinned(&triangles, &envelopes, &skin_bones());
    let mesh = mesh_file::read(&bytes).unwrap();
    assert_eq!(mesh.version, "4.00");
    assert_eq!(mesh.positions, POSITIONS);
    assert_eq!(mesh.faces, FACES[..2]);
    assert!(mesh.is_skinned);
    let skin = mesh.skin.unwrap();
    assert_eq!(skin.bones, skin_bones());
    assert_eq!(
        skin.weights,
        [0, 1, 2, 3].map(|at| match at {
            0 | 1 => [(0, 255), (0, 0), (0, 0), (0, 0)],
            _ => [(1, 191), (0, 64), (0, 0), (0, 0)],
        })
    );
}

#[test]
fn a_subset_holds_at_most_26_bones() {
    // A strip of 30 faces, each on bones of its own.
    let bones: Vec<mesh_file::Bone> = (0..60)
        .map(|at| mesh_file::Bone {
            name: format!("Bone{at}"),
            parent: None,
            cull_distance: 0.0,
            cframe: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        })
        .collect();
    let mut triangles = Vec::new();
    let mut envelopes = Vec::new();
    for face in 0..30u16 {
        let x = f64::from(face);
        let corner = |position: [f64; 3]| mesh::Corner {
            position,
            normal: None,
            uv: [0.0, 0.0],
            colour: [1.0; 4],
        };
        triangles.push([
            corner([x, 0.0, 0.0]),
            corner([x + 1.0, 0.0, 0.0]),
            corner([x, 1.0, 0.0]),
        ]);
        let envelope = [(2 * face, 128), (2 * face + 1, 127), (0, 0), (0, 0)];
        envelopes.push([envelope; 3]);
    }
    let bytes = mesh::write_skinned(&triangles, &envelopes, &bones);
    let mesh = mesh_file::read(&bytes).unwrap();
    let skin = mesh.skin.unwrap();
    assert_eq!(mesh.faces.len(), 30);
    for (face, corners) in mesh.faces.iter().enumerate() {
        for &vertex in corners {
            let face = face as u16;
            assert_eq!(
                skin.weights[vertex as usize],
                [(2 * face, 128), (2 * face + 1, 127), (0, 0), (0, 0)]
            );
        }
    }
    // Three subsets, as one holds 26 bones, 13 faces, and the faces need 60.
    let subsets = u16::from_le_bytes([bytes[13 + 20], bytes[13 + 21]]);
    assert_eq!(subsets, 3);
}

#[test]
fn a_7_00_skinning_chunk_is_read_as_4_00_lays_it_out() {
    let (triangles, envelopes) = skinned_quad();
    let written = mesh::write_skinned(&triangles, &envelopes, &skin_bones());
    let plain = mesh_file::read(&written).unwrap();
    // The 4.00 file's envelopes, bones, names and subsets, each after its
    // count, as the chunk holds them.
    let header = &written[13..];
    let vertex_count = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
    let face_count = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
    let bone_count = usize::from(u16::from_le_bytes([header[14], header[15]]));
    let names_len = u32::from_le_bytes(header[16..20].try_into().unwrap()) as usize;
    let subset_count = usize::from(u16::from_le_bytes([header[20], header[21]]));
    let mut at = 24 + vertex_count * 40;
    let mut part = |len: usize| {
        let bytes = &header[at..at + len];
        at += len;
        bytes
    };
    let envelopes = part(vertex_count * 8).to_vec();
    part(face_count * 12 + 2 * 4);
    let bones = part(bone_count * 60).to_vec();
    let names = part(names_len).to_vec();
    let subsets = part(subset_count * 72).to_vec();
    let mut data = Vec::new();
    for (count, bytes) in [
        (vertex_count, envelopes),
        (bone_count, bones),
        (names_len, names),
        (subset_count, subsets),
    ] {
        data.extend_from_slice(&(count as u32).to_le_bytes());
        data.extend(bytes);
    }

    let mut bytes = quad_7_00();
    bytes.extend(chunk("SKINNING", 1, &data));
    let mesh = mesh_file::read(&bytes).unwrap();
    assert!(mesh.is_skinned);
    assert_eq!(mesh.skin, plain.skin);
}

#[test]
fn a_version_not_read_and_a_broken_file_are_errors() {
    let error = mesh_file::read(b"version 8.00\nCOREMESH").unwrap_err();
    assert!(error.to_string().contains("version 8.00"), "{error}");
    assert!(mesh_file::read(b"not a mesh").is_err());
    let mut bytes = b"version 7.00\n".to_vec();
    bytes.extend(chunk("COREMESH", 3, &[0; 8]));
    assert!(mesh_file::read(&bytes).is_err());
    let mut bytes = b"version 7.00\n".to_vec();
    bytes.extend(chunk("COREMESH", 2, &[4, 0, 0, 0, b'D', b'R', b'A', b'C']));
    assert!(mesh_file::read(&bytes).is_err());
    // A chunk that says it is longer than the file.
    let mut bytes = b"version 6.00\n".to_vec();
    bytes.extend(&chunk("COREMESH", 1, &[0; 8])[..20]);
    assert!(mesh_file::read(&bytes).is_err());
}

/// Every `.mesh` file under `RBX_FBX_MESHES`, such as those Roblox serves
/// copied out of Studio's cache: each reads, with faces, each in range.
/// (Old files' normals aren't always unit long, so they aren't checked.)
#[test]
#[ignore = "needs RBX_FBX_MESHES, a folder of real .mesh files"]
fn real_mesh_files_read() {
    let folder = std::env::var("RBX_FBX_MESHES").expect("RBX_FBX_MESHES names a folder");
    let mut by_version: std::collections::BTreeMap<String, usize> = Default::default();
    let mut failures = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(folder)];
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            stack.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            continue;
        }
        if path.extension().is_none_or(|extension| extension != "mesh") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        match mesh_file::read(&bytes) {
            Ok(mesh) => {
                assert!(!mesh.faces.is_empty(), "{}", path.display());
                if mesh.is_skinned {
                    match &mesh.skin {
                        Some(skin) => {
                            assert_eq!(skin.weights.len(), mesh.positions.len());
                            *by_version.entry("skinned".to_owned()).or_default() += 1;
                        }
                        None => failures.push(format!("{}: its skin doesn't read", path.display())),
                    }
                }
                *by_version.entry(mesh.version).or_default() += 1;
            }
            // A file all of whose vertices aren't numbers, which Roblox has
            // served, has nothing to draw.
            Err(error) if error.to_string() == "The mesh has no faces" => {
                *by_version.entry("no faces".to_owned()).or_default() += 1;
            }
            Err(error) => failures.push(format!("{}: {error:#}", path.display())),
        }
    }
    println!("read: {by_version:?}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(!by_version.is_empty(), "no .mesh files");
}
