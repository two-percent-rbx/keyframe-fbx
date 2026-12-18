//! `AnimationConstraint` joints (`docs/mapping.md`, Joints): the joints of
//! Roblox's Avatar Joint Upgrade, a bone each as a `Motor6D` is, whose rest
//! is its attachments' `CFrame`s. An R15 of them, one of both kinds of
//! joint and omni-forge's forms, from `RBX_FBX_FORMS`, through an FBX and
//! back, through Blender too, near the origin and far from it; an edit to a
//! bone's rest comes back in its attachments, and a take plays on its bones
//! as on a `Motor6D`'s.

use super::{
    Assets, fbx_to_tree,
    generated_tests::{Capture, warnings_about},
    generic, math, model,
    parts_tests::{as_read, cframe_of, near, through_blender_with},
    scene::{self, Kind},
    takes_tests::{
        self, ON_FRAME_10, move_key, sequence, sequence_named, take_names,
        through_blender_simplified, through_blender_takes,
    },
    tree_tests::{child, differences, instance_named, name_of, property, section, through_blender},
    tree_to_fbx,
    writer::{Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Ref, Variant, Vector3},
};
use std::collections::BTreeMap;

const WALK: [(f32, f32, f32); 3] = [(0.0, 0.0, 0.0), (0.1, 0.3, -0.2), (0.25, 0.1, 0.4)];

/// Far from the origin, where float32 is noisy.
pub(super) const FAR: [f32; 3] = [5000.0, 50.0, 3500.0];

/// The joints of the R15 that a mixed rig makes `AnimationConstraint`s.
const MIXED: [&str; 4] = ["Waist", "Neck", "LeftShoulder", "RightHip"];

fn value_of(dom: &WeakDom, instance: Ref, name: &str) -> CFrame {
    match dom
        .get_by_ref(instance)
        .unwrap()
        .properties
        .get(&name.into())
    {
        Some(Variant::CFrame(cframe)) => *cframe,
        other => panic!("{name} is {other:?}"),
    }
}

fn referent_of(dom: &WeakDom, instance: Ref, name: &str) -> Ref {
    match dom
        .get_by_ref(instance)
        .unwrap()
        .properties
        .get(&name.into())
    {
        Some(Variant::Ref(referent)) => *referent,
        other => panic!("{name} is {other:?}"),
    }
}

/// The tree with its `Motor6D`s named in `joints`, or every one, made
/// `AnimationConstraint`s as the Avatar Joint Upgrade makes them: under
/// `Part1`, joining the `<joint>RigAttachment` of each part, which is put at
/// `C0` on `Part0` and `C1` on `Part1`, and made where there is none. It is
/// the tree as a file gives it.
pub(super) fn with_animation_constraints(
    dom: &WeakDom,
    root: Ref,
    joints: Option<&[&str]>,
) -> (WeakDom, Ref) {
    let mut dom = model::read(&model::write_binary(dom, &[root]).unwrap()).unwrap();
    let root = dom.root().children()[0];
    let motors: Vec<Ref> = dom
        .descendants_of(root)
        .filter(|instance| {
            instance.class == "Motor6D"
                && joints.is_none_or(|joints| joints.contains(&instance.name.as_str()))
        })
        .map(|instance| instance.referent())
        .collect();
    for motor in motors {
        let instance = dom.get_by_ref(motor).unwrap();
        let name = instance.name.clone();
        let parent = instance.parent();
        let ends = [
            (
                referent_of(&dom, motor, "Part0"),
                value_of(&dom, motor, "C0"),
            ),
            (
                referent_of(&dom, motor, "Part1"),
                value_of(&dom, motor, "C1"),
            ),
        ];
        let attachment_name = format!("{name}RigAttachment");
        let attachments = ends.map(|(part, cframe)| {
            let found = dom
                .get_by_ref(part)
                .unwrap()
                .children()
                .iter()
                .copied()
                .find(|&child| {
                    let child = dom.get_by_ref(child).unwrap();
                    child.class == "Attachment" && child.name == attachment_name
                });
            match found {
                Some(found) => {
                    dom.get_by_ref_mut(found)
                        .unwrap()
                        .properties
                        .insert("CFrame".into(), Variant::CFrame(cframe));
                    found
                }
                None => dom.insert(
                    part,
                    InstanceBuilder::new("Attachment")
                        .with_name(attachment_name.as_str())
                        .with_property("CFrame", cframe),
                ),
            }
        });
        dom.destroy(motor);
        dom.insert(
            parent,
            InstanceBuilder::new("AnimationConstraint")
                .with_name(name.as_str())
                .with_property("Attachment0", attachments[0])
                .with_property("Attachment1", attachments[1]),
        );
    }
    as_read(&dom, root)
}

/// The R15 with `sequences` in it, as a file gives it, `Motor6D`s and all.
fn motor_r15(sequences: Vec<InstanceBuilder>) -> (WeakDom, Ref) {
    takes_tests::rig(sequences)
}

/// The R15 with `sequences`, its joints `AnimationConstraint`s, or only
/// those in `joints`.
fn r15(joints: Option<&[&str]>, sequences: Vec<InstanceBuilder>) -> (WeakDom, Ref) {
    let (dom, model) = motor_r15(sequences);
    with_animation_constraints(&dom, model, joints)
}

