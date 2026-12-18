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
pub(super) struct BoneOf {
    pub name: &'static str,
    pub parent: Option<u16>,
    pub position: [f32; 3],
    pub degrees: f32,
}

/// A box from -`half` to `half` as a skinned mesh file, each corner's
/// weights by its position.
pub(super) fn skinned_box(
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
    skinned_body_with(None)
}

/// A pose of a keyframe, turned about X by `degrees`.
fn pose(name: &str, degrees: f32, weight: f32) -> InstanceBuilder {
    let (sin, cos) = degrees.to_radians().sin_cos();
    InstanceBuilder::new("Pose")
        .with_name(name)
        .with_property(
            "CFrame",
            CFrame::new(
                Vector3::new(0.0, 0.0, 0.0),
                Matrix3::new(
                    Vector3::new(1.0, 0.0, 0.0),
                    Vector3::new(0.0, cos, -sin),
                    Vector3::new(0.0, sin, cos),
                ),
            ),
        )
        .with_property("Weight", weight)
        .with_property("EasingStyle", rbx_dom_weak::types::Enum::from_u32(0))
        .with_property("EasingDirection", rbx_dom_weak::types::Enum::from_u32(0))
}

/// A sequence that swings the tail, its two `Bone`s, and turns the waist.
fn swing() -> InstanceBuilder {
    InstanceBuilder::new("KeyframeSequence")
        .with_name("Swing")
        .with_property("Loop", true)
        .with_property("Priority", rbx_dom_weak::types::Enum::from_u32(2))
        .with_children(
            [(0.0f32, 0.0f32), (0.5, 30.0), (1.0, -20.0)].map(|(time, degrees)| {
                InstanceBuilder::new("Keyframe")
                    .with_name("Keyframe")
                    .with_property("Time", time)
                    .with_child(
                        pose("HumanoidRootPart", 0.0, 0.0).with_child(
                            pose("LowerTorso", 0.0, 0.0)
                                .with_child(pose("UpperTorso", degrees / 2.0, 1.0))
                                .with_child(
                                    pose("Tail", degrees, 1.0)
                                        .with_child(pose("TailTip", -degrees, 1.0)),
                                ),
                        ),
                    )
            }),
        )
}

