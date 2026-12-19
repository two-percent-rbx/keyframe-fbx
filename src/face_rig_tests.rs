//! A dynamic head's face rig, from its mesh file's FACS data
//! (`docs/mapping.md`, The face, As built (slice 11)): the data read and
//! written back byte for byte, the rig and its face map, the round trip
//! unedited and edited, edits that can't be written back, and the rig
//! through Blender. The head is made here; Roblox's own heads are read from
//! `RBX_FBX_MESHES` and `RBX_FBX_FACS_HEADS` in the ignored tests.

use super::{
    AssetKey, Assets, Tree, face_rig,
    facs::{self, Facs, Matrix},
    fbx_to_tree,
    generated_tests::{Capture, warnings_about},
    generic, mesh_file,
    parts_tests::as_read,
    reader,
    skins_tests::{BoneOf, skinned_box},
    takes_tests::{
        ON_FRAME_10, curves_of, object_id, objects, sequence_named, take_names,
        through_blender_simplified,
    },
    tree::read_tree,
    tree_tests::{bundled, differences},
    tree_to_fbx,
    writer::{self, Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Content, Matrix3, Ref, Vector3},
};
use std::collections::BTreeMap;

const HEAD: &str = "rbxassetid://711";

/// The bones of the head's FACS data, its controls and its correctives:
/// `JawDrop_Pucker`, `LeftEyeClosed_RightEyeClosed` and
/// `JawDrop_LeftEyeClosed_RightEyeClosed`, which shows the second with it.
const BONES: [&str; 3] = ["Jaw", "LeftEye", "RightEye"];
const CONTROLS: [&str; 4] = ["c_JD", "c_PK", "l_EC", "r_EC"];
const POSES: usize = 7;

/// The value the head's data means for a matrix, a bone and a pose: a move
/// in studs or a turn in degrees, 0 where the pose leaves the bone be.
fn meant(matrix: usize, bone: usize, pose: usize) -> f64 {
    match (matrix, BONES[bone], pose) {
        // JawDrop: the jaw down and turned open.
        (1, "Jaw", 0) => -0.1,
        (3, "Jaw", 0) => 20.0,
        (5, "Jaw", 0) => 4.0,
        // Pucker: the jaw forward a little.
        (2, "Jaw", 1) => 0.05,
        (4, "Jaw", 1) => -6.0,
        // LeftEyeClosed and RightEyeClosed: each eye turned shut.
        (3, "LeftEye", 2) => 25.0,
        (3, "RightEye", 3) => 25.0,
        (0, "LeftEye", 2) => 0.01,
        // JawDrop_Pucker's corrective.
        (1, "Jaw", 4) => 0.02,
        (3, "Jaw", 4) => -3.0,
        // LeftEyeClosed_RightEyeClosed's.
        (3, "LeftEye", 5) => -5.0,
        (3, "RightEye", 5) => -5.0,
        // JawDrop_LeftEyeClosed_RightEyeClosed's.
        (1, "Jaw", 6) => 0.01,
        (5, "RightEye", 6) => 2.0,
        _ => 0.0,
    }
}

fn quantized(matrix: usize, min: f32, max: f32) -> Matrix {
    let values = (0..BONES.len())
        .flat_map(|bone| (0..POSES).map(move |pose| (bone, pose)))
        .map(|(bone, pose)| {
            let value = meant(matrix, bone, pose);
            ((value - f64::from(min)) / f64::from(max - min) * 65535.0).round() as u16
        })
        .collect();
    Matrix::Quantized {
        rows: BONES.len() as u32,
        columns: POSES as u32,
        min,
        max,
        values,
    }
}

/// The head's FACS data, quantized as Roblox's is but for its Z turns,
/// which are raw.
fn head_facs() -> Facs {
    Facs {
        bones: BONES.map(str::to_owned).to_vec(),
        controls: CONTROLS.map(str::to_owned).to_vec(),
        matrices: [
            quantized(0, -0.2, 0.2),
            quantized(1, -0.2, 0.2),
            quantized(2, -0.15, 0.15),
            quantized(3, -40.0, 40.0),
            quantized(4, -40.0, 40.0),
            Matrix::Raw {
                rows: BONES.len() as u32,
                columns: POSES as u32,
                values: (0..BONES.len())
                    .flat_map(|bone| (0..POSES).map(move |pose| meant(5, bone, pose) as f32))
                    .collect(),
            },
        ],
        twos: vec![[0, 1], [2, 3]],
        threes: vec![[0, 2, 3]],
    }
}

/// The head's mesh: a box skinned to its own bone, `DynamicHead` under it
/// and the face bones under that, its lower half the jaw's and each eye an
/// upper quarter, as a 5.00 file with the FACS data.
fn head_mesh() -> Vec<u8> {
    head_mesh_with(&facs::write(&head_facs()))
}

/// The head's mesh with the FACS data `blob`.
fn head_mesh_with(blob: &[u8]) -> Vec<u8> {
    let bones = [
        BoneOf {
            name: "Head",
            parent: None,
            position: [0.0; 3],
            degrees: 0.0,
        },
        BoneOf {
            name: "DynamicHead",
            parent: Some(0),
            position: [0.0, 0.1, 0.0],
            degrees: 0.0,
        },
        BoneOf {
            name: "Jaw",
            parent: Some(1),
            position: [0.0, -0.3, 0.2],
            degrees: 15.0,
        },
        BoneOf {
            name: "LeftEye",
            parent: Some(1),
            position: [0.2, 0.2, 0.4],
            degrees: 0.0,
        },
        BoneOf {
            name: "RightEye",
            parent: Some(1),
            position: [-0.2, 0.2, 0.4],
            degrees: -10.0,
        },
    ];
    let four = skinned_box([0.6, 0.6, 0.6], &bones, |position| {
        if position[1] < 0.0 {
            [(2, 255), (0, 0), (0, 0), (0, 0)]
        } else if position[0] > 0.0 {
            [(3, 200), (1, 55), (0, 0), (0, 0)]
        } else {
            [(4, 255), (0, 0), (0, 0), (0, 0)]
        }
    });
    facs::with_facs(&four, blob)
}

fn at(position: [f32; 3]) -> CFrame {
    CFrame::new(
        Vector3::new(position[0], position[1], position[2]),
        Matrix3::identity(),
    )
}

/// An avatar's root part and its dynamic head, `Head`, jointed to it by
/// `Neck`, with a `FaceControls` under the head, at `origin`, the head's
/// `Size` `size` (its file's is 1.2 a side).
fn avatar(origin: [f32; 3], size: [f32; 3], mesh: Vec<u8>) -> (WeakDom, Ref, Assets) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Avatar"),
    );
    let place = |offset: [f32; 3]| at([0, 1, 2].map(|axis| origin[axis] + offset[axis]));
    let root = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("HumanoidRootPart")
            .with_property("CFrame", place([0.0, 3.0, 0.0]))
            .with_property("Size", Vector3::new(2.0, 2.0, 1.0)),
    );
    let size = Vector3::new(size[0], size[1], size[2]);
    let head = dom.insert(
        model,
        InstanceBuilder::new("MeshPart")
            .with_name("Head")
            .with_property("CFrame", place([0.0, 4.6, 0.0]))
            .with_property("Size", size)
            .with_property("InitialSize", size)
            .with_property("MeshContent", Content::from_uri(HEAD))
            .with_property("HasSkinnedMesh", true),
    );
    dom.insert(
        head,
        InstanceBuilder::new("Motor6D")
            .with_name("Neck")
            .with_property("Part0", root)
            .with_property("Part1", head)
            .with_property("C0", at([0.0, 1.6, 0.0]))
            .with_property("C1", at([0.0; 3])),
    );
    dom.insert(head, InstanceBuilder::new("FaceControls"));
    let mut assets = Assets::new();
    assets.0.insert(AssetKey::Uri(HEAD.to_owned()), mesh);
    let (dom, model) = as_read(&dom, model);
    let (dom, model) = as_read(&dom, model);
    (dom, model, assets)
}