/// The tree with the neck's saved `Transform` turned and its physics set,
/// as a ragdoll's is: `IsKinematic` off, `MaxForce` and `MaxTorque` set.
fn with_physics(dom: &WeakDom, root: Ref) -> (WeakDom, Ref) {
    let mut dom = model::read(&model::write_binary(dom, &[root]).unwrap()).unwrap();
    let root = dom.root().children()[0];
    let neck = instance_named(&dom, child(&dom, root, &["Head"]), "Neck").referent();
    let (sin, cos) = 0.5f32.sin_cos();
    let turned = CFrame::new(
        Vector3::new(0.0, 0.0, 0.0),
        rbx_dom_weak::types::Matrix3::new(
            Vector3::new(cos, 0.0, sin),
            Vector3::new(0.0, 1.0, 0.0),
            Vector3::new(-sin, 0.0, cos),
        ),
    );
    let properties = &mut dom.get_by_ref_mut(neck).unwrap().properties;
    properties.insert("Transform".into(), Variant::CFrame(turned));
    properties.insert("IsKinematic".into(), Variant::Bool(false));
    properties.insert("MaxForce".into(), Variant::Float32(1250.5));
    properties.insert("MaxTorque".into(), Variant::Float32(800.25));
    as_read(&dom, root)
}

/// The tree moved by `by`: each part's `CFrame` and each model's pivot.
pub(super) fn moved_by(dom: &WeakDom, root: Ref, by: [f32; 3]) -> (WeakDom, Ref) {
    let mut dom = model::read(&model::write_binary(dom, &[root]).unwrap()).unwrap();
    let root = dom.root().children()[0];
    let shift = |cframe: &CFrame| {
        CFrame::new(
            Vector3::new(
                cframe.position.x + by[0],
                cframe.position.y + by[1],
                cframe.position.z + by[2],
            ),
            cframe.orientation,
        )
    };
    let all: Vec<Ref> = std::iter::once(root)
        .chain(dom.descendants_of(root).map(|instance| instance.referent()))
        .collect();
    for referent in all {
        let instance = dom.get_by_ref_mut(referent).unwrap();
        let is_part = model::is_a(instance, "BasePart");
        let properties = &mut instance.properties;
        if is_part && let Some(Variant::CFrame(cframe)) = properties.get(&"CFrame".into()) {
            let moved = shift(cframe);
            properties.insert("CFrame".into(), Variant::CFrame(moved));
        }
        if let Some(Variant::OptionalCFrame(Some(pivot))) = properties.get(&"WorldPivotData".into())
        {
            let moved = shift(pivot);
            properties.insert(
                "WorldPivotData".into(),
                Variant::OptionalCFrame(Some(moved)),
            );
        }
    }
    as_read(&dom, root)
}

/// That the tree came back as `expected`, a tree as a file gives it.
fn assert_same(expected: &WeakDom, root: Ref, tree: &super::Tree, what: &str) {
    assert_eq!(tree.roots().len(), 1, "{what}");
    let found = differences(expected, root, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "{what}:\n{}", found.join("\n"));
    let compared = super::compare_models(expected, root, tree.dom(), tree.roots()[0]);
    assert!(compared.is_match(), "{what}: {:?}", compared.differences);
}

/// Each bone of the file: its name, its FBX parent's and its
/// `roblox_class`.
fn bones(fbx: &[u8]) -> Vec<(String, Option<String>, Option<String>)> {
    let nodes = super::reader::read(fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    let mut found: Vec<_> = objects
        .objects
        .iter()
        .filter(|object| object.kind == Kind::Bone)
        .map(|object| {
            let class = object
                .properties
                .iter()
                .find(|property| property.name == generic::CLASS)
                .and_then(|property| property.values.first())
                .and_then(|value| value.as_bytes())
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned());
            let parent = object
                .parent
                .map(|parent| objects.objects[parent].name.clone());
            (object.name.clone(), parent, class)
        })
        .collect();
    found.sort();
    found
}

/// The bone named `name` moved `by` studs along Roblox's Y, its parent's Y
/// in the R15, as a move in edit mode moves its rest and what hangs from
/// it.
fn raise_bone(nodes: &mut [Node], name: &str, by: f64) {
    let bone = section(nodes, "Objects")
        .iter_mut()
        .find(|node| {
            node.name == "Model"
                && name_of(node) == name
                && matches!(&node.props[2], Value::String(kind) if kind == b"LimbNode")
        })
        .unwrap_or_else(|| panic!("no bone {name}"));
    let translation = property(bone, "Lcl Translation");
    let Value::F64(y) = &mut translation.props[5] else {
        panic!("a translation is doubles")
    };
    *y += by;
}

/// The tree read from the FBX of `dom` after `edit`.
fn edited(dom: &WeakDom, root: Ref, edit: impl FnOnce(&mut Vec<Node>)) -> super::Tree {
    super::tree_tests::edited(dom, &[root], edit)
}

