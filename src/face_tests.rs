//! A `KeyframeSequence`'s face values, its `NumberPose`s, as face control
//! bones in its take (`docs/mapping.md`, The face, As built (slice 9)): the
//! round trip, an edited face, the controls' rest, and the takes through
//! Blender.

use super::{
    Assets, fbx_to_tree,
    generated_tests::{Capture, warnings_about},
    model, reader, scene,
    sequence::{self, FACE_CONTROLS},
    takes::FACE_CONTROL,
    takes_tests::{
        assert_same, copy_take, curves_of, edited, object_id, objects, pose, pose_at_key, rig,
        sequence_named, take_names, through_blender_simplified, turned_x,
    },
    tree_tests::{child, differences},
    tree_to_fbx,
    writer::{Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Enum, Matrix3, Ref, Vector3},
};
use std::collections::BTreeMap;

/// A keyframe of a talking sequence: its time, the waist's turn about X, and
/// each face control's value.
type Talk<'a> = (f32, f32, &'a [(&'a str, f64)]);

/// A sequence on the R15 that turns the waist and keys the face controls
/// under the head, as Roblox's Animation Editor lays them out: a
/// `FaceControls` Folder of `NumberPose`s under the `Head` pose. A waist of
/// 0 throughout leaves the body at rest.
fn talking(name: &str, keys: &[Talk]) -> InstanceBuilder {
    let is_body_still = keys.iter().all(|&(_, waist, _)| waist == 0.0);
    InstanceBuilder::new("KeyframeSequence")
        .with_name(name)
        .with_property("Loop", false)
        .with_property("Priority", Enum::from_u32(2))
        .with_children(keys.iter().map(|&(time, waist, faces)| {
            let numbers = faces.iter().map(|&(control, value)| {
                InstanceBuilder::new("NumberPose")
                    .with_name(control)
                    .with_property("Value", value)
                    .with_property("Weight", 1.0f32)
                    .with_property("EasingStyle", Enum::from_u32(0))
                    .with_property("EasingDirection", Enum::from_u32(0))
            });
            let head = pose(
                "Head",
                CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()),
                0.0,
            )
            .with_child(
                InstanceBuilder::new("Folder")
                    .with_name(FACE_CONTROLS)
                    .with_children(numbers),
            );
            let upper = pose(
                "UpperTorso",
                turned_x(waist),
                if is_body_still { 0.0 } else { 1.0 },
            )
            .with_child(head);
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
                        pose(
                            "LowerTorso",
                            CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()),
                            0.0,
                        )
                        .with_child(upper),
                    ),
                )
        }))
}

const TALK: [Talk; 3] = [
    (0.0, 0.0, &[("JawDrop", 0.0), ("LeftEyeClosed", 0.25)]),
    (0.1, 0.3, &[("JawDrop", 0.8), ("LeftEyeClosed", 0.5)]),
    (0.25, 0.1, &[("JawDrop", 0.3), ("LeftEyeClosed", 1.0)]),
];
const SMILE: [Talk; 3] = [
    (0.0, 0.0, &[("JawDrop", 0.5)]),
    (0.2, 0.0, &[("JawDrop", 0.1)]),
    (0.4, 0.0, &[("JawDrop", 0.9)]),
];

/// The R15 with a talking sequence, a face-only one and one that moves the
/// body only.
fn faces() -> (WeakDom, Ref) {
    rig(vec![
        talking("Talk", &TALK),
        talking("Smile", &SMILE),
        super::takes_tests::sequence("Walk", &[(0.0, 0.0, 0.0), (0.2, 0.4, 0.1)]),
    ])
}

/// The face sample of a sequence in a tree, by its name and the control's.
fn face_at(dom: &WeakDom, sequence: Ref, control: &str, time: f64) -> f64 {
    let bytes = model::write_binary(dom, &[sequence]).unwrap();
    let read = sequence::read(&bytes).unwrap();
    let face = read
        .faces
        .iter()
        .position(|face| face.name == control)
        .unwrap_or_else(|| panic!("no face control {control}"));
    read.face_sample(face, time).unwrap()
}

fn sequence_bytes(dom: &WeakDom, sequence: Ref) -> Vec<u8> {
    model::write_binary(dom, &[sequence]).unwrap()
}