fn head() -> (WeakDom, Ref, Assets) {
    avatar([0.0; 3], [1.2; 3], head_mesh())
}

/// The head's mesh file coming back.
fn head_file(tree: &Tree) -> &super::TreeFile {
    tree.files()
        .iter()
        .find(|file| tree.dom().get_by_ref(file.instance).unwrap().name == "Head")
        .expect("the head's mesh file")
}

/// The tree back is the one written, its head's mesh unchanged.
fn assert_unchanged(dom: &WeakDom, model: Ref, mut tree: Tree, label: &str) {
    let file = head_file(&tree);
    assert!(file.is_unchanged, "{label}: the head's mesh is a new one");
    let (instance, uri) = (file.instance, file.previous.clone().unwrap());
    tree.set_content(instance, "MeshContent", &uri);
    let found = differences(dom, model, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "{label}:\n{}", found.join("\n"));
    assert!(
        sequence_named(tree.dom(), tree.roots()[0], "Head").is_empty(),
        "{label}: the rig's take came back as a sequence"
    );
}

/// The FACS data of a mesh file.
fn facs_of(bytes: &[u8]) -> Facs {
    mesh_file::read(bytes)
        .unwrap()
        .facs
        .expect("the file has FACS data that reads")
}

/// A head's mesh node's text custom property.
fn text_of(fbx: &[u8], node: &str, name: &str) -> Option<String> {
    let nodes = reader::read(fbx).unwrap();
    let objects = super::scene::read_objects(&nodes).unwrap().objects;
    let object = objects
        .iter()
        .find(|object| object.name == node && object.kind == super::scene::Kind::Mesh)?;
    object
        .properties
        .iter()
        .find(|property| property.name == name)
        .and_then(super::encoding::Raw::of)
        .and_then(|raw| raw.text().ok().map(str::to_owned))
}

#[test]
fn facs_data_reads_and_writes_back_byte_for_byte() {
    let bytes = facs::write(&head_facs());
    let read = facs::read(&bytes).unwrap();
    assert_eq!(read, head_facs());
    assert_eq!(facs::write(&read), bytes);
    assert_eq!(
        (0..POSES)
            .map(|pose| read.pose_name(pose))
            .collect::<Vec<_>>(),
        [
            "JawDrop",
            "Pucker",
            "LeftEyeClosed",
            "RightEyeClosed",
            "JawDrop_Pucker",
            "LeftEyeClosed_RightEyeClosed",
            "JawDrop_LeftEyeClosed_RightEyeClosed",
        ]
    );
    // The three-pose corrective's frame shows its controls, the corrective
    // of two of them, and itself.
    assert_eq!(read.shown(6), [0, 2, 3, 5, 6]);
    // In a 5.00 file and in a 6.00 file's FACS chunk.
    assert_eq!(facs_of(&head_mesh()), head_facs());
    assert_eq!(facs_of(&as_chunks(&head_mesh())), head_facs());
}

/// The head's 5.00 file as a 6.00 file of chunks, its FACS data in a `FACS`
/// chunk after the data's size.
fn as_chunks(five: &[u8]) -> Vec<u8> {
    let header = &five[13..];
    let read_u32 = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap()) as usize;
    let vertex_count = read_u32(4);
    let face_count = read_u32(8);
    let bone_count = usize::from(u16::from_le_bytes([header[14], header[15]]));
    let names_len = read_u32(16);
    let subset_count = usize::from(u16::from_le_bytes([header[20], header[21]]));
    let facs_len = read_u32(28);
    let mut at = 32;
    let mut part = |len: usize| {
        let bytes = header[at..at + len].to_vec();
        at += len;
        bytes
    };
    let vertices = part(vertex_count * 40);
    let envelopes = part(vertex_count * 8);
    let faces = part(face_count * 12);
    part(2 * 4);
    let bones = part(bone_count * 60);
    let names = part(names_len);
    let subsets = part(subset_count * 72);
    let facs = part(facs_len);
    let chunk = |name: &str, data: &[u8]| {
        let mut bytes = name.as_bytes().to_vec();
        bytes.resize(8, 0);
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(data);
        bytes
    };
    let mut core = (vertex_count as u32).to_le_bytes().to_vec();
    core.extend(vertices);
    core.extend_from_slice(&(face_count as u32).to_le_bytes());
    core.extend(faces);
    let mut lods = 3u16.to_le_bytes().to_vec();
    lods.push(1);
    lods.extend_from_slice(&2u32.to_le_bytes());
    for offset in [0, face_count as u32] {
        lods.extend_from_slice(&offset.to_le_bytes());
    }
    let mut skinning = Vec::new();
    for (count, bytes) in [
        (vertex_count, envelopes),
        (bone_count, bones),
        (names_len, names),
        (subset_count, subsets),
    ] {
        skinning.extend_from_slice(&(count as u32).to_le_bytes());
        skinning.extend(bytes);
    }
    let mut sized = (facs.len() as u32).to_le_bytes().to_vec();
    sized.extend(facs);
    let mut bytes = b"version 6.00\n".to_vec();
    bytes.extend(chunk("COREMESH", &core));
    bytes.extend(chunk("LODS", &lods));
    bytes.extend(chunk("SKINNING", &skinning));
    bytes.extend(chunk("FACS", &sized));
    bytes
}

#[test]
fn facs_data_the_specification_doesn_t_lay_out_is_refused() {
    let good = facs::write(&head_facs());
    let refused = |bytes: &[u8], what: &str| {
        assert!(facs::read(bytes).is_err(), "{what} is read");
    };
    let mut trailing = good.clone();
    trailing.push(0);
    refused(&trailing, "a byte after the correctives");
    refused(&good[..good.len() - 1], "data cut short");
    let mut unknown = head_facs();
    unknown.controls[1] = "c_XX".to_owned();
    refused(&facs::write(&unknown), "an unknown control");
    let mut out_of_range = head_facs();
    out_of_range.twos[0] = [0, 9];
    refused(&facs::write(&out_of_range), "a corrective of no control");
    let mut twice = head_facs();
    twice.threes[0] = [0, 2, 2];
    refused(&facs::write(&twice), "a corrective of a control twice");
    let mut narrow = head_facs();
    narrow.matrices[2] = Matrix::Raw {
        rows: 3,
        columns: 6,
        values: vec![0.0; 18],
    };
    refused(&facs::write(&narrow), "a matrix of a column too few");
    // A matrix of version 3.
    let mut version = good.clone();
    let start = 24 + "Jaw\0LeftEye\0RightEye\0".len() + "c_JD\0c_PK\0l_EC\0r_EC\0".len();
    version[start] = 3;
    refused(&version, "a matrix of version 3");
    // The header's size of the matrices wrong.
    let mut sized = good.clone();
    sized[8] += 1;
    refused(&sized, "a wrong size of the matrices");
    // A file whose FACS data doesn't read keeps has_facs and says why.
    let read = mesh_file::read(&as_chunks(&head_mesh_with(&trailing))).unwrap();
    assert!(read.has_facs && read.facs.is_none() && read.facs_error.is_some());
}

