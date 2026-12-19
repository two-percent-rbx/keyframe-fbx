//! A tree's `KeyframeSequence`s as takes (`docs/mapping.md`, Animations;
//! slice 5): the names, the matching of takes to empties, the stored
//! sequence against a new fit, and round trips, through Blender too.

use super::{
    Assets, compare_models, export, fbx_to_tree,
    generated_tests::{Capture, warnings_about},
    generic, model, reader, scene,
    takes::{self, escape, id_of, is_cut, is_named_through_blender, sequence_name, unescape},
    tree_tests::{bundled, child, differences},
    tree_to_fbx,
    writer::{self, Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{Attributes, CFrame, Enum, Matrix3, Ref, Variant, Vector3},
};
use std::collections::BTreeMap;

pub(super) fn turned_x(radians: f32) -> CFrame {
    let (sine, cosine) = radians.sin_cos();
    CFrame::new(
        Vector3::new(0.0, 0.0, 0.0),
        Matrix3 {
            x: Vector3::new(1.0, 0.0, 0.0),
            y: Vector3::new(0.0, cosine, -sine),
            z: Vector3::new(0.0, sine, cosine),
        },
    )
}

pub(super) fn pose(name: &str, cframe: CFrame, weight: f32) -> InstanceBuilder {
    InstanceBuilder::new("Pose")
        .with_name(name)
        .with_property("CFrame", cframe)
        .with_property("Weight", weight)
        .with_property("EasingStyle", Enum::from_u32(0))
        .with_property("EasingDirection", Enum::from_u32(0))
}

/// A sequence on the R15's torso: at each time, the waist and the root
/// turned about X by the two angles.
pub(super) fn sequence(name: &str, keys: &[(f32, f32, f32)]) -> InstanceBuilder {
    sequence_with(name, keys, &|_, keyframe, root| keyframe.with_child(root))
}

/// The sequence, each keyframe made by `make` of its index, the keyframe and
/// its root pose.
fn sequence_with(
    name: &str,
    keys: &[(f32, f32, f32)],
    make: &dyn Fn(usize, InstanceBuilder, InstanceBuilder) -> InstanceBuilder,
) -> InstanceBuilder {
    InstanceBuilder::new("KeyframeSequence")
        .with_name(name)
        .with_property("Loop", true)
        .with_property("Priority", Enum::from_u32(2))
        .with_children(
            keys.iter()
                .enumerate()
                .map(|(index, &(time, root, waist))| {
                    let keyframe = InstanceBuilder::new("Keyframe")
                        .with_name("Keyframe")
                        .with_property("Time", time);
                    let root_pose = pose(
                        "HumanoidRootPart",
                        CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()),
                        0.0,
                    )
                    .with_child(
                        pose("LowerTorso", turned_x(root), 1.0).with_child(pose(
                            "UpperTorso",
                            turned_x(waist),
                            1.0,
                        )),
                    );
                    make(index, keyframe, root_pose)
                }),
        )
}

const WALK: [(f32, f32, f32); 3] = [(0.0, 0.0, 0.0), (0.1, 0.3, -0.2), (0.25, 0.1, 0.4)];
const WAVE: [(f32, f32, f32); 4] = [
    (0.0, 0.0, 0.0),
    (0.05, 0.0, 0.5),
    (0.2, 0.2, 0.9),
    (0.5, 0.0, 0.1),
];

/// The R15 with the sequences under it, as a file gives it: read twice, as
/// `rbx_binary` gives an instance with no `UniqueId` one when it writes it.
pub(super) fn rig(sequences: Vec<InstanceBuilder>) -> (WeakDom, Ref) {
    let mut dom = model::read(include_bytes!("../rigs/R15.rbxmx")).unwrap();
    let model = dom.root().children()[0];
    for sequence in sequences {
        dom.insert(model, sequence);
    }
    let (dom, model) = super::parts_tests::as_read(&dom, model);
    super::parts_tests::as_read(&dom, model)
}

/// A sequence with a marker on its second keyframe, its third named, and an
/// attribute on its first.
fn marked(name: &str) -> InstanceBuilder {
    sequence_with(name, &WAVE, &|index, keyframe, root| {
        let keyframe = keyframe.with_child(root);
        match index {
            0 => {
                let mut attributes = Attributes::new();
                attributes.insert("Step".to_owned(), Variant::Float64(2.0));
                keyframe.with_property("Attributes", attributes)
            }
            1 => keyframe.with_child(
                InstanceBuilder::new("KeyframeMarker")
                    .with_name("Hit")
                    .with_property("Value", "left"),
            ),
            2 => keyframe.with_name("Swing"),
            _ => keyframe,
        }
    })
}

pub(super) fn sequence_named(dom: &WeakDom, root: Ref, name: &str) -> Vec<Ref> {
    dom.get_by_ref(root)
        .unwrap()
        .children()
        .iter()
        .copied()
        .filter(|&child| {
            let child = dom.get_by_ref(child).unwrap();
            child.class == "KeyframeSequence" && child.name == name
        })
        .collect()
}

/// The file's nodes for the tree, edited.
pub(super) fn edited(dom: &WeakDom, root: Ref, edit: impl FnOnce(&mut Vec<Node>)) -> super::Tree {
    let mut nodes = generic::nodes(dom, &[root], bundled()).unwrap();
    edit(&mut nodes);
    fbx_to_tree(&writer::write(&nodes), &BTreeMap::new(), "unused").unwrap()
}

pub(super) fn objects(nodes: &mut [Node]) -> &mut Node {
    nodes
        .iter_mut()
        .find(|node| node.name == "Objects")
        .unwrap()
}

pub(super) fn stack_name(node: &Node) -> String {
    match &node.props[1] {
        Value::String(bytes) => {
            String::from_utf8_lossy(bytes.split(|&byte| byte == 0).next().unwrap()).into_owned()
        }
        _ => panic!("a stack has a name"),
    }
}

pub(super) fn take_names(fbx: &[u8]) -> Vec<String> {
    let nodes = reader::read(fbx).unwrap();
    let objects = nodes.iter().find(|node| node.name == "Objects").unwrap();
    let mut names: Vec<String> = objects
        .children_named("AnimationStack")
        .map(|node| {
            let name = node.props[1].as_bytes().unwrap();
            String::from_utf8_lossy(name.split(|&byte| byte == 0).next().unwrap()).into_owned()
        })
        .collect();
    names.sort();
    names
}

fn rename_take(nodes: &mut [Node], from: &str, to: &str) {
    let stack = objects(nodes)
        .children
        .iter_mut()
        .find(|node| node.name == "AnimationStack" && stack_name(node) == from)
        .unwrap_or_else(|| panic!("no take {from}"));
    stack.props[1] = export::object_name(to, "AnimStack");
}

/// Moves the middle key of each curve of the take by `by`.
fn move_keys(nodes: &mut [Node], take: &str, by: f32) {
    move_key(nodes, take, &|count| count / 2, by);
}

/// Moves the key `at` gives of each curve of the take, of its count of
/// keys, by `by`.
pub(super) fn move_key(nodes: &mut [Node], take: &str, at: &dyn Fn(usize) -> usize, by: f32) {
    let curves: Vec<i64> = curves_of(nodes, take)
        .into_iter()
        .flat_map(|animated| animated.curves.into_iter().map(|(_, curve)| curve))
        .collect();
    assert!(!curves.is_empty());
    for node in &mut objects(nodes).children {
        if node.name == "AnimationCurve" && curves.contains(&object_id(node)) {
            let values = node
                .children
                .iter_mut()
                .find(|child| child.name == "KeyValueFloat")
                .unwrap();
            if let Value::F32Array(values) = &mut values.props[0] {
                let key = at(values.len());
                values[key] += by;
            }
        }
    }
}

/// A curve node of a take.
pub(super) struct Animated {
    /// The model it animates, by id.
    pub(super) model: i64,
    /// The property it animates, as `Lcl Rotation`.
    pub(super) property: String,
    /// Its curves, by id, with the axis each is on.
    pub(super) curves: Vec<(usize, i64)>,
}

/// Each curve node of the take.
pub(super) fn curves_of(nodes: &[Node], take: &str) -> Vec<Animated> {
    let all = &nodes
        .iter()
        .find(|node| node.name == "Objects")
        .unwrap()
        .children;
    let stack = all
        .iter()
        .find(|node| node.name == "AnimationStack" && stack_name(node) == take)
        .map(object_id)
        .unwrap_or_else(|| panic!("no take {take}"));
    let links: Vec<(i64, i64, Option<String>)> = nodes
        .iter()
        .find(|node| node.name == "Connections")
        .unwrap()
        .children
        .iter()
        .map(|c| match (&c.props[1], &c.props[2]) {
            (Value::I64(child), Value::I64(parent)) => (
                *child,
                *parent,
                c.props.get(3).map(|property| match property {
                    Value::String(bytes) => String::from_utf8_lossy(bytes).into_owned(),
                    _ => panic!("a connection's property is a string"),
                }),
            ),
            _ => panic!("a connection has ids"),
        })
        .collect();
    let children_of = |parent: i64| -> Vec<(i64, Option<String>)> {
        links
            .iter()
            .filter(|(_, p, _)| *p == parent)
            .map(|(c, _, property)| (*c, property.clone()))
            .collect()
    };
    children_of(stack)
        .into_iter()
        .flat_map(|(layer, _)| children_of(layer))
        .map(|(curve_node, _)| {
            let (model, property) = links
                .iter()
                .find(|(child, _, property)| *child == curve_node && property.is_some())
                .map(|(_, parent, property)| (*parent, property.clone().unwrap()))
                .unwrap();
            let curves = children_of(curve_node)
                .into_iter()
                .map(|(curve, axis)| {
                    let axis = match axis.as_deref() {
                        Some("d|X") => 0,
                        Some("d|Y") => 1,
                        Some("d|Z") => 2,
                        other => panic!("a curve on {other:?}"),
                    };
                    (axis, curve)
                })
                .collect();
            Animated {
                model,
                property,
                curves,
            }
        })
        .collect()
}

/// Sets the static `Lcl` values of each bone the take moves to its curves'
/// values at their key `key`, as Blender writes them with the scene on a
/// frame of the take's.
pub(super) fn pose_at_key(nodes: &mut [Node], take: &str, key: usize) {
    let animated = curves_of(nodes, take);
    let value_of = |nodes: &[Node], curve: i64| -> f64 {
        let node = nodes
            .iter()
            .find(|node| node.name == "Objects")
            .unwrap()
            .children
            .iter()
            .find(|node| node.name == "AnimationCurve" && object_id(node) == curve)
            .unwrap();
        let values = node
            .children
            .iter()
            .find(|child| child.name == "KeyValueFloat")
            .unwrap();
        match &values.props[0] {
            Value::F32Array(values) => f64::from(values[key]),
            _ => panic!("a curve's values are f32"),
        }
    };
    let mut posed = 0;
    for Animated {
        model,
        property,
        curves,
    } in animated
    {
        let values: Vec<(usize, f64)> = curves
            .iter()
            .map(|&(axis, curve)| (axis, value_of(nodes, curve)))
            .collect();
        let node = objects(nodes)
            .children
            .iter_mut()
            .find(|node| node.name == "Model" && object_id(node) == model)
            .unwrap();
        let p = super::tree_tests::property(node, &property);
        for (axis, value) in values {
            p.props[4 + axis] = Value::F64(value);
        }
        posed += 1;
    }
    assert!(posed > 0, "the take {take} moves no bone");
}

pub(super) fn assert_same(expected: &WeakDom, root: Ref, tree: &super::Tree) {
    let found = differences(expected, root, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "{}", found.join("\n"));
    let compared = compare_models(expected, root, tree.dom(), tree.roots()[0]);
    assert!(compared.is_match(), "{:?}", compared.differences);
}

/// Two R15s in a folder, `R15` with Walk and Bend and `Other` with Idle,
/// as a file gives them.
fn pair() -> (WeakDom, Ref) {
    let mut dom = model::read(include_bytes!("../rigs/R15.rbxmx")).unwrap();
    let model = dom.root().children()[0];
    let mut copy = model::read(include_bytes!("../rigs/R15.rbxmx")).unwrap();
    let other = copy.root().children()[0];
    copy.get_by_ref_mut(other).unwrap().name = "Other".to_owned();
    let folder = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Folder").with_name("Pair"),
    );
    dom.transfer_within(model, folder);
    copy.transfer(other, &mut dom, folder);
    dom.insert(model, sequence("Walk", &WALK));
    dom.insert(model, marked("Bend"));
    dom.insert(
        other,
        sequence("Idle", &[(0.0, 0.0, 0.0), (0.3, 0.0, 0.6), (0.6, 0.0, 0.0)]),
    );
    let (dom, folder) = super::parts_tests::as_read(&dom, folder);
    super::parts_tests::as_read(&dom, folder)
}