/// The models of a file whose `roblox_face_control` is set, by name, with
/// its value.
fn control_bones(fbx: &[u8]) -> BTreeMap<String, String> {
    let nodes = reader::read(fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    objects
        .objects
        .iter()
        .filter_map(|object| {
            let property = object
                .properties
                .iter()
                .find(|property| property.name == FACE_CONTROL)?;
            let value = property.values.first()?.as_bytes()?;
            assert_eq!(object.kind, scene::Kind::Bone, "{} is a bone", object.name);
            Some((
                object.name.clone(),
                String::from_utf8_lossy(value).into_owned(),
            ))
        })
        .collect()
}

#[test]
fn face_takes_come_back_whole() {
    let (dom, model) = faces();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_eq!(take_names(&fbx), ["Smile", "Talk", "Walk"]);
    // One FaceControls bone, and a bone for each control a take keys.
    assert_eq!(
        control_bones(&fbx),
        BTreeMap::from([
            (FACE_CONTROLS.to_owned(), String::new()),
            ("JawDrop".to_owned(), "JawDrop".to_owned()),
            ("LeftEyeClosed".to_owned(), "LeftEyeClosed".to_owned()),
        ])
    );
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    // No instance for the control bones, and each sequence byte for byte.
    assert_same(&dom, model, &tree);
    for name in ["Talk", "Smile", "Walk"] {
        let expected = sequence_named(&dom, model, name)[0];
        let back = sequence_named(tree.dom(), tree.roots()[0], name)[0];
        assert_eq!(
            sequence_bytes(&dom, expected),
            sequence_bytes(tree.dom(), back),
            "{name}"
        );
    }
    // The bytes again.
    assert_eq!(fbx, tree_to_fbx(&dom, &[model], &Assets::new()).unwrap());
}

#[test]
fn a_face_take_plays_its_values_on_its_control_bones() {
    let (dom, model) = rig(vec![talking("Smile", &SMILE)]);
    let mut nodes = super::generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    let jaw = jaw_curve(&mut nodes, "Smile");
    // Frame 0 is neutral, frame 1 the sequence's time 0, at 60 a second.
    assert_eq!(jaw[0], 0.0);
    assert!((jaw[1] - 0.5).abs() < 1e-6, "{jaw:?}");
    assert!((jaw[13] - 0.1).abs() < 1e-6, "{jaw:?}");
    assert!((jaw[25] - 0.9).abs() < 1e-6, "{jaw:?}");
}

/// The values of the take's `JawDrop` bone's X curve, by frame.
fn jaw_curve(nodes: &mut [Node], take: &str) -> Vec<f32> {
    control_curve(nodes, take, "JawDrop").clone()
}

/// The values of the X curve of the face control `control`'s bone in the
/// take.
fn control_curve<'a>(nodes: &'a mut [Node], take: &str, control: &str) -> &'a mut Vec<f32> {
    let bone = objects(nodes)
        .children
        .iter()
        .find(|node| {
            node.name == "Model"
                && matches!(&node.props[1], Value::String(bytes)
                    if bytes.split(|&byte| byte == 0).next() == Some(control.as_bytes()))
        })
        .map(object_id)
        .unwrap();
    let curve = curves_of(nodes, take)
        .into_iter()
        .find(|animated| animated.model == bone && animated.property == "Lcl Translation")
        .unwrap()
        .curves
        .into_iter()
        .find(|&(axis, _)| axis == 0)
        .unwrap()
        .1;
    let node = objects(nodes)
        .children
        .iter_mut()
        .find(|node| node.name == "AnimationCurve" && object_id(node) == curve)
        .unwrap();
    let values = node
        .children
        .iter_mut()
        .find(|child| child.name == "KeyValueFloat")
        .unwrap();
    match &mut values.props[0] {
        Value::F32Array(values) => values,
        _ => panic!("a curve's values are f32"),
    }
}

/// Adds `by` to the key `at` of the X curve of the face control `control`'s
/// bone in the take.
fn move_control_key(nodes: &mut [Node], take: &str, control: &str, at: usize, by: f32) {
    control_curve(nodes, take, control)[at] += by;
}