/// An `AnimationConstraint`'s attachments' `CFrame`s, by the path of its
/// `Part1` and its name.
pub(super) fn attachments(dom: &WeakDom, root: Ref, part1: &str, name: &str) -> [CFrame; 2] {
    let joint = instance_named(dom, child(dom, root, &[part1]), name).referent();
    ["Attachment0", "Attachment1"].map(|end| value_of(dom, referent_of(dom, joint, end), "CFrame"))
}

/// A `Motor6D`'s `C0` and `C1`.
pub(super) fn frames(dom: &WeakDom, root: Ref, part1: &str, name: &str) -> [CFrame; 2] {
    let joint = instance_named(dom, child(dom, root, &[part1]), name).referent();
    ["C0", "C1"].map(|property| value_of(dom, joint, property))
}

/// The part each joint of the R15 moves, by the joint's name.
const JOINTS: [(&str, &str); 15] = [
    ("Root", "LowerTorso"),
    ("Waist", "UpperTorso"),
    ("Neck", "Head"),
    ("LeftShoulder", "LeftUpperArm"),
    ("LeftElbow", "LeftLowerArm"),
    ("LeftWrist", "LeftHand"),
    ("RightShoulder", "RightUpperArm"),
    ("RightElbow", "RightLowerArm"),
    ("RightWrist", "RightHand"),
    ("LeftHip", "LeftUpperLeg"),
    ("LeftKnee", "LeftLowerLeg"),
    ("LeftAnkle", "LeftFoot"),
    ("RightHip", "RightUpperLeg"),
    ("RightKnee", "RightLowerLeg"),
    ("RightAnkle", "RightFoot"),
];

/// Whether two places are one within `near`'s tolerance, or four float32
/// steps at the larger of their coordinates, far from the origin.
fn near_at(a: &CFrame, b: &CFrame) -> bool {
    let largest = [a.position, b.position]
        .iter()
        .flat_map(|position| [position.x, position.y, position.z])
        .fold(0.0f32, |largest, value| largest.max(value.abs()));
    let tolerance = (4.0 * (largest.next_up() - largest)).max(1e-4);
    let is_close = |a: Vector3, b: Vector3| {
        (a.x - b.x).abs() <= tolerance
            && (a.y - b.y).abs() <= tolerance
            && (a.z - b.z).abs() <= tolerance
    };
    is_close(a.position, b.position)
        && near(
            &CFrame::new(Vector3::new(0.0, 0.0, 0.0), a.orientation),
            &CFrame::new(Vector3::new(0.0, 0.0, 0.0), b.orientation),
        )
}

/// That each joint of `tree` is where the same joint of `motors` is: an
/// `AnimationConstraint`'s attachments at the `Motor6D`'s `C0` and `C1`,
/// and every part where the other tree has it.
fn assert_like_motors(motors: &super::Tree, tree: &super::Tree, what: &str) {
    let (motor_dom, motor_root) = (motors.dom(), motors.roots()[0]);
    let (dom, root) = (tree.dom(), tree.roots()[0]);
    for (joint, part) in JOINTS {
        let wanted = frames(motor_dom, motor_root, part, joint);
        let class = instance_named(dom, child(dom, root, &[part]), joint)
            .class
            .to_string();
        let found = if class == "AnimationConstraint" {
            attachments(dom, root, part, joint)
        } else {
            frames(dom, root, part, joint)
        };
        for (found, wanted) in found.iter().zip(&wanted) {
            assert!(
                near(found, wanted),
                "{what}: {joint}: {found:?}, not {wanted:?}"
            );
        }
        let (found, wanted) = (
            cframe_of(dom, root, &[part]),
            cframe_of(motor_dom, motor_root, &[part]),
        );
        assert!(
            near_at(&found, &wanted),
            "{what}: {part}: {found:?}, not {wanted:?}"
        );
    }
}

/// That each `AnimationConstraint` of the tree holds its `Part1` where it
/// is: `Part0`'s `CFrame` times `Attachment0`'s is `Part1`'s times
/// `Attachment1`'s.
pub(super) fn assert_held(dom: &WeakDom, root: Ref, what: &str) {
    let constraints: Vec<Ref> = dom
        .descendants_of(root)
        .filter(|instance| instance.class == "AnimationConstraint")
        .map(|instance| instance.referent())
        .collect();
    for constraint in constraints {
        let [at0, at1] = ["Attachment0", "Attachment1"].map(|end| {
            let attachment = referent_of(dom, constraint, end);
            let part = dom.get_by_ref(attachment).unwrap().parent();
            let frame = |instance: Ref| model::frame_of(&value_of(dom, instance, "CFrame"));
            frame(part).mul(&frame(attachment))
        });
        let name = &dom.get_by_ref(constraint).unwrap().name;
        let held = super::to_model::cframe(&at0);
        let at = super::to_model::cframe(&at1);
        assert!(near_at(&held, &at), "{what}: {name}: {held:?} isn't {at:?}");
    }
}