/// The skinned body, with the sequence `sequence` in it.
fn skinned_body_with(sequence: Option<InstanceBuilder>) -> (WeakDom, Ref, Assets) {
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
    if let Some(sequence) = sequence {
        dom.insert(model, sequence);
    }
    let (dom, model) = as_read(&dom, model);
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
/// `Size` around its bounds' centre in thousandths and its normal rounded,
/// with its weights by bone name.
fn weights_by_place(bytes: &[u8], size: [f64; 3]) -> BTreeMap<[i64; 6], Vec<(String, u8)>> {
    let file = mesh_file::read(bytes).unwrap();
    let skin = file.skin.as_ref().expect("a skin");
    let space = super::native::file_space(&file, size.map(|value| value as f32));
    let mut found = BTreeMap::new();
    for &vertex in file.faces.iter().flatten() {
        let position = file.positions[vertex as usize];
        let normal = file.normals[vertex as usize];
        let place = [0, 1, 2, 3, 4, 5].map(|axis| {
            if axis < 3 {
                ((f64::from(position[axis]) - space.centre[axis]) * space.scale[axis] * 1000.0)
                    .round() as i64
            } else {
                normal[axis - 3].round() as i64
            }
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
pub(super) fn cluster<'a>(nodes: &'a mut [Node], mesh: &str, bone: &str) -> &'a mut Node {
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

pub(super) fn values<'a>(node: &'a mut Node, name: &str) -> &'a mut Value {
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

/// That the skinned body came back with its waist's bone `rise` studs up,
/// as a move in edit mode leaves it: the waist's `C0` and `C1` both moved
/// with the bone, every part and `Bone` where it was, and each skin's file
/// as it was.
fn assert_waist_raised(dom: &WeakDom, model: Ref, assets: &Assets, tree: Tree, rise: f64) {
    let root = tree.roots()[0];
    let waist = ["UpperTorso", "Waist"];
    for property in ["C0", "C1"] {
        let (offset, angle) = turn_between(
            &cframe_named(dom, model, &waist, property),
            &cframe_named(tree.dom(), root, &waist, property),
        );
        let wanted = [0.0, rise, 0.0];
        assert!(
            (0..3).all(|axis| (offset[axis] - wanted[axis]).abs() < 1e-4),
            "{property}: {offset:?}"
        );
        assert!(angle < 1e-4, "{property}: {angle}");
    }
    let cframe_of = super::parts_tests::cframe_of;
    for path in [
        &["HumanoidRootPart"][..],
        &["LowerTorso"],
        &["UpperTorso"],
        &["Badge"],
        &["LowerTorso", "Tail"],
        &["LowerTorso", "Tail", "TailTip"],
    ] {
        assert!(
            super::parts_tests::near(
                &cframe_of(tree.dom(), root, path),
                &cframe_of(dom, model, path)
            ),
            "{path:?}"
        );
    }
    // Roblox bends a part-named bone by its part's CFrame, so the joint's
    // pivot moving leaves every record, and so both files, as they were.
    assert_skins(dom, model, assets, tree, &[], &["UpperTorso"]);
}

#[test]
fn a_skinned_part_s_joint_bone_moved_comes_back_as_its_joint_s_rest() {
    let (dom, model, assets) = skinned_body();
    // The waist's bone and its binds 0.3 studs along Blender's Z, Roblox's
    // Y, as a move in edit mode makes them; the meshes stay.
    let tree = edited(&dom, model, &assets, |nodes| {
        for mesh in ["LowerTorso", "UpperTorso"] {
            let Value::F64Array(link) = values(cluster(nodes, mesh, "UpperTorso"), "TransformLink")
            else {
                panic!("a matrix is doubles")
            };
            link[13] += 0.3;
        }
        let id = model_id(nodes, "UpperTorso", "LimbNode");
        let bone = section(nodes, "Objects")
            .iter_mut()
            .find(|node| node.name == "Model" && id_of(node) == id)
            .unwrap();
        let translation = super::tree_tests::property(bone, "Lcl Translation");
        let Value::F64(y) = &mut translation.props[5] else {
            panic!("a translation is doubles")
        };
        *y += 0.3;
    });
    assert_waist_raised(&dom, model, &assets, tree, 0.3);
}

#[test]
fn a_take_on_bones_plays_on_the_skin_s_armature_and_comes_back() {
    let (dom, model, assets) = skinned_body_with(Some(swing()));
    // The take's curves move the waist's bone and the tail's.
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    let mut animated: Vec<String> = super::takes_tests::curves_of(&nodes, "Swing")
        .iter()
        .map(|curve| {
            section(&mut nodes, "Objects")
                .iter()
                .find(|node| node.name == "Model" && id_of(node) == curve.model)
                .map(name_of)
                .unwrap()
        })
        .collect();
    animated.sort();
    animated.dedup();
    assert_eq!(animated, ["Tail", "TailTip", "UpperTorso"]);
    let fbx = writer::write(&nodes);
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_skins(&dom, model, &assets, tree, &[], &[]);
}

/// Puts the body's armature at its rest, as its data's Rest Position does,
/// for the export.
const AT_REST: &str = r#"
bpy.data.objects["Body"].data.pose_position = "REST"
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_skinned_body_with_a_take_on_its_bones_comes_back_through_blender() {
    use super::{
        parts_tests::through_blender_with,
        takes_tests::{ON_FRAME_10, through_blender_takes},
    };
    let (dom, model, assets) = skinned_body_with(Some(swing()));
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    for (what, again) in [
        ("default export", super::tree_tests::through_blender(&fbx)),
        (
            "default export on frame 10",
            through_blender_with(&fbx, ON_FRAME_10),
        ),
        ("takes' export", through_blender_takes(&fbx, "")),
        (
            "takes' export on frame 10",
            through_blender_takes(&fbx, ON_FRAME_10),
        ),
        ("export at rest", through_blender_with(&fbx, AT_REST)),
    ] {
        println!("{what}");
        let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
        assert_skins(&dom, model, &assets, tree, &[], &[]);
    }
}

/// Moves the tail's bone a quarter stud up in edit mode, which leaves its
/// tip where it was.
const TAIL_MOVED: &str = r#"
body = bpy.data.objects["Body"]
bpy.context.view_layer.objects.active = body
bpy.ops.object.mode_set(mode="EDIT")
bone = body.data.edit_bones["Tail"]
bone.head.z += 0.25
bone.tail.z += 0.25
bpy.ops.object.mode_set(mode="OBJECT")
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_bone_moved_in_blender_comes_back_moved_with_its_record() {
    let (dom, model, assets) = skinned_body();
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let again = super::parts_tests::through_blender_with(&fbx, TAIL_MOVED);
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let root = tree.roots()[0];
    let tail = super::parts_tests::cframe_of(tree.dom(), root, &["LowerTorso", "Tail"]);
    let was = super::parts_tests::cframe_of(&dom, model, &["LowerTorso", "Tail"]);
    assert!(
        (tail.position.y - was.position.y - 0.25).abs() < 1e-4,
        "{tail:?}"
    );
    assert!((tail.position.x - was.position.x).abs() < 1e-4, "{tail:?}");
    assert!((tail.position.z - was.position.z).abs() < 1e-4, "{tail:?}");
    let file = tree
        .files()
        .iter()
        .find(|file| tree.dom().get_by_ref(file.instance).unwrap().name == "LowerTorso")
        .unwrap();
    let skin = mesh_file::read(&file.bytes).unwrap().skin.unwrap();
    let given = mesh_file::read(&lower_torso_mesh()).unwrap();
    let space = super::native::file_space(
        &given,
        size_of(&dom, model, "LowerTorso").map(|value| value as f32),
    );
    for (bone, was) in skin.bones.iter().zip(&given.skin.as_ref().unwrap().bones) {
        assert_eq!(bone.name, was.name);
        let record = super::native::record_frame(&was.cframe, &space);
        let lift = if bone.name == "Tail" { 0.25 } else { 0.0 };
        for axis in 0..3 {
            let moved = if axis == 1 { lift } else { 0.0 };
            assert!(
                (f64::from(bone.cframe[9 + axis]) - record.position[axis] - moved).abs() < 1e-4,
                "{}: {:?} {:?}",
                bone.name,
                bone.cframe,
                record.position
            );
        }
    }
    assert_skins(&dom, model, &assets, tree, &["LowerTorso"], &[]);
}

/// Moves the waist's bone, the upper torso's, 0.3 studs up in edit mode,
/// which leaves the skinned parts where they were, and exports on frame 10.
const WAIST_RAISED: &str = r#"
body = bpy.data.objects["Body"]
bpy.context.view_layer.objects.active = body
bpy.ops.object.mode_set(mode="EDIT")
bone = body.data.edit_bones["UpperTorso"]
bone.head.z += 0.3
bone.tail.z += 0.3
bpy.ops.object.mode_set(mode="OBJECT")
bpy.context.scene.frame_set(10)
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_skinned_part_s_joint_bone_moved_in_blender_comes_back_as_its_joint_s_rest() {
    let (dom, model, assets) = skinned_body();
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let again = super::parts_tests::through_blender_with(&fbx, WAIST_RAISED);
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    assert_waist_raised(&dom, model, &assets, tree, 0.3);
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_skinned_part_s_joint_bone_moved_in_blender_on_an_animated_body_comes_back() {
    use super::{parts_tests::through_blender_with, takes_tests::through_blender_takes};
    let (dom, model, assets) = skinned_body_with(Some(swing()));
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    for (what, again) in [
        ("takes' export", through_blender_takes(&fbx, WAIST_RAISED)),
        ("default export", through_blender_with(&fbx, WAIST_RAISED)),
    ] {
        println!("{what}");
        let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
        assert_waist_raised(&dom, model, &assets, tree, 0.3);
    }
}

/// Gives the first three vertices of the lower torso wholly to the tail's
/// tip, as painting them does.
const REPAINTED: &str = r#"
mesh = bpy.data.objects["LowerTorso"]
assert mesh.type == "MESH", mesh.type
for group in mesh.vertex_groups:
    group.remove([0, 1, 2])
mesh.vertex_groups["TailTip"].add([0, 1, 2], 1.0, "REPLACE")
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn weights_repainted_in_blender_come_back_as_painted() {
    let (dom, model, assets) = skinned_body();
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let again = super::parts_tests::through_blender_with(&fbx, REPAINTED);
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let file = tree
        .files()
        .iter()
        .find(|file| tree.dom().get_by_ref(file.instance).unwrap().name == "LowerTorso")
        .unwrap();
    let size = size_of(&dom, model, "LowerTorso");
    let back = weights_by_place(&file.bytes, size);
    let given = weights_by_place(&lower_torso_mesh(), size);
    // The first face's three corners, at +X.
    let painted: Vec<[i64; 6]> = [[1, -1, -1], [1, 1, -1], [1, 1, 1]]
        .map(|signs| {
            [0, 1, 2, 3, 4, 5].map(|axis| match axis {
                0..3 => (f64::from(signs[axis]) * size[axis] / 2.0 * 1000.0).round() as i64,
                3 => 1,
                _ => 0,
            })
        })
        .to_vec();
    for (place, weights) in &given {
        if painted.contains(place) {
            assert_eq!(back[place], [("TailTip".to_owned(), 255)], "{place:?}");
        } else {
            assert_eq!(&back[place], weights, "{place:?}");
        }
    }
    assert_skins(&dom, model, &assets, tree, &["LowerTorso"], &[]);
}

/// A skinned mesh Roblox serves of each version that has skins, from
/// `RBX_FBX_MESHES`, a folder of real `.mesh` files by version, each on a
/// `MeshPart` of its own with a `Motor6D` from a root part.
fn real_skinned() -> Option<(WeakDom, Ref, Assets)> {
    let folder = std::env::var("RBX_FBX_MESHES").ok()?;
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Body"),
    );
    let mut assets = Assets::new();
    for version in ["4.00", "4.01", "5.00", "7.00"] {
        let Ok(entries) = std::fs::read_dir(std::path::Path::new(&folder).join(version)) else {
            continue;
        };
        let mut paths: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
        paths.sort();
        let Some((file, bytes)) = paths.iter().find_map(|path| {
            let bytes = std::fs::read(path).ok()?;
            let file = mesh_file::read(&bytes).ok()?;
            file.skin.is_some().then_some((file, bytes))
        }) else {
            continue;
        };
        let offset = assets.0.len() as f32 * 4.0;
        let extent = super::native::file_extent(&file);
        let size = Vector3::new(extent[0] as f32, extent[1] as f32, extent[2] as f32);
        let root = dom.insert(
            model,
            InstanceBuilder::new("Part")
                .with_name(format!("Root{}", version.replace('.', "_")))
                .with_property("CFrame", at([offset, 3.0, 0.0]))
                .with_property("Size", Vector3::new(1.0, 1.0, 1.0)),
        );
        let uri = format!("rbxassetid://{}", 900 + assets.0.len());
        let part = dom.insert(
            model,
            InstanceBuilder::new("MeshPart")
                .with_name(format!("Real{}", version.replace('.', "_")))
                .with_property("CFrame", turned([offset, 2.0, 0.0], 20.0))
                .with_property("Size", size)
                .with_property("InitialSize", size)
                .with_property("MeshContent", Content::from_uri(uri.as_str()))
                .with_property("HasSkinnedMesh", true),
        );
        dom.insert(
            part,
            InstanceBuilder::new("Motor6D")
                .with_name("Joint")
                .with_property("Part0", root)
                .with_property("Part1", part)
                .with_property("C0", at([0.0, -1.0, 0.0]))
                .with_property("C1", turned([0.0; 3], -20.0)),
        );
        assets.0.insert(AssetKey::Uri(uri), bytes);
    }
    if assets.0.is_empty() {
        return None;
    }
    let (dom, model) = as_read(&dom, model);
    Some((dom, model, assets))
}

#[test]
#[ignore = "needs RBX_FBX_MESHES, a folder of real .mesh files by version, and Blender 5.3"]
fn real_skinned_meshes_come_back_unchanged_through_blender() {
    let (dom, model, assets) = real_skinned().expect("RBX_FBX_MESHES has skinned meshes");
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let count = assets.0.len();
    for fbx in [fbx.clone(), super::tree_tests::through_blender(&fbx)] {
        let mut tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        assert_eq!(tree.files().len(), count);
        let mut fills = Vec::new();
        for file in tree.files() {
            let part = tree.dom().get_by_ref(file.instance).unwrap();
            assert!(file.is_unchanged, "{}", part.name);
            let given = &assets.0[&AssetKey::Uri(file.previous.clone().unwrap())];
            let size = size_of(&dom, model, &part.name);
            assert_eq!(
                weights_by_place(&file.bytes, size),
                weights_by_place(given, size),
                "{}",
                part.name
            );
            fills.push((file.instance, file.previous.clone().unwrap()));
        }
        for (instance, uri) in fills {
            tree.set_content(instance, "MeshContent", &uri);
        }
        let found = differences(&dom, model, tree.dom(), tree.roots()[0]);
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}

fn chunk(name: &str, version: u32, data: &[u8]) -> Vec<u8> {
    let mut bytes = name.as_bytes().to_vec();
    bytes.resize(8, 0);
    bytes.extend_from_slice(&version.to_le_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
}

/// A skinned 4.00 file as a 6.00 file of chunks, as Roblox's chunked files
/// lay it out, with a `FACS` chunk, a dynamic head's face poses, after it.
fn with_facs(written: &[u8]) -> Vec<u8> {
    let header = &written[13..];
    let read_u32 = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap()) as usize;
    let vertex_count = read_u32(4);
    let face_count = read_u32(8);
    let bone_count = usize::from(u16::from_le_bytes([header[14], header[15]]));
    let names_len = read_u32(16);
    let subset_count = usize::from(u16::from_le_bytes([header[20], header[21]]));
    let mut at = 24;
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
    let mut bytes = b"version 6.00\n".to_vec();
    bytes.extend(chunk("COREMESH", 1, &core));
    bytes.extend(chunk("LODS", 1, &lods));
    bytes.extend(chunk("SKINNING", 1, &skinning));
    bytes.extend(chunk("FACS", 1, &[0; 16]));
    bytes
}

#[test]
fn a_skinned_mesh_with_facs_data_is_marked_and_kept_while_unchanged() {
    let facs = with_facs(&lower_torso_mesh());
    let file = mesh_file::read(&facs).unwrap();
    assert!(file.has_facs && file.skin.is_some());
    assert!(!mesh_file::read(&lower_torso_mesh()).unwrap().has_facs);

    let (dom, model, mut assets) = skinned_body();
    assets.0.insert(AssetKey::Uri(LOWER.to_owned()), facs);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    // roblox_facs on the lower torso's mesh alone.
    let nodes = super::reader::read(&fbx).unwrap();
    let objects = super::scene::read_objects(&nodes).unwrap().objects;
    let marked: Vec<&str> = objects
        .iter()
        .filter(|object| {
            object.properties.iter().any(|property| {
                property.name == super::skins::FACS
                    && matches!(
                        property.values.first(),
                        Some(super::reader::Property::I32(1))
                    )
            })
        })
        .map(|object| object.name.as_str())
        .collect();
    assert_eq!(marked, ["LowerTorso"]);

    // Unchanged, its file, FACS data and all, is kept.
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_skins(&dom, model, &assets, tree, &[], &[]);

    // Its weights edited, it is a new file, which has none (and the reader
    // warns of the face's poses dropped).
    let tree = edited(&dom, model, &assets, |nodes| {
        let tail = cluster(nodes, "LowerTorso", "Tail");
        let Value::F64Array(weights) = values(tail, "Weights") else {
            panic!("a cluster's weights are doubles")
        };
        weights[0] = 0.0;
    });
    let file = tree
        .files()
        .iter()
        .find(|file| tree.dom().get_by_ref(file.instance).unwrap().name == "LowerTorso")
        .unwrap();
    assert!(!file.is_unchanged);
    assert!(!mesh_file::read(&file.bytes).unwrap().has_facs);
}

/// The turn from `was` to `now`, in `was`'s own space: its offset and its
/// angle in radians.
fn turn_between(was: &CFrame, now: &CFrame) -> ([f64; 3], f64) {
    let turn = super::model::frame_of(was)
        .inverse()
        .mul(&super::model::frame_of(now));
    let rotation = &turn.rotation;
    let trace = rotation[0][0] + rotation[1][1] + rotation[2][2];
    (turn.position, ((trace - 1.0) / 2.0).clamp(-1.0, 1.0).acos())
}

fn cframe_named(dom: &WeakDom, root: Ref, path: &[&str], name: &str) -> CFrame {
    let instance = super::tree_tests::child(dom, root, path);
    match dom
        .get_by_ref(instance)
        .unwrap()
        .properties
        .get(&name.into())
    {
        Some(Variant::CFrame(cframe)) => *cframe,
        other => panic!("{path:?}.{name} is {other:?}"),
    }
}

/// That the skinned body, exported with its waist's bone and its tail's
/// turned half a radian and no take, comes back as the posed export rule
/// says: the waist's pose its C0's rest, the tail `Bone` at its pose, and
/// both skins as they were, as their binds are.
fn assert_posed(dom: &WeakDom, model: Ref, tree: Tree) {
    let root = tree.roots()[0];
    let waist = ["UpperTorso", "Waist"];
    let (offset, angle) = turn_between(
        &cframe_named(dom, model, &waist, "C0"),
        &cframe_named(tree.dom(), root, &waist, "C0"),
    );
    assert!(offset.iter().all(|value| value.abs() < 1e-5), "{offset:?}");
    assert!((angle - 0.5).abs() < 1e-4, "{angle}");
    assert!(super::parts_tests::near(
        &cframe_named(tree.dom(), root, &waist, "C1"),
        &cframe_named(dom, model, &waist, "C1")
    ));
    let cframe_of = super::parts_tests::cframe_of;
    for path in [&["UpperTorso"][..], &["Badge"]] {
        assert!(
            !super::parts_tests::near(
                &cframe_of(tree.dom(), root, path),
                &cframe_of(dom, model, path)
            ),
            "{path:?}"
        );
    }
    for path in [
        &["LowerTorso"][..],
        &["HumanoidRootPart"],
        &["LowerTorso", "Tail", "TailTip"],
    ] {
        assert!(
            super::parts_tests::near(
                &cframe_of(tree.dom(), root, path),
                &cframe_of(dom, model, path)
            ),
            "{path:?}"
        );
    }
    let held = super::model::frame_of(&cframe_of(tree.dom(), root, &["LowerTorso"]))
        .mul(&super::model::frame_of(&cframe_named(
            tree.dom(),
            root,
            &waist,
            "C0",
        )))
        .mul(&super::model::frame_of(&cframe_named(tree.dom(), root, &waist, "C1")).inverse());
    assert!(super::parts_tests::near(
        &super::to_model::cframe(&held),
        &cframe_of(tree.dom(), root, &["UpperTorso"])
    ));
    let tail = ["LowerTorso", "Tail"];
    let (offset, angle) = turn_between(
        &cframe_of(dom, model, &tail),
        &cframe_of(tree.dom(), root, &tail),
    );
    assert!(offset.iter().all(|value| value.abs() < 1e-5), "{offset:?}");
    assert!((angle - 0.5).abs() < 1e-4, "{angle}");
    assert_skins(
        dom,
        model,
        &assets_of_body(),
        tree,
        &[],
        &["UpperTorso", "Badge", "LowerTorso"],
    );
}

fn assets_of_body() -> Assets {
    skinned_body().2
}

#[test]
fn a_skinned_body_exported_posed_comes_back_as_posed_exports_do() {
    let (dom, model, assets) = skinned_body();
    let tree = edited(&dom, model, &assets, |nodes| {
        for name in ["UpperTorso", "Tail"] {
            let id = model_id(nodes, name, "LimbNode");
            let bone = section(nodes, "Objects")
                .iter_mut()
                .find(|node| node.name == "Model" && id_of(node) == id)
                .unwrap();
            let rotation = super::tree_tests::property(bone, "Lcl Rotation");
            let Value::F64(x) = &mut rotation.props[4] else {
                panic!("a rotation is doubles")
            };
            *x += 0.5f64.to_degrees();
        }
    });
    assert_posed(&dom, model, tree);
}

/// Poses the waist's bone and the tail's, half a radian each, for the
/// export, which has no take.
const POSED: &str = r#"
body = bpy.data.objects["Body"]
for name in ["UpperTorso", "Tail"]:
    body.pose.bones[name].rotation_mode = "XYZ"
    body.pose.bones[name].rotation_euler = (0.5, 0.0, 0.0)
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_skinned_body_exported_posed_from_blender_comes_back_as_posed_exports_do() {
    let (dom, model, assets) = skinned_body();
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let again = super::parts_tests::through_blender_with(&fbx, POSED);
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    assert_posed(&dom, model, tree);
}

/// The skinned body with its joints `AnimationConstraint`s.
fn skinned_body_of_constraints(sequence: Option<InstanceBuilder>) -> (WeakDom, Ref, Assets) {
    let (dom, model, assets) = skinned_body_with(sequence);
    let (dom, model) =
        super::animation_constraints_tests::with_animation_constraints(&dom, model, None);
    (dom, model, assets)
}

/// That the body of `AnimationConstraint`s came back from an edit as the
/// body of `Motor6D`s did from the same: each joint's attachments at the
/// other's `C0` and `C1`, the parts and `Bone`s where it has them, the skins
/// as `assert_skins` checks them and the joints holding their parts.
fn assert_constraints_like_motors(
    dom: &WeakDom,
    model: Ref,
    assets: &Assets,
    motors: &Tree,
    tree: Tree,
) {
    use super::animation_constraints_tests::{assert_held, attachments, frames};
    let (motor_dom, motor_root) = (motors.dom(), motors.roots()[0]);
    let root = tree.roots()[0];
    for (joint, part) in [("Root", "LowerTorso"), ("Waist", "UpperTorso")] {
        let wanted = frames(motor_dom, motor_root, part, joint);
        let found = attachments(tree.dom(), root, part, joint);
        for (found, wanted) in found.iter().zip(&wanted) {
            assert!(
                super::parts_tests::near(found, wanted),
                "{joint}: {found:?}, not {wanted:?}"
            );
        }
    }
    let cframe_of = super::parts_tests::cframe_of;
    for path in [
        &["HumanoidRootPart"][..],
        &["LowerTorso"],
        &["UpperTorso"],
        &["Badge"],
        &["LowerTorso", "Tail"],
        &["LowerTorso", "Tail", "TailTip"],
    ] {
        let (found, wanted) = (
            cframe_of(tree.dom(), root, path),
            cframe_of(motor_dom, motor_root, path),
        );
        assert!(
            super::parts_tests::near(&found, &wanted),
            "{path:?}: {found:?}, not {wanted:?}"
        );
    }
    assert_held(tree.dom(), root, "skinned");
    assert_skins(
        dom,
        model,
        assets,
        tree,
        &[],
        &["UpperTorso", "Badge", "LowerTorso"],
    );
}

#[test]
fn a_skinned_body_of_animation_constraints_comes_back_as_it_went_in() {
    let (dom, model, assets) = skinned_body_of_constraints(Some(swing()));
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_skins(&dom, model, &assets, tree, &[], &[]);
}

/// The waist's bone and its binds raised 0.3 studs, as a move in edit mode
/// makes them.
fn raise_waist(nodes: &mut [Node]) {
    for mesh in ["LowerTorso", "UpperTorso"] {
        let Value::F64Array(link) = values(cluster(nodes, mesh, "UpperTorso"), "TransformLink")
        else {
            panic!("a matrix is doubles")
        };
        link[13] += 0.3;
    }
    let id = model_id(nodes, "UpperTorso", "LimbNode");
    let bone = section(nodes, "Objects")
        .iter_mut()
        .find(|node| node.name == "Model" && id_of(node) == id)
        .unwrap();
    let translation = super::tree_tests::property(bone, "Lcl Translation");
    let Value::F64(y) = &mut translation.props[5] else {
        panic!("a translation is doubles")
    };
    *y += 0.3;
}

/// The waist's bone and the tail's turned half a radian, as an export made
/// posed writes them.
fn pose_waist(nodes: &mut [Node]) {
    for name in ["UpperTorso", "Tail"] {
        let id = model_id(nodes, name, "LimbNode");
        let bone = section(nodes, "Objects")
            .iter_mut()
            .find(|node| node.name == "Model" && id_of(node) == id)
            .unwrap();
        let rotation = super::tree_tests::property(bone, "Lcl Rotation");
        let Value::F64(x) = &mut rotation.props[4] else {
            panic!("a rotation is doubles")
        };
        *x += 0.5f64.to_degrees();
    }
}

#[test]
fn a_skinned_part_s_animation_constraint_bone_moved_or_posed_comes_back_as_a_motor6d_s() {
    let (motors, motors_model, motor_assets) = skinned_body();
    let (dom, model, assets) = skinned_body_of_constraints(None);
    for edit in [raise_waist as fn(&mut [Node]), pose_waist] {
        let expected = edited(&motors, motors_model, &motor_assets, |nodes| edit(nodes));
        let tree = edited(&dom, model, &assets, |nodes| edit(nodes));
        assert_constraints_like_motors(&dom, model, &assets, &expected, tree);
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_skinned_body_of_animation_constraints_comes_back_through_blender_edited_or_not() {
    use super::{parts_tests::through_blender_with, takes_tests::through_blender_takes};
    let (motors, motors_model, motor_assets) = skinned_body_with(Some(swing()));
    let motors_fbx = tree_to_fbx(&motors, &[motors_model], &motor_assets).unwrap();
    let (dom, model, assets) = skinned_body_of_constraints(Some(swing()));
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    for (what, script) in [
        ("unedited", ""),
        ("unedited on frame 10", super::takes_tests::ON_FRAME_10),
        ("waist raised", WAIST_RAISED),
    ] {
        for (export, trip) in [
            (
                "default export",
                through_blender_with as fn(&[u8], &str) -> Vec<u8>,
            ),
            ("takes' export", through_blender_takes),
        ] {
            println!("{what}, {export}");
            let tree = fbx_to_tree(&trip(&fbx, script), &BTreeMap::new(), "unused").unwrap();
            if script.is_empty() || script == super::takes_tests::ON_FRAME_10 {
                assert_skins(&dom, model, &assets, tree, &[], &[]);
                continue;
            }
            let expected =
                fbx_to_tree(&trip(&motors_fbx, script), &BTreeMap::new(), "unused").unwrap();
            assert_constraints_like_motors(&dom, model, &assets, &expected, tree);
        }
    }
    // The posed export is made of the bodies with no take.
    let (motors_bare, motors_bare_model, _) = skinned_body();
    let motors_bare_fbx = tree_to_fbx(&motors_bare, &[motors_bare_model], &motor_assets).unwrap();
    let expected = fbx_to_tree(
        &through_blender_with(&motors_bare_fbx, POSED),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    let (bare, bare_model, _) = skinned_body_of_constraints(None);
    let bare_fbx = tree_to_fbx(&bare, &[bare_model], &assets).unwrap();
    let tree = fbx_to_tree(
        &through_blender_with(&bare_fbx, POSED),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    assert_constraints_like_motors(&bare, bare_model, &assets, &expected, tree);
}