#[test]
fn a_head_s_facs_data_is_its_face_rig_with_its_face_map() {
    let (dom, model, assets) = head();
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert_eq!(take_names(&fbx), ["Head"]);
    assert_eq!(
        text_of(&fbx, "Head", face_rig::ROOT_FACE_JOINT).as_deref(),
        Some("DynamicHead")
    );
    for pose in 0..POSES {
        assert_eq!(
            text_of(&fbx, "Head", &face_rig::frame_property(pose + 1)),
            Some(head_facs().pose_name(pose))
        );
    }
    // Frame 0 is named neutral, as Studio's 3D Importer wants.
    assert_eq!(
        text_of(&fbx, "Head", "Frame0").as_deref(),
        Some(face_rig::NEUTRAL)
    );
    assert_eq!(
        text_of(&fbx, "Head", face_rig::DATA),
        Some(base64::encode(facs::write(&head_facs())))
    );
    // The jaw's Y on frame 1, JawDrop's, is 0.1 below its rest (its bind is
    // turned about Y); frame 0 its rest; and a frame a pose, to frame 7.
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    let jaw = jaw_curves(&mut nodes);
    let rest = jaw[1].1[0];
    let found = jaw[1].1[1] - rest;
    assert!((found + 0.1).abs() < 1e-4, "{found}");
    assert_eq!(
        jaw[1].0.last(),
        Some(&super::export::tick(POSES, face_rig::RATE))
    );
}

/// The jaw's `Lcl Translation` curves in the rig's take: each axis's key
/// times and values.
fn jaw_curves(nodes: &mut [Node]) -> Vec<(Vec<i64>, Vec<f32>)> {
    curve_values(nodes, "Jaw", "Lcl Translation")
}

fn curve_values(nodes: &mut [Node], bone: &str, property: &str) -> Vec<(Vec<i64>, Vec<f32>)> {
    let ids = curve_ids(nodes, bone, property);
    ids.into_iter()
        .map(|id| {
            let curve = objects(nodes)
                .children
                .iter()
                .find(|node| node.name == "AnimationCurve" && object_id(node) == id)
                .unwrap();
            let child = |name: &str| {
                &curve
                    .children
                    .iter()
                    .find(|child| child.name == name)
                    .unwrap()
                    .props[0]
            };
            match (child("KeyTime"), child("KeyValueFloat")) {
                (Value::I64Array(times), Value::F32Array(values)) => {
                    (times.clone(), values.clone())
                }
                _ => panic!("a curve has times and values"),
            }
        })
        .collect()
}

/// The curves of a bone's property in the rig's take, by axis, X Y Z.
fn curve_ids(nodes: &mut [Node], bone: &str, property: &str) -> Vec<i64> {
    let bone = objects(nodes)
        .children
        .iter()
        .find(|node| {
            node.name == "Model"
                && matches!(&node.props[1], Value::String(bytes)
                    if bytes.split(|&byte| byte == 0).next() == Some(bone.as_bytes()))
        })
        .map(object_id)
        .unwrap();
    let mut curves = curves_of(nodes, "Head")
        .into_iter()
        .find(|animated| animated.model == bone && animated.property == property)
        .unwrap()
        .curves;
    curves.sort();
    curves.into_iter().map(|(_, id)| id).collect()
}

/// Adds `by` to a bone's curve on `axis` at `frame` in the rig's take.
fn move_key(nodes: &mut [Node], bone: &str, property: &str, axis: usize, frame: usize, by: f32) {
    let ids = curve_ids(nodes, bone, property);
    let tick = super::export::tick(frame, face_rig::RATE);
    let curve = objects(nodes)
        .children
        .iter_mut()
        .find(|node| node.name == "AnimationCurve" && object_id(node) == ids[axis])
        .unwrap();
    let at = match &curve
        .children
        .iter()
        .find(|child| child.name == "KeyTime")
        .unwrap()
        .props[0]
    {
        Value::I64Array(times) => times.iter().position(|&time| time == tick).unwrap(),
        _ => panic!("a curve has times"),
    };
    match &mut curve
        .children
        .iter_mut()
        .find(|child| child.name == "KeyValueFloat")
        .unwrap()
        .props[0]
    {
        Value::F32Array(values) => values[at] += by,
        _ => panic!("a curve has values"),
    }
}

/// The FBX's nodes, edited, read as a tree.
fn edited(dom: &WeakDom, root: Ref, assets: &Assets, edit: impl FnOnce(&mut Vec<Node>)) -> Tree {
    let mut nodes = generic::nodes_with_assets(dom, &[root], assets, bundled()).unwrap();
    edit(&mut nodes);
    read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap()
}

#[test]
fn an_unedited_face_rig_comes_back_as_its_mesh_file_was() {
    for (label, mesh) in [("5.00", head_mesh()), ("6.00", as_chunks(&head_mesh()))] {
        let (dom, model, assets) = avatar([0.0; 3], [1.2; 3], mesh);
        let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
        assert_unchanged(
            &dom,
            model,
            fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
            label,
        );
    }
}

/// The step a quantized matrix holds for a bone and a pose.
fn step(facs: &Facs, matrix: usize, bone: usize, pose: usize) -> u16 {
    match &facs.matrices[matrix] {
        Matrix::Quantized {
            columns, values, ..
        } => values[bone * *columns as usize + pose],
        Matrix::Raw { .. } => panic!("matrix {matrix} is raw"),
    }
}

#[test]
fn a_pose_edited_comes_back_in_a_new_mesh_file_as_the_edit() {
    let (dom, model, assets) = head();
    // JawDrop's frame, frame 1: the jaw 0.05 further down.
    let down = 0.05f64;
    let tree = edited(&dom, model, &assets, |nodes| {
        move_key(nodes, "Jaw", "Lcl Translation", 1, 1, -down as f32);
    });
    let file = head_file(&tree);
    assert!(!file.is_unchanged);
    assert!(file.bytes.starts_with(b"version 5.00\n"));
    let back = facs_of(&file.bytes);
    let stored = head_facs();
    let jaw_drop_y = back.own(0, 0)[0][1];
    assert!(
        (jaw_drop_y - (-0.1 - down)).abs() < 1e-5,
        "JawDrop moves the jaw {jaw_drop_y}"
    );
    // JawDrop_Pucker's frame, which shows JawDrop, is as it was, so its
    // corrective makes up the edit; the three-pose one's too.
    for pose in [4, 6] {
        let found = back.own(0, pose)[0][1];
        let expected = stored.own(0, pose)[0][1] + down;
        assert!(
            (found - expected).abs() < 1e-5,
            "{pose}: {found} {expected}"
        );
    }
    // Every other value is the step it was.
    for matrix in 0..5 {
        for bone in 0..BONES.len() {
            for pose in 0..POSES {
                if matrix == 1 && bone == 0 && [0, 4, 6].contains(&pose) {
                    continue;
                }
                assert_eq!(
                    step(&back, matrix, bone, pose),
                    step(&stored, matrix, bone, pose),
                    "{matrix} {bone} {pose}"
                );
            }
        }
    }
    assert_eq!(back.matrices[5], stored.matrices[5]);
}

