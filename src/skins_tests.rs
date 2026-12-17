//! Skins, slice 6 of `docs/mapping.md`: skinned `MeshPart`s and `Bone`s as
//! an FBX skin on the armature, and back, unchanged and edited.

use super::{
    AssetKey, Assets, Tree, fbx_to_tree, generic, mesh, mesh_file,
    parts_tests::as_read,
    tree::read_tree,
    tree_tests::{bundled, differences, instance_named, name_of, section},
    tree_to_fbx,
    writer::{self, Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Content, Matrix3, Ref, Variant, Vector3},
};
use std::collections::BTreeMap;

fn at(position: [f32; 3]) -> CFrame {
    CFrame::new(
        Vector3::new(position[0], position[1], position[2]),
        Matrix3::identity(),
    )
}

fn turned(position: [f32; 3], degrees: f32) -> CFrame {
    let (sin, cos) = degrees.to_radians().sin_cos();
    CFrame::new(
        Vector3::new(position[0], position[1], position[2]),
        Matrix3::new(
            Vector3::new(cos, 0.0, sin),
            Vector3::new(0.0, 1.0, 0.0),
            Vector3::new(-sin, 0.0, cos),
        ),
    )
}

/// A skin's bone: its name, its parent and its record's position, turned
/// about Y by `degrees`.
struct BoneOf {
    name: &'static str,
    parent: Option<u16>,
    position: [f32; 3],
    degrees: f32,
}

/// A box from -`half` to `half` as a skinned mesh file, each corner's
/// weights by its position.
fn skinned_box(
    half: [f64; 3],
    bones: &[BoneOf],
    weights_of: impl Fn([f64; 3]) -> mesh::Envelope,
) -> Vec<u8> {
    let corner = |signs: [f64; 3]| [0, 1, 2].map(|axis| signs[axis] * half[axis]);
    // Each face's four corners, counter-clockwise seen from outside.
    let faces: [[[f64; 3]; 4]; 6] = [
        [[1., -1., -1.], [1., 1., -1.], [1., 1., 1.], [1., -1., 1.]],
        [
            [-1., -1., 1.],
            [-1., 1., 1.],
            [-1., 1., -1.],
            [-1., -1., -1.],
        ],
        [[-1., 1., -1.], [-1., 1., 1.], [1., 1., 1.], [1., 1., -1.]],
        [
            [-1., -1., 1.],
            [-1., -1., -1.],
            [1., -1., -1.],
            [1., -1., 1.],
        ],
        [[-1., -1., 1.], [1., -1., 1.], [1., 1., 1.], [-1., 1., 1.]],
        [
            [1., -1., -1.],
            [-1., -1., -1.],
            [-1., 1., -1.],
            [1., 1., -1.],
        ],
    ];
    let mut triangles = Vec::new();
    let mut envelopes = Vec::new();
    for face in faces {
        let corners = face.map(|signs| mesh::Corner {
            position: corner(signs),
            normal: None,
            uv: [(signs[0] + 1.0) / 2.0, (signs[1] + 1.0) / 2.0],
            colour: [1.0; 4],
        });
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            triangles.push([corners[a], corners[b], corners[c]]);
            envelopes.push([a, b, c].map(|at| weights_of(corners[at].position)));
        }
    }
    let bones: Vec<mesh_file::Bone> = bones
        .iter()
        .map(|bone| {
            let (sin, cos) = bone.degrees.to_radians().sin_cos();
            let [x, y, z] = bone.position;
            mesh_file::Bone {
                name: bone.name.to_owned(),
                parent: bone.parent,
                cull_distance: 4.5,
                cframe: [cos, 0.0, sin, 0.0, 1.0, 0.0, -sin, 0.0, cos, x, y, z],
            }
        })
        .collect();
    mesh::write_skinned(&triangles, &envelopes, &bones)
}

const LOWER: &str = "rbxassetid://501";
const UPPER: &str = "rbxassetid://502";