pub(super) fn object_id(node: &Node) -> i64 {
    match node.props[0] {
        Value::I64(id) => id,
        _ => panic!("an object has an id"),
    }
}

pub(super) fn connections(nodes: &mut [Node]) -> &mut Node {
    nodes
        .iter_mut()
        .find(|node| node.name == "Connections")
        .unwrap()
}

/// What Blender's exporter writes of the take's action on the armature
/// `onto`: a copy of the take named `name`, on the bones of `onto` of the
/// names of those it moves.
pub(super) fn copy_take(nodes: &mut [Node], take: &str, onto: &str, name: &str) {
    let links: Vec<(i64, i64, Option<Vec<u8>>)> = connections(nodes)
        .children
        .iter()
        .map(|c| match (&c.props[1], &c.props[2]) {
            (Value::I64(child), Value::I64(parent)) => (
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
    let all = objects(nodes).children.clone();
    let by_id = |id: i64| all.iter().find(|node| object_id(node) == id);
    let model_name = |node: &Node| match &node.props[1] {
        Value::String(bytes) => {
            String::from_utf8_lossy(bytes.split(|&byte| byte == 0).next().unwrap()).into_owned()
        }
        _ => panic!("a model has a name"),
    };
    let parent_of = |id: i64| {
        links
            .iter()
            .find(|(child, parent, property)| {
                *child == id
                    && property.is_none()
                    && by_id(*parent).is_some_and(|node| node.name == "Model")
            })
            .map(|link| link.1)
    };
    // The bones under the armature `onto`, by name.
    let under_onto = |mut id: i64| {
        while let Some(parent) = parent_of(id) {
            if model_name(by_id(parent).unwrap()) == onto {
                return true;
            }
            id = parent;
        }
        false
    };
    let bones: Vec<(String, i64)> = all
        .iter()
        .filter(|node| node.name == "Model" && under_onto(object_id(node)))
        .map(|node| (model_name(node), object_id(node)))
        .collect();
    let stack = all
        .iter()
        .find(|node| node.name == "AnimationStack" && stack_name(node) == take)
        .unwrap();
    let mut next = 1 << 40;
    let mut new_id = || {
        next += 1;
        next
    };
    let mut added = Vec::new();
    let mut added_links = Vec::new();
    let mut copy_of = |node: &Node, id: i64| {
        let mut copy = node.clone();
        copy.props[0] = Value::I64(id);
        added.push(copy);
    };
    let new_stack = new_id();
    let mut stack_copy = stack.clone();
    stack_copy.props[1] = export::object_name(name, "AnimStack");
    stack_copy.props[0] = Value::I64(new_stack);
    let children_of = |parent: i64| -> Vec<(i64, Option<Vec<u8>>)> {
        links
            .iter()
            .filter(|(_, p, _)| *p == parent)
            .map(|(c, _, property)| (*c, property.clone()))
            .collect()
    };
    for (layer, _) in children_of(object_id(stack)) {
        let new_layer = new_id();
        copy_of(by_id(layer).unwrap(), new_layer);
        added_links.push((new_layer, new_stack, None));
        for (curve_node, _) in children_of(layer) {
            let new_node = new_id();
            copy_of(by_id(curve_node).unwrap(), new_node);
            added_links.push((new_node, new_layer, None));
            for (curve, property) in children_of(curve_node) {
                let new_curve = new_id();
                copy_of(by_id(curve).unwrap(), new_curve);
                added_links.push((new_curve, new_node, property));
            }
            let (bone, property) = links
                .iter()
                .find(|(child, _, property)| *child == curve_node && property.is_some())
                .map(|(_, parent, property)| (*parent, property.clone()))
                .unwrap();
            let bone_name = model_name(by_id(bone).unwrap());
            let onto_bone = bones.iter().find(|(name, _)| *name == bone_name).unwrap().1;
            added_links.push((new_node, onto_bone, property));
        }
    }
    added.push(stack_copy);
    objects(nodes).children.extend(added);
    for (child, parent, property) in added_links {
        let mut props = vec![
            Value::from(if property.is_some() { "OP" } else { "OO" }),
            child.into(),
            parent.into(),
        ];
        props.extend(property.map(Value::String));
        connections(nodes).children.push(Node::new("C", props));
    }
}

/// Blender's `bake_anim_simplify_factor` 1 on every curve of the file
/// (`fbx_utils.py`'s `simplify`): a key is kept where it differs enough from
/// a key beside it, or from the last key kept, and the first and the last
/// are kept as `bake_anim_force_startend_keying` keeps them.
pub(super) fn simplify(nodes: &mut [Node]) {
    let is_different = |a: f32, b: f32| {
        let (a, b) = (f64::from(a), f64::from(b));
        (a - b).abs() > 0.001 * (a.abs() + b.abs()).max(0.1)
    };
    let mut dropped = 0;
    for node in &mut objects(nodes).children {
        if node.name != "AnimationCurve" {
            continue;
        }
        let child = |node: &mut Node, name: &str| -> usize {
            node.children
                .iter()
                .position(|child| child.name == name)
                .unwrap()
        };
        let (times_at, values_at, count_at) = (
            child(node, "KeyTime"),
            child(node, "KeyValueFloat"),
            child(node, "KeyAttrRefCount"),
        );
        let (Value::I64Array(times), Value::F32Array(values)) = (
            node.children[times_at].props[0].clone(),
            node.children[values_at].props[0].clone(),
        ) else {
            panic!("a curve has keys");
        };
        let last = values.len() - 1;
        let mut is_kept = vec![false; values.len()];
        for at in 1..=last {
            if is_different(values[at - 1], values[at]) {
                is_kept[at - 1] = true;
                is_kept[at] = true;
            }
        }
        let mut kept_value = values[0];
        for at in 1..=last {
            if is_kept[at] {
                kept_value = values[at];
            } else if is_different(kept_value, values[at]) {
                is_kept[at] = true;
                kept_value = values[at];
            }
        }
        is_kept[0] = true;
        is_kept[last] = true;
        let kept: Vec<usize> = (0..=last).filter(|&at| is_kept[at]).collect();
        dropped += values.len() - kept.len();
        node.children[times_at].props[0] =
            Value::I64Array(kept.iter().map(|&at| times[at]).collect());
        node.children[values_at].props[0] =
            Value::F32Array(kept.iter().map(|&at| values[at]).collect());
        node.children[count_at].props[0] = Value::I32Array(vec![kept.len() as i32]);
    }
    assert!(dropped > 0, "Blender would drop no key");
}

/// A sequence turning slowly, near a quarter turn and eased, as much of a
/// real clip does, so that Blender's default export drops frames from it.
fn slow(name: &str) -> InstanceBuilder {
    let eased = |name: &str, radians: f32| {
        pose(name, turned_x(radians), 1.0).with_property("EasingStyle", Enum::from_u32(3))
    };
    InstanceBuilder::new("KeyframeSequence")
        .with_name(name)
        .with_property("Loop", true)
        .with_property("Priority", Enum::from_u32(2))
        .with_children([(0.0, 1.2, 1.4), (0.5, 1.21, 1.43), (1.0, 1.23, 1.41)].map(
            |(time, root, waist): (f32, f32, f32)| {
                InstanceBuilder::new("Keyframe")
                    .with_name("Keyframe")
                    .with_property("Time", time)
                    .with_child(
                        pose(
                            "HumanoidRootPart",
                            CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()),
                            0.0,
                        )
                        .with_child(
                            eased("LowerTorso", root).with_child(eased("UpperTorso", waist)),
                        ),
                    )
            },
        ))
}

#[test]
fn a_take_name_escapes_and_reads_back() {
    assert_eq!(escape("Combo#7"), "Combo%237");
    assert_eq!(escape("100%|done"), "100%25%7Cdone");
    assert_eq!(unescape("100%25%7Cdone"), "100%|done");
    assert_eq!(unescape(&escape("a%23b#c|d%")), "a%23b#c|d%");
    assert_eq!(sequence_name("Rig|Rig|Combo%237#12"), "Combo#7");
    assert_eq!(id_of("Rig|Rig|Combo%237#12"), Some(12));
    // A sequence named `Combo#7` is no id.
    assert_eq!(id_of("Combo%237"), None);
    // Only digits follow the `#`.
    assert_eq!(id_of("Rig|Run#12a"), None);
    assert_eq!(id_of("Rig|Run#"), None);
}

#[test]
fn a_cut_name_is_read_for_no_id() {
    let whole = "Hero_Character_Rig|Hero_Character_Rig|Hero_Character_Rig|Run#12";
    let cut = super::names::import_cut(whole.as_bytes());
    assert!(is_cut(&cut));
    let exported = format!("Hero_Character_Rig|Hero_Character_Rig|{cut}");
    assert!(is_cut(&exported));
    // A cut can fall in the id, `#1` of `#12`, which isn't read as 1.
    assert!(is_cut("Rig|Rig|Run#1_a1b2c3d"));
    assert_eq!(id_of("Rig|Rig|Run#1_a1b2c3d"), None);
    assert!(!is_cut("Rig|Run#12"));
    assert!(!is_cut("Rig|Run_a1b2c3d#12"));
    // Past 55 bytes before the hash, it isn't Blender's cut.
    assert!(!is_cut(&format!("{}_a1b2c3d", "x".repeat(56))));
}

#[test]
fn the_replay_of_blender_s_naming_gives_the_names_blender_gave() {
    // Run in Blender 5.3 (docs/mapping.md, The Blender round trip): `Run#12`
    // on `Hero_Character_Rig` comes back whole from two trips, 82 bytes, and
    // is cut on the third import.
    let armature = "Hero_Character_Rig";
    let two = format!("{armature}|{armature}|{armature}|{armature}|Run#12");
    assert_eq!(two.len(), 82);
    assert!(is_named_through_blender("Run#12", armature, &two));
    let cut = super::names::import_cut(two.as_bytes());
    let three = format!("{armature}|{armature}|{cut}");
    assert!(is_named_through_blender("Run#12", armature, &three));
    assert!(is_named_through_blender("Run#12", armature, "Run#12"));
    assert!(!is_named_through_blender("Run#12", "Other", &two));
    assert!(!is_named_through_blender("Run#13", armature, &two));
}

#[test]
fn several_sequences_come_back_whole() {
    let (dom, model) = rig(vec![
        sequence("Walk", &WALK),
        marked("Wave"),
        sequence("Combo", &WALK),
        sequence("Combo", &WAVE),
    ]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let names = take_names(&fbx);
    assert_eq!(names.len(), 4);
    assert!(names.contains(&"Walk".to_owned()) && names.contains(&"Wave".to_owned()));
    assert_eq!(
        names
            .iter()
            .filter(|name| name.starts_with("Combo#"))
            .count(),
        2
    );
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
    // The bytes again.
    assert_eq!(fbx, tree_to_fbx(&dom, &[model], &Assets::new()).unwrap());
}

/// Each `AnimationLayer` record of a file's bytes, as its end offset, where
/// its properties end, and its children read.
fn layer_records(fbx: &[u8]) -> Vec<(usize, usize)> {
    let name = b"\x0eAnimationLayer";
    (0..fbx.len() - name.len())
        .filter(|&at| at >= 12 && &fbx[at..at + name.len()] == name)
        .map(|at| {
            let start = at - 12;
            let word = |offset: usize| {
                u32::from_le_bytes(fbx[start + offset..start + offset + 4].try_into().unwrap())
                    as usize
            };
            (word(0), at + name.len() + word(8))
        })
        .collect()
}

#[test]
fn a_take_s_layer_ends_in_an_empty_block_as_blender_writes_it() {
    // Studio's 3D Importer finds no animation timeline in a file whose
    // AnimationLayer has no block.
    let (dom, model) = rig(vec![
        sequence("Walk", &WALK),
        sequence("Run", &[(0.0, 0.0, 0.0), (0.5, 0.4, 0.1)]),
    ]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let layers = layer_records(&fbx);
    assert_eq!(layers.len(), 2);
    for (end, props_end) in layers {
        assert_eq!(end, props_end + 13);
        assert!(fbx[props_end..end].iter().all(|&byte| byte == 0));
    }
    let nodes = reader::read(&fbx).unwrap();
    let objects = nodes.iter().find(|node| node.name == "Objects").unwrap();
    assert!(
        objects
            .children_named("AnimationLayer")
            .all(|layer| layer.children.is_empty())
    );
}

#[test]
fn a_take_plays_its_sequence_as_the_clip_rules_read_it() {
    let (dom, model) = rig(vec![sequence("Walk", &WALK)]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = reader::read(&fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    let file_objects = nodes.iter().find(|node| node.name == "Objects").unwrap();
    let layer = file_objects
        .children_named("AnimationLayer")
        .next()
        .unwrap()
        .props[0]
        .as_i64()
        .unwrap();
    let armature = objects
        .objects
        .iter()
        .find(|object| object.name == "R15")
        .unwrap()
        .id;
    let scene = scene::read_filtered(
        &nodes,
        Some(&scene::Take {
            layers: &[layer],
            armature,
        }),
    )
    .unwrap();
    assert_eq!(scene.fps, 60.0);
    let animated: Vec<&str> = scene
        .bones
        .iter()
        .filter(|bone| bone.is_animated())
        .map(|bone| bone.name.as_str())
        .collect();
    assert_eq!(animated, ["LowerTorso", "UpperTorso"]);
}

#[test]
fn a_sequence_that_can_t_be_a_take_is_generic() {
    let odd = sequence_with("Odd", &WALK, &|index, keyframe, root| {
        let root = if index == 1 {
            root.with_child(
                InstanceBuilder::new("NumberPose")
                    .with_name("JawDrop")
                    .with_property("Value", 0.5f32),
            )
        } else {
            root
        };
        keyframe.with_child(root)
    });
    let stray = sequence_with("Stray", &WALK, &|index, keyframe, root| {
        let root = if index == 1 {
            root.with_child(pose("Tail", turned_x(0.2), 1.0))
        } else {
            root
        };
        keyframe.with_child(root)
    });
    let (dom, model) = rig(vec![odd, stray, sequence("Walk", &WALK)]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_eq!(take_names(&fbx), ["Walk"]);
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
    );
}

#[test]
fn a_take_is_matched_by_its_id() {
    // Two sequences of one name that play the same, so that only the id says
    // which is which.
    let (dom, model) = rig(vec![sequence("Combo", &WAVE), marked("Combo")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let names = take_names(&fbx);
    assert_eq!(names.len(), 2);
    // Renamed so that the higher id's take comes first, and the first
    // sequence's edited.
    let tree = edited(&dom, model, |nodes| {
        rename_take(nodes, &names[0], &format!("Z|{}", names[0]));
        move_keys(nodes, &format!("Z|{}", names[0]), 0.5);
        rename_take(nodes, &names[1], &format!("A|{}", names[1]));
    });
    let root = tree.roots()[0];
    let back = sequence_named(tree.dom(), root, "Combo");
    let expected = sequence_named(&dom, model, "Combo");
    // The second, unedited, is its stored sequence; the first is fitted
    // again.
    assert!(differences(&dom, expected[1], tree.dom(), back[1]).is_empty());
    assert!(!differences(&dom, expected[0], tree.dom(), back[0]).is_empty());
}

#[test]
fn a_take_is_matched_through_blender_s_naming() {
    // Names that Blender cuts on the second trip, edited, so that neither
    // the name nor the play says which empty is whose.
    let walk = format!("Walk{}", "w".repeat(56));
    let wave = format!("Wave{}", "w".repeat(56));
    let (dom, model) = rig(vec![sequence(&walk, &WALK), marked(&wave)]);
    let tripped = |name: &str| {
        let action = format!("R15|{name}");
        let take = format!("R15|{action}");
        let cut = super::names::import_cut(take.as_bytes());
        format!("R15|R15|{cut}")
    };
    let tree = edited(&dom, model, |nodes| {
        rename_take(nodes, &walk, &tripped(&walk));
        move_keys(nodes, &tripped(&walk), 0.5);
        rename_take(nodes, &wave, &tripped(&wave));
        move_keys(nodes, &tripped(&wave), 0.5);
    });
    let root = tree.roots()[0];
    assert_eq!(sequence_named(tree.dom(), root, &walk).len(), 1);
    let wave_back = sequence_named(tree.dom(), root, &wave);
    assert_eq!(wave_back.len(), 1);
    // Wave's markers came back with it, fitted again.
    let found = tree.dom();
    let has_marker = found
        .get_by_ref(wave_back[0])
        .unwrap()
        .children()
        .iter()
        .flat_map(|&keyframe| found.get_by_ref(keyframe).unwrap().children())
        .any(|&child| found.get_by_ref(child).unwrap().class == "KeyframeMarker");
    assert!(has_marker);
    assert_eq!(
        tree.dom().get_by_ref(root).unwrap().children().len(),
        dom.get_by_ref(model).unwrap().children().len()
    );
}

#[test]
fn a_renamed_take_that_still_plays_its_sequence_is_matched_by_play() {
    let (dom, model) = rig(vec![sequence("Walk", &WALK), marked("Wave")]);
    let tree = edited(&dom, model, |nodes| {
        rename_take(nodes, "Walk", "Strut");
        rename_take(nodes, "Wave", "Greeting");
    });
    assert_same(&dom, model, &tree);
}

#[test]
fn an_edited_take_of_another_armature_s_name_is_matched_by_name() {
    let (dom, model) = rig(vec![sequence("Walk", &WALK), sequence("Wave", &WAVE)]);
    let tree = edited(&dom, model, |nodes| {
        rename_take(nodes, "Walk", "Other|Walk");
        move_keys(nodes, "Other|Walk", 0.5);
        rename_take(nodes, "Wave", "Other|Wave");
        move_keys(nodes, "Other|Wave", 0.5);
    });
    let root = tree.roots()[0];
    assert_eq!(sequence_named(tree.dom(), root, "Walk").len(), 1);
    assert_eq!(sequence_named(tree.dom(), root, "Wave").len(), 1);
}

#[test]
fn a_renamed_and_edited_take_is_the_last_one_left() {
    let (dom, model) = rig(vec![sequence("Walk", &WALK), sequence("Wave", &WAVE)]);
    let tree = edited(&dom, model, |nodes| {
        rename_take(nodes, "Walk", "Strut");
        move_keys(nodes, "Strut", 0.5);
    });
    let root = tree.roots()[0];
    assert_eq!(sequence_named(tree.dom(), root, "Walk").len(), 0);
    assert_eq!(sequence_named(tree.dom(), root, "Strut").len(), 1);
    assert_eq!(sequence_named(tree.dom(), root, "Wave").len(), 1);
}

#[test]
fn a_take_left_over_is_a_new_sequence_and_an_empty_left_over_keeps_its_own() {
    let (dom, model) = rig(vec![sequence("Walk", &WALK), sequence("Wave", &WAVE)]);
    let tree = edited(&dom, model, |nodes| {
        rename_take(nodes, "Walk", "Strut");
        move_keys(nodes, "Strut", 0.5);
        rename_take(nodes, "Wave", "Greeting");
        move_keys(nodes, "Greeting", 0.5);
    });
    let root = tree.roots()[0];
    // Two of each left: neither take is the last one.
    for name in ["Walk", "Wave", "Strut", "Greeting"] {
        assert_eq!(sequence_named(tree.dom(), root, name).len(), 1, "{name}");
    }
    let walk = sequence_named(tree.dom(), root, "Walk")[0];
    let (expected_walk,) = (sequence_named(&dom, model, "Walk")[0],);
    let found = differences(&dom, expected_walk, tree.dom(), walk);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn an_edited_take_is_fitted_again_with_its_markers_and_named_keyframes() {
    let (dom, model) = rig(vec![marked("Wave")]);
    let tree = edited(&dom, model, |nodes| move_keys(nodes, "Wave", 0.5));
    let root = tree.roots()[0];
    let wave = sequence_named(tree.dom(), root, "Wave")[0];
    let found_dom = tree.dom();
    let keyframes: Vec<&rbx_dom_weak::Instance> = found_dom
        .get_by_ref(wave)
        .unwrap()
        .children()
        .iter()
        .map(|&child| found_dom.get_by_ref(child).unwrap())
        .collect();
    let at = |time: f32| {
        keyframes
            .iter()
            .find(|keyframe| {
                matches!(keyframe.properties.get(&"Time".into()), Some(Variant::Float32(t)) if (t - time).abs() < 0.001)
            })
            .unwrap_or_else(|| panic!("no keyframe at {time}"))
    };
    let marker = at(0.05);
    let markers: Vec<String> = marker
        .children()
        .iter()
        .map(|&child| found_dom.get_by_ref(child).unwrap())
        .filter(|child| child.class == "KeyframeMarker")
        .map(|child| child.name.clone())
        .collect();
    assert_eq!(markers, ["Hit"]);
    assert_eq!(at(0.2).name, "Swing");
    // The first keyframe's attribute is lost to the fit.
    let first = at(0.0);
    assert!(!matches!(
        first.properties.get(&"Attributes".into()),
        Some(Variant::Attributes(attributes)) if !attributes.is_empty()
    ));
    // And its settings are the empty's.
    let instance = found_dom.get_by_ref(wave).unwrap();
    assert_eq!(
        instance.properties.get(&"Loop".into()),
        Some(&Variant::Bool(true))
    );
}

#[test]
fn an_unedited_take_gives_back_the_stored_sequence_byte_for_byte() {
    let (dom, model) = rig(vec![marked("Wave")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    let wave = sequence_named(tree.dom(), tree.roots()[0], "Wave")[0];
    let expected = sequence_named(&dom, model, "Wave")[0];
    assert_eq!(
        model::write_binary(&dom, &[expected]).unwrap(),
        model::write_binary(tree.dom(), &[wave]).unwrap()
    );
    let _ = takes::SEQUENCE;
}

/// Imports the FBX, runs the edit and exports every action as a take, with
/// `docs/conversion.md`'s Fixture settings for the bake.
const TAKES_TRIP: &str = r#"
import bpy, sys
source, destination = sys.argv[sys.argv.index("--") + 1:][:2]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.fbx(filepath=source, use_custom_props=True)
def action(name):
    found = [action for action in bpy.data.actions if action.name.endswith("|" + name)]
    assert len(found) == 1, [action.name for action in bpy.data.actions]
    return found[0]
def curves(action):
    return [curve for layer in action.layers for strip in layer.strips
            for bag in strip.channelbags for curve in bag.fcurves]
EDIT
bpy.ops.export_scene.fbx(filepath=destination, use_custom_props=True,
    bake_anim_use_all_actions=True, bake_anim_use_nla_strips=False,
    bake_anim_simplify_factor=SIMPLIFY, bake_anim_step=1.0,
    bake_anim_force_startend_keying=True)
"#;

/// The FBX after a trip through Blender that runs `edit` before exporting.
pub(super) fn through_blender_takes(fbx: &[u8], edit: &str) -> Vec<u8> {
    through_blender_simplified(fbx, edit, "0.000001")
}

/// The FBX after a trip through Blender that runs `edit` and exports at the
/// `bake_anim_simplify_factor` `simplify`.
pub(super) fn through_blender_simplified(fbx: &[u8], edit: &str, simplify: &str) -> Vec<u8> {
    let folder = tempfile::tempdir().unwrap();
    let script = folder.path().join("takes.py");
    let source = folder.path().join("tree.fbx");
    let destination = folder.path().join("tree_again.fbx");
    std::fs::write(
        &script,
        TAKES_TRIP
            .replace("EDIT", edit)
            .replace("SIMPLIFY", simplify),
    )
    .unwrap();
    std::fs::write(&source, fbx).unwrap();
    run_blender(&script, &[&source, &destination]);
    std::fs::read(destination).unwrap()
}

pub(super) fn run_blender(script: &std::path::Path, arguments: &[&std::path::Path]) -> String {
    let output = std::process::Command::new(super::tree_tests::blender())
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "--python-exit-code",
            "1",
            "--python",
        ])
        .arg(script)
        .arg("--")
        .args(arguments)
        .output()
        .expect("Blender runs; set BLENDER to its path");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "Blender failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
}

fn several() -> (WeakDom, Ref) {
    rig(vec![
        sequence("Walk", &WALK),
        marked("Wave"),
        sequence("Combo", &WALK),
        sequence("Combo", &WAVE),
    ])
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn several_takes_come_back_whole_from_two_trips_through_blender() {
    let (dom, model) = several();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let once = through_blender_takes(&fbx, "");
    assert_eq!(take_names(&once).len(), 4, "{:?}", take_names(&once));
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
    );
    let twice = through_blender_takes(&once, "");
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap(),
    );
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_take_edited_in_blender_comes_back_fitted_with_its_markers() {
    let (dom, model) = several();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    // A key of the waist moved, in the middle of the clip.
    let edit = r#"
moved = 0
for curve in curves(action("Wave")):
    if "UpperTorso" in curve.data_path and "rotation" in curve.data_path and curve.array_index == 1:
        points = curve.keyframe_points
        points[len(points) // 2].co[1] += 0.2
        curve.update()
        moved += 1
assert moved == 1, moved
"#;
    let tree = fbx_to_tree(
        &through_blender_takes(&fbx, edit),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    let root = tree.roots()[0];
    let found = tree.dom();
    let wave = sequence_named(found, root, "Wave");
    assert_eq!(wave.len(), 1);
    let expected = sequence_named(&dom, model, "Wave")[0];
    assert!(!differences(&dom, expected, found, wave[0]).is_empty());
    let keyframes: Vec<&rbx_dom_weak::Instance> = found
        .get_by_ref(wave[0])
        .unwrap()
        .children()
        .iter()
        .map(|&child| found.get_by_ref(child).unwrap())
        .collect();
    let at = |time: f32| {
        keyframes
            .iter()
            .find(|keyframe| {
                matches!(keyframe.properties.get(&"Time".into()),
                    Some(Variant::Float32(found)) if (found - time).abs() < 0.001)
            })
            .unwrap_or_else(|| panic!("no keyframe at {time}"))
    };
    let markers: Vec<&str> = at(0.05)
        .children()
        .iter()
        .map(|&child| found.get_by_ref(child).unwrap())
        .filter(|child| child.class == "KeyframeMarker")
        .map(|child| child.name.as_str())
        .collect();
    assert_eq!(markers, ["Hit"]);
    assert_eq!(at(0.2).name, "Swing");
    // The other takes come back whole.
    for (name, index) in [("Walk", 0), ("Combo", 0), ("Combo", 1)] {
        let expected = sequence_named(&dom, model, name)[index];
        let back = sequence_named(found, root, name)[index];
        let differences = differences(&dom, expected, found, back);
        assert!(differences.is_empty(), "{}", differences.join("\n"));
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_action_renamed_in_blender_is_matched() {
    let (dom, model) = several();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let edit = r#"
action("Walk").name = "Strut"
"#;
    let again = through_blender_takes(&fbx, edit);
    assert!(
        take_names(&again)
            .iter()
            .any(|name| name.ends_with("|Strut"))
    );
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap(),
    );
    // Renamed and edited, the one take left: the sequence takes its name.
    let edit = r#"
walk = action("Walk")
walk.name = "Strut"
for curve in curves(walk):
    if "LowerTorso" in curve.data_path and "rotation" in curve.data_path and curve.array_index == 1:
        points = curve.keyframe_points
        points[len(points) // 2].co[1] += 0.2
        curve.update()
"#;
    let (dom, model) = rig(vec![sequence("Walk", &WALK), marked("Wave")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let tree = fbx_to_tree(
        &through_blender_takes(&fbx, edit),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    let root = tree.roots()[0];
    assert_eq!(sequence_named(tree.dom(), root, "Walk").len(), 0);
    assert_eq!(sequence_named(tree.dom(), root, "Strut").len(), 1);
    let expected = sequence_named(&dom, model, "Wave")[0];
    let back = sequence_named(tree.dom(), root, "Wave")[0];
    assert!(differences(&dom, expected, tree.dom(), back).is_empty());
}

/// Each bone's head in Blender's world, against the root's, of each
/// armature the file imports as.
const BONE_HEADS: &str = r#"
import bpy, sys, json
source, destination = sys.argv[sys.argv.index("--") + 1:][:2]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.fbx(filepath=source, use_custom_props=True)
heads = {}
for armature in [ob for ob in bpy.data.objects if ob.type == "ARMATURE"]:
    for bone in armature.data.bones:
        heads[bone.name] = list(armature.matrix_world @ bone.head_local)
with open(destination, "w") as file:
    json.dump(heads, file)
"#;

fn bone_heads(fbx: &[u8]) -> BTreeMap<String, [f64; 3]> {
    let folder = tempfile::tempdir().unwrap();
    let script = folder.path().join("heads.py");
    let source = folder.path().join("file.fbx");
    let destination = folder.path().join("heads.json");
    std::fs::write(&script, BONE_HEADS).unwrap();
    std::fs::write(&source, fbx).unwrap();
    run_blender(&script, &[&source, &destination]);
    serde_json::from_slice(&std::fs::read(destination).unwrap()).unwrap()
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_clip_and_its_model_face_the_same_way_in_blender() {
    let (dom, model) = rig(vec![]);
    let tree = bone_heads(&tree_to_fbx(&dom, &[model], &Assets::new()).unwrap());
    let mut skeleton = super::Skeleton::new();
    skeleton
        .add_rig(include_bytes!("../rigs/R15.rbxmx"), None)
        .unwrap();
    let (clip_dom, clip_model) = rig(vec![sequence("Walk", &WALK)]);
    let walk = sequence_named(&clip_dom, clip_model, "Walk")[0];
    let clip = super::keyframe_sequence_to_fbx(
        &model::write_binary(&clip_dom, &[walk]).unwrap(),
        &skeleton,
    )
    .unwrap();
    let clip = bone_heads(&clip);
    let from_root = |heads: &BTreeMap<String, [f64; 3]>, name: &str| {
        let root = heads["HumanoidRootPart"];
        let head = heads[name];
        [0, 1, 2].map(|axis| head[axis] - root[axis])
    };
    // The left hand is on Blender's +X, the head up, each the same in both.
    for name in ["LeftHand", "RightFoot", "Head", "UpperTorso"] {
        let (a, b) = (from_root(&tree, name), from_root(&clip, name));
        let apart = (0..3)
            .map(|axis| (a[axis] - b[axis]).abs())
            .fold(0.0, f64::max);
        assert!(
            apart < 0.001,
            "{name}: {a:?} in the model, {b:?} in the clip"
        );
    }
    let hand = from_root(&tree, "LeftHand");
    assert!(hand[0] > 1.0, "{hand:?}");
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn several_takes_come_back_whole_through_blender_s_default_export() {
    let (dom, model) = several();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let once = super::tree_tests::through_blender(&fbx);
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
    );
}

#[test]
fn blenders_copies_of_a_take_on_another_rig_are_left_out() {
    let (dom, folder) = pair();
    let (walk, bend, idle) = ("R15|Walk", "R15|Bend", "Other|Idle");
    // As Blender exports the three actions on both rigs.
    let tree = edited(&dom, folder, |nodes| {
        for (take, armature) in [("Walk", "R15"), ("Bend", "R15"), ("Idle", "Other")] {
            rename_take(nodes, take, &format!("{armature}|{armature}|{take}"));
        }
        copy_take(nodes, "R15|R15|Walk", "Other", &format!("Other|{walk}"));
        copy_take(nodes, "R15|R15|Bend", "Other", &format!("Other|{bend}"));
        copy_take(nodes, "Other|Other|Idle", "R15", &format!("R15|{idle}"));
    });
    assert_same(&dom, folder, &tree);

    // Edited, the copy's edited with the take, and left out still.
    let tree = edited(&dom, folder, |nodes| {
        rename_take(nodes, "Walk", "R15|R15|Walk");
        move_keys(nodes, "R15|R15|Walk", 0.5);
        copy_take(nodes, "R15|R15|Walk", "Other", &format!("Other|{walk}"));
    });
    let found = tree.dom();
    let root = tree.roots()[0];
    let rigs = found.get_by_ref(root).unwrap().children().to_vec();
    let sequences: Vec<(String, String)> = rigs
        .iter()
        .flat_map(|&rig| {
            let rig = found.get_by_ref(rig).unwrap();
            rig.children()
                .iter()
                .map(|&child| found.get_by_ref(child).unwrap())
                .filter(|child| child.class == "KeyframeSequence")
                .map(|child| (rig.name.clone(), child.name.clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    let mut sequences = sequences;
    sequences.sort();
    assert_eq!(
        sequences,
        [
            ("Other".to_owned(), "Idle".to_owned()),
            ("R15".to_owned(), "Bend".to_owned()),
            ("R15".to_owned(), "Walk".to_owned())
        ]
    );

    // A take of the action's name that moves the other rig otherwise is the
    // user's, and a new sequence.
    let tree = edited(&dom, folder, |nodes| {
        copy_take(nodes, "Walk", "Other", "Other|Walk");
        move_keys(nodes, "Other|Walk", 0.5);
    });
    let other = tree.dom().get_by_ref(tree.roots()[0]).unwrap().children()[1];
    assert_eq!(tree.dom().get_by_ref(other).unwrap().name, "Other");
    assert_eq!(sequence_named(tree.dom(), other, "Walk").len(), 1);
}

#[test]
fn frames_blenders_default_export_leaves_out_are_no_edit() {
    let (dom, model) = rig(vec![slow("Drift"), sequence("Walk", &WALK)]);
    let tree = edited(&dom, model, |nodes| simplify(nodes));
    assert_same(&dom, model, &tree);
    // A key moved is still an edit.
    let tree = edited(&dom, model, |nodes| {
        simplify(nodes);
        move_keys(nodes, "Drift", 0.01);
    });
    let expected = sequence_named(&dom, model, "Drift")[0];
    let back = sequence_named(tree.dom(), tree.roots()[0], "Drift")[0];
    assert!(!differences(&dom, expected, tree.dom(), back).is_empty());
}

/// A small sway of `LowerTorso` about X: still at 0, 0.6 degrees at half a
/// second and 0.3 at a second, near 0, where Blender's threshold is a
/// ten-thousandth of a degree.
fn sway(name: &str) -> InstanceBuilder {
    sequence(
        name,
        &[
            (0.0, 0.0, 0.0),
            (0.5, 0.6f32.to_radians(), 0.0),
            (1.0, 0.3f32.to_radians(), 0.0),
        ],
    )
}

/// The sway, then on about X to `peak` degrees: half of it at a second and
/// a half and all of it at two, so that the curve passes 180 degrees after
/// Blender starts it near 0 where `peak` is past 180.
fn sway_then_turn(name: &str, peak: f32) -> InstanceBuilder {
    sequence(
        name,
        &[
            (0.0, 0.0, 0.0),
            (0.5, 0.6f32.to_radians(), 0.0),
            (1.0, 0.3f32.to_radians(), 0.0),
            (1.5, (peak / 2.0).to_radians(), 0.0),
            (2.0, peak.to_radians(), 0.0),
        ],
    )
}

/// Replaces the keys of the take's `Lcl Rotation` curve whose values range
/// the most, from its first (the rest) through the one at the take's time
/// `through`, with the straight line between those two, by time.
fn flatten(nodes: &mut [Node], take: &str, through: f64) {
    flatten_between(nodes, take, None, through);
}

/// As `flatten`, from the key at the take's time `from` where it is given.
fn flatten_between(nodes: &mut [Node], take: &str, from: Option<f64>, through: f64) {
    const TICKS_PER_SECOND: f64 = 46_186_158_000.0;
    let rotations: Vec<i64> = curves_of(nodes, take)
        .into_iter()
        .filter(|animated| animated.property == "Lcl Rotation")
        .flat_map(|animated| animated.curves.into_iter().map(|(_, curve)| curve))
        .collect();
    let keys = |node: &Node| -> (Vec<i64>, Vec<f32>) {
        let child = |name: &str| {
            &node
                .children
                .iter()
                .find(|child| child.name == name)
                .unwrap()
                .props[0]
        };
        match (child("KeyTime"), child("KeyValueFloat")) {
            (Value::I64Array(times), Value::F32Array(values)) => (times.clone(), values.clone()),
            _ => panic!("a curve has keys"),
        }
    };
    let range = |values: &[f32]| {
        let (low, high) = values
            .iter()
            .fold((f32::MAX, f32::MIN), |(low, high), &value| {
                (low.min(value), high.max(value))
            });
        high - low
    };
    let curve = objects(nodes)
        .children
        .iter_mut()
        .filter(|node| node.name == "AnimationCurve" && rotations.contains(&object_id(node)))
        .max_by(|a, b| range(&keys(a).1).total_cmp(&range(&keys(b).1)))
        .unwrap();
    let (times, mut values) = keys(curve);
    assert!(range(&values) > 0.5, "the take sways: {values:?}");
    // The take's keys start at the rest, a frame before its time 0.
    let seconds = |at: usize| (times[at] - times[1]) as f64 / TICKS_PER_SECOND;
    let key_at = |time: f64| {
        let at = (0..times.len())
            .rfind(|&at| seconds(at) <= time + 0.001)
            .unwrap();
        assert!((seconds(at) - time).abs() < 0.001, "no key at {time}");
        at
    };
    let last = key_at(through);
    let first = from.map_or(0, key_at);
    let (first_value, last_value) = (values[first], values[last]);
    for at in first..=last {
        let along =
            ((times[at] - times[first]) as f64 / (times[last] - times[first]) as f64) as f32;
        values[at] = first_value + (last_value - first_value) * along;
    }
    let line = values;
    let node = curve
        .children
        .iter_mut()
        .find(|child| child.name == "KeyValueFloat")
        .unwrap();
    node.props[0] = Value::F32Array(line);
}

/// That `sequence` comes back as stored, and with its sway flattened to the
/// straight line from 0 to 0.3 degrees through a second (about 0.45 degrees
/// off at half a second, far past what Blender's thinning leaves near 0)
/// comes back fitted again, holding the line, and Walk as stored.
fn assert_flattened_sway_is_an_edit(sequence_of: impl Fn() -> InstanceBuilder, what: &str) {
    let (dom, model) = rig(vec![sequence_of(), sequence("Walk", &WALK)]);
    let name = dom
        .get_by_ref(model)
        .unwrap()
        .children()
        .iter()
        .map(|&child| dom.get_by_ref(child).unwrap())
        .find(|child| child.class == "KeyframeSequence" && child.name != "Walk")
        .unwrap()
        .name
        .clone();
    let tree = edited(&dom, model, |_| ());
    assert_same(&dom, model, &tree);
    let tree = edited(&dom, model, |nodes| flatten(nodes, &name, 1.0));
    let expected = sequence_named(&dom, model, &name)[0];
    let back = sequence_named(tree.dom(), tree.roots()[0], &name)[0];
    assert!(
        !differences(&dom, expected, tree.dom(), back).is_empty(),
        "{what}: the flattened sway came back as stored"
    );
    let walk = sequence_named(&dom, model, "Walk")[0];
    let walk_back = sequence_named(tree.dom(), tree.roots()[0], "Walk")[0];
    let found = differences(&dom, walk, tree.dom(), walk_back);
    assert!(found.is_empty(), "{what}: {}", found.join("\n"));
    // The fit holds the line: LowerTorso turned 0.15 degrees at half a
    // second, not 0.6.
    let fitted = super::sequence::read(&model::write_binary(tree.dom(), &[back]).unwrap()).unwrap();
    let pose = fitted
        .names
        .iter()
        .position(|name| name == "LowerTorso")
        .unwrap();
    let (_, turn) = fitted.sample(pose, 0.5).unwrap_or(super::sequence::REST);
    let degrees = super::math::angle_between(&turn, &super::sequence::REST.1).to_degrees();
    assert!((degrees - 0.15).abs() < 0.02, "{what}: {degrees}");
}

#[test]
fn a_small_sway_flattened_to_a_straight_line_is_an_edit() {
    assert_flattened_sway_is_an_edit(|| sway("Sway"), "the sway");
}

#[test]
fn a_sway_flattened_before_a_turn_past_180_degrees_is_an_edit() {
    // Blender starts the curve near 0, so it is in one branch on every trip
    // however far it turns later, and the line is no thinning of it.
    for peak in [190.0, 181.0, 170.0] {
        assert_flattened_sway_is_an_edit(|| sway_then_turn("Turn", peak), &format!("peak {peak}"));
    }
}

/// The frames Blender 5.3's `AnimationCurveNodeWrapper.simplify`
/// (`io_scene_fbx/fbx_utils.py`) keys of a curve at
/// `bake_anim_simplify_factor` 1 with `bake_anim_force_startend_keying`,
/// step for step as it does it: a value and the one before it where they
/// differ; then, in order, each value not keyed and not equal to the one
/// before where it differs from the nearest keyed value before it (the
/// first where there is none), that nearest as it was before this pass
/// unless this pass keyed a nearer one; and the first and the last where
/// anything is keyed.
fn blender_keys(values: &[f64]) -> Vec<bool> {
    let min_reldiff_fac = 1.0e-3;
    let min_absdiff_fac = 0.1;
    let differs =
        |a: f64, b: f64| (a - b).abs() > min_reldiff_fac * (a.abs() + b.abs()).max(min_absdiff_fac);
    let count = values.len();
    let mut enabled = vec![false; count];
    for current in 1..count {
        if differs(values[current], values[current - 1]) {
            enabled[current - 1] = true;
            enabled[current] = true;
        }
    }
    // `p_enabled_idx_in_sampled_values`: the nearest enabled index at or
    // before each value from the second on, 0 where there is none.
    let mut nearest = vec![0; count];
    for current in 1..count {
        nearest[current] = if enabled[current] {
            current
        } else {
            nearest[current - 1]
        };
    }
    let to_check: Vec<usize> = (1..count)
        .filter(|&current| !enabled[current] && values[current - 1] != values[current])
        .collect();
    let enough: Vec<bool> = to_check
        .iter()
        .map(|&current| differs(values[current], values[nearest[current]]))
        .collect();
    if enough.iter().any(|&is| is) {
        let mut new_enabled: Option<usize> = None;
        for (&current, &is_enough) in to_check.iter().zip(&enough) {
            let is_enough = match new_enabled {
                Some(new) if new > nearest[current] => differs(values[current], values[new]),
                _ => is_enough,
            };
            if is_enough {
                enabled[current] = true;
                new_enabled = Some(current);
            }
        }
    }
    if enabled.iter().any(|&is| is) {
        enabled[0] = true;
        enabled[count - 1] = true;
    }
    enabled
}

/// The straight line between the keyed frames, as Blender's importer reads
/// them back.
fn line_through(values: &[f64], keyed: &[bool]) -> Vec<f64> {
    let mut line = values.to_vec();
    let mut before = 0;
    for after in (1..values.len()).filter(|&frame| keyed[frame]) {
        for (frame, value) in line.iter_mut().enumerate().take(after).skip(before + 1) {
            let along = (frame - before) as f64 / (after - before) as f64;
            *value = values[before] + (values[after] - values[before]) * along;
        }
        before = after;
    }
    line
}

/// A small sway sampled at 30 frames a second, in degrees: 0, 0.6 at frame
/// 15 and 0.3 at frame 30, straight between.
fn sway_curve() -> Vec<f64> {
    (0..=30)
        .map(|frame| {
            let frame = f64::from(frame);
            if frame <= 15.0 {
                0.6 * frame / 15.0
            } else {
                0.6 - 0.3 * (frame - 15.0) / 15.0
            }
        })
        .collect()
}

#[test]
fn blender_thinned_keeps_the_frames_blender_s_simplify_keeps() {
    // An eased swing, a sway near 0, a curve through 180 as speed's Tail01's
    // Y angle, plateaus and a steady drift, and a seeded walk.
    let eased: Vec<f64> = (0..=60)
        .map(|frame| {
            let t = f64::from(frame) / 60.0;
            30.0 + 2.0 * (3.0 * t * t - 2.0 * t * t * t)
        })
        .collect();
    let through_180: Vec<f64> = (0..=120)
        .map(|frame| 187.5 + 8.0 * (f64::from(frame) / 19.0).sin())
        .collect();
    let plateaus: Vec<f64> = [
        1.0, 1.0, 1.0004, 1.0004, 1.0009, 1.0013, 1.0013, 1.0013, 1.003,
    ]
    .into_iter()
    .chain((0..40).map(|frame| 1.003 + 0.0002 * f64::from(frame)))
    .collect();
    let mut seed = 0x2545_f491_u64;
    let walk: Vec<f64> = (0..200)
        .scan(12.0, |value, _| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            *value += ((seed >> 33) as f64 / f64::from(1u32 << 31) - 0.5) * 0.03;
            Some(*value)
        })
        .collect();
    // The sway, near 0, keeps every frame; the others leave some out.
    for (what, curve, is_thinned) in [
        ("eased", eased, true),
        ("sway", sway_curve(), false),
        ("through 180", through_180, true),
        ("plateaus", plateaus, true),
        ("walk", walk, true),
    ] {
        let keyed = blender_keys(&curve);
        let kept = keyed.iter().filter(|&&is| is).count();
        assert!(
            kept > 2 && (kept < curve.len()) == is_thinned,
            "{what}: Blender keys {kept} of {}",
            curve.len()
        );
        assert_eq!(
            takes::blender_thinned(&curve),
            line_through(&curve, &keyed),
            "{what}"
        );
    }
}

/// The branches `euler_branches` allows a bone whose `Lcl Rotation` curves
/// start at `start`, Blender's pose at the export frame any of `poses`, each
/// XYZ Euler angles in degrees Blender had to its float32 noise.
fn branches_from(start: [f64; 3], poses: &[[f64; 3]]) -> [Vec<f64>; 3] {
    let exports: Vec<_> = poses
        .iter()
        .map(|pose| (super::math::euler([0, 1, 2], pose), [takes::EULER_NOISE; 3]))
        .collect();
    takes::euler_branches(&start, &exports).map(|mut branches| {
        branches.sort_by(f64::total_cmp);
        branches
    })
}

/// The branches `euler_branches` allows the X axis of a bone turned about X
/// alone through `curve`'s angles, frame 0 its rest and the curve's start,
/// Blender exporting on any of its frames.
fn x_branches(curve: &[f64]) -> Vec<f64> {
    let poses: Vec<[f64; 3]> = curve.iter().map(|&angle| [angle, 0.0, 0.0]).collect();
    let [x, y, z] = branches_from([curve[0], 0.0, 0.0], &poses);
    assert_eq!((y, z), (vec![0.0], vec![0.0]));
    x
}

#[test]
fn blender_starts_a_curve_compatible_with_the_pose_at_the_export_frame() {
    // As Blender 5.3's `to_euler('XYZ', compat)` starts a rest about X
    // compatible with the pose it exports on: 30 degrees with the pose at
    // -170 starts at -330, 100 with -100 at -260, and 30 with -140 at 30.
    // Read from a file a trip on the rest's own frame wrote, that is a turn
    // back; from the turned trip's, a turn on.
    for (rest, pose, turned) in [
        (30.0, -170.0, true),
        (100.0, -100.0, true),
        (30.0, -140.0, false),
    ] {
        let poses = [[rest, 0.0, 0.0], [pose, 0.0, 0.0]];
        let [x, y, z] = branches_from([rest, 0.0, 0.0], &poses);
        let wanted = if turned { vec![-360.0, 0.0] } else { vec![0.0] };
        assert_eq!(
            (&x, &y, &z),
            (&wanted, &vec![0.0], &vec![0.0]),
            "{rest} {pose}"
        );
        if turned {
            let [x, _, _] = branches_from([rest - 360.0, 0.0, 0.0], &poses);
            assert_eq!(x, [0.0, 360.0], "{rest} {pose}");
        }
    }
    // Half a turn from the pose is the edge: at 179.99 degrees Blender keeps
    // the rest's angle, at 180.01 it turns it.
    assert_eq!(x_branches(&[10.0, 10.0 - 179.99]), [0.0]);
    assert_eq!(x_branches(&[10.0, 10.0 - 180.01]), [-360.0, 0.0]);
    // Blender starts the rest of 100 degrees about X compatible with a pose
    // of 175 about Y in the other solution, at (-80, 180, 180): its X and Z
    // half a turn away, its Y reflected, thinned as itself half a turn back.
    assert_eq!(
        branches_from([100.0, 0.0, 0.0], &[[100.0, 0.0, 0.0], [0.0, 175.0, 0.0]]),
        [
            vec![-180.0, 0.0],
            vec![-180.0, 0.0],
            vec![-180.0, 0.0, 180.0]
        ]
    );
}

#[test]
fn blender_thinned_turns_a_curve_only_where_blender_can_start_it_a_turn_away() {
    let noise = super::fit::ROTATION_TOLERANCE.to_degrees();
    // A small sway is in one branch on every trip, so it is thinned in the
    // file's only, at its own threshold.
    let sway = sway_curve();
    assert_eq!(x_branches(&sway), [0.0]);
    // Through 180, another trip can have started on the other side.
    let up: Vec<f64> = (0..=30)
        .map(|frame| 179.8 + 15.7 * f64::from(frame) / 30.0)
        .collect();
    assert_eq!(x_branches(&up), [-360.0, 0.0]);
    let down: Vec<f64> = up.iter().map(|angle| -angle).collect();
    assert_eq!(x_branches(&down), [0.0, 360.0]);
    // Started near 0, reaching 180 only later: one branch, as each pose is
    // within half a turn of the rest.
    let later: Vec<f64> = (0..=30)
        .map(|frame| 190.0 * f64::from(frame) / 30.0)
        .collect();
    assert_eq!(x_branches(&later), [0.0]);
    let later: Vec<f64> = later.iter().map(|angle| -angle).collect();
    assert_eq!(x_branches(&later), [0.0]);
    // Near 180 but not reaching it, as near -180: one branch.
    let near: Vec<f64> = up.iter().map(|angle| angle - 16.0).collect();
    assert_eq!(x_branches(&near), [0.0]);
    let near: Vec<f64> = near.iter().map(|angle| -angle).collect();
    assert_eq!(x_branches(&near), [0.0]);
    // Started at 180 within Blender's float32 noise, as atan2 gives it on
    // either side, exported on the rest: a turn back too. So too a rest
    // short of it with the frame after it at 180 within the noise.
    let touching: Vec<f64> = (0..=30)
        .map(|frame| 180.0 - takes::EULER_NOISE / 2.0 - f64::from(frame))
        .collect();
    assert_eq!(x_branches(&touching), [-360.0, 0.0]);
    let after: Vec<f64> = std::iter::once(179.9912).chain(touching).collect();
    assert_eq!(x_branches(&after), [-360.0, 0.0]);
    // Short of 180 by more than that noise, though within the unedited
    // level, Blender can't give it the other side, and it and the frames
    // after it, all short of 180, start in their branch.
    let short: Vec<f64> = (0..=30)
        .map(|frame| 180.0 - noise / 2.0 - f64::from(frame))
        .collect();
    assert_eq!(x_branches(&short), [0.0]);
    let second: Vec<f64> = std::iter::once(179.9912).chain(short).collect();
    assert_eq!(x_branches(&second), [0.0]);
    let third: Vec<f64> = std::iter::once(179.9).chain(second).collect();
    assert_eq!(x_branches(&third), [0.0]);

    // The sway flattened to the line from its first frame to its last,
    // 0.45 degrees off at frame 15, is no thinning of it in the branches
    // allowed, so it reads as an edit...
    let line: Vec<f64> = (0..=30)
        .map(|frame| 0.3 * f64::from(frame) / 30.0)
        .collect();
    let is_thinning = |thinned: &[Vec<f64>]| {
        thinned
            .iter()
            .any(|curve| (0..=30).all(|frame| (curve[frame] - line[frame]).abs() <= noise))
    };
    let thinned = takes::thinnings(&sway, &x_branches(&sway));
    assert!(!is_thinning(&thinned));
    assert!(
        thinned
            .iter()
            .all(|curve| (curve[15] - line[15]).abs() > 0.4)
    );
    // ...where turned a whole turn, Blender's threshold that of angles near
    // 360 degrees, it would be the very line, and dropped.
    for far in [360.0, -360.0] {
        assert!(is_thinning(&takes::thinnings(&sway, &[far])), "{far}");
    }
}

/// The R15 with its `Root` joint's rest turned `degrees` about X, `C0` and
/// `C1` both, so that its parts are where they were and `LowerTorso`'s bone
/// rests turned so.
fn turned_root_rig(degrees: f32, sequences: Vec<InstanceBuilder>) -> (WeakDom, Ref) {
    let (mut dom, model) = rig(sequences);
    let root = dom
        .descendants_of(model)
        .find(|instance| instance.class == "Motor6D" && instance.name == "Root")
        .unwrap()
        .referent();
    let turn = turned_x(degrees.to_radians()).orientation;
    let rows = |m: &Matrix3| [m.x, m.y, m.z].map(|row| [row.x, row.y, row.z]);
    let properties = &mut dom.get_by_ref_mut(root).unwrap().properties;
    for name in ["C0", "C1"] {
        let Some(&Variant::CFrame(cframe)) = properties.get(&name.into()) else {
            panic!("the Root joint has a {name}");
        };
        let (a, b) = (rows(&cframe.orientation), rows(&turn));
        let row = |i: usize| {
            let at = |j: usize| (0..3).map(|k| a[i][k] * b[k][j]).sum::<f32>();
            Vector3::new(at(0), at(1), at(2))
        };
        let orientation = Matrix3 {
            x: row(0),
            y: row(1),
            z: row(2),
        };
        properties.insert(
            name.into(),
            Variant::CFrame(CFrame::new(cframe.position, orientation)),
        );
    }
    super::parts_tests::as_read(&dom, model)
}

/// On `turned_root_rig`'s 30 degrees: `LowerTorso` on about X from its rest
/// to 195 degrees (-165) from 0.1 to 0.2 seconds, so that frame 10 is
/// there, back to 90 and to 0, then a sway near 0, 0.6 degrees and back to
/// 0.3.
fn round_the_turn(name: &str) -> InstanceBuilder {
    let degrees = |angle: f32| angle.to_radians();
    sequence(
        name,
        &[
            (0.0, 0.0, 0.0),
            (0.1, degrees(165.0), 0.0),
            (0.2, degrees(165.0), 0.0),
            (0.4, degrees(60.0), 0.0),
            (0.6, degrees(-30.0), 0.0),
            (1.1, degrees(-29.4), 0.0),
            (1.6, degrees(-29.7), 0.0),
        ],
    )
}

#[test]
fn a_take_another_take_s_pose_starts_a_turn_away_is_thinned_there() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // On the rig resting 30 degrees about X, Blender exporting on frame 10
    // with BesideTurn the active action starts BesideSway's curve
    // compatible with BesideTurn's pose there, -165 degrees, at -330, where
    // its threshold flattens the sway to the line from the rest to its end,
    // 0.45 degrees off at half a second: BesideSway as stored, and an edit
    // that flattens it so is lost to it, with a warning.
    let (dom, model) =
        turned_root_rig(30.0, vec![round_the_turn("BesideTurn"), sway("BesideSway")]);
    let tree = edited(&dom, model, |_| ());
    assert_same(&dom, model, &tree);
    assert!(thinning_warnings("BesideSway").is_empty());
    let tree = edited(&dom, model, |nodes| flatten(nodes, "BesideSway", 1.0));
    assert_same(&dom, model, &tree);
    let warned = thinning_warnings("BesideSway");
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_absorbed(&warned[0], "LowerTorso's curve about X", 0.45);
    assert!(thinning_warnings("BesideTurn").is_empty());
    // With no take's pose half a turn from the rest, it is an edit.
    let (dom, model) = turned_root_rig(30.0, vec![sway("AloneSway"), sequence("Walk", &WALK)]);
    let tree = edited(&dom, model, |_| ());
    assert_same(&dom, model, &tree);
    let tree = edited(&dom, model, |nodes| flatten(nodes, "AloneSway", 1.0));
    let expected = sequence_named(&dom, model, "AloneSway")[0];
    let back = sequence_named(tree.dom(), tree.roots()[0], "AloneSway")[0];
    assert!(!differences(&dom, expected, tree.dom(), back).is_empty());
    assert!(thinning_warnings("AloneSway").is_empty());
}

/// The warnings so far that an edit of the take named `take` can't be told
/// from Blender's thinning of a curve started a turn away.
fn thinning_warnings(take: &str) -> Vec<String> {
    warnings_about("can't be told from Blender's thinning")
        .into_iter()
        .filter(|warning| warning.contains(&format!("{take} ")))
        .collect()
}

/// That `warning` names `curve` and a deviation within a hundredth of a
/// degree of `degrees`.
fn assert_absorbed(warning: &str, curve: &str, degrees: f64) {
    assert!(warning.contains(curve), "{warning}");
    assert!((absorbed_size(warning) - degrees).abs() < 0.01, "{warning}");
}

/// The size, in degrees, a warning that an edit can't be told from
/// Blender's thinning gives.
fn absorbed_size(warning: &str) -> f64 {
    warning
        .split("up to ")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .and_then(|size| size.parse().ok())
        .unwrap_or_else(|| panic!("no size in {warning}"))
}

/// The sway near the rest through a second, then on about X to `peak`
/// degrees from 1.1 to 1.2 seconds, so that frame 71 is there, back to 60
/// and to 0.
fn sway_then_round(name: &str, peak: f32) -> InstanceBuilder {
    let degrees = |angle: f32| angle.to_radians();
    sequence(
        name,
        &[
            (0.0, 0.0, 0.0),
            (0.5, degrees(0.6), 0.0),
            (1.0, degrees(0.3), 0.0),
            (1.1, degrees(peak), 0.0),
            (1.2, degrees(peak), 0.0),
            (1.4, degrees(60.0), 0.0),
            (1.6, 0.0, 0.0),
        ],
    )
}

#[test]
fn a_sway_flattened_where_its_take_turns_past_half_a_turn_is_read_as_stored_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // On the rig resting 30 degrees about X, a take turning on to 195
    // degrees, -165, Blender can export on a frame in its turn, starting its
    // curve at -330 and thinning it at the threshold of angles near 330: its
    // sway near 0 after the turn, or near 30 before it, flattened to a line
    // 0.45 degrees off can't be told from that, and is read as stored, with
    // a warning.
    for (name, from, through, made) in [
        ("AfterTurn", Some(0.6), 1.6, round_the_turn("AfterTurn")),
        (
            "BeforeTurn",
            None,
            1.0,
            sway_then_round("BeforeTurn", 165.0),
        ),
    ] {
        let (dom, model) = turned_root_rig(30.0, vec![made]);
        let tree = edited(&dom, model, |_| ());
        assert_same(&dom, model, &tree);
        assert!(thinning_warnings(name).is_empty());
        let tree = edited(&dom, model, |nodes| {
            flatten_between(nodes, name, from, through);
        });
        assert_same(&dom, model, &tree);
        let warned = thinning_warnings(name);
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert_absorbed(&warned[0], "LowerTorso's curve about X", 0.45);
    }
    // Turning on to 170 only, 140 degrees from the rest, Blender starts its
    // curve in its branch on every frame, and the sway flattened is an edit.
    let (dom, model) = turned_root_rig(30.0, vec![sway_then_round("ShortTurn", 140.0)]);
    let tree = edited(&dom, model, |nodes| flatten(nodes, "ShortTurn", 1.0));
    let expected = sequence_named(&dom, model, "ShortTurn")[0];
    let back = sequence_named(tree.dom(), tree.roots()[0], "ShortTurn")[0];
    assert!(!differences(&dom, expected, tree.dom(), back).is_empty());
    assert!(thinning_warnings("ShortTurn").is_empty());
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_sway_thinned_a_turn_away_through_blender_is_read_as_stored_with_a_warning() {
    use super::parts_tests::through_blender_with;
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // On the rig resting 30 degrees about X, a take turning on to 195
    // degrees exported on a frame in its turn and then on frame 0 comes back
    // with its sway the line its thinning a turn away leaves, 0.45 degrees
    // off, and the sway flattened to that line and exported once on frame 0
    // comes back the same: each is read as stored, with a warning.
    for (name, from, through, frame, made) in [
        (
            "TurnThenSway",
            Some(0.6),
            1.6,
            10,
            round_the_turn("TurnThenSway"),
        ),
        (
            "SwayThenTurn",
            None,
            1.0,
            71,
            sway_then_round("SwayThenTurn", 165.0),
        ),
    ] {
        let (dom, model) = turned_root_rig(30.0, vec![made]);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        let on_frame = format!("bpy.context.scene.frame_set({frame})\n");
        let turned = through_blender_with(&through_blender_with(&fbx, &on_frame), "");
        let mut nodes = generic::nodes(&dom, &[model], bundled()).unwrap();
        flatten_between(&mut nodes, name, from, through);
        let edited = through_blender_with(&writer::write(&nodes), "");
        for (what, fbx) in [
            (format!("on frame {frame} and then on frame 0"), turned),
            ("flattened, on frame 0".to_owned(), edited),
        ] {
            let before = thinning_warnings(name).len();
            let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
            let found = differences(&dom, model, tree.dom(), tree.roots()[0]);
            assert!(found.is_empty(), "{name} {what}:\n{}", found.join("\n"));
            let warned = thinning_warnings(name);
            assert_eq!(warned.len(), before + 1, "{name} {what}: {warned:?}");
            assert_absorbed(&warned[before], "LowerTorso's curve about X", 0.45);
        }
    }
}

/// On the R15: `LowerTorso` on about X from its rest to `peak` degrees by
/// half a second, held there to a second.
fn turn_to(name: &str, peak: f32) -> InstanceBuilder {
    sequence(
        name,
        &[
            (0.0, 0.0, 0.0),
            (0.5, peak.to_radians(), 0.0),
            (1.0, peak.to_radians(), 0.0),
        ],
    )
}

#[test]
fn another_take_s_pose_short_of_half_a_turn_starts_no_turn() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // Blender starts a curve resting at 0 a turn away only where the active
    // take's pose is half a turn from it to Blender's float32 noise: in
    // Blender 5.3's Python, poses at 179, 179.5, 179.9 and -179.5 degrees
    // all start it at 0. So NearSway flattened to the line from the rest to
    // its end, 0.45 degrees off, is an edit beside a turn to any of those,
    // and beside one to 180 can't be told from Blender's thinning, and is
    // read as stored with a warning.
    for peak in [179.0, 179.5, 179.9, 180.0, 180.5] {
        let before = thinning_warnings("NearSway").len();
        let (dom, model) = rig(vec![sway("NearSway"), turn_to("NearTurn", peak)]);
        let tree = edited(&dom, model, |nodes| flatten(nodes, "NearSway", 1.0));
        let expected = sequence_named(&dom, model, "NearSway")[0];
        let back = sequence_named(tree.dom(), tree.roots()[0], "NearSway")[0];
        let found = differences(&dom, expected, tree.dom(), back);
        assert_eq!(found.is_empty(), peak == 180.0, "{peak}: {found:?}");
        let warned = thinning_warnings("NearSway");
        assert_eq!(
            warned.len() - before,
            usize::from(peak == 180.0),
            "{peak}: {warned:?}"
        );
        if peak == 180.0 {
            assert_absorbed(&warned[before], "LowerTorso's curve about X", 0.45);
        }
    }
}

/// On `turned_root_rig`'s 30 degrees: `LowerTorso` on about X to `peak`
/// degrees from 0.1 to 0.2 seconds, so that frame 10 is there, then to
/// `level` by 0.4 seconds, held to half a second, `sway` degrees past it at a
/// second and back at a second and a half, held to two.
fn turn_then_sway_at(name: &str, peak: f32, level: f32, sway: f32) -> InstanceBuilder {
    let degrees = |angle: f32| (angle - 30.0).to_radians();
    sequence(
        name,
        &[
            (0.0, 0.0, 0.0),
            (0.1, degrees(peak), 0.0),
            (0.2, degrees(peak), 0.0),
            (0.4, degrees(level), 0.0),
            (0.5, degrees(level), 0.0),
            (1.0, degrees(level + sway), 0.0),
            (1.5, degrees(level), 0.0),
            (2.0, degrees(level), 0.0),
        ],
    )
}

/// How a take came back.
#[derive(Debug)]
enum CameBack {
    /// Fitted again, as an edit.
    Fitted,
    /// As its stored sequence, with no warning.
    Stored,
    /// As its stored sequence, with a warning that an edit up to this size,
    /// in degrees, of `LowerTorso`'s curve about X can't be told from
    /// Blender's thinning.
    Warned(f64),
}

/// How `turn_then_sway_at`'s take on `turned_root_rig`'s 30 degrees comes
/// back with its sway's keys, from half a second to a second and a half,
/// flattened in the file to the straight line between them, `sway` degrees
/// off at a second. Unedited, it comes back as stored with no warning.
fn flattened_sway(peak: f32, level: f32, sway: f32) -> CameBack {
    let name = format!(
        "Sway{}At{}By{}",
        peak as i32,
        level as i32,
        (sway * 1000.0).round() as i32
    );
    let (dom, model) = turned_root_rig(30.0, vec![turn_then_sway_at(&name, peak, level, sway)]);
    let tree = edited(&dom, model, |_| ());
    assert_same(&dom, model, &tree);
    assert!(thinning_warnings(&name).is_empty(), "{name}, unedited");
    let tree = edited(&dom, model, |nodes| {
        flatten_between(nodes, &name, Some(0.5), 1.5);
    });
    let expected = sequence_named(&dom, model, &name)[0];
    let back = sequence_named(tree.dom(), tree.roots()[0], &name)[0];
    let warned = thinning_warnings(&name);
    if !differences(&dom, expected, tree.dom(), back).is_empty() {
        assert!(warned.is_empty(), "{name}: {warned:?}");
        return CameBack::Fitted;
    }
    match warned.as_slice() {
        [] => CameBack::Stored,
        [warning] => {
            assert!(warning.contains("LowerTorso's curve about X"), "{warning}");
            CameBack::Warned(absorbed_size(warning))
        }
        _ => panic!("{name}: {warned:?}"),
    }
}

/// That the flattened sways of `rows`, each its peak, level and sway, come
/// back as each says, a warning's size within a thousandth of a degree.
fn assert_flattened_sways(rows: &[(f32, f32, f32, CameBack)]) {
    for (peak, level, sway, wanted) in rows {
        let came = flattened_sway(*peak, *level, *sway);
        let is_as_wanted = match (wanted, &came) {
            (CameBack::Warned(wanted), CameBack::Warned(size)) => (size - wanted).abs() < 0.001,
            (CameBack::Stored, CameBack::Stored) | (CameBack::Fitted, CameBack::Fitted) => true,
            _ => false,
        };
        assert!(
            is_as_wanted,
            "{peak} {level} {sway}: {came:?}, not {wanted:?}"
        );
    }
}

#[test]
fn a_sway_only_a_turned_threshold_leaves_out_is_read_as_stored_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // On the rig resting 30 degrees about X, a take on to 195 degrees, -165,
    // by frame 10: exported there, Blender starts its curve at -330, where at
    // a level of 90 degrees, -270, its threshold is three times the file's
    // own, 0.54 against 0.18, and at 45, -315, seven times, 0.63 against
    // 0.09. A sway there flattened in the file is no thinning of it in the
    // file's branch, and only the turned threshold leaves it out, so an edit
    // that flattens it can't be told from Blender's thinning: read as
    // stored, with a warning of the sway's size, though it is within two of
    // the file's own thresholds (0.36 at 90, 0.18 at 45). Turning on to 170
    // only, no export starts the curve a turn away, and the sway flattened
    // is a new fit.
    use CameBack::{Fitted, Warned};
    assert_flattened_sways(&[
        (195.0, 90.0, 0.35, Warned(0.35)),
        (195.0, 90.0, 0.30, Warned(0.30)),
        (195.0, 45.0, 0.17, Warned(0.17)),
        (195.0, 90.0, 0.50, Warned(0.50)),
        (170.0, 90.0, 0.35, Fitted),
    ]);
}

#[test]
fn a_flattened_sway_near_half_a_turn_is_warned_of_a_fifth_of_a_degree_past_the_file_s_threshold() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // At 140 degrees the curve's threshold a turn back, at -220, is wider
    // than the file's own, 0.44 degrees against 0.28. A sway the file's own
    // threshold leaves out too, 0.28, is Blender's thinning in the file's
    // own branch, read as stored with no warning; one only the turned
    // threshold leaves out, 0.29 or 0.43, is read as stored with a warning;
    // one neither leaves out, 0.44, is a new fit. Within 36 degrees of ±180
    // frames left out up to 0.2 past the file's threshold are allowed: at
    // 150, 0.42 against 0.30 a turn back, a sway of 0.41 reads with no
    // warning, and at 175 one of 0.36. Past 180, at 185, -175 a turn back,
    // the turned threshold is the narrower, 0.35 against 0.37, but a trip
    // there keeps a frame of the sway's rise the file's own threshold leaves
    // out, and a trip after it in the file's branch leaves that out with the
    // sway, up to two of the turned thresholds: 0.57, 0.199 past the file's
    // threshold, reads with no warning, 0.58 and 0.69 with one, and 0.70 is
    // a new fit; at 200, 0.60 with none and 0.61 with one. At 220, -140 a
    // turn back and 0.28 against 0.44, no further allowance: 0.44 reads with
    // none, 0.45 and 0.55 with one, and 0.56 is a new fit.
    use CameBack::{Fitted, Stored, Warned};
    assert_flattened_sways(&[
        (195.0, 140.0, 0.28, Stored),
        (195.0, 140.0, 0.29, Warned(0.29)),
        (195.0, 140.0, 0.43, Warned(0.43)),
        (195.0, 140.0, 0.44, Fitted),
        (195.0, 150.0, 0.30, Stored),
        (195.0, 150.0, 0.41, Stored),
        (195.0, 150.0, 0.42, Fitted),
        (195.0, 175.0, 0.36, Stored),
        (195.0, 185.0, 0.36, Stored),
        (195.0, 185.0, 0.57, Stored),
        (195.0, 185.0, 0.58, Warned(0.58)),
        (195.0, 185.0, 0.69, Warned(0.69)),
        (195.0, 185.0, 0.70, Fitted),
        (195.0, 200.0, 0.60, Stored),
        (195.0, 200.0, 0.61, Warned(0.61)),
        (195.0, 220.0, 0.44, Stored),
        (195.0, 220.0, 0.45, Warned(0.45)),
        (195.0, 220.0, 0.55, Warned(0.55)),
        (195.0, 220.0, 0.56, Fitted),
    ]);
}

/// How the takes of `rows`, each `turn_then_sway_at`'s on to 195 degrees
/// with its level and sway, all on one `turned_root_rig` of 30 degrees, come
/// back with each sway's keys, from half a second to a second and a half,
/// flattened in the file to the straight line between them and the file
/// then through one of Blender's default exports on frame 0: an edit, and a
/// trip after it. Through that export unedited, each comes back as stored
/// with no warning.
fn flattened_sways_through_blender(rows: &[(f32, f32)]) -> Vec<CameBack> {
    use super::parts_tests::through_blender_with;
    let names: Vec<String> = rows
        .iter()
        .map(|(level, sway)| format!("TripSway{level}By{}", (sway * 1000.0).round() as i32))
        .collect();
    let takes = rows
        .iter()
        .zip(&names)
        .map(|(&(level, sway), name)| turn_then_sway_at(name, 195.0, level, sway))
        .collect();
    let (dom, model) = turned_root_rig(30.0, takes);
    let mut nodes = generic::nodes(&dom, &[model], bundled()).unwrap();
    let unedited = through_blender_with(&writer::write(&nodes), "");
    for name in &names {
        flatten_between(&mut nodes, name, Some(0.5), 1.5);
    }
    let edited = through_blender_with(&writer::write(&nodes), "");
    let before: Vec<usize> = names
        .iter()
        .map(|name| thinning_warnings(name).len())
        .collect();
    let tree = fbx_to_tree(&unedited, &BTreeMap::new(), "unused").unwrap();
    let found = differences(&dom, model, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "unedited:\n{}", found.join("\n"));
    for (name, before) in names.iter().zip(&before) {
        let warned = thinning_warnings(name);
        assert_eq!(warned.len(), *before, "{name}, unedited: {warned:?}");
    }
    let tree = fbx_to_tree(&edited, &BTreeMap::new(), "unused").unwrap();
    names
        .iter()
        .zip(before)
        .map(|(name, before)| {
            let expected = sequence_named(&dom, model, name)[0];
            let back = sequence_named(tree.dom(), tree.roots()[0], name)[0];
            let warned = &thinning_warnings(name)[before..];
            if !differences(&dom, expected, tree.dom(), back).is_empty() {
                assert!(warned.is_empty(), "{name}: {warned:?}");
                return CameBack::Fitted;
            }
            match warned {
                [] => CameBack::Stored,
                [warning] => {
                    assert!(warning.contains("LowerTorso's curve about X"), "{warning}");
                    CameBack::Warned(absorbed_size(warning))
                }
                _ => panic!("{name}: {warned:?}"),
            }
        })
        .collect()
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_sway_flattened_near_half_a_turn_through_blender_is_warned_of_a_fifth_of_a_degree_past() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // Flattened in the file and taken through Blender on frame 0, a sway's
    // frames are left out of the file's curve, the straight line between
    // its keys. A thinning a turn back holds such a frame only where it is
    // that line, and its frames left out past the file's own threshold are
    // warned of, near half a turn only past a fifth of a degree more: at
    // 185, its threshold 0.37, a sway of 0.39, 0.50 or 0.54, 0.02 to 0.17
    // past it, reads as stored with no warning, and one of 0.60 or 0.68,
    // 0.23 or 0.31 past, with one; at 200, its threshold 0.40, 0.59 with
    // none and 0.62 with one.
    use CameBack::{Stored, Warned};
    let rows = [
        (185.0, 0.39, Stored),
        (185.0, 0.50, Stored),
        (185.0, 0.54, Stored),
        (185.0, 0.60, Warned(0.60)),
        (185.0, 0.68, Warned(0.68)),
        (200.0, 0.59, Stored),
        (200.0, 0.62, Warned(0.62)),
    ];
    let sways: Vec<(f32, f32)> = rows.iter().map(|&(level, sway, _)| (level, sway)).collect();
    for ((level, sway, wanted), came) in rows.iter().zip(flattened_sways_through_blender(&sways)) {
        let is_as_wanted = match (wanted, &came) {
            (Warned(wanted), Warned(size)) => (size - wanted).abs() < 0.01,
            (Stored, Stored) => true,
            _ => false,
        };
        assert!(is_as_wanted, "{level} {sway}: {came:?}, not {wanted:?}");
    }
}

#[test]
fn past_own_is_how_far_past_the_file_s_own_threshold_a_thinning_leaves_frames_out() {
    let most = |curves: &[Vec<f64>]| curves.iter().flatten().copied().fold(0.0_f64, f64::max);
    // A sway at 90 degrees up 0.35 and back: thinned in the file's own
    // branch it leaves out nothing past its own threshold, though its line
    // is 0.22 degrees off the sway's top; a turn back, at -270, it leaves the
    // sway out whole, its top 0.17 past the file's threshold of 0.18, once
    // and then twice.
    let sway: Vec<f64> = std::iter::repeat_n(90.0, 10)
        .chain((1..=30).map(|frame| 90.0 + 0.35 * f64::from(frame) / 30.0))
        .chain((1..=30).map(|frame| 90.35 - 0.35 * f64::from(frame) / 30.0))
        .chain(std::iter::repeat_n(90.0, 10))
        .collect();
    let past = takes::past_own(&sway, &[0.0, -360.0]);
    assert_eq!(past.len(), 4);
    assert_eq!(most(&past[..2]), 0.0);
    let own_off = sway
        .iter()
        .zip(takes::blender_thinned(&sway))
        .map(|(value, thinned)| (value - thinned).abs())
        .fold(0.0, f64::max);
    assert!((own_off - 0.22).abs() < 0.01, "{own_off}");
    for turned in &past[2..] {
        let top = most(std::slice::from_ref(turned));
        assert!((top - 0.17).abs() < 0.001, "{top}");
    }
    // As speed's Tail01's Y angle, from 180 to 195.5 degrees and back: a turn
    // back, from -180 to -164.5, its threshold is the narrower, and every
    // frame it leaves out the file's own leaves out too, though its line is
    // up to 0.46 degrees off the file's own thinning: none past it.
    let tail: Vec<f64> = (0..=120)
        .map(|frame| 187.75 - 7.75 * (std::f64::consts::TAU * f64::from(frame) / 120.0).cos())
        .collect();
    assert_eq!(most(&takes::past_own(&tail, &[0.0, -360.0])), 0.0);
    let turned = &takes::thinnings(&tail, &[-360.0])[0];
    let apart = turned
        .iter()
        .zip(takes::blender_thinned(&tail))
        .map(|(turned, own)| (turned - own).abs())
        .fold(0.0, f64::max);
    assert!(apart > 0.45, "{apart}");
    // The file's curve the other side of 180, from -180 to -164.5, a turn
    // on is the wider: past the file's own by up to 0.05 degrees.
    let other_side: Vec<f64> = tail.iter().map(|angle| angle - 360.0).collect();
    let top = most(&takes::past_own(&other_side, &[360.0]));
    assert!((top - 0.05).abs() < 0.001, "{top}");
    // A sway at 185 degrees up 0.69 over 15 frames and back: a turn back, at
    // -175, its threshold the narrower, the first thinning keeps frame 17,
    // 0.368 up, where the file's own threshold of 0.370 keeps 18, and leaves
    // out nothing past the file's own; the second, in the file's branch,
    // leaves out frame 17 with the whole sway, its top 0.319 past the file's
    // threshold from the key before.
    let narrow: Vec<f64> = std::iter::repeat_n(185.0, 10)
        .chain((1..=15).map(|frame| 185.0 + 0.69 * f64::from(frame) / 15.0))
        .chain((1..=15).map(|frame| 185.69 - 0.69 * f64::from(frame) / 15.0))
        .chain(std::iter::repeat_n(185.0, 10))
        .collect();
    let past = takes::past_own(&narrow, &[-360.0]);
    assert_eq!(most(&past[..1]), 0.0);
    let top = most(&past[1..]);
    assert!((top - 0.319).abs() < 0.001, "{top}");
    let twice = &takes::thinnings(&narrow, &[-360.0])[1];
    assert!(twice.iter().all(|&value| value == 185.0), "{twice:?}");
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn takes_round_a_turn_come_back_whole_from_two_trips_on_either_frame() {
    use super::animation_constraints_tests::{FAR, moved_by, trips};
    use super::parts_tests::through_blender_with;
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let warned = || thinning_warnings("RoundTurn").len() + thinning_warnings("RoundSway").len();
    // Exported on frame 10 with RoundTurn active, the file's first take,
    // Blender starts both takes' `LowerTorso` X a turn back of where it
    // starts them on frame 0, and thins them there; then on frame 0 in their
    // own branch, and so the other way. Blender writes its takes in name
    // order, so on the second trip RoundSway is the first and the active
    // one, its pose at frame 10 near 30, and on frame 10 too it starts them
    // at 30. So exported on frame 0, or once, each comes back with no
    // warning; exported on frame 10 and then again, RoundSway's sway is the
    // line its thinning a turn away left, which an edit can be, and is
    // warned of.
    for at in [[0.0; 3], FAR] {
        let (dom, model) =
            turned_root_rig(30.0, vec![round_the_turn("RoundTurn"), sway("RoundSway")]);
        let (dom, model) = moved_by(&dom, model, at);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        for (what, once) in trips(&fbx, "") {
            let is_default_on_frame_10 = what == "default export on frame 10";
            let is_on_frame_10 = what.ends_with("on frame 10");
            let what = format!("{at:?} {what}");
            let before = warned();
            let tree = fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap();
            let found = differences(&dom, model, tree.dom(), tree.roots()[0]);
            assert!(found.is_empty(), "{what}:\n{}", found.join("\n"));
            assert_eq!(warned(), before, "{what} warns");
            for (frame, edit) in [("frame 0", ""), ("frame 10", ON_FRAME_10)] {
                let twice = through_blender_with(&once, edit);
                let before = warned();
                let sway_before = thinning_warnings("RoundSway").len();
                let tree = fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap();
                let found = differences(&dom, model, tree.dom(), tree.roots()[0]);
                let what = format!("{what}, then the default export on {frame}");
                assert!(found.is_empty(), "{what}:\n{}", found.join("\n"));
                if is_default_on_frame_10 {
                    let sway = thinning_warnings("RoundSway");
                    assert!(sway.len() > sway_before, "{what} doesn't warn: {sway:?}");
                } else if is_on_frame_10 == (frame == "frame 10") {
                    assert_eq!(warned(), before, "{what} warns");
                }
            }
        }
        // Named so that Blender lists the turning take first, it is the
        // active one on both trips, which start both takes' curves at -330,
        // and the two come back with no warning.
        let (dom, model) =
            turned_root_rig(30.0, vec![round_the_turn("FirstTurn"), sway("SecondSway")]);
        let (dom, model) = moved_by(&dom, model, at);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        let twice = through_blender_with(&through_blender_with(&fbx, ON_FRAME_10), ON_FRAME_10);
        let tree = fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap();
        let found = differences(&dom, model, tree.dom(), tree.roots()[0]);
        assert!(found.is_empty(), "{at:?} first turn:\n{}", found.join("\n"));
        assert!(thinning_warnings("FirstTurn").is_empty());
        assert!(thinning_warnings("SecondSway").is_empty());
    }
}

#[test]
fn a_rig_exported_on_another_frame_than_its_rest_comes_back_at_its_rest() {
    let (dom, model) = rig(vec![sequence("Walk", &WALK), marked("Wave")]);
    // As Blender writes the bones with the scene on a frame of Wave's.
    let tree = edited(&dom, model, |nodes| pose_at_key(nodes, "Wave", 2));
    assert_same(&dom, model, &tree);
}

#[test]
fn the_rest_is_a_matched_take_s_before_a_new_one_s() {
    let (dom, model) = rig(vec![sequence("Walk", &WALK)]);
    // A take made in Blender, named before Walk, that starts posed.
    let tree = edited(&dom, model, |nodes| {
        pose_at_key(nodes, "Walk", 2);
        copy_take(nodes, "Walk", "R15", "Aaa");
        move_key(nodes, "Aaa", &|_| 0, 0.5);
    });
    let root = tree.roots()[0];
    assert_eq!(sequence_named(tree.dom(), root, "Aaa").len(), 1);
    for part in ["LowerTorso", "UpperTorso", "Head"] {
        let found = differences(
            &dom,
            child(&dom, model, &[part]),
            tree.dom(),
            child(tree.dom(), root, &[part]),
        );
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
    let expected = sequence_named(&dom, model, "Walk")[0];
    let back = sequence_named(tree.dom(), root, "Walk")[0];
    assert!(differences(&dom, expected, tree.dom(), back).is_empty());
}

/// Puts the scene on frame 10, inside each take, as it is after editing an
/// animation.
pub(super) const ON_FRAME_10: &str = r#"
bpy.context.scene.frame_set(10)
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_rig_exported_on_another_frame_comes_back_at_its_rest_from_blender() {
    let (dom, model) = rig(vec![sequence("Walk", &WALK), marked("Wave")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &fbx_to_tree(
            &through_blender_takes(&fbx, ON_FRAME_10),
            &BTreeMap::new(),
            "unused",
        )
        .unwrap(),
    );
    assert_same(
        &dom,
        model,
        &fbx_to_tree(
            &super::parts_tests::through_blender_with(&fbx, ON_FRAME_10),
            &BTreeMap::new(),
            "unused",
        )
        .unwrap(),
    );
}

/// Moves the R15's `UpperTorso` bone up in edit mode, which moves the waist
/// and the parts it carries, and exports on frame 10.
const REST_EDITED: &str = r#"
rig = bpy.data.objects["R15"]
bpy.context.view_layer.objects.active = rig
bpy.ops.object.mode_set(mode="EDIT")
bone = rig.data.edit_bones["UpperTorso"]
bone.head.z += 0.1
bone.tail.z += 0.1
bpy.ops.object.mode_set(mode="OBJECT")
bpy.context.scene.frame_set(10)
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_rest_edited_in_blender_on_an_animated_rig_comes_back() {
    use super::parts_tests::{cframe_of, near, through_blender_with};
    // The same edit on the rig with no takes, which slice 2 reads.
    let (bare, bare_model) = rig(vec![]);
    let bare_fbx = tree_to_fbx(&bare, &[bare_model], &Assets::new()).unwrap();
    let expected = fbx_to_tree(
        &through_blender_with(&bare_fbx, REST_EDITED),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    let (dom, model) = rig(vec![sequence("Walk", &WALK), marked("Wave")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    for again in [
        through_blender_takes(&fbx, REST_EDITED),
        through_blender_with(&fbx, REST_EDITED),
    ] {
        let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
        let root = tree.roots()[0];
        let joint = |dom: &WeakDom, root: Ref, path: &[&str], name: &str| match dom
            .get_by_ref(child(dom, root, path))
            .unwrap()
            .properties
            .get(&name.into())
        {
            Some(Variant::CFrame(cframe)) => *cframe,
            other => panic!("{path:?}.{name} is {other:?}"),
        };
        let waist = ["UpperTorso", "Waist"];
        assert!(!near(
            &joint(tree.dom(), root, &waist, "C0"),
            &joint(&dom, model, &waist, "C0")
        ));
        let expected_root = expected.roots()[0];
        for (path, property) in [
            (&waist[..], "C0"),
            (&waist[..], "C1"),
            (&["Head", "Neck"][..], "C0"),
            (&["LeftUpperArm", "LeftShoulder"][..], "C0"),
        ] {
            let (found, wanted) = (
                joint(tree.dom(), root, path, property),
                joint(expected.dom(), expected_root, path, property),
            );
            assert!(
                near(&found, &wanted),
                "{path:?}.{property}: {found:?}, not {wanted:?}"
            );
        }
        for path in [
            &["UpperTorso"][..],
            &["LowerTorso"],
            &["Head"],
            &["LeftHand"],
        ] {
            let (found, wanted) = (
                cframe_of(tree.dom(), root, path),
                cframe_of(expected.dom(), expected_root, path),
            );
            assert!(near(&found, &wanted), "{path:?}: {found:?}, not {wanted:?}");
        }
        for name in ["Walk", "Wave"] {
            let expected = sequence_named(&dom, model, name)[0];
            let back = sequence_named(tree.dom(), root, name)[0];
            let found = differences(&dom, expected, tree.dom(), back);
            assert!(found.is_empty(), "{}", found.join("\n"));
        }
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn two_animated_rigs_come_back_whole_from_blender() {
    let (dom, folder) = pair();
    let fbx = tree_to_fbx(&dom, &[folder], &Assets::new()).unwrap();
    let once = through_blender_takes(&fbx, "");
    // Each action on both rigs.
    assert_eq!(take_names(&once).len(), 6, "{:?}", take_names(&once));
    assert_same(
        &dom,
        folder,
        &fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
    );
    let default = super::tree_tests::through_blender(&fbx);
    assert_same(
        &dom,
        folder,
        &fbx_to_tree(&default, &BTreeMap::new(), "unused").unwrap(),
    );
}

/// The R15 with the game clip at `RBX_FBX_CLIP`, an FBX the clip rules read.
fn game_clip() -> (WeakDom, Ref) {
    let path = std::env::var("RBX_FBX_CLIP").expect("RBX_FBX_CLIP names a clip's FBX");
    let fbx = std::fs::read(&path).unwrap();
    let clip = model::read(&super::fbx_to_keyframe_sequence(&fbx, "Clip").unwrap()).unwrap();
    let mut dom = model::read(include_bytes!("../rigs/R15.rbxmx")).unwrap();
    let model = dom.root().children()[0];
    let mut clip = clip;
    let sequence = clip.root().children()[0];
    clip.transfer(sequence, &mut dom, model);
    let (dom, model) = super::parts_tests::as_read(&dom, model);
    super::parts_tests::as_read(&dom, model)
}

/// Run with `RBX_FBX_CLIP` set to one of the game's clips on the R15, as
/// `omni-forge/assets/animations/humanoid/walk.fbx`.
#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH, and RBX_FBX_CLIP, a game clip's FBX"]
fn a_game_clip_comes_back_whole_from_blenders_default_export() {
    let (dom, model) = game_clip();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let once = through_blender_simplified(&fbx, "", "1.0");
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
    );
    // A key moved a degree is still an edit.
    let edit = r#"
moved = 0
for curve in curves(action("Clip")):
    if "rotation" in curve.data_path and len(curve.keyframe_points) > 4 and moved == 0:
        points = curve.keyframe_points
        points[len(points) // 2].co[1] += 0.0175
        curve.update()
        moved += 1
assert moved == 1, moved
"#;
    let tree = fbx_to_tree(
        &through_blender_simplified(&fbx, edit, "1.0"),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    let expected = sequence_named(&dom, model, "Clip")[0];
    let back = sequence_named(tree.dom(), tree.roots()[0], "Clip")[0];
    assert!(!differences(&dom, expected, tree.dom(), back).is_empty());
}