#[test]
fn a_turn_edited_past_its_matrix_s_range_comes_back_raw() {
    let (dom, model, assets) = head();
    // LeftEyeClosed's frame, frame 3: the left eye 30 degrees more about
    // its X, past the matrix's 40.
    let tree = edited(&dom, model, &assets, |nodes| {
        move_key(nodes, "LeftEye", "Lcl Rotation", 0, 3, 30.0);
    });
    let back = facs_of(&head_file(&tree).bytes);
    let turn = back.own(1, 2)[1][0];
    assert!((turn - 55.0).abs() < 1e-3, "{turn}");
    assert!(matches!(back.matrices[3], Matrix::Raw { .. }));
    // Every other value of it as Roblox read it before.
    let stored = head_facs();
    for bone in 0..BONES.len() {
        for pose in 0..POSES {
            if bone == 1 && [2, 5, 6].contains(&pose) {
                continue;
            }
            assert_eq!(
                back.matrices[3].value(bone, pose) as f32,
                stored.matrices[3].value(bone, pose) as f32,
                "{bone} {pose}"
            );
        }
    }
}

#[test]
fn edits_a_mesh_file_can_t_hold_are_left_out_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model, assets) = head();
    // The jaw off its bind on frame 0, the root part's bone moved in the
    // rig's take, and the face map edited.
    let tree = edited(&dom, model, &assets, |nodes| {
        move_key(nodes, "Jaw", "Lcl Translation", 1, 0, 0.05);
        let head = objects(nodes)
            .children
            .iter_mut()
            .find(|node| {
                node.name == "Model"
                    && matches!(&node.props[1], Value::String(bytes)
                        if bytes.starts_with(b"Head\0"))
                    && matches!(&node.props[2], Value::String(kind) if kind == b"Mesh")
            })
            .unwrap();
        let list = head
            .children
            .iter_mut()
            .find(|child| child.name == "Properties70")
            .unwrap();
        for (name, value) in [(&b"Frame2"[..], "Funneler"), (b"Frame0", "Rest")] {
            let frame = list
                .children
                .iter_mut()
                .find(|child| matches!(&child.props[0], Value::String(found) if found == name))
                .unwrap();
            frame.props[4] = Value::from(value);
        }
    });
    let jaw = warnings_about("off its bind on frame 0");
    assert!(jaw.iter().any(|warning| warning.contains("Jaw")), "{jaw:?}");
    let map = warnings_about("face map");
    assert!(
        map.iter().any(|warning| warning.contains("Frame0, Frame2")),
        "{map:?}"
    );
    // The poses are read against the bind, so they are as they were.
    let file = head_file(&tree);
    assert!(file.is_unchanged);
    // No attribute is made of the face map.
    let head = tree
        .dom()
        .descendants()
        .find(|instance| instance.name == "Head" && instance.class == "MeshPart")
        .unwrap();
    assert!(!matches!(
        head.properties.get(&"Attributes".into()),
        Some(rbx_dom_weak::types::Variant::Attributes(attributes)) if !attributes.is_empty()
    ));
}

#[test]
fn a_face_rig_s_take_moving_another_bone_is_warned_of() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model, assets) = head();
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    // The rig's take turning DynamicHead, the root face joint, through a
    // copy of the jaw's X turn.
    let jaw = model_id(&mut nodes, "Jaw");
    let dynamic = model_id(&mut nodes, "DynamicHead");
    copy_curves_to(&mut nodes, jaw, dynamic);
    let tree = read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap();
    let found = warnings_about("which are no face bones");
    assert!(
        found.iter().any(|warning| warning.contains("DynamicHead")),
        "{found:?}"
    );
    assert!(head_file(&tree).is_unchanged);
}

/// The id of the model named `name`.
fn model_id(nodes: &mut [Node], name: &str) -> i64 {
    objects(nodes)
        .children
        .iter()
        .find(|node| {
            node.name == "Model"
                && matches!(&node.props[1], Value::String(bytes)
                    if bytes.split(|&byte| byte == 0).next() == Some(name.as_bytes()))
        })
        .map(object_id)
        .unwrap()
}

/// A copy of the `Lcl Rotation` curve node of the model `from`, and its
/// curves, on the model `onto`, in the same layer.
fn copy_curves_to(nodes: &mut [Node], from: i64, onto: i64) {
    let links: Vec<(String, i64, i64, Option<Vec<u8>>)> = super::takes_tests::connections(nodes)
        .children
        .iter()
        .map(|c| match (&c.props[0], &c.props[1], &c.props[2]) {
            (Value::String(kind), Value::I64(child), Value::I64(parent)) => (
                String::from_utf8_lossy(kind).into_owned(),
                *child,
                *parent,
                c.props.get(3).and_then(|property| match property {
                    Value::String(bytes) => Some(bytes.clone()),
                    _ => None,
                }),
            ),
            _ => panic!("a connection has ids"),
        })
        .collect();
    let node = links
        .iter()
        .find(|(_, _, parent, property)| {
            *parent == from && property.as_deref() == Some(b"Lcl Rotation".as_slice())
        })
        .unwrap()
        .1;
    let layer = links
        .iter()
        .find(|(kind, child, _, _)| kind == "OO" && *child == node)
        .unwrap()
        .2;
    let curves: Vec<(i64, Vec<u8>)> = links
        .iter()
        .filter(|(_, _, parent, _)| *parent == node)
        .map(|(_, child, _, property)| (*child, property.clone().unwrap()))
        .collect();
    let mut next = 90_000_000i64;
    let mut copy = |id: i64, nodes: &mut [Node]| {
        next += 1;
        let mut found = objects(nodes)
            .children
            .iter()
            .find(|node| object_id(node) == id)
            .unwrap()
            .clone();
        found.props[0] = Value::I64(next);
        objects(nodes).children.push(found);
        next
    };
    let new_node = copy(node, nodes);
    let mut added = vec![
        Node::new("C", vec!["OO".into(), new_node.into(), layer.into()]),
        Node::new(
            "C",
            vec![
                "OP".into(),
                new_node.into(),
                onto.into(),
                "Lcl Rotation".into(),
            ],
        ),
    ];
    for (curve, property) in curves {
        let new_curve = copy(curve, nodes);
        added.push(Node::new(
            "C",
            vec![
                "OP".into(),
                new_curve.into(),
                new_node.into(),
                Value::String(property),
            ],
        ));
    }
    super::takes_tests::connections(nodes)
        .children
        .extend(added);
}

/// A sequence that nods the head, about X, from 0 to `degrees` and back.
fn nod(name: &str, degrees: f32) -> InstanceBuilder {
    let turned = |degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        CFrame::new(
            Vector3::new(0.0, 0.0, 0.0),
            Matrix3::new(
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, cos, -sin),
                Vector3::new(0.0, sin, cos),
            ),
        )
    };
    InstanceBuilder::new("KeyframeSequence")
        .with_name(name)
        .with_property("Loop", true)
        .with_property("Priority", rbx_dom_weak::types::Enum::from_u32(2))
        .with_children(
            [(0.0f32, 0.0f32), (0.2, degrees), (0.4, 0.0)].map(|(time, angle)| {
                InstanceBuilder::new("Keyframe")
                    .with_name("Keyframe")
                    .with_property("Time", time)
                    .with_child(
                        super::takes_tests::pose("HumanoidRootPart", at([0.0; 3]), 0.0)
                            .with_child(super::takes_tests::pose("Head", turned(angle), 1.0)),
                    )
            }),
        )
}