/// The lower torso's skin: its own bone and the tail's two `Bone`s, the
/// upper torso's and a bone of its own, `Root`, that no instance is.
fn lower_torso_mesh() -> Vec<u8> {
    skinned_box(
        [1.0, 0.25, 0.5],
        &[
            BoneOf {
                name: "Root",
                parent: None,
                position: [0.0, -0.25, 0.0],
                degrees: 0.0,
            },
            BoneOf {
                name: "LowerTorso",
                parent: Some(0),
                position: [0.0, 0.0, 0.0],
                degrees: 0.0,
            },
            BoneOf {
                name: "Tail",
                parent: Some(1),
                position: [0.0, -0.125, 0.5],
                degrees: 30.0,
            },
            BoneOf {
                name: "TailTip",
                parent: Some(2),
                position: [0.25, -0.125, 0.75],
                degrees: 30.0,
            },
            BoneOf {
                name: "UpperTorso",
                parent: Some(1),
                position: [0.0, 0.25, 0.0],
                degrees: 0.0,
            },
        ],
        |[x, y, z]| match (x > 0.0, y > 0.0, z > 0.0) {
            (_, true, _) => [(1, 128), (4, 127), (0, 0), (0, 0)],
            (true, false, true) => [(3, 200), (2, 55), (0, 0), (0, 0)],
            (false, false, true) => [(2, 100), (1, 100), (0, 55), (0, 0)],
            _ => [(1, 255), (0, 0), (0, 0), (0, 0)],
        },
    )
}

/// The upper torso's skin, on its bone and the lower torso's.
fn upper_torso_mesh() -> Vec<u8> {
    skinned_box(
        [1.0, 0.4, 0.5],
        &[
            BoneOf {
                name: "UpperTorso",
                parent: None,
                position: [0.0, 0.0, 0.0],
                degrees: 0.0,
            },
            BoneOf {
                name: "LowerTorso",
                parent: None,
                position: [0.0, -0.6, 0.0],
                degrees: 0.0,
            },
        ],
        |[_, y, _]| {
            if y > 0.0 {
                [(0, 255), (0, 0), (0, 0), (0, 0)]
            } else {
                [(0, 170), (1, 85), (0, 0), (0, 0)]
            }
        },
    )
}

/// A body of a root part, two skinned `MeshPart`s on `Motor6D`s, the
/// lower one with a tail of two `Bone`s, and a plain `Part` welded to the
/// upper one; it is the tree as a file gives it, and the mesh files.
fn skinned_body() -> (WeakDom, Ref, Assets) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Body"),
    );
    let root = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("HumanoidRootPart")
            .with_property("CFrame", at([0.0, 3.0, 0.0]))
            .with_property("Size", Vector3::new(2.0, 2.0, 1.0)),
    );
    let mesh_part = |name: &str, cframe: CFrame, size: Vector3, initial: Vector3, uri: &str| {
        InstanceBuilder::new("MeshPart")
            .with_name(name)
            .with_property("CFrame", cframe)
            .with_property("Size", size)
            .with_property("InitialSize", initial)
            .with_property("MeshContent", Content::from_uri(uri))
            .with_property("HasSkinnedMesh", true)
    };
    let lower = dom.insert(
        model,
        mesh_part(
            "LowerTorso",
            at([0.0, 2.8, 0.0]),
            Vector3::new(2.0, 0.4, 1.0),
            Vector3::new(2.0, 0.5, 1.0),
            LOWER,
        ),
    );
    let upper = dom.insert(
        model,
        mesh_part(
            "UpperTorso",
            turned([0.0, 3.6, 0.0], 10.0),
            Vector3::new(2.0, 0.8, 1.0),
            Vector3::new(2.0, 0.8, 1.0),
            UPPER,
        ),
    );
    let motor = |name: &str, part0: Ref, part1: Ref, c0: CFrame, c1: CFrame| {
        InstanceBuilder::new("Motor6D")
            .with_name(name)
            .with_property("Part0", part0)
            .with_property("Part1", part1)
            .with_property("C0", c0)
            .with_property("C1", c1)
    };
    dom.insert(
        lower,
        motor("Root", root, lower, at([0.0, -0.2, 0.0]), at([0.0; 3])),
    );
    dom.insert(
        upper,
        motor(
            "Waist",
            lower,
            upper,
            at([0.0, 0.4, 0.0]),
            turned([0.0, -0.4, 0.0], -10.0),
        ),
    );
    let tail = dom.insert(
        lower,
        InstanceBuilder::new("Bone")
            .with_name("Tail")
            .with_property("CFrame", turned([0.0, -0.1, 0.5], 30.0)),
    );
    dom.insert(
        tail,
        InstanceBuilder::new("Bone")
            .with_name("TailTip")
            .with_property("CFrame", at([0.0, 0.0, 0.3])),
    );
    let badge = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Badge")
            .with_property("CFrame", at([0.0, 3.6, -0.6]))
            .with_property("Size", Vector3::new(0.4, 0.4, 0.2)),
    );
    dom.insert(
        badge,
        InstanceBuilder::new("Weld")
            .with_name("BadgeWeld")
            .with_property("Part0", upper)
            .with_property("Part1", badge)
            .with_property("C0", at([0.0, 0.0, -0.6]))
            .with_property("C1", at([0.0; 3])),
    );
    dom.get_by_ref_mut(model)
        .unwrap()
        .properties
        .insert("PrimaryPart".into(), Variant::Ref(root));
    let (dom, model) = as_read(&dom, model);
    let mut assets = Assets::new();
    assets
        .0
        .insert(AssetKey::Uri(LOWER.to_owned()), lower_torso_mesh());
    assets
        .0
        .insert(AssetKey::Uri(UPPER.to_owned()), upper_torso_mesh());
    (dom, model, assets)
}