#[test]
fn an_animation_constraint_r15_has_an_armature_of_its_joints() {
    let (motors, motors_model) = motor_r15(vec![]);
    let (dom, model) = r15(None, vec![]);
    let motor_bones = bones(&tree_to_fbx(&motors, &[motors_model], &Assets::new()).unwrap());
    let found = bones(&tree_to_fbx(&dom, &[model], &Assets::new()).unwrap());
    // The same bones under the same parents, each joint's of its class.
    assert_eq!(found.len(), motor_bones.len());
    for ((name, parent, class), (motor_name, motor_parent, motor_class)) in
        found.iter().zip(&motor_bones)
    {
        assert_eq!((name, parent), (motor_name, motor_parent));
        let wanted = motor_class
            .as_deref()
            .map(|class| class.replace("Motor6D", "AnimationConstraint"));
        assert_eq!(class, &wanted, "{name}");
    }
    assert_eq!(
        found
            .iter()
            .filter(|(_, _, class)| class.as_deref() == Some("AnimationConstraint"))
            .count(),
        15
    );
}

#[test]
fn an_animation_constraint_r15_comes_back_the_same_near_and_far() {
    for at in [[0.0; 3], FAR] {
        let (dom, model) = r15(None, vec![]);
        let (dom, model) = with_physics(&dom, model);
        let (dom, model) = moved_by(&dom, model, at);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        assert_same(&dom, model, &tree, &format!("{at:?}"));
    }
}

#[test]
fn a_mixed_rig_comes_back_the_same() {
    let (dom, model) = r15(Some(&MIXED), vec![sequence("Walk", &WALK)]);
    let found = bones(&tree_to_fbx(&dom, &[model], &Assets::new()).unwrap());
    let class_of = |name: &str| {
        found
            .iter()
            .find(|(bone, _, _)| bone == name)
            .and_then(|(_, _, class)| class.clone())
    };
    assert_eq!(class_of("Head").as_deref(), Some("AnimationConstraint"));
    assert_eq!(class_of("LeftLowerArm").as_deref(), Some("Motor6D"));
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
        "mixed",
    );
}

#[test]
fn a_bone_moved_in_edit_mode_comes_back_in_its_attachments() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let edit = |nodes: &mut Vec<Node>| raise_bone(nodes, "UpperTorso", 0.25);
    let (motors, motors_model) = motor_r15(vec![]);
    let expected = edited(&motors, motors_model, edit);
    for joints in [None, Some(&MIXED[..])] {
        let what = format!("{joints:?}");
        let (dom, model) = r15(joints, vec![]);
        let tree = edited(&dom, model, edit);
        assert_like_motors(&expected, &tree, &what);
        assert_held(tree.dom(), tree.roots()[0], &what);
        // The waist's Attachment0, on the lower torso, took the move, and
        // its Attachment1 and every other joint's are as they were.
        let root = tree.roots()[0];
        let [a0, a1] = attachments(tree.dom(), root, "UpperTorso", "Waist");
        let [a0_was, a1_was] = attachments(&dom, model, "UpperTorso", "Waist");
        assert!(
            (a0.position.y - a0_was.position.y - 0.25).abs() < 1e-5,
            "{what}"
        );
        assert_eq!(
            (a0.position.x, a0.position.z, a0.orientation),
            (a0_was.position.x, a0_was.position.z, a0_was.orientation),
            "{what}"
        );
        assert_eq!(a1, a1_was, "{what}");
        let neck = attachments(tree.dom(), root, "Head", "Neck");
        assert_eq!(neck, attachments(&dom, model, "Head", "Neck"), "{what}");
        assert!(
            !warnings_about("The AnimationConstraints Waist aren't at their rest").is_empty(),
            "{what}"
        );
    }
}

#[test]
fn a_part_moved_off_its_bone_gets_a_new_attachment1() {
    let edit = |nodes: &mut Vec<Node>| {
        // The head's mesh a stud along an axis of its bone.
        let head = section(nodes, "Objects")
            .iter_mut()
            .find(|node| {
                node.name == "Model"
                    && name_of(node) == "Head"
                    && matches!(&node.props[2], Value::String(kind) if kind == b"Mesh")
            })
            .unwrap();
        let Value::F64(x) = property(head, "Lcl Translation").props[4] else {
            panic!("a translation is three doubles")
        };
        property(head, "Lcl Translation").props[4] = Value::F64(x + 1.0);
    };
    let (motors, motors_model) = motor_r15(vec![]);
    let expected = edited(&motors, motors_model, edit);
    let (dom, model) = r15(None, vec![]);
    let tree = edited(&dom, model, edit);
    assert_like_motors(&expected, &tree, "head moved");
    assert_held(tree.dom(), tree.roots()[0], "head moved");
    let root = tree.roots()[0];
    let [a0, _] = attachments(tree.dom(), root, "Head", "Neck");
    assert_eq!(a0, attachments(&dom, model, "Head", "Neck")[0]);
}

/// The name of the FBX parent of the node whose id is `id`.
fn parent_name(nodes: &mut [Node], id: i64) -> String {
    let parent = section(nodes, "Connections")
        .iter()
        .find_map(
            |connection| match (&connection.props[1], &connection.props[2]) {
                (Value::I64(child), Value::I64(parent)) if *child == id => Some(*parent),
                _ => None,
            },
        )
        .unwrap();
    section(nodes, "Objects")
        .iter()
        .find(|node| matches!(node.props[0], Value::I64(found) if found == parent))
        .map(name_of)
        .unwrap()
}