#[test]
fn a_resized_head_s_face_rig_comes_back_and_its_new_file_scales_its_moves() {
    let (dom, model, assets) = avatar([0.0; 3], [2.4, 1.2, 1.2], head_mesh());
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert_unchanged(
        &dom,
        model,
        fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
        "resized",
    );
    // A pose edited: the new file's vertices are in the part's space, twice
    // as wide, and so are its moves.
    let tree = edited(&dom, model, &assets, |nodes| {
        move_key(nodes, "LeftEye", "Lcl Rotation", 0, 3, 1.0);
    });
    let back = facs_of(&head_file(&tree).bytes);
    let stored = head_facs();
    let x = back.own(1, 2)[0][0];
    assert!((x - 2.0 * stored.own(1, 2)[0][0]).abs() < 1e-5, "{x}");
    let turn = back.own(1, 2)[1][0];
    assert!((turn - 26.0).abs() < 1e-3, "{turn}");
}

#[test]
fn a_head_whose_geometry_is_edited_keeps_its_facs_data_in_its_new_file() {
    let (dom, model, assets) = head();
    let tree = edited(&dom, model, &assets, |nodes| {
        let geometry = objects(nodes)
            .children
            .iter_mut()
            .find(|node| node.name == "Geometry")
            .unwrap();
        let vertices = geometry
            .children
            .iter_mut()
            .find(|child| child.name == "Vertices")
            .unwrap();
        let Value::F64Array(points) = &mut vertices.props[0] else {
            panic!("vertices are doubles")
        };
        points[0] += 0.01;
    });
    let file = head_file(&tree);
    assert!(!file.is_unchanged);
    assert_eq!(
        facs::write(&facs_of(&file.bytes)),
        facs::write(&head_facs())
    );
}

#[test]
fn a_face_rig_s_take_beside_sequences_is_none_of_theirs() {
    let (mut dom, model, assets) = head();
    dom.insert(model, nod("Nod", 15.0));
    let (dom, model) = as_read(&dom, model);
    let (dom, model) = as_read(&dom, model);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert_eq!(take_names(&fbx), ["Head", "Nod"]);
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_eq!(sequence_named(tree.dom(), tree.roots()[0], "Nod").len(), 1);
    assert_unchanged(&dom, model, tree, "beside a sequence");
}

#[test]
fn a_head_s_attribute_named_as_its_face_map_is_kept_apart_from_it() {
    let (mut dom, model, assets) = head();
    let head = dom
        .descendants()
        .find(|instance| instance.name == "Head" && instance.class == "MeshPart")
        .unwrap()
        .referent();
    let mut attributes = rbx_dom_weak::types::Attributes::new();
    for name in ["Frame0", "Frame1"] {
        attributes.insert(
            name.to_owned(),
            rbx_dom_weak::types::Variant::String("mine".to_owned()),
        );
    }
    dom.get_by_ref_mut(head).unwrap().properties.insert(
        "Attributes".into(),
        rbx_dom_weak::types::Variant::Attributes(attributes),
    );
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert_eq!(text_of(&fbx, "Head", "Frame1").as_deref(), Some("JawDrop"));
    assert_eq!(
        text_of(&fbx, "Head", "Frame0").as_deref(),
        Some(face_rig::NEUTRAL)
    );
    assert_unchanged(
        &dom,
        model,
        fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
        "an attribute",
    );
}

// Through Blender.