/// Each skinned vertex of a mesh file, by its position at the part's
/// `Size` around its bounds' centre, rounded, with its weights by bone name.
fn weights_by_place(bytes: &[u8], size: [f64; 3]) -> BTreeMap<[i64; 3], Vec<(String, u8)>> {
    let file = mesh_file::read(bytes).unwrap();
    let skin = file.skin.as_ref().expect("a skin");
    let space = super::native::file_space(&file, size.map(|value| value as f32));
    let mut found = BTreeMap::new();
    for &vertex in file.faces.iter().flatten() {
        let position = file.positions[vertex as usize];
        let place = [0, 1, 2].map(|axis| {
            ((f64::from(position[axis]) - space.centre[axis]) * space.scale[axis] * 1000.0).round()
                as i64
        });
        let mut weights: Vec<(String, u8)> = skin.weights[vertex as usize]
            .iter()
            .filter(|(_, weight)| *weight > 0)
            .map(|&(bone, weight)| (skin.bones[usize::from(bone)].name.clone(), weight))
            .collect();
        weights.sort();
        let previous = found.insert(place, weights.clone());
        if let Some(previous) = previous {
            assert_eq!(previous, weights, "a vertex at {place:?} with two skins");
        }
    }
    found
}

fn size_of(dom: &WeakDom, root: Ref, name: &str) -> [f64; 3] {
    match instance_named(dom, root, name)
        .properties
        .get(&"Size".into())
    {
        Some(Variant::Vector3(size)) => [size.x, size.y, size.z].map(f64::from),
        _ => panic!("{name} has a Size"),
    }
}