#[test]
fn an_attachment_moved_off_its_bone_is_put_back_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model) = r15(None, vec![]);
    let tree = edited(&dom, model, |nodes| {
        // The neck's attachment on the torso, half a stud along X.
        let ids: Vec<i64> = section(nodes, "Objects")
            .iter()
            .filter(|node| node.name == "Model" && name_of(node) == "NeckRigAttachment")
            .map(|node| match node.props[0] {
                Value::I64(id) => id,
                _ => panic!("a node's id is an i64"),
            })
            .collect();
        let id = *ids
            .iter()
            .find(|&&id| parent_name(nodes, id) == "UpperTorso")
            .unwrap();
        let attachment = section(nodes, "Objects")
            .iter_mut()
            .find(|node| matches!(node.props[0], Value::I64(found) if found == id))
            .unwrap();
        let Value::F64(x) = property(attachment, "Lcl Translation").props[4] else {
            panic!("a translation is three doubles")
        };
        property(attachment, "Lcl Translation").props[4] = Value::F64(x + 0.5);
    });
    assert_same(&dom, model, &tree, "attachment moved");
    assert!(!warnings_about("NeckRigAttachment's empty was moved off Neck's bone").is_empty());
}

/// Parts `A`, `B` welded to it and `C` on an `AnimationConstraint` from
/// `B`, whose bone hangs from `A`'s, as a file gives them.
fn welded_then_jointed() -> (WeakDom, Ref) {
    let at = |x: f32| {
        CFrame::new(
            Vector3::new(x, 0.0, 0.0),
            rbx_dom_weak::types::Matrix3::identity(),
        )
    };
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(dom.root_ref(), InstanceBuilder::new("Model").with_name("M"));
    let part = |name: &str, x: f32| {
        InstanceBuilder::new("Part")
            .with_name(name)
            .with_property("CFrame", at(x))
            .with_property("Size", Vector3::new(2.0, 1.5, 3.0))
    };
    let a = dom.insert(model, part("A", 0.0));
    let b = dom.insert(model, part("B", 3.0));
    let c = dom.insert(model, part("C", 6.0));
    dom.insert(
        b,
        InstanceBuilder::new("Weld")
            .with_name("AB")
            .with_property("Part0", a)
            .with_property("Part1", b)
            .with_property("C0", at(3.0))
            .with_property("C1", at(0.0)),
    );
    let a0 = dom.insert(
        b,
        InstanceBuilder::new("Attachment")
            .with_name("BC0")
            .with_property("CFrame", at(1.5)),
    );
    let a1 = dom.insert(
        c,
        InstanceBuilder::new("Attachment")
            .with_name("BC1")
            .with_property("CFrame", at(-1.5)),
    );
    dom.insert(
        c,
        InstanceBuilder::new("AnimationConstraint")
            .with_name("BC")
            .with_property("Attachment0", a0)
            .with_property("Attachment1", a1),
    );
    as_read(&dom, model)
}

#[test]
fn a_joint_from_a_welded_part_takes_its_bone_s_move() {
    let (dom, model) = welded_then_jointed();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
        "unedited",
    );
    let tree = edited(&dom, model, |nodes| raise_bone(nodes, "C", 0.25));
    let root = tree.roots()[0];
    assert_held(tree.dom(), root, "raised");
    let [a0, a1] = attachments(tree.dom(), root, "C", "BC");
    let [a0_was, a1_was] = attachments(&dom, model, "C", "BC");
    assert!(
        (a0.position.y - a0_was.position.y - 0.25).abs() < 1e-5,
        "{a0:?}"
    );
    assert_eq!(a1, a1_was);
}