/// The head's FBX through Blender at the Fixture's settings and at the
/// default export, from frame 0 and frame 10, each twice, every file
/// coming back as the tree was.
fn assert_through_blender(dom: &WeakDom, model: Ref, assets: &Assets) {
    let fbx = tree_to_fbx(dom, &[model], assets).unwrap();
    for frame in ["", ON_FRAME_10] {
        for (simplify, label) in [
            ("0.000001", "the Fixture's settings"),
            ("1.0", "the default"),
        ] {
            let label = format!("{label}, frame {}", if frame.is_empty() { 0 } else { 10 });
            let once = through_blender_simplified(&fbx, frame, simplify);
            assert_unchanged(
                dom,
                model,
                fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
                &format!("{label}, once"),
            );
            let twice = through_blender_simplified(&once, frame, simplify);
            assert_unchanged(
                dom,
                model,
                fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap(),
                &format!("{label}, twice"),
            );
        }
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_face_rig_comes_back_as_it_was_from_two_trips_through_blender() {
    let (dom, model, assets) = head();
    assert_through_blender(&dom, model, &assets);
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_face_rig_far_from_the_origin_comes_back_as_it_was_from_blender() {
    let (dom, model, assets) = avatar([5000.0, 50.0, 3500.0], [1.2; 3], head_mesh());
    assert_through_blender(&dom, model, &assets);
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_face_rig_beside_a_sequence_comes_back_from_blender() {
    let (mut dom, model, assets) = head();
    dom.insert(model, nod("Nod", 15.0));
    let (dom, model) = as_read(&dom, model);
    let (dom, model) = as_read(&dom, model);
    assert_through_blender(&dom, model, &assets);
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_face_rig_beside_a_sequence_far_from_the_origin_comes_back_from_blender_quietly() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (mut dom, model, assets) = avatar([5000.0, 50.0, 3500.0], [1.2; 3], head_mesh());
    dom.insert(model, nod("FarNod", 15.0));
    let (dom, model) = as_read(&dom, model);
    let (dom, model) = as_read(&dom, model);
    assert_through_blender(&dom, model, &assets);
    // Blender's float32 noise on the face bones there, about 0.001, is no
    // move of the face.
    let found = warnings_about("FarNod moves Head's face bones");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_pose_edited_in_blender_comes_back_as_the_edit() {
    let (dom, model, assets) = head();
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    // The left eye's pose bone on frame 4 (LeftEyeClosed's frame 3, as the
    // importer moves a take a frame on) turned 2 more degrees about its own
    // X, keyed into the rig's action.
    let edit = r#"
import mathutils
act = action("Head")
arm = [o for o in bpy.data.objects if o.type == 'ARMATURE'][0]
arm.animation_data.action = act
scene = bpy.context.scene
scene.frame_set(4)
bone = arm.pose.bones["LeftEye"]
bone.rotation_mode = 'QUATERNION'
bone.rotation_quaternion = bone.rotation_quaternion @ mathutils.Quaternion((1, 0, 0), 2 * 3.141592653589793 / 180)
bone.keyframe_insert("rotation_quaternion", frame=4)
"#;
    for (simplify, label) in [
        ("0.000001", "the Fixture's settings"),
        ("1.0", "the default"),
    ] {
        let once = through_blender_simplified(&fbx, edit, simplify);
        let tree = fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap();
        let back = facs_of(&head_file(&tree).bytes);
        let stored = head_facs();
        let turn = back.own(1, 2)[1][0];
        assert!((turn - 27.0).abs() < 0.01, "{label}: {turn}");
        for pose in [0, 1, 3] {
            for matrix in 0..5 {
                for bone in 0..BONES.len() {
                    assert_eq!(
                        step(&back, matrix, bone, pose),
                        step(&stored, matrix, bone, pose),
                        "{label}: {matrix} {bone} {pose}"
                    );
                }
            }
        }
    }
}

// Roblox's own heads.

/// Each mesh file with FACS data under a folder, at any depth.
fn heads_in(folder: &str) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(folder)];
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            stack.extend(
                std::fs::read_dir(&path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if facs::of_file(&bytes).is_some() {
            found.push((path.display().to_string(), bytes));
        }
    }
    found.sort();
    found
}

/// The real heads: `RBX_FBX_MESHES`'s and `RBX_FBX_FACS_HEADS`'s, a folder
/// of dynamic heads' mesh files.
fn real_heads() -> Vec<(String, Vec<u8>)> {
    let mut heads = Vec::new();
    for variable in ["RBX_FBX_MESHES", "RBX_FBX_FACS_HEADS"] {
        if let Ok(folder) = std::env::var(variable) {
            heads.extend(heads_in(&folder));
        }
    }
    heads
}

#[test]
#[ignore = "needs RBX_FBX_MESHES or RBX_FBX_FACS_HEADS, folders of real .mesh files"]
fn roblox_s_own_facs_data_reads_and_writes_back_byte_for_byte() {
    let heads = real_heads();
    assert!(!heads.is_empty(), "no head with FACS data");
    for (path, bytes) in &heads {
        let blob = facs::of_file(bytes).unwrap().unwrap();
        let read = facs::read(blob).unwrap_or_else(|error| panic!("{path}: {error:#}"));
        assert_eq!(facs::write(&read), blob, "{path}");
        let file = mesh_file::read(bytes).unwrap();
        assert_eq!(file.facs.as_ref(), Some(&read), "{path}");
    }
}

/// Whether a mesh file's skin has a bone of each of its face bones.
fn has_every_face_bone(bytes: &[u8]) -> bool {
    let file = mesh_file::read(bytes).unwrap();
    let (Some(skin), Some(facs)) = (&file.skin, &file.facs) else {
        return false;
    };
    facs.bones
        .iter()
        .all(|name| skin.bones.iter().any(|bone| bone.name == *name))
}

/// A real head on an avatar, its `Size` its file's extent.
fn real_avatar(bytes: &[u8], origin: [f32; 3]) -> (WeakDom, Ref, Assets) {
    let file = mesh_file::read(bytes).unwrap();
    let extent = super::native::file_extent(&file);
    avatar(origin, extent.map(|axis| axis as f32), bytes.to_vec())
}

#[test]
#[ignore = "needs RBX_FBX_MESHES or RBX_FBX_FACS_HEADS, folders of real .mesh files"]
fn roblox_s_own_heads_come_back_as_they_were() {
    for (path, bytes) in real_heads() {
        let (dom, model, assets) = real_avatar(&bytes, [0.0; 3]);
        let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
        // A head whose skin has every face bone has its rig; one whose skin
        // doesn't (one served has 6 bones and 57 face bones) has none, and
        // keeps its data while its mesh is unchanged.
        assert_eq!(
            take_names(&fbx).len(),
            usize::from(has_every_face_bone(&bytes)),
            "{path}"
        );
        assert_unchanged(
            &dom,
            model,
            fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
            &path,
        );
    }
}

#[test]
#[ignore = "needs RBX_FBX_MESHES or RBX_FBX_FACS_HEADS, and Blender 5.3"]
fn roblox_s_own_heads_come_back_as_they_were_from_blender() {
    let heads = real_heads();
    // The first and the largest of each version.
    let mut chosen: Vec<&(String, Vec<u8>)> = Vec::new();
    for version in [b"version 5.00".as_slice(), b"version 7.00".as_slice()] {
        let of: Vec<&(String, Vec<u8>)> = heads
            .iter()
            .filter(|(_, bytes)| bytes.starts_with(version) && has_every_face_bone(bytes))
            .collect();
        chosen.extend(of.first());
        chosen.extend(of.iter().max_by_key(|(_, bytes)| {
            mesh_file::read(bytes)
                .ok()
                .and_then(|file| file.facs)
                .map_or(0, |facs| facs.pose_count() * facs.bones.len())
        }));
    }
    // And every head whose FACS data is at rest, whose rig's take moves no
    // bone.
    for head in &heads {
        let is_at_rest = mesh_file::read(&head.1)
            .ok()
            .and_then(|file| file.facs)
            .is_some_and(|facs| {
                facs.matrices.iter().all(|matrix| {
                    (0..facs.bones.len()).all(|bone| {
                        (0..facs.pose_count()).all(|pose| matrix.value(bone, pose).abs() < 1e-30)
                    })
                })
            });
        if is_at_rest && has_every_face_bone(&head.1) && !chosen.contains(&head) {
            chosen.push(head);
        }
    }
    assert!(!chosen.is_empty(), "no head with FACS data");
    for (path, bytes) in chosen {
        for origin in [[0.0; 3], [5000.0, 50.0, 3500.0]] {
            let (dom, model, assets) = real_avatar(bytes, origin);
            let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
            for frame in ["", ON_FRAME_10] {
                for simplify in ["0.000001", "1.0"] {
                    let label = format!("{path} at {origin:?}, {simplify}, {frame:?}");
                    let once = through_blender_simplified(&fbx, frame, simplify);
                    assert_unchanged(
                        &dom,
                        model,
                        fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
                        &format!("{label}, once"),
                    );
                    let twice = through_blender_simplified(&once, frame, simplify);
                    assert_unchanged(
                        &dom,
                        model,
                        fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap(),
                        &format!("{label}, twice"),
                    );
                }
            }
        }
    }
}

#[test]
fn a_skin_s_bone_named_as_blender_renames_a_second_keeps_its_name() {
    // Roblox's heads have `LeftUpperCenterEyelid.001` beside
    // `LeftUpperCenterEyelid`.
    let bone = |name, parent, x| BoneOf {
        name,
        parent,
        position: [x, 0.2, 0.4],
        degrees: 0.0,
    };
    let bones = [
        bone("Head", None, 0.0),
        bone("Eyelid", Some(0), 0.2),
        bone("Eyelid.001", Some(0), -0.2),
    ];
    let mesh = skinned_box([0.6, 0.6, 0.6], &bones, |position| {
        if position[0] > 0.0 {
            [(1, 255), (0, 0), (0, 0), (0, 0)]
        } else {
            [(2, 255), (0, 0), (0, 0), (0, 0)]
        }
    });
    let (dom, model, assets) = avatar([0.0; 3], [1.2; 3], mesh);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert_unchanged(
        &dom,
        model,
        fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
        "Eyelid.001",
    );
}

#[test]
fn correctives_of_the_same_controls_are_refused_and_kept_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // `JawDrop_Pucker` twice, its controls the other way round.
    let mut twice = head_facs();
    twice.twos = vec![[0, 1], [1, 0]];
    let blob = facs::write(&twice);
    assert!(facs::read(&blob).is_err());
    let mesh = head_mesh_with(&blob);
    let file = mesh_file::read(&mesh).unwrap();
    assert!(file.has_facs && file.facs.is_none() && file.facs_error.is_some());
    // The head has no rig, says why, and comes back with its file as it was.
    let (dom, model, assets) = avatar([0.0; 3], [1.2; 3], mesh.clone());
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert!(take_names(&fbx).is_empty());
    let found = warnings_about("FACS data doesn't read, so it has no face rig");
    assert!(
        found.iter().any(|warning| warning.contains("Head")),
        "{found:?}"
    );
    assert_unchanged(
        &dom,
        model,
        fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
        "two correctives of one set",
    );
}

#[test]
fn a_move_along_one_of_the_take_s_axes_far_out_is_read_along_all_of_the_bone_s() {
    // The jaw, its bind turned 15 degrees about Y, moved 0.03 along the
    // take's X on Pucker's frame, frame 2, about 6,000 studs out: along its
    // own Z that is 0.0078, under sixteen float32 steps there, which is
    // still the edit's.
    let (dom, model, assets) = avatar([5000.0, 50.0, 3500.0], [1.2; 3], head_mesh());
    let tree = edited(&dom, model, &assets, |nodes| {
        move_key(nodes, "Jaw", "Lcl Translation", 0, 2, 0.03);
    });
    let back = facs_of(&head_file(&tree).bytes);
    let stored = head_facs();
    let turned = 15f64.to_radians();
    let [x, y, z] = [0, 1, 2].map(|axis| back.own(0, 1)[0][axis] - stored.own(0, 1)[0][axis]);
    let along_z = (0.03 * turned.sin()).abs();
    assert!((x - 0.03 * turned.cos()).abs() < 1e-4, "{x}");
    assert!(y.abs() < 1e-4, "{y}");
    assert!((z.abs() - along_z).abs() < 1e-4, "{z} {along_z}");
}

#[test]
fn a_record_far_out_kept_within_blender_s_float32_noise_is_warned_of() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model, assets) = avatar([5000.0, 50.0, 3500.0], [1.2; 3], head_mesh());
    // The left eye's bind turned about the world's Y, as a turn in edit
    // mode makes it.
    let turned = |radians: f64| {
        edited(&dom, model, &assets, |nodes| {
            let Value::F64Array(link) = super::skins_tests::values(
                super::skins_tests::cluster(nodes, "Head", "LeftEye"),
                "TransformLink",
            ) else {
                panic!("a matrix is doubles")
            };
            let (sin, cos) = radians.sin_cos();
            for row in 0..3 {
                let (x, z) = (link[4 * row], link[4 * row + 2]);
                link[4 * row] = cos * x + sin * z;
                link[4 * row + 2] = -sin * x + cos * z;
            }
        })
    };
    // The left eye's record's rotation in a mesh file.
    let eye = |bytes: &[u8]| {
        let file = mesh_file::read(bytes).unwrap();
        let bone = file
            .skin
            .unwrap()
            .bones
            .into_iter()
            .find(|bone| bone.name == "LeftEye")
            .unwrap();
        bone.cframe[..9].to_vec()
    };
    let stored = eye(&head_mesh());
    let apart = |found: &[f32]| {
        found
            .iter()
            .zip(&stored)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    };
    // Within the noise of a short bone this far out: the record stored,
    // with a warning. (The rig reads the eye off its bind on frame 0, so
    // the file is a new one.)
    let tree = turned(0.0005);
    assert!(apart(&eye(&head_file(&tree).bytes)) < 1e-6);
    let found = warnings_about("can't be told from Blender's float32 noise");
    assert!(
        found
            .iter()
            .any(|warning| warning.contains("Head's skin") && warning.contains("LeftEye")),
        "{found:?}"
    );
    // Past it: the record is the edit's.
    let tree = turned(0.005);
    assert!(apart(&eye(&head_file(&tree).bytes)) > 1e-3);
}

#[test]
fn a_second_rig_take_on_the_head_s_armature_is_left_out_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model, assets) = head();
    // A copy of the rig's take, named as Blender names it, on the same
    // armature, put before the rig's own in the file.
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    super::takes_tests::copy_take(&mut nodes, "Head", "Avatar", "Avatar|Avatar|Head");
    let objects = objects(&mut nodes);
    let copy = objects
        .children
        .iter()
        .rposition(|node| node.name == "AnimationStack")
        .unwrap();
    let stack = objects.children.remove(copy);
    let first = objects
        .children
        .iter()
        .position(|node| node.name == "AnimationStack")
        .unwrap();
    objects.children.insert(first, stack);
    let tree = read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap();
    let found = warnings_about("Head's face rig has more than one take named for it");
    assert!(
        found
            .iter()
            .any(|warning| warning.contains("rig is Head, none being edited")
                && warning.contains("Avatar|Avatar|Head (as its FACS data stored) is left out")),
        "{found:?}"
    );
    assert!(head_file(&tree).is_unchanged);
}