/// That the tree's skinned parts' files are their meshes, unchanged or not
/// as `changed` says, each skin as its given file has it but for
/// `changed`; and, each URI put back where the file is unchanged, that the
/// tree is `expected` but for `changed` and `also`.
fn assert_skins(
    expected: &WeakDom,
    root: Ref,
    assets: &Assets,
    mut tree: Tree,
    changed: &[&str],
    also: &[&str],
) {
    let tree_root = tree.roots()[0];
    let mut fills = Vec::new();
    assert_eq!(tree.files().len(), 2);
    for file in tree.files() {
        let part = tree.dom().get_by_ref(file.instance).unwrap();
        let name = part.name.as_str();
        assert!(file.bytes.starts_with(b"version 4.00\n"), "{name}");
        assert_eq!(file.is_unchanged, !changed.contains(&name), "{name}");
        assert_eq!(
            part.properties.get(&"HasSkinnedMesh".into()),
            Some(&Variant::Bool(true)),
            "{name}"
        );
        let given = &assets.0[&AssetKey::Uri(file.previous.clone().unwrap())];
        let size = size_of(expected, root, name);
        if !changed.contains(&name) {
            assert_eq!(
                weights_by_place(&file.bytes, size),
                weights_by_place(given, size),
                "{name}"
            );
            fills.push((file.instance, file.previous.clone().unwrap()));
        }
    }
    for (instance, uri) in fills {
        tree.set_content(instance, "MeshContent", &uri);
    }
    let found: Vec<String> = differences(expected, root, tree.dom(), tree_root)
        .into_iter()
        .filter(|difference| {
            !changed
                .iter()
                .chain(also)
                .any(|name| difference.starts_with(&format!("/Body/{name}")))
        })
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_skinned_body_comes_back_as_it_went_in() {
    let (dom, model, assets) = skinned_body();
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_skins(&dom, model, &assets, tree, &[], &[]);
}

#[test]
fn a_skinned_part_hangs_from_its_armature_with_a_cluster_for_each_bone() {
    let (dom, model, assets) = skinned_body();
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let nodes = super::reader::read(&fbx).unwrap();
    let objects = super::scene::read_objects(&nodes).unwrap().objects;
    let named = |name: &str| {
        objects
            .iter()
            .position(|object| object.name == name)
            .unwrap_or_else(|| panic!("a node named {name}"))
    };
    let bone_names = |part: &str| -> Vec<String> {
        objects[named(part)]
            .clusters
            .iter()
            .map(|cluster| objects[cluster.bone].name.clone())
            .collect()
    };
    assert_eq!(
        bone_names("LowerTorso"),
        ["Root", "LowerTorso", "Tail", "TailTip", "UpperTorso"]
    );
    assert_eq!(bone_names("UpperTorso"), ["UpperTorso", "LowerTorso"]);
    // The meshes hang from the armature, the body, and the bones from the
    // root's: the tail from the lower torso's, `Root` a bone of the skin's
    // own under the root bone.
    let parent = |name: &str| {
        objects[named(name)]
            .parent
            .map(|at| objects[at].name.as_str())
    };
    for name in ["LowerTorso", "UpperTorso"] {
        assert!(objects[named(name)].is_skinned);
    }
    let lower = objects[named("LowerTorso")].clusters[1].bone;
    assert_eq!(objects[lower].kind, super::scene::Kind::Bone);
    assert_eq!(
        objects[lower].parent.map(|at| objects[at].name.as_str()),
        Some("HumanoidRootPart")
    );
    let mesh_parent = objects[named("LowerTorso")].parent.unwrap();
    assert_eq!(objects[mesh_parent].name, "Body");
    assert_eq!(parent("Tail"), Some("LowerTorso"));
    assert_eq!(parent("TailTip"), Some("Tail"));
    assert_eq!(objects[named("Tail")].kind, super::scene::Kind::Bone);
    assert_eq!(parent("Root"), Some("HumanoidRootPart"));
    // The badge is welded to the upper torso's mesh.
    assert_eq!(parent("Badge"), Some("UpperTorso"));
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_skinned_body_comes_back_as_it_went_in_through_blender() {
    let (dom, model, assets) = skinned_body();
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let once = super::tree_tests::through_blender(&fbx);
    let tree = fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap();
    assert_skins(&dom, model, &assets, tree, &[], &[]);
    let twice = super::tree_tests::through_blender(&once);
    let tree = fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap();
    assert_skins(&dom, model, &assets, tree, &[], &[]);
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

fn id_of(node: &Node) -> i64 {
    let Value::I64(id) = node.props[0] else {
        panic!("a node's id is an i64")
    };
    id
}

/// The id of the model of `kind` named `name`.
fn model_id(nodes: &mut [Node], name: &str, kind: &str) -> i64 {
    let model = section(nodes, "Objects")
        .iter()
        .find(|node| {
            node.name == "Model"
                && name_of(node) == name
                && matches!(&node.props[2], Value::String(bytes) if bytes == kind.as_bytes())
        })
        .unwrap();
    id_of(model)
}

/// The cluster on the bone named `bone`, of the skin on the mesh named
/// `mesh`.
fn cluster<'a>(nodes: &'a mut [Node], mesh: &str, bone: &str) -> &'a mut Node {
    let mesh = model_id(nodes, mesh, "Mesh");
    let bone = model_id(nodes, bone, "LimbNode");
    let links: Vec<(i64, i64)> = section(nodes, "Connections")
        .iter()
        .map(|connection| {
            let (Value::I64(child), Value::I64(parent)) =
                (&connection.props[1], &connection.props[2])
            else {
                panic!("a connection joins ids")
            };
            (*child, *parent)
        })
        .collect();
    let parent_of = |child: i64| {
        links
            .iter()
            .filter(move |link| link.0 == child)
            .map(|link| link.1)
    };
    // The skin on the mesh's geometry, and the bone's cluster in it.
    let geometries: Vec<i64> = links
        .iter()
        .filter(|link| link.1 == mesh)
        .map(|link| link.0)
        .collect();
    let skins: Vec<i64> = links
        .iter()
        .filter(|link| geometries.contains(&link.1))
        .map(|link| link.0)
        .collect();
    let found = parent_of(bone)
        .find(|&cluster| parent_of(cluster).any(|skin| skins.contains(&skin)))
        .expect("the bone's cluster in the mesh's skin");
    section(nodes, "Objects")
        .iter_mut()
        .find(|node| node.name == "Deformer" && id_of(node) == found)
        .unwrap()
}

fn values<'a>(node: &'a mut Node, name: &str) -> &'a mut Value {
    &mut node
        .children
        .iter_mut()
        .find(|child| child.name == name)
        .unwrap()
        .props[0]
}