#[test]
fn an_edited_face_curve_comes_back_as_number_poses() {
    let (dom, model) = faces();
    // Frame 13, the sequence's 0.2 seconds, a key of Smile's, up 0.25.
    let tree = edited(&dom, model, |nodes| {
        move_control_key(nodes, "Smile", "JawDrop", 13, 0.25);
    });
    let root = tree.roots()[0];
    let smile = sequence_named(tree.dom(), root, "Smile")[0];
    let expected = sequence_named(&dom, model, "Smile")[0];
    assert!(!differences(&dom, expected, tree.dom(), smile).is_empty());
    // Fitted again, as NumberPoses in a FaceControls Folder under the head.
    let read = sequence::read(&sequence_bytes(tree.dom(), smile)).unwrap();
    assert_eq!(read.faces.len(), 1);
    assert_eq!(read.names[read.faces[0].pose], "Head");
    for (time, value) in [(0.0, 0.5), (0.2, 0.35), (0.4, 0.9), (0.1, 0.3)] {
        let found = face_at(tree.dom(), smile, "JawDrop", time);
        assert!((found - value).abs() < 0.0001, "{time}: {found}");
    }
    // The other takes come back whole.
    for name in ["Talk", "Walk"] {
        let expected = sequence_named(&dom, model, name)[0];
        let back = sequence_named(tree.dom(), root, name)[0];
        assert_eq!(
            sequence_bytes(&dom, expected),
            sequence_bytes(tree.dom(), back),
            "{name}"
        );
    }
}

#[test]
fn a_face_value_moved_past_1_is_held_at_1() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model) = rig(vec![talking("Smile", &SMILE)]);
    let tree = edited(&dom, model, |nodes| {
        move_control_key(nodes, "Smile", "JawDrop", 25, 0.5);
    });
    let smile = sequence_named(tree.dom(), tree.roots()[0], "Smile")[0];
    let found = face_at(tree.dom(), smile, "JawDrop", 0.4);
    assert!((found - 1.0).abs() < 1e-6, "{found}");
    let held = warnings_about("moves the face control JawDrop past 0 or 1");
    assert_eq!(held.len(), 1, "{held:?}");
}

#[test]
fn a_face_control_an_edit_holds_still_is_warned_of() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model) = rig(vec![talking("Gasp", &TALK)]);
    // LeftEyeClosed held at one value from frame 0, as Blender writes a
    // control an action doesn't key, and JawDrop moved.
    let tree = edited(&dom, model, |nodes| {
        control_curve(nodes, "Gasp", "LeftEyeClosed").fill(0.75);
        move_control_key(nodes, "Gasp", "JawDrop", 7, 0.125);
    });
    let gasp = sequence_named(tree.dom(), tree.roots()[0], "Gasp")[0];
    let read = sequence::read(&sequence_bytes(tree.dom(), gasp)).unwrap();
    let names: Vec<&str> = read.faces.iter().map(|face| face.name.as_str()).collect();
    assert_eq!(names, ["JawDrop"]);
    let gone = warnings_about(
        "Gasp was edited and its take no longer moves the face control LeftEyeClosed",
    );
    assert_eq!(gone.len(), 1, "{gone:?}");
}