#[test]
fn of_two_rig_takes_on_a_posed_head_the_edited_one_is_the_rig() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // A posed head, its rig's take imported by Blender as the action
    // `Avatar|Head` and exported unedited as `Avatar|Avatar|Head`, and a new
    // action the user named `Head`, holding the edit, exported as
    // `Avatar|Head`: first by name, the unedited one comes first.
    let (dom, model, assets) = head_named(&head_facs(), "EditHead");
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    super::takes_tests::copy_take(&mut nodes, "EditHead", "Avatar", "Avatar|Avatar|EditHead");
    let tree = read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap();
    assert!(file_named(&tree, "EditHead").is_unchanged);
    // The jaw 0.05 further on JawDrop's frame, in the user's take.
    let ids = {
        let bone = objects(&mut nodes)
            .children
            .iter()
            .find(|node| {
                node.name == "Model"
                    && matches!(&node.props[1], Value::String(bytes)
                        if bytes.starts_with(b"Jaw\0"))
            })
            .map(object_id)
            .unwrap();
        let mut curves = curves_of(&nodes, "EditHead")
            .into_iter()
            .find(|animated| animated.model == bone && animated.property == "Lcl Translation")
            .unwrap()
            .curves;
        curves.sort();
        curves
    };
    let tick = super::export::tick(1, face_rig::RATE);
    let curve = objects(&mut nodes)
        .children
        .iter_mut()
        .find(|node| node.name == "AnimationCurve" && object_id(node) == ids[1].1)
        .unwrap();
    let at = match &curve
        .children
        .iter()
        .find(|child| child.name == "KeyTime")
        .unwrap()
        .props[0]
    {
        Value::I64Array(times) => times.iter().position(|&time| time == tick).unwrap(),
        _ => panic!("a curve has times"),
    };
    match &mut curve
        .children
        .iter_mut()
        .find(|child| child.name == "KeyValueFloat")
        .unwrap()
        .props[0]
    {
        Value::F32Array(values) => values[at] += 0.05,
        _ => panic!("a curve has values"),
    }
    rename_take(&mut nodes, "EditHead", "Avatar|EditHead");
    let tree = read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap();
    let file = file_named(&tree, "EditHead");
    assert!(!file.is_unchanged);
    // The data is the edit's.
    assert!(facs_of(&file.bytes) != head_facs());
    let found = warnings_about("EditHead's face rig has more than one take named for it");
    assert!(
        found.iter().any(
            |warning| warning.contains("rig is Avatar|EditHead, the first edited")
                && warning.contains("Avatar|Avatar|EditHead (as its FACS data stored) is left out")
        ),
        "{found:?}"
    );
}

/// The head's FACS data at rest throughout, as some of Roblox's own heads
/// have it (every value about 1e-38, on bones whose records aren't
/// turned): its rig's take moves no bone.
fn still_facs() -> Facs {
    let mut facs = head_facs();
    for matrix in &mut facs.matrices {
        *matrix = Matrix::Raw {
            rows: BONES.len() as u32,
            columns: POSES as u32,
            values: vec![0.0; BONES.len() * POSES],
        };
    }
    facs
}