#[test]
fn takes_play_on_an_animation_constraint_r15_as_on_a_motor6d_one() {
    let sequences = || vec![sequence("Walk", &WALK)];
    let (motors, motors_model) = motor_r15(sequences());
    let (dom, model) = r15(None, sequences());
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_eq!(take_names(&fbx), ["Walk"]);
    let nodes = generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    assert!(!takes_tests::curves_of(&nodes, "Walk").is_empty());
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
        "take",
    );
    // A key moved is refitted as it is on the Motor6D rig.
    let edit = |nodes: &mut Vec<Node>| move_key(nodes, "Walk", &|count| count / 2, 0.2);
    let expected = takes_tests::edited(&motors, motors_model, edit);
    let tree = takes_tests::edited(&dom, model, edit);
    let wanted = sequence_named(expected.dom(), expected.roots()[0], "Walk")[0];
    let found = sequence_named(tree.dom(), tree.roots()[0], "Walk")[0];
    assert!(
        !differences(
            &dom,
            sequence_named(&dom, model, "Walk")[0],
            tree.dom(),
            found
        )
        .is_empty()
    );
    // A refitted sequence has a new UniqueId.
    let found: Vec<String> = differences(expected.dom(), wanted, tree.dom(), found)
        .into_iter()
        .filter(|line| !line.starts_with("/Walk.UniqueId:"))
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_bone_moved_in_edit_mode_on_an_animated_rig_comes_back_in_its_attachments() {
    let edit = |nodes: &mut Vec<Node>| raise_bone(nodes, "UpperTorso", 0.25);
    let (bare, bare_model) = motor_r15(vec![]);
    let expected = edited(&bare, bare_model, edit);
    let (dom, model) = r15(None, vec![sequence("Walk", &WALK)]);
    let tree = edited(&dom, model, edit);
    assert_like_motors(&expected, &tree, "animated");
    assert_held(tree.dom(), tree.roots()[0], "animated");
    let expected = sequence_named(&dom, model, "Walk")[0];
    let back = sequence_named(tree.dom(), tree.roots()[0], "Walk")[0];
    let found = differences(&dom, expected, tree.dom(), back);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The Blender trips a test makes: the default export and the takes'
/// (the fixtures'), each on frame 0 and on frame 10, after `edit`.
pub(super) fn trips(fbx: &[u8], edit: &str) -> Vec<(String, Vec<u8>)> {
    let on_frame_10 = format!("{edit}\n{ON_FRAME_10}");
    vec![
        ("default export".to_owned(), through_blender_with(fbx, edit)),
        (
            "default export on frame 10".to_owned(),
            through_blender_with(fbx, &on_frame_10),
        ),
        ("takes' export".to_owned(), through_blender_takes(fbx, edit)),
        (
            "takes' export on frame 10".to_owned(),
            through_blender_takes(fbx, &on_frame_10),
        ),
    ]
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_animation_constraint_r15_and_a_mixed_one_come_back_the_same_through_blender() {
    for at in [[0.0; 3], FAR] {
        for joints in [None, Some(&MIXED[..])] {
            let (dom, model) = r15(joints, vec![sequence("Walk", &WALK)]);
            let (dom, model) = with_physics(&dom, model);
            let (dom, model) = moved_by(&dom, model, at);
            let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
            for (what, once) in trips(&fbx, "") {
                let what = format!("{at:?} {joints:?} {what}");
                let tree = fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap();
                assert_same(&dom, model, &tree, &what);
                let twice = through_blender(&once);
                let tree = fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap();
                assert_same(&dom, model, &tree, &format!("{what}, twice"));
            }
        }
    }
}

/// Moves the R15's `UpperTorso` bone up in edit mode, which moves the waist
/// and the parts it carries.
const REST_EDITED: &str = r#"
rig = bpy.data.objects["R15"]
bpy.context.view_layer.objects.active = rig
bpy.ops.object.mode_set(mode="EDIT")
bone = rig.data.edit_bones["UpperTorso"]
bone.head.z += 0.1
bone.tail.z += 0.1
bpy.ops.object.mode_set(mode="OBJECT")
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_bone_moved_in_edit_mode_in_blender_comes_back_in_its_attachments() {
    let walk_of = |tree: &super::Tree| sequence_named(tree.dom(), tree.roots()[0], "Walk")[0];
    let read = |fbx: &[u8]| fbx_to_tree(fbx, &BTreeMap::new(), "unused").unwrap();
    // The tree written again and through Blender's default export.
    let again = |tree: &super::Tree| {
        let fbx = tree_to_fbx(tree.dom(), &[tree.roots()[0]], &Assets::new()).unwrap();
        read(&through_blender(&fbx))
    };
    for at in [[0.0; 3], FAR] {
        let (motors, motors_model) = motor_r15(vec![sequence("Walk", &WALK)]);
        let (motors, motors_model) = moved_by(&motors, motors_model, at);
        let motors_fbx = tree_to_fbx(&motors, &[motors_model], &Assets::new()).unwrap();
        let motor_trips = trips(&motors_fbx, REST_EDITED);
        for joints in [None, Some(&MIXED[..])] {
            let (dom, model) = r15(joints, vec![sequence("Walk", &WALK)]);
            let (dom, model) = moved_by(&dom, model, at);
            let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
            for ((what, once), (_, motors_once)) in
                trips(&fbx, REST_EDITED).into_iter().zip(&motor_trips)
            {
                let what = format!("{at:?} {joints:?} {what}");
                let expected = read(motors_once);
                let tree = read(&once);
                assert_like_motors(&expected, &tree, &what);
                assert_held(tree.dom(), tree.roots()[0], &what);
                let walk = sequence_named(&dom, model, "Walk")[0];
                let found = differences(&dom, walk, tree.dom(), walk_of(&tree));
                assert!(found.is_empty(), "{what}:\n{}", found.join("\n"));
                // A second trip leaves the edit as it is.
                let twice = again(&tree);
                let found = differences(tree.dom(), tree.roots()[0], twice.dom(), twice.roots()[0]);
                assert!(found.is_empty(), "{what}, twice:\n{}", found.join("\n"));
            }
        }
    }
}

/// Exports the R15 with its waist posed, half a radian about X, and no
/// takes.
const POSED: &str = r#"
rig = bpy.data.objects["R15"]
rig.pose.bones["UpperTorso"].rotation_mode = "XYZ"
rig.pose.bones["UpperTorso"].rotation_euler = (0.5, 0.0, 0.0)
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_export_made_posed_keeps_the_pose_in_the_attachments() {
    for at in [[0.0; 3], FAR] {
        let (motors, motors_model) = motor_r15(vec![]);
        let (motors, motors_model) = moved_by(&motors, motors_model, at);
        let motors_fbx = tree_to_fbx(&motors, &[motors_model], &Assets::new()).unwrap();
        let expected = fbx_to_tree(
            &through_blender_with(&motors_fbx, POSED),
            &BTreeMap::new(),
            "unused",
        )
        .unwrap();
        for joints in [None, Some(&MIXED[..])] {
            let what = format!("{at:?} {joints:?}");
            let (dom, model) = r15(joints, vec![]);
            let (dom, model) = moved_by(&dom, model, at);
            let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
            let tree = fbx_to_tree(
                &through_blender_with(&fbx, POSED),
                &BTreeMap::new(),
                "unused",
            )
            .unwrap();
            assert_like_motors(&expected, &tree, &what);
            assert_held(tree.dom(), tree.roots()[0], &what);
            assert!(
                !near(
                    &cframe_of(tree.dom(), tree.roots()[0], &["Head"]),
                    &cframe_of(&dom, model, &["Head"])
                ),
                "{what}"
            );
        }
    }
}

/// `RBX_FBX_AJU`: an R15 Studio built from a `HumanoidDescription`, its
/// joints `AnimationConstraint`s, saved as an `.rbxm`; Roblox's asset, so
/// not kept in the repository.
fn real_rig() -> (WeakDom, Ref) {
    let path = std::env::var("RBX_FBX_AJU").expect("RBX_FBX_AJU names an .rbxm of an R15");
    let dom = model::read(&std::fs::read(path).unwrap()).unwrap();
    let root = dom.root().children()[0];
    as_read(&dom, root)
}

#[test]
#[ignore = "needs RBX_FBX_AJU, an R15 of AnimationConstraints Studio built"]
fn a_real_animation_constraint_r15_comes_back_the_same_and_takes_an_edit() {
    let (dom, model) = real_rig();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let found = bones(&fbx);
    assert_eq!(
        found
            .iter()
            .filter(|(_, _, class)| class.as_deref() == Some("AnimationConstraint"))
            .count(),
        15,
        "{found:?}"
    );
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
        "real",
    );
    let tree = edited(&dom, model, |nodes| raise_bone(nodes, "UpperTorso", 0.25));
    assert_held(tree.dom(), tree.roots()[0], "real, edited");
}

#[test]
#[ignore = "needs RBX_FBX_AJU, an R15 of AnimationConstraints Studio built, and Blender 5.3"]
fn a_real_animation_constraint_r15_comes_back_the_same_through_blender() {
    let (dom, model) = real_rig();
    for at in [[0.0; 3], FAR] {
        let (dom, model) = moved_by(&dom, model, at);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        for (what, once) in trips(&fbx, "") {
            let what = format!("{at:?} {what}");
            let tree = fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap();
            assert_same(&dom, model, &tree, &what);
            let twice = through_blender(&once);
            let tree = fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap();
            assert_same(&dom, model, &tree, &format!("{what}, twice"));
        }
    }
}

/// Omni-forge's forms, from `RBX_FBX_FORMS`.
const FORMS: [&str; 3] = ["bulwark", "cinder", "speed"];

fn form(name: &str) -> (WeakDom, Ref) {
    let folder = std::env::var("RBX_FBX_FORMS").expect("RBX_FBX_FORMS names the forms' folder");
    let bytes = std::fs::read(std::path::Path::new(&folder).join(format!("{name}.rbxm"))).unwrap();
    let dom = model::read(&bytes).unwrap();
    let root = dom.root().children()[0];
    as_read(&dom, root)
}

/// That each `AnimationConstraint` of the form is a bone of an armature.
fn assert_armature(dom: &WeakDom, model: Ref, fbx: &[u8], name: &str) {
    let constraints = dom
        .descendants_of(model)
        .filter(|instance| instance.class == "AnimationConstraint")
        .count();
    assert!(constraints > 0, "{name}");
    let found = bones(fbx);
    let jointed = found
        .iter()
        .filter(|(_, _, class)| class.as_deref() == Some("AnimationConstraint"))
        .count();
    assert_eq!(jointed, constraints, "{name}: {found:?}");
}

#[test]
#[ignore = "needs RBX_FBX_FORMS, the folder of omni-forge's forms"]
fn each_form_has_an_armature_of_its_animation_constraints_and_comes_back_the_same() {
    for name in FORMS {
        let (dom, model) = form(name);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        assert_armature(&dom, model, &fbx, name);
        let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        let found = without_take_ids(differences(&dom, model, tree.dom(), tree.roots()[0]));
        assert!(found.is_empty(), "{name}:\n{}", found.join("\n"));
    }
}

#[test]
#[ignore = "needs RBX_FBX_FORMS, the folder of omni-forge's forms, and Blender 5.3"]
fn each_form_comes_back_the_same_through_blender() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    for name in FORMS {
        for at in [[0.0; 3], FAR] {
            let (dom, model) = form(name);
            let (dom, model) = moved_by(&dom, model, at);
            let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
            for (what, once) in trips(&fbx, "") {
                let what = format!("{name} {at:?} {what}");
                let tree = fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap();
                let found = without_take_ids(differences(&dom, model, tree.dom(), tree.roots()[0]));
                assert!(found.is_empty(), "{what}:\n{}", found.join("\n"));
                let twice = through_blender(&once);
                let tree = fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap();
                let found = without_take_ids(differences(&dom, model, tree.dom(), tree.roots()[0]));
                assert!(found.is_empty(), "{what}, twice:\n{}", found.join("\n"));
            }
        }
    }
    // Speed's tail joints are read at their rest, so none is warned of.
    let warned = warnings_about("Tail");
    assert!(warned.is_empty(), "{warned:?}");
}