#[test]
fn a_control_bone_s_rest_is_not_its_take_s_frame_0() {
    let (dom, model) = faces();
    let tree = edited(&dom, model, |nodes| {
        // As Blender writes the bones on a frame of Talk's.
        pose_at_key(nodes, "Talk", 7);
        // A take made in Blender, named before the others, whose frame 0
        // holds its face off neutral, beside them.
        copy_take(nodes, "Smile", "R15", "Aaa");
        move_control_key(nodes, "Aaa", "JawDrop", 0, 0.4);
    });
    let root = tree.roots()[0];
    // Its values are the bone's place along X, not its move from frame 0.
    let made = sequence_named(tree.dom(), root, "Aaa")[0];
    for (time, value) in [(0.0, 0.5), (0.2, 0.1), (0.4, 0.9)] {
        let found = face_at(tree.dom(), made, "JawDrop", time);
        assert!((found - value).abs() < 0.0001, "{time}: {found}");
    }
    // The rig and the other sequences are as they were.
    for part in ["LowerTorso", "UpperTorso", "Head"] {
        let found = differences(
            &dom,
            child(&dom, model, &[part]),
            tree.dom(),
            child(tree.dom(), root, &[part]),
        );
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
    for name in ["Talk", "Smile", "Walk"] {
        let expected = sequence_named(&dom, model, name)[0];
        let back = sequence_named(tree.dom(), root, name)[0];
        assert_eq!(
            sequence_bytes(&dom, expected),
            sequence_bytes(tree.dom(), back),
            "{name}"
        );
    }
}

#[test]
fn a_face_take_left_over_is_a_new_sequence_with_its_face() {
    let (dom, model) = rig(vec![talking("Talk", &TALK)]);
    let tree = edited(&dom, model, |nodes| {
        copy_take(nodes, "Talk", "R15", "Chat");
    });
    let root = tree.roots()[0];
    let chat = sequence_named(tree.dom(), root, "Chat")[0];
    for (control, time, value) in [
        ("JawDrop", 0.1, 0.8),
        ("JawDrop", 0.25, 0.3),
        ("LeftEyeClosed", 0.0, 0.25),
        ("LeftEyeClosed", 0.25, 1.0),
    ] {
        let found = face_at(tree.dom(), chat, control, time);
        assert!((found - value).abs() < 0.0001, "{control} {time}: {found}");
    }
}

#[test]
fn a_number_pose_that_is_no_face_control_makes_its_sequence_generic() {
    let odd: [Talk; 2] = [
        (0.0, 0.0, &[("Wiggle", 0.0)]),
        (0.1, 0.0, &[("Wiggle", 0.5)]),
    ];
    let (dom, model) = rig(vec![talking("Odd", &odd), talking("Smile", &SMILE)]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_eq!(take_names(&fbx), ["Smile"]);
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
    );
}

#[test]
fn a_body_take_left_over_has_no_face() {
    let (dom, model) = faces();
    let tree = edited(&dom, model, |nodes| {
        copy_take(nodes, "Walk", "R15", "Stroll");
    });
    let stroll = sequence_named(tree.dom(), tree.roots()[0], "Stroll")[0];
    let read = sequence::read(&sequence_bytes(tree.dom(), stroll)).unwrap();
    assert!(read.faces.is_empty());
}

// Through Blender.

/// The rig with each of its parts moved by `by`, as a file gives it.
fn moved_far(mut dom: WeakDom, model: Ref, by: [f32; 3]) -> (WeakDom, Ref) {
    let mut stack = vec![model];
    while let Some(referent) = stack.pop() {
        let instance = dom.get_by_ref_mut(referent).unwrap();
        stack.extend(instance.children().iter().copied());
        if !model::is_a(instance, "BasePart") {
            continue;
        }
        if let Some(rbx_dom_weak::types::Variant::CFrame(cframe)) =
            instance.properties.get_mut(&"CFrame".into())
        {
            cframe.position.x += by[0];
            cframe.position.y += by[1];
            cframe.position.z += by[2];
        }
    }
    let (dom, model) = super::parts_tests::as_read(&dom, model);
    super::parts_tests::as_read(&dom, model)
}

/// Each take's sequence back from a file is the original, byte for byte.
fn assert_sequences_whole(dom: &WeakDom, model: Ref, fbx: &[u8], names: &[&str]) {
    let tree = fbx_to_tree(fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(dom, model, &tree);
    for name in names {
        let expected = sequence_named(dom, model, name)[0];
        let back = sequence_named(tree.dom(), tree.roots()[0], name)[0];
        assert_eq!(
            sequence_bytes(dom, expected),
            sequence_bytes(tree.dom(), back),
            "{name}"
        );
    }
}

/// The FBX through Blender at the Fixture's settings and at the default
/// export, each on frame 10 and twice.
fn through_blender_both(fbx: &[u8], edit: &str) -> [(Vec<u8>, &'static str); 2] {
    [
        ("0.000001", "the Fixture's settings"),
        ("1.0", "the default"),
    ]
    .map(|(simplify, label)| (through_blender_simplified(fbx, edit, simplify), label))
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn face_takes_come_back_each_with_its_own_face_from_two_trips_through_blender() {
    let (dom, model) = faces();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    for frame in ["", super::takes_tests::ON_FRAME_10] {
        for (simplify, label) in [
            ("0.000001", "the Fixture's settings"),
            ("1.0", "the default"),
        ] {
            let once = through_blender_simplified(&fbx, frame, simplify);
            assert_eq!(
                take_names(&once).len(),
                3,
                "{label}: {:?}",
                take_names(&once)
            );
            assert_sequences_whole(&dom, model, &once, &["Talk", "Smile", "Walk"]);
            let twice = through_blender_simplified(&once, frame, simplify);
            assert_sequences_whole(&dom, model, &twice, &["Talk", "Smile", "Walk"]);
        }
    }
}

/// Two R15s in a folder, `R15` with Talk and Smile and `Other` with Chat,
/// as a file gives them.
fn two_faces() -> (WeakDom, Ref) {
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
    dom.insert(model, talking("Talk", &TALK));
    dom.insert(model, talking("Smile", &SMILE));
    dom.insert(
        other,
        talking(
            "Chat",
            &[
                (0.0, 0.2, &[("JawDrop", 0.25), ("Pucker", 0.0)]),
                (0.3, 0.0, &[("JawDrop", 0.75), ("Pucker", 1.0)]),
            ],
        ),
    );
    let (dom, folder) = super::parts_tests::as_read(&dom, folder);
    super::parts_tests::as_read(&dom, folder)
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn two_rigs_with_faces_come_back_whole_from_blender_without_its_copies() {
    let (dom, folder) = two_faces();
    let fbx = tree_to_fbx(&dom, &[folder], &Assets::new()).unwrap();
    for (once, label) in through_blender_both(&fbx, super::takes_tests::ON_FRAME_10) {
        // Blender writes each action on both rigs.
        assert!(
            take_names(&once).len() > 3,
            "{label}: {:?}",
            take_names(&once)
        );
        let twice = through_blender_simplified(&once, super::takes_tests::ON_FRAME_10, "0.000001");
        for fbx in [once, twice] {
            let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
            let found = differences(&dom, folder, tree.dom(), tree.roots()[0]);
            assert!(found.is_empty(), "{label}:\n{}", found.join("\n"));
        }
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_face_key_moved_in_blender_comes_back() {
    let (dom, model) = faces();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    // Smile's key at 0.2 seconds, its lowest past frame 0 (Blender's 1, as
    // its importer moves a take a frame on), up 0.25, its other frames as
    // they were.
    let edit = r#"
moved = 0
for curve in curves(action("Smile")):
    if '"JawDrop"' in curve.data_path and "location" in curve.data_path and curve.array_index == 0:
        point = min((point for point in curve.keyframe_points if point.co[0] > 1.5),
            key=lambda point: point.co[1])
        point.co[1] += 0.25
        curve.update()
        moved += 1
assert moved == 1, moved
bpy.context.scene.frame_set(10)
"#;
    for (once, label) in through_blender_both(&fbx, edit) {
        let tree = fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap();
        let root = tree.roots()[0];
        let smile = sequence_named(tree.dom(), root, "Smile")[0];
        let found = face_at(tree.dom(), smile, "JawDrop", 0.2);
        assert!((found - 0.35).abs() < 0.001, "{label}: {found}");
        for (time, value) in [(0.0, 0.5), (0.4, 0.9)] {
            let found = face_at(tree.dom(), smile, "JawDrop", time);
            assert!((found - value).abs() < 0.001, "{label} {time}: {found}");
        }
        for name in ["Talk", "Walk"] {
            let expected = sequence_named(&dom, model, name)[0];
            let back = sequence_named(tree.dom(), root, name)[0];
            assert_eq!(
                sequence_bytes(&dom, expected),
                sequence_bytes(tree.dom(), back),
                "{label}: {name}"
            );
        }
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_body_take_and_a_face_take_on_one_rig_far_from_the_origin_come_back_from_blender() {
    let (dom, model) = rig(vec![
        talking("Smile", &SMILE),
        super::takes_tests::sequence("Walk", &[(0.0, 0.0, 0.0), (0.2, 0.4, 0.1)]),
    ]);
    let (dom, model) = moved_far(dom, model, [3000.0, 1200.0, -2500.0]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    for frame in ["", super::takes_tests::ON_FRAME_10] {
        for (once, label) in through_blender_both(&fbx, frame) {
            assert_sequences_whole(&dom, model, &once, &["Smile", "Walk"]);
            let _ = label;
        }
    }
}

// A mood clip, as Roblox's own saves it.

/// The names of the face controls of `MoodNeutral`, Roblox's own clip.
const MOOD_CONTROLS: [(&str, f64); 4] = [
    ("RightLipCornerPuller", 1.0),
    ("LeftLipStretcher", 0.619_047_619_047_619_1),
    ("LeftLipCornerPuller", 1.0),
    ("RightLipStretcher", 0.619_047_619_047_619_1),
];

/// A clip laid out as Roblox's own face clip `MoodNeutral` is: a
/// `KeyframeSequence` of `Core` priority whose keyframe holds
/// `HumanoidRootPart`, `LowerTorso`, `UpperTorso` and `Head` poses, each of
/// weight 0 and `Linear` `In`, and a `FaceControls` Folder under the head of
/// weight-1, `Linear` `In` `NumberPose`s with a `Float64` `Value`, with an
/// `AnimationRigData` child beside the keyframe.
fn mood(name: &str) -> InstanceBuilder {
    let identity = || CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity());
    let numbers = MOOD_CONTROLS.iter().map(|&(control, value)| {
        InstanceBuilder::new("NumberPose")
            .with_name(control)
            .with_property("Value", value)
            .with_property("Weight", 1.0f32)
            .with_property("EasingStyle", Enum::from_u32(0))
            .with_property("EasingDirection", Enum::from_u32(0))
    });
    let head = pose("Head", identity(), 0.0).with_child(
        InstanceBuilder::new("Folder")
            .with_name(FACE_CONTROLS)
            .with_children(numbers),
    );
    let body = pose("HumanoidRootPart", identity(), 0.0).with_child(
        pose("LowerTorso", identity(), 0.0)
            .with_child(pose("UpperTorso", identity(), 0.0).with_child(head)),
    );
    InstanceBuilder::new("KeyframeSequence")
        .with_name(name)
        .with_property("Loop", false)
        .with_property("Priority", Enum::from_u32(1000))
        .with_property("AuthoredHipHeight", 2.0f32)
        .with_child(
            InstanceBuilder::new("Keyframe")
                .with_name("Keyframe")
                .with_property("Time", 0.0f32)
                .with_child(body),
        )
        .with_child(
            InstanceBuilder::new("AnimationRigData")
                .with_name("SS_lower_v7AnimationRigData")
                .with_property(
                    "label",
                    rbx_dom_weak::types::BinaryString::from(vec![
                        2, 0, 0, 0, 21, 0, 0, 0, 0, 0, 0, 0,
                    ]),
                )
                .with_property(
                    "Generic",
                    rbx_dom_weak::types::BinaryString::from(vec![
                        255, 255, 255, 255, 0, 0, 0, 0, 0,
                    ]),
                ),
        )
}

/// A `KeyframeSequence` and what is under it, copied from a model file.
fn copy_instance(dom: &WeakDom, referent: Ref) -> InstanceBuilder {
    let instance = dom.get_by_ref(referent).unwrap();
    let mut builder = InstanceBuilder::new(instance.class.as_str()).with_name(&instance.name);
    for (name, value) in &instance.properties {
        builder = builder.with_property(*name, value.clone());
    }
    builder.with_children(
        instance
            .children()
            .iter()
            .map(|&child| copy_instance(dom, child))
            .collect::<Vec<_>>(),
    )
}

/// That the FBX's tree is `dom`'s but for the sequence's empty `Attributes`
/// and `Tags`, which the generic layer leaves out as it does any instance's,
/// and that the clip's `Core` priority, its `AnimationRigData` and its face
/// are as they were.
fn assert_mood_whole(dom: &WeakDom, model: Ref, fbx: &[u8], name: &str) {
    let tree = fbx_to_tree(fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(dom, model, &tree);
    let expected = sequence_named(dom, model, name)[0];
    let found = sequence_named(tree.dom(), tree.roots()[0], name)[0];
    let priority = |dom: &WeakDom, sequence: Ref| {
        dom.get_by_ref(sequence).unwrap().properties[&"Priority".into()].clone()
    };
    assert_eq!(priority(dom, expected), priority(tree.dom(), found));
    let rig_data = |dom: &WeakDom, sequence: Ref| {
        let data: Vec<_> = dom
            .get_by_ref(sequence)
            .unwrap()
            .children()
            .iter()
            .map(|&child| dom.get_by_ref(child).unwrap())
            .filter(|child| child.class == "AnimationRigData")
            .collect();
        assert_eq!(data.len(), 1);
        (
            data[0].name.clone(),
            data[0].properties[&"label".into()].clone(),
            data[0].properties[&"Generic".into()].clone(),
        )
    };
    assert_eq!(rig_data(dom, expected), rig_data(tree.dom(), found));
    let before = sequence::read(&sequence_bytes(dom, expected)).unwrap();
    let after = sequence::read(&sequence_bytes(tree.dom(), found)).unwrap();
    assert_eq!(before.faces.len(), after.faces.len());
    assert_eq!(before.names, after.names);
    for face in &before.faces {
        let again = after
            .faces
            .iter()
            .find(|again| again.name == face.name)
            .unwrap();
        let (value, weight) = (face.entries[0].unwrap(), again.entries[0].unwrap());
        assert_eq!(value.value, weight.value, "{}", face.name);
        assert_eq!(value.weight, 1.0);
        assert_eq!(weight.weight, 1.0);
    }
}

/// That a clip laid out as `MoodNeutral` is a take on the R15, each control
/// a bone, and comes back whole.
fn assert_mood_is_a_take(dom: &WeakDom, model: Ref, name: &str, controls: &[&str]) -> Vec<u8> {
    let fbx = tree_to_fbx(dom, &[model], &Assets::new()).unwrap();
    assert_eq!(take_names(&fbx), [name]);
    let mut bones: Vec<String> = control_bones(&fbx).into_keys().collect();
    bones.sort();
    let mut wanted: Vec<String> = controls.iter().map(|&control| control.to_owned()).collect();
    wanted.push(FACE_CONTROLS.to_owned());
    wanted.sort();
    assert_eq!(bones, wanted);
    assert_mood_whole(dom, model, &fbx, name);
    assert_eq!(fbx, tree_to_fbx(dom, &[model], &Assets::new()).unwrap());
    fbx
}

#[test]
fn a_clip_laid_out_as_roblox_s_mood_clips_are_is_a_take_and_comes_back_whole() {
    let (dom, model) = rig(vec![mood("MoodNeutral")]);
    let controls: Vec<&str> = MOOD_CONTROLS.iter().map(|&(control, _)| control).collect();
    assert_mood_is_a_take(&dom, model, "MoodNeutral", &controls);
    let expected = sequence_named(&dom, model, "MoodNeutral")[0];
    for (control, value) in MOOD_CONTROLS {
        let found = face_at(&dom, expected, control, 0.0);
        assert!((found - value).abs() < 1e-6, "{control}: {found}");
    }
}

/// `MoodNeutral`, Roblox's own face clip as Studio saved it, from the file
/// `RBX_FBX_MOOD` names.
fn real_mood() -> InstanceBuilder {
    let path = std::env::var("RBX_FBX_MOOD").expect("RBX_FBX_MOOD names MoodNeutral.rbxm");
    let dom = model::read(&std::fs::read(path).unwrap()).unwrap();
    copy_instance(&dom, dom.root().children()[0])
}

#[test]
#[ignore = "needs RBX_FBX_MOOD, Roblox's MoodNeutral.rbxm"]
fn roblox_s_own_mood_clip_is_a_take_and_comes_back_whole() {
    let (dom, model) = rig(vec![real_mood()]);
    let controls: Vec<&str> = MOOD_CONTROLS.iter().map(|&(control, _)| control).collect();
    assert_mood_is_a_take(&dom, model, "MoodNeutral", &controls);
    let expected = sequence_named(&dom, model, "MoodNeutral")[0];
    for (control, value) in MOOD_CONTROLS {
        let found = face_at(&dom, expected, control, 0.0);
        assert!((found - value).abs() < 1e-6, "{control}: {found}");
    }
}

#[test]
#[ignore = "needs RBX_FBX_MOOD, Roblox's MoodNeutral.rbxm, and Blender 5.3"]
fn roblox_s_own_mood_clip_comes_back_whole_from_blender() {
    let (dom, model) = rig(vec![real_mood()]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    for frame in ["", super::takes_tests::ON_FRAME_10] {
        for (once, label) in through_blender_both(&fbx, frame) {
            println!("{label}");
            assert_mood_whole(&dom, model, &once, "MoodNeutral");
            let twice = through_blender_simplified(&once, frame, "0.000001");
            assert_mood_whole(&dom, model, &twice, "MoodNeutral");
        }
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_clip_laid_out_as_roblox_s_mood_clips_are_comes_back_whole_from_blender() {
    let (dom, model) = rig(vec![mood("MoodNeutral")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    for frame in ["", super::takes_tests::ON_FRAME_10] {
        for (once, label) in through_blender_both(&fbx, frame) {
            println!("{label}");
            assert_mood_whole(&dom, model, &once, "MoodNeutral");
            let twice = through_blender_simplified(&once, frame, "0.000001");
            assert_mood_whole(&dom, model, &twice, "MoodNeutral");
        }
    }
}

/// The tree with its joints `AnimationConstraint`s, as Roblox's Avatar Joint
/// Upgrade makes an R15's.
fn of_constraints((dom, model): (WeakDom, Ref)) -> (WeakDom, Ref) {
    super::animation_constraints_tests::with_animation_constraints(&dom, model, None)
}

#[test]
fn face_takes_on_a_rig_of_animation_constraints_come_back_whole() {
    let (dom, model) = of_constraints(faces());
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_eq!(take_names(&fbx), ["Smile", "Talk", "Walk"]);
    assert_eq!(
        control_bones(&fbx),
        BTreeMap::from([
            (FACE_CONTROLS.to_owned(), String::new()),
            ("JawDrop".to_owned(), "JawDrop".to_owned()),
            ("LeftEyeClosed".to_owned(), "LeftEyeClosed".to_owned()),
        ])
    );
    assert_sequences_whole(&dom, model, &fbx, &["Talk", "Smile", "Walk"]);
    let (dom, model) = of_constraints(rig(vec![mood("MoodNeutral")]));
    let controls: Vec<&str> = MOOD_CONTROLS.iter().map(|&(control, _)| control).collect();
    assert_mood_is_a_take(&dom, model, "MoodNeutral", &controls);
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn face_takes_on_a_rig_of_animation_constraints_come_back_from_two_trips_through_blender() {
    let (dom, model) = of_constraints(faces());
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    for frame in ["", super::takes_tests::ON_FRAME_10] {
        for (simplify, label) in [
            ("0.000001", "the Fixture's settings"),
            ("1.0", "the default"),
        ] {
            println!("{label} {frame}");
            let once = through_blender_simplified(&fbx, frame, simplify);
            assert_sequences_whole(&dom, model, &once, &["Talk", "Smile", "Walk"]);
            let twice = through_blender_simplified(&once, frame, simplify);
            assert_sequences_whole(&dom, model, &twice, &["Talk", "Smile", "Walk"]);
        }
    }
}

#[test]
#[ignore = "needs RBX_FBX_MOOD, Roblox's MoodNeutral.rbxm, and Blender 5.3"]
fn roblox_s_own_mood_clip_on_a_rig_of_animation_constraints_comes_back_whole_from_blender() {
    let (dom, model) = of_constraints(rig(vec![real_mood()]));
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    for frame in ["", super::takes_tests::ON_FRAME_10] {
        for (once, label) in through_blender_both(&fbx, frame) {
            println!("{label}");
            assert_mood_whole(&dom, model, &once, "MoodNeutral");
            let twice = through_blender_simplified(&once, frame, "0.000001");
            assert_mood_whole(&dom, model, &twice, "MoodNeutral");
        }
    }
}