/// The avatar of `head()` with its head named `StillHead`, its mesh's FACS
/// data `facs`.
fn still_head(facs: &Facs) -> (WeakDom, Ref, Assets) {
    head_named(facs, "StillHead")
}

/// The avatar of `head()` with its head named `name`, its mesh's FACS data
/// `facs`.
fn head_named(facs: &Facs, name: &str) -> (WeakDom, Ref, Assets) {
    let (mut dom, model, assets) = avatar([0.0; 3], [1.2; 3], head_mesh_with(&facs::write(facs)));
    let head = dom
        .descendants()
        .find(|instance| instance.name == "Head" && instance.class == "MeshPart")
        .unwrap()
        .referent();
    dom.get_by_ref_mut(head).unwrap().name = name.to_owned();
    (dom, model, assets)
}

fn still_file(tree: &Tree) -> &super::TreeFile {
    file_named(tree, "StillHead")
}

fn file_named<'a>(tree: &'a Tree, name: &str) -> &'a super::TreeFile {
    tree.files()
        .iter()
        .find(|file| tree.dom().get_by_ref(file.instance).unwrap().name == name)
        .expect("the head's mesh file")
}

#[test]
fn a_face_rig_at_rest_comes_back_quietly_and_its_poses_edited_are_read() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model, assets) = still_head(&still_facs());
    let nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    // The rig's take is in the file, and moves no bone.
    assert_eq!(take_names(&writer::write(&nodes)), ["StillHead"]);
    assert!(curves_of(&nodes, "StillHead").is_empty());
    let fbx = writer::write(&nodes);
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert!(still_file(&tree).is_unchanged);
    let found = warnings_about("StillHead");
    assert!(found.is_empty(), "{found:?}");

    // Its take gone, as Blender's export leaves out a take that moves
    // nothing: as it was, quietly, as an edit would have moved a bone.
    let without_take = |nodes: &[Node]| {
        let mut nodes = nodes.to_vec();
        objects(&mut nodes)
            .children
            .retain(|node| node.name != "AnimationStack");
        read_tree(
            &writer::write(&nodes),
            &BTreeMap::new(),
            "unused",
            bundled(),
        )
        .unwrap()
    };
    let tree = without_take(&nodes);
    assert!(still_file(&tree).is_unchanged);
    let found = warnings_about("StillHead");
    assert!(found.is_empty(), "{found:?}");

    // Its poses edited: a take of `head_facs()`'s poses on the same head is
    // read into the new file's data.
    let (posed_dom, posed_model, posed_assets) = still_head(&head_facs());
    let mut posed =
        generic::nodes_with_assets(&posed_dom, &[posed_model], &posed_assets, bundled()).unwrap();
    let posed_clean = posed.clone();
    with_data(&mut posed, &still_facs());
    let tree = read_tree(
        &writer::write(&posed),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap();
    let file = still_file(&tree);
    assert!(!file.is_unchanged);
    let back = facs_of(&file.bytes);
    let jaw_drop_y = back.own(0, 0)[0][1];
    assert!((jaw_drop_y + 0.1).abs() < 1e-4, "{jaw_drop_y}");
    assert!(warnings_about("StillHead").is_empty());

    // A posed head's take deleted is warned of, its data as it was.
    let tree = without_take(&posed_clean);
    assert!(still_file(&tree).is_unchanged);
    let found = warnings_about("StillHead's face rig's take StillHead is gone");
    assert_eq!(found.len(), 1, "{found:?}");
}

fn objects_mut(nodes: &mut [Node]) -> impl Iterator<Item = &mut Node> {
    objects(nodes).children.iter_mut()
}

/// The nodes with the head's `roblox_facs_data` that of `facs`: a take of
/// the poses the nodes were written with, edited against `facs`.
fn with_data(nodes: &mut [Node], facs: &Facs) {
    let super::encoding::Custom::Text(data) = super::face_rig::data(facs) else {
        panic!("the data is text")
    };
    for node in objects_mut(nodes) {
        if let Some(list) = node
            .children
            .iter_mut()
            .find(|child| child.name == "Properties70")
        {
            for property in &mut list.children {
                if matches!(&property.props[0], Value::String(name) if name == face_rig::DATA.as_bytes())
                {
                    property.props[4] = Value::from(data.as_str());
                }
            }
        }
    }
}

/// Renames the take `from` to `to`, as an action of that name in Blender
/// would be exported.
fn rename_take(nodes: &mut [Node], from: &str, to: &str) {
    let stack = objects(nodes)
        .children
        .iter_mut()
        .find(|node| {
            node.name == "AnimationStack"
                && matches!(&node.props[1], Value::String(bytes)
                    if bytes.split(|&byte| byte == 0).next() == Some(from.as_bytes()))
        })
        .unwrap();
    let mut name = to.as_bytes().to_vec();
    name.extend_from_slice(b"\x00\x01AnimStack");
    stack.props[1] = Value::String(name);
}

#[test]
fn a_take_that_is_no_rig_s_moving_face_bones_is_warned_of() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // A posed head: a take `Smile` beside its rig's, a copy of the rig's.
    let (dom, model, assets) = head();
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    super::takes_tests::copy_take(&mut nodes, "Head", "Avatar", "Smile");
    let tree = read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap();
    assert!(head_file(&tree).is_unchanged);
    let found = warnings_about("The take Smile moves Head's face bones");
    assert!(
        found
            .iter()
            .any(|warning| warning.contains("key it into the action Avatar|Head")),
        "{found:?}"
    );

    // A head at rest, whose rig's take Blender leaves out: a take `Frown`
    // of poses on its face bones.
    let (dom, model, assets) = head_named(&head_facs(), "QuietHead");
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    with_data(&mut nodes, &still_facs());
    rename_take(&mut nodes, "QuietHead", "Frown");
    let tree = read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap();
    assert!(file_named(&tree, "QuietHead").is_unchanged);
    let found = warnings_about("The take Frown moves QuietHead's face bones");
    assert!(
        found
            .iter()
            .any(|warning| warning.contains("key it into the action Avatar|QuietHead")),
        "{found:?}"
    );
    assert_eq!(
        sequence_named(tree.dom(), tree.roots()[0], "Frown").len(),
        1
    );
}

#[test]
fn a_take_of_an_action_named_for_the_rig_is_the_rig() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // A head at rest edited in Blender in a new action named `NamedHead`,
    // exported as `Avatar|NamedHead`, or named `Avatar|NamedHead`, exported
    // as `Avatar|Avatar|NamedHead`.
    for name in ["Avatar|NamedHead", "Avatar|Avatar|NamedHead"] {
        let (dom, model, assets) = head_named(&head_facs(), "NamedHead");
        let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
        with_data(&mut nodes, &still_facs());
        rename_take(&mut nodes, "NamedHead", name);
        let tree = read_tree(
            &writer::write(&nodes),
            &BTreeMap::new(),
            "unused",
            bundled(),
        )
        .unwrap();
        let file = file_named(&tree, "NamedHead");
        assert!(!file.is_unchanged, "{name}");
        let jaw_drop_y = facs_of(&file.bytes).own(0, 0)[0][1];
        assert!((jaw_drop_y + 0.1).abs() < 1e-4, "{name}: {jaw_drop_y}");
        assert!(sequence_named(tree.dom(), tree.roots()[0], name).is_empty());
        let found = warnings_about(&format!("The take {name} moves"));
        assert!(found.is_empty(), "{found:?}");
    }
}