#[test]
fn weights_edited_come_back_as_the_edit() {
    let (dom, model, assets) = skinned_body();
    // The tail's tip takes the whole of every point the tail moves.
    let mut moved = Vec::new();
    let tree = edited(&dom, model, &assets, |nodes| {
        let tail = cluster(nodes, "LowerTorso", "Tail");
        let Value::I32Array(points) = values(tail, "Indexes").clone() else {
            panic!("a cluster's indexes are ints")
        };
        moved = points.clone();
        let Value::F64Array(weights) = values(tail, "Weights") else {
            panic!("a cluster's weights are doubles")
        };
        weights.iter_mut().for_each(|weight| *weight = 0.0);
        let tip = cluster(nodes, "LowerTorso", "TailTip");
        let Value::I32Array(tip_points) = values(tip, "Indexes").clone() else {
            panic!("a cluster's indexes are ints")
        };
        let Value::F64Array(tip_weights) = values(tip, "Weights").clone() else {
            panic!("a cluster's weights are doubles")
        };
        let mut points = tip_points.clone();
        let mut weights = tip_weights.clone();
        for &point in &moved {
            if !points.contains(&point) {
                points.push(point);
                weights.push(1.0);
            }
        }
        *values(tip, "Indexes") = Value::I32Array(points);
        *values(tip, "Weights") = Value::F64Array(weights);
    });
    assert!(!moved.is_empty());
    let file = tree
        .files()
        .iter()
        .find(|file| tree.dom().get_by_ref(file.instance).unwrap().name == "LowerTorso")
        .unwrap();
    let size = size_of(&dom, model, "LowerTorso");
    let back = weights_by_place(&file.bytes, size);
    let given = weights_by_place(&lower_torso_mesh(), size);
    assert_eq!(back.len(), given.len());
    let mut edits = 0;
    for (place, weights) in &given {
        let names: Vec<&str> = weights.iter().map(|(name, _)| name.as_str()).collect();
        if names.contains(&"Tail") {
            edits += 1;
            assert!(
                back[place].iter().all(|(name, _)| name != "Tail"),
                "{place:?}"
            );
            assert!(
                back[place].iter().any(|(name, _)| name == "TailTip"),
                "{place:?}"
            );
            assert_eq!(
                back[place]
                    .iter()
                    .map(|(_, weight)| u32::from(*weight))
                    .sum::<u32>(),
                255
            );
        } else {
            assert_eq!(&back[place], weights, "{place:?}");
        }
    }
    assert!(edits > 0);
    assert_skins(&dom, model, &assets, tree, &["LowerTorso"], &[]);
}

#[test]
fn a_bone_moved_comes_back_moved_with_its_record() {
    let (dom, model, assets) = skinned_body();
    // The tail's bone and its bind both a quarter stud along Blender's Z,
    // Roblox's Y, as a move in edit mode makes them.
    let tree = edited(&dom, model, &assets, |nodes| {
        let tail = cluster(nodes, "LowerTorso", "Tail");
        let Value::F64Array(link) = values(tail, "TransformLink") else {
            panic!("a matrix is doubles")
        };
        link[13] += 0.25;
        let id = model_id(nodes, "Tail", "LimbNode");
        let model = section(nodes, "Objects")
            .iter_mut()
            .find(|node| node.name == "Model" && id_of(node) == id)
            .unwrap();
        let translation = super::tree_tests::property(model, "Lcl Translation");
        let Value::F64(y) = &mut translation.props[5] else {
            panic!("a translation is doubles")
        };
        *y += 0.25;
    });
    let root = tree.roots()[0];
    let tail = super::parts_tests::cframe_of(tree.dom(), root, &["LowerTorso", "Tail"]);
    let was = super::parts_tests::cframe_of(&dom, model, &["LowerTorso", "Tail"]);
    assert!(
        (tail.position.y - was.position.y - 0.25).abs() < 1e-5,
        "{tail:?}"
    );
    let file = tree
        .files()
        .iter()
        .find(|file| tree.dom().get_by_ref(file.instance).unwrap().name == "LowerTorso")
        .unwrap();
    assert!(!file.is_unchanged);
    let skin = mesh_file::read(&file.bytes).unwrap().skin.unwrap();
    let given = mesh_file::read(&lower_torso_mesh()).unwrap();
    let space =
        super::native::file_space(&given, size_of(&dom, model, "LowerTorso").map(|v| v as f32));
    for (bone, was) in skin.bones.iter().zip(&given.skin.as_ref().unwrap().bones) {
        assert_eq!(bone.name, was.name);
        let record = super::native::record_frame(&was.cframe, &space);
        let lift = if bone.name == "Tail" { 0.25 } else { 0.0 };
        assert!(
            (f64::from(bone.cframe[10]) - record.position[1] - lift).abs() < 1e-5,
            "{}: {:?} {:?}",
            bone.name,
            bone.cframe,
            record.position
        );
    }
    // The tail's tip, which hangs from it, stays where it was in the world.
    assert_skins(&dom, model, &assets, tree, &["LowerTorso"], &[]);
}