/// Moves the middle key of a curve of speed's `Tail20`, deep in its tail, in
/// TailRun: `PATH`'s axis `INDEX` by `BY`.
const TAIL_MOVED: &str = r#"
moved = 0
for curve in curves(action("TailRun")):
    if curve.data_path == 'pose.bones["Tail20"].PATH' and curve.array_index == INDEX:
        points = curve.keyframe_points
        points[len(points) // 2].co[1] += BY
        curve.update()
        moved += 1
assert moved == 1, moved
"#;

/// The largest move of `bone` between two sequences over their keyframes'
/// times: in studs and in radians.
fn largest_move(dom: &WeakDom, sequence: Ref, other: &WeakDom, other_sequence: Ref) -> [f64; 2] {
    let read = |dom: &WeakDom, sequence: Ref| {
        super::sequence::read(&model::write_binary(dom, &[sequence]).unwrap()).unwrap()
    };
    let (first, second) = (read(dom, sequence), read(other, other_sequence));
    let pose_of = |sequence: &super::sequence::Sequence| {
        sequence
            .names
            .iter()
            .position(|name| name == "Tail20")
            .expect("Tail20 has a pose")
    };
    let (pose, other_pose) = (pose_of(&first), pose_of(&second));
    let last = first.times.last().copied().unwrap_or_default();
    (0..=600).map(|step| last * f64::from(step) / 600.0).fold(
        [0.0f64; 2],
        |[studs, radians], time| {
            let rest = super::sequence::REST;
            let (a, b) = (
                first.sample(pose, time).unwrap_or(rest),
                second.sample(other_pose, time).unwrap_or(rest),
            );
            [
                studs.max(math::length(&math::sub(&a.0, &b.0))),
                radians.max(math::angle_between(&a.1, &b.1)),
            ]
        },
    )
}

/// The sequence named `name` under the tree's `Animations` folder.
fn animation(dom: &WeakDom, model: Ref, name: &str) -> Ref {
    child(dom, model, &["Animations", name])
}

#[test]
#[ignore = "needs RBX_FBX_FORMS, the folder of omni-forge's forms, and Blender 5.3"]
fn a_small_edit_deep_in_speed_s_tail_comes_back_near_and_far() {
    // A hundredth of a stud along X, and about a tenth of a degree: the
    // quaternion's X moved by the sine of half of it.
    let edits = [
        ("location", "0", "0.01", [0.005, 0.015], [0.0, 0.0005]),
        (
            "rotation_quaternion",
            "1",
            "0.000873",
            [0.0, 0.005],
            [0.1f64.to_radians() / 2.0, 0.1f64.to_radians() * 1.5],
        ),
    ];
    for at in [[0.0; 3], FAR] {
        let (dom, model) = form("speed");
        let (dom, model) = moved_by(&dom, model, at);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        for (path, index, by, studs, radians) in edits {
            let what = format!("{at:?} {path} by {by}");
            let edit = TAIL_MOVED
                .replace("PATH", path)
                .replace("INDEX", index)
                .replace("BY", by);
            let tree = fbx_to_tree(
                &through_blender_simplified(&fbx, &edit, "1.0"),
                &BTreeMap::new(),
                "unused",
            )
            .unwrap();
            // TailRun is fitted again, and all else comes back as it was.
            let found = without_take_ids(differences(&dom, model, tree.dom(), tree.roots()[0]));
            assert!(
                found
                    .iter()
                    .any(|line| line.starts_with("/XLR8/Animations/TailRun")),
                "{what}: TailRun isn't fitted again"
            );
            let others: Vec<&String> = found
                .iter()
                .filter(|line| !line.starts_with("/XLR8/Animations/TailRun"))
                .collect();
            assert!(others.is_empty(), "{what}:\n{others:?}");
            // The fit holds the edit.
            let [moved_studs, moved_radians] = largest_move(
                &dom,
                animation(&dom, model, "TailRun"),
                tree.dom(),
                animation(tree.dom(), tree.roots()[0], "TailRun"),
            );
            assert!(
                (studs[0]..=studs[1]).contains(&moved_studs)
                    && (radians[0]..=radians[1]).contains(&moved_radians),
                "{what}: Tail20 moved {moved_studs} studs and {moved_radians} radians"
            );
        }
    }
}

/// The differences, without those `each_form_s_unions_come_back_as_they_were`
/// leaves out too.
fn without_take_ids(found: Vec<String>) -> Vec<String> {
    super::unions_tests::without_take_ids(found)
}
