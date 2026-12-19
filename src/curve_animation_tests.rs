//! A `CurveAnimation` as a take (`docs/mapping.md`, Curve animations, As
//! built (slice 10)): the round trip, edits fitted curve by curve, layouts
//! that stay generic, and the takes through Blender.

use super::{
    Assets,
    curves::{
        self, FloatCurve, FloatKey, Interpolation, LEFT_SET, RIGHT_SET, RotationCurve, RotationKey,
    },
    curves_tests::editor,
    fbx_to_tree,
    generated_tests::{Capture, warnings_about},
    math::{Mat3, Vec3},
    model,
    sequence::FACE_CONTROLS,
    takes_tests::{
        ON_FRAME_10, assert_same, curves_of, edited, object_id, objects, rig, sequence, take_names,
        through_blender_simplified,
    },
    tree_to_fbx,
    writer::{Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{Enum, Ref, Variant},
};
use std::collections::BTreeMap;

/// A key of a float curve: its time in seconds, value, interpolation and
/// the tangents set.
type Key = (f32, f32, Interpolation, Option<f32>, Option<f32>);

fn float(name: &str, keys: &[Key]) -> InstanceBuilder {
    let curve = FloatCurve {
        keys: keys
            .iter()
            .map(|&(time, value, interpolation, left, right)| FloatKey {
                time: (time * 2400.0).round() as u32,
                interpolation,
                flags: left.map_or(0, |_| LEFT_SET) | right.map_or(0, |_| RIGHT_SET),
                value,
                left: left.unwrap_or(0.0),
                right: right.unwrap_or(0.0),
            })
            .collect(),
    };
    InstanceBuilder::new("FloatCurve")
        .with_name(name)
        .with_property(
            "ValuesAndTimes",
            curves::binary(curves::write_float(&curve)),
        )
}

fn xyz(class: &str, name: &str, axes: [&[Key]; 3]) -> InstanceBuilder {
    InstanceBuilder::new(class).with_name(name).with_children(
        ["X", "Y", "Z"]
            .iter()
            .zip(axes)
            .filter(|(_, keys)| !keys.is_empty())
            .map(|(axis, keys)| float(axis, keys)),
    )
}

fn euler(order: u32, axes: [&[Key]; 3]) -> InstanceBuilder {
    xyz("EulerRotationCurve", "Rotation", axes)
        .with_property("RotationOrder", Enum::from_u32(order))
}

/// A quaternion key: its time, its turn of `radians` about `axis`, and its
/// byte (`0x0d` Linear, `0x0e` Cubic, `0x0c` Constant, both tangents set, as
/// Luau's `RotationCurveKey.new` writes them).
fn quaternion(keys: &[(f32, usize, f32, u8)]) -> InstanceBuilder {
    let curve = RotationCurve {
        keys: keys
            .iter()
            .map(|&(time, axis, radians, byte)| {
                let (sine, cosine) = (radians / 2.0).sin_cos();
                let mut rotation = [0.0, 0.0, 0.0, cosine];
                rotation[axis] = sine;
                RotationKey {
                    time: (time * 2400.0).round() as u32,
                    byte,
                    rotation,
                    left: 0.0,
                    right: 0.0,
                }
            })
            .collect(),
    };
    InstanceBuilder::new("RotationCurve")
        .with_name("Rotation")
        .with_property(
            "ValuesAndTimes",
            curves::binary(curves::write_rotation(&curve)),
        )
}

fn folder(name: &str) -> InstanceBuilder {
    InstanceBuilder::new("Folder").with_name(name)
}

use Interpolation::{Constant, Cubic, Linear};

/// A curve clip on the R15's torso and face, as the Animation Editor lays
/// one out: the waist's position on each interpolation and its
/// turn as Euler angles of `order`, the chest's turn as a quaternion, the
/// jaw's curve under the head, and a marker curve, which isn't read.
fn curvy(name: &str, order: u32) -> InstanceBuilder {
    let waist = folder("LowerTorso")
        .with_child(xyz(
            "Vector3Curve",
            "Position",
            [
                &[
                    (0.0, 0.0, Linear, None, None),
                    (0.25, 0.3, Linear, None, None),
                    (0.5, 0.0, Linear, None, None),
                ],
                &[
                    (0.0, 0.0, Constant, None, None),
                    (0.2, 0.1, Constant, None, None),
                    (0.4, 0.0, Linear, None, None),
                ],
                &[
                    (0.0, 0.0, Cubic, None, Some(1.0)),
                    (0.5, 0.2, Cubic, Some(-0.5), None),
                ],
            ],
        ))
        .with_child(euler(
            order,
            [
                &[
                    (0.0, 0.0, Cubic, None, Some(2.0)),
                    (0.25, 0.5, Cubic, Some(0.0), Some(-1.0)),
                    (0.5, 0.1, Linear, None, None),
                ],
                &[
                    (0.0, 0.0, Linear, None, None),
                    (0.5, 0.3, Linear, None, None),
                ],
                &[],
            ],
        ))
        .with_child(
            folder("UpperTorso")
                .with_child(quaternion(&[
                    (0.0, 0, 0.0, 0x0d),
                    (0.25, 0, 0.4, 0x0e),
                    (0.5, 1, 0.3, 0x0d),
                ]))
                .with_child(
                    folder("Head").with_child(folder(FACE_CONTROLS).with_child(float(
                        "JawDrop",
                        &[
                            (0.0, 0.0, Linear, None, None),
                            (0.3, 0.8, Cubic, None, None),
                            (0.5, 0.2, Linear, None, None),
                        ],
                    ))),
                ),
        );
    InstanceBuilder::new("CurveAnimation")
        .with_name(name)
        .with_property("Loop", true)
        .with_property("Priority", Enum::from_u32(2))
        .with_child(folder("HumanoidRootPart").with_child(waist))
        .with_child(
            InstanceBuilder::new("MarkerCurve")
                .with_name("Steps")
                .with_property(
                    "ValuesAndTimes",
                    Variant::BinaryString(vec![1, 0, 0, 0, 0, 0, 0, 0, 9, 9].into()),
                ),
        )
}

fn clip_named(dom: &WeakDom, root: Ref, name: &str) -> Ref {
    dom.get_by_ref(root)
        .unwrap()
        .children()
        .iter()
        .copied()
        .find(|&child| {
            let child = dom.get_by_ref(child).unwrap();
            matches!(child.class.as_str(), "CurveAnimation" | "KeyframeSequence")
                && child.name == name
        })
        .unwrap_or_else(|| panic!("no clip {name}"))
}

fn clip_bytes(dom: &WeakDom, root: Ref, name: &str) -> Vec<u8> {
    model::write_binary(dom, &[clip_named(dom, root, name)]).unwrap()
}

/// The `ValuesAndTimes` of each curve under a clip, by its path.
fn curves_by_path(dom: &WeakDom, root: Ref, name: &str) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut stack = vec![(clip_named(dom, root, name), String::new())];
    while let Some((referent, path)) = stack.pop() {
        let instance = dom.get_by_ref(referent).unwrap();
        if let Some(Variant::BinaryString(data)) = instance.properties.get(&"ValuesAndTimes".into())
        {
            found.insert(path.clone(), AsRef::<[u8]>::as_ref(data).to_vec());
        }
        for &child in instance.children() {
            let name = &dom.get_by_ref(child).unwrap().name;
            stack.push((child, format!("{path}/{name}")));
        }
    }
    found
}

/// The clip of a tree played as its take is: a joint's pose at a time.
fn joint_at(dom: &WeakDom, root: Ref, name: &str, joint: &str, seconds: f64) -> (Vec3, Mat3) {
    let animation = dom.get_by_ref(clip_named(dom, root, name)).unwrap();
    let clip = curves::from_instance(dom, animation).unwrap();
    clip.joints
        .iter()
        .find(|found| found.name == joint)
        .unwrap_or_else(|| panic!("no joint {joint}"))
        .sample(seconds)
}

fn curvy_rig() -> (WeakDom, Ref) {
    rig(vec![
        curvy("Curvy", 0),
        curvy("Swayed", 3),
        sequence("Walk", &[(0.0, 0.0, 0.0), (0.2, 0.4, 0.1)]),
    ])
}

#[test]
fn curve_clips_are_takes_and_come_back_whole() {
    let (dom, model) = curvy_rig();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_eq!(take_names(&fbx), ["Curvy", "Swayed", "Walk"]);
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
    for name in ["Curvy", "Swayed"] {
        assert_eq!(
            clip_bytes(&dom, model, name),
            clip_bytes(tree.dom(), tree.roots()[0], name),
            "{name}"
        );
    }
}

/// A curve of `class` holding `hex`, `ValuesAndTimes` as the Animation
/// Editor saved them.
fn saved(class: &str, name: &str, hex: &str) -> InstanceBuilder {
    InstanceBuilder::new(class)
        .with_name(name)
        .with_property("ValuesAndTimes", curves::binary(hex_bytes(hex)))
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

fn saved_xyz(class: &str, name: &str, axes: [&str; 3]) -> InstanceBuilder {
    InstanceBuilder::new(class).with_name(name).with_children(
        ["X", "Y", "Z"]
            .iter()
            .zip(axes)
            .map(|(axis, hex)| saved("FloatCurve", axis, hex)),
    )
}

/// A position the editor didn't key: three empty axes.
fn unkeyed() -> InstanceBuilder {
    saved_xyz("Vector3Curve", "Position", [editor::EMPTY; 3])
}

/// The two clips the Animation Editor saved in our spare place, with the
/// bytes it saved: "SeedKFS [CHANNELS]", of Euler angles, the waist's in
/// YXZ, one of its keys Constant and one tangent dragged, and an arm's track
/// added with one key; and "SeedKFS [CHANNELS] Q", of quaternions. Each has
/// a root folder with no curves, empty axes, the jaw under the neck's
/// folder, an empty `NamedKeyframeEvent` marker curve and a marker, the
/// rig's `AnimationRigData` and a `CollectionService` tag, `Loop` false and
/// `Action` priority, as the editor saved them.
fn editor_clips() -> [InstanceBuilder; 2] {
    let top = |name: &str, tag: &str, root: InstanceBuilder| {
        let mut tags = rbx_dom_weak::types::Tags::new();
        tags.push(tag);
        InstanceBuilder::new("CurveAnimation")
            .with_name(name)
            .with_property("Loop", false)
            .with_property("Priority", Enum::from_u32(2))
            .with_property("Tags", tags)
            .with_child(root)
            .with_child(saved(
                "MarkerCurve",
                "NamedKeyframeEvent",
                editor::NAMED_KEYFRAME_EVENT,
            ))
            .with_child(saved("MarkerCurve", "Hit", editor::HIT))
            .with_child(
                InstanceBuilder::new("AnimationRigData")
                    .with_name("AERigAnimationRigData")
                    .with_property("Generic", curves::binary(hex_bytes(editor::RIG_GENERIC)))
                    .with_property("label", curves::binary(hex_bytes(editor::RIG_LABEL))),
            )
    };
    let jaw = || folder(FACE_CONTROLS).with_child(saved("FloatCurve", "JawDrop", editor::JAW));
    let euler = |order: u32, axes: [&str; 3]| {
        saved_xyz("EulerRotationCurve", "Rotation", axes)
            .with_property("RotationOrder", Enum::from_u32(order))
    };
    let turn = |hex: &str| saved("RotationCurve", "Rotation", hex);
    let channels = top(
        "SeedKFS [CHANNELS]",
        editor::TAG,
        folder("HumanoidRootPart").with_child(
            folder("LowerTorso")
                .with_child(saved_xyz(
                    "Vector3Curve",
                    "Position",
                    [editor::WAIST_X, editor::WAIST_Y, editor::EMPTY],
                ))
                .with_child(euler(3, editor::WAIST_EULER))
                .with_child(
                    folder("UpperTorso")
                        .with_child(
                            folder("Head")
                                .with_child(unkeyed())
                                .with_child(euler(0, editor::NECK_EULER))
                                .with_child(jaw()),
                        )
                        .with_child(unkeyed())
                        .with_child(euler(0, editor::CHEST_EULER))
                        .with_child(
                            folder("RightUpperArm")
                                .with_child(unkeyed())
                                .with_child(turn(editor::ARM_TURN)),
                        ),
                ),
        ),
    );
    let quaternions = top(
        "SeedKFS [CHANNELS] Q",
        editor::TAG_Q,
        folder("HumanoidRootPart").with_child(
            folder("LowerTorso")
                .with_child(
                    folder("UpperTorso")
                        .with_child(
                            folder("Head")
                                .with_child(jaw())
                                .with_child(unkeyed())
                                .with_child(turn(editor::NECK_TURN)),
                        )
                        .with_child(unkeyed())
                        .with_child(turn(editor::CHEST_TURN)),
                )
                .with_child(saved_xyz(
                    "Vector3Curve",
                    "Position",
                    [editor::WAIST_X_Q, editor::WAIST_Y_Q, editor::EMPTY],
                ))
                .with_child(turn(editor::WAIST_TURN)),
        ),
    );
    [channels, quaternions]
}

const CHANNELS: &str = "SeedKFS [CHANNELS]";
const CHANNELS_Q: &str = "SeedKFS [CHANNELS] Q";

/// The clip's `Tags` and its `AnimationRigData`, whole.
fn editor_extras(dom: &WeakDom, root: Ref, name: &str) -> (Variant, Vec<u8>) {
    let clip = dom.get_by_ref(clip_named(dom, root, name)).unwrap();
    let rig_data: Vec<Ref> = clip
        .children()
        .iter()
        .copied()
        .filter(|&child| dom.get_by_ref(child).unwrap().class == "AnimationRigData")
        .collect();
    assert_eq!(rig_data.len(), 1, "{name}");
    (
        clip.properties[&"Tags".into()].clone(),
        model::write_binary(dom, &rig_data).unwrap(),
    )
}

#[test]
fn clips_the_animation_editor_saved_are_takes_and_come_back_whole() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model) = rig(editor_clips().into());
    for name in [CHANNELS, CHANNELS_Q] {
        let animation = dom.get_by_ref(clip_named(&dom, model, name)).unwrap();
        let clip = curves::from_instance(&dom, animation).unwrap();
        assert_eq!(clip.times, [0, 1200, 2400], "{name}");
        assert_eq!(clip.faces.len(), 1, "{name}");
    }
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_eq!(take_names(&fbx), [CHANNELS, CHANNELS_Q]);
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
    for name in [CHANNELS, CHANNELS_Q] {
        assert!(
            clip_bytes(&dom, model, name) == clip_bytes(tree.dom(), tree.roots()[0], name),
            "{name}"
        );
        assert_eq!(
            editor_extras(&dom, model, name),
            editor_extras(tree.dom(), tree.roots()[0], name)
        );
    }
    assert!(
        warnings_about("SeedKFS").is_empty(),
        "{:?}",
        warnings_about("SeedKFS")
    );
}

#[test]
fn an_edited_clip_the_animation_editor_saved_is_fitted_and_keeps_the_rest() {
    let (dom, model) = rig(editor_clips().into());
    let tree = edited(&dom, model, |nodes| {
        move_curve(nodes, CHANNELS_Q, "UpperTorso", "Lcl Rotation", 2, 2, 4.0);
        move_curve(nodes, CHANNELS, "LowerTorso", "Lcl Translation", 0, 2, 0.05);
    });
    let root = tree.roots()[0];
    for (name, edited) in [
        (CHANNELS_Q, "UpperTorso/Rotation"),
        (CHANNELS, "LowerTorso/Position/"),
    ] {
        let before = curves_by_path(&dom, model, name);
        let after = curves_by_path(tree.dom(), root, name);
        assert_eq!(
            before.keys().collect::<Vec<_>>(),
            after.keys().collect::<Vec<_>>()
        );
        // Only the edited curve is fitted again; the empty axes, the other
        // curves and the marker curves are as the editor saved them.
        let changed: Vec<&String> = after
            .keys()
            .filter(|path| before[*path] != after[*path])
            .collect();
        assert!(
            changed.len() == 1 && changed[0].contains(edited),
            "{name}: {changed:?}"
        );
        assert_eq!(
            editor_extras(&dom, model, name),
            editor_extras(tree.dom(), root, name)
        );
    }
    let fitted = curves::read_rotation(
        &curves_by_path(tree.dom(), root, CHANNELS_Q)["/HumanoidRootPart/LowerTorso/UpperTorso/Rotation"],
    )
    .unwrap();
    // Linear, no tangent set.
    assert!(fitted.keys.iter().all(|key| key.byte == 0x01));
    // The waist's axis moved is keyed.
    let after = curves_by_path(tree.dom(), root, CHANNELS);
    let moved = after
        .keys()
        .find(|path| {
            path.contains("LowerTorso/Position/")
                && curves_by_path(&dom, model, CHANNELS)[*path] != after[*path]
        })
        .unwrap();
    assert!(!curves::read_float(&after[moved]).unwrap().keys.is_empty());
}

/// The model node of a bone, by name.
fn bone_id(nodes: &mut [Node], name: &str) -> i64 {
    objects(nodes)
        .children
        .iter()
        .find(|node| {
            node.name == "Model"
                && matches!(&node.props[1], Value::String(bytes)
                    if bytes.split(|&byte| byte == 0).next() == Some(name.as_bytes()))
        })
        .map(object_id)
        .unwrap_or_else(|| panic!("no bone {name}"))
}

/// Adds `by` to the take's curve of the bone's property on `axis` from key
/// `from` on.
fn move_curve(
    nodes: &mut [Node],
    take: &str,
    bone: &str,
    property: &str,
    axis: usize,
    from: usize,
    by: f32,
) {
    let bone = bone_id(nodes, bone);
    let curve = curves_of(nodes, take)
        .into_iter()
        .find(|animated| animated.model == bone && animated.property == property)
        .and_then(|animated| {
            animated
                .curves
                .into_iter()
                .find(|&(found, _)| found == axis)
                .map(|(_, curve)| curve)
        })
        .unwrap_or_else(|| panic!("no curve of {property} on {axis}"));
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
    let Value::F32Array(values) = &mut values.props[0] else {
        panic!("a curve's values are f32");
    };
    assert!(
        values.len() > from,
        "{property} on {axis} has {} keys",
        values.len()
    );
    for value in values.iter_mut().skip(from) {
        *value += by;
    }
}

#[test]
fn an_edited_curve_take_fits_only_the_curves_it_no_longer_plays() {
    let (dom, model) = curvy_rig();
    let tree = edited(&dom, model, |nodes| {
        move_curve(nodes, "Curvy", "UpperTorso", "Lcl Rotation", 2, 10, 4.0);
    });
    let root = tree.roots()[0];
    let before = curves_by_path(&dom, model, "Curvy");
    let after = curves_by_path(tree.dom(), root, "Curvy");
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    for (path, data) in &before {
        if path.ends_with("UpperTorso/Rotation") {
            assert_ne!(after[path], *data, "{path} is fitted again");
            let fitted = curves::read_rotation(&after[path]).unwrap();
            assert!(fitted.keys.iter().all(|key| key.byte == 0x01));
            // Its instance is the stored one, which keeps its id.
            let id = |dom: &WeakDom, root: Ref| {
                let clip = clip_named(dom, root, "Curvy");
                let rotation = super::tree_tests::child(
                    dom,
                    clip,
                    &["HumanoidRootPart", "LowerTorso", "UpperTorso", "Rotation"],
                );
                dom.get_by_ref(rotation).unwrap().properties[&"UniqueId".into()].clone()
            };
            assert_eq!(id(&dom, model), id(tree.dom(), root));
        } else {
            assert_eq!(after[path], *data, "{path} is kept");
        }
    }
    // The rest of the tree, the other clips and the clip's own properties
    // are as they were.
    assert_eq!(
        clip_bytes(&dom, model, "Swayed"),
        clip_bytes(tree.dom(), root, "Swayed")
    );
    // The edit plays: 4 degrees more about the bone's Z from frame 10.
    let (_, stored) = joint_at(&dom, model, "Curvy", "UpperTorso", 0.4);
    let (_, fitted) = joint_at(tree.dom(), root, "Curvy", "UpperTorso", 0.4);
    let apart = super::math::angle_between(
        &super::math::quat_from_mat(&stored),
        &super::math::quat_from_mat(&fitted),
    );
    assert!(
        (apart.to_degrees() - 4.0).abs() < 0.01,
        "{}",
        apart.to_degrees()
    );
}

#[test]
fn an_edited_euler_angle_is_fitted_again_and_the_others_kept() {
    let (dom, model) = curvy_rig();
    for (name, order) in [("Curvy", 0), ("Swayed", 3)] {
        let tree = edited(&dom, model, |nodes| {
            move_curve(nodes, name, "LowerTorso", "Lcl Rotation", 1, 5, 2.0);
        });
        let root = tree.roots()[0];
        let before = curves_by_path(&dom, model, name);
        let after = curves_by_path(tree.dom(), root, name);
        let changed: Vec<&String> = after
            .keys()
            .filter(|path| before.get(*path) != Some(&after[*path]))
            .collect();
        assert!(
            changed
                .iter()
                .all(|path| path.contains("LowerTorso/Rotation")),
            "order {order}: {changed:?}"
        );
        assert!(!changed.is_empty(), "order {order}");
        let time = 0.3;
        let (_, stored) = joint_at(&dom, model, name, "LowerTorso", time);
        let (_, fitted) = joint_at(tree.dom(), root, name, "LowerTorso", time);
        let apart = super::math::angle_between(
            &super::math::quat_from_mat(&stored),
            &super::math::quat_from_mat(&fitted),
        );
        assert!(
            (apart.to_degrees() - 2.0).abs() < 0.05,
            "order {order}: {}",
            apart.to_degrees()
        );
    }
}

#[test]
fn an_edited_position_and_face_are_fitted_axis_by_axis() {
    let (dom, model) = curvy_rig();
    let tree = edited(&dom, model, |nodes| {
        move_curve(nodes, "Curvy", "LowerTorso", "Lcl Translation", 0, 20, 0.05);
        move_curve(nodes, "Curvy", "JawDrop", "Lcl Translation", 0, 25, -0.1);
    });
    let root = tree.roots()[0];
    let before = curves_by_path(&dom, model, "Curvy");
    let after = curves_by_path(tree.dom(), root, "Curvy");
    let changed: Vec<&String> = after
        .keys()
        .filter(|path| before.get(*path) != Some(&after[*path]))
        .collect();
    assert_eq!(changed.len(), 2, "{changed:?}");
    assert!(
        changed.iter().any(|path| path.contains("JawDrop")),
        "{changed:?}"
    );
    assert!(
        changed.iter().any(|path| path.contains("/Position/")),
        "{changed:?}"
    );
    let jaw = |dom: &WeakDom, root: Ref, time: f64| {
        let animation = dom.get_by_ref(clip_named(dom, root, "Curvy")).unwrap();
        let clip = curves::from_instance(dom, animation).unwrap();
        clip.faces[0].values.sample(time).unwrap()
    };
    // From frame 25, 0.4 seconds, the jaw is 0.1 less.
    let (stored, fitted) = (jaw(&dom, model, 0.45), jaw(tree.dom(), root, 0.45));
    assert!((stored - fitted - 0.1).abs() < 0.0001, "{stored} {fitted}");
}

#[test]
fn a_curve_clip_not_laid_out_as_a_rig_s_is_generic_and_comes_back_whole() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let loose = InstanceBuilder::new("CurveAnimation")
        .with_name("LooseCurves")
        .with_property("Loop", false)
        .with_property("Priority", Enum::from_u32(2))
        .with_child(float("Float", &[(0.0, 1.0, Linear, None, None)]));
    let mut unknown = curvy("UnknownVersion", 0);
    let mut odd = curves::write_float(&FloatCurve::default());
    odd[0] = 7;
    unknown = unknown.with_child(
        folder("RightHand").with_child(
            xyz("Vector3Curve", "Position", [&[], &[], &[]]).with_child(
                InstanceBuilder::new("FloatCurve")
                    .with_name("X")
                    .with_property("ValuesAndTimes", curves::binary(odd)),
            ),
        ),
    );
    let (dom, model) = rig(vec![loose, unknown, curvy("Curvy", 0)]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_eq!(take_names(&fbx), ["Curvy"]);
    for name in ["LooseCurves", "UnknownVersion"] {
        let warnings = warnings_about(&format!("CurveAnimation {name} is a generic empty"));
        assert!(!warnings.is_empty(), "{name}");
    }
    assert!(
        warnings_about("UnknownVersion is a generic empty")
            .iter()
            .any(|warning| warning.contains("version 7")),
    );
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
    for name in ["LooseCurves", "UnknownVersion", "Curvy"] {
        assert_eq!(
            clip_bytes(&dom, model, name),
            clip_bytes(tree.dom(), tree.roots()[0], name),
            "{name}"
        );
    }
}

#[test]
fn a_curve_clip_s_take_is_at_a_rate_holding_its_keys() {
    // Odd's key a 300th of a second in, 8 ticks, puts the file at 300
    // frames a second, at which Fine's take is played too.
    let (dom, model) = rig(vec![
        curvy("Fine", 0),
        InstanceBuilder::new("CurveAnimation")
            .with_name("Odd")
            .with_property("Loop", false)
            .with_property("Priority", Enum::from_u32(2))
            .with_child(
                folder("HumanoidRootPart").with_child(folder("LowerTorso").with_child(xyz(
                    "Vector3Curve",
                    "Position",
                    [
                        &[
                            (0.0, 0.0, Linear, None, None),
                            (1.0 / 300.0, 0.1, Linear, None, None),
                            (0.1, 0.0, Linear, None, None),
                        ],
                        &[],
                        &[],
                    ],
                ))),
            ),
    ]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = super::reader::read(&fbx).unwrap();
    let take = super::scene::Take {
        layers: &[],
        armature: 0,
    };
    assert_eq!(
        super::scene::read_filtered(&nodes, Some(&take))
            .unwrap()
            .fps,
        300.0
    );
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
}

/// A clip turning the waist with its Y angle at the gimbal lock, a quarter
/// turn, and the chest with its ZYX order's Y 0.0003 radians
/// off it, each with its outer and inner angles moving.
fn locked(name: &str) -> InstanceBuilder {
    let quarter = std::f32::consts::FRAC_PI_2;
    // Blender's float32 Euler angles turn a pose so near the lock by about
    // 0.0004 radians, four times the unedited level, which it is taken
    // within as noise (`generic::euler_noise`).
    let near = quarter - 0.0003;
    InstanceBuilder::new("CurveAnimation")
        .with_name(name)
        .with_property("Loop", false)
        .with_property("Priority", Enum::from_u32(2))
        .with_child(
            folder("HumanoidRootPart").with_child(
                folder("LowerTorso")
                    .with_child(xyz(
                        "Vector3Curve",
                        "Position",
                        [
                            &[
                                (0.0, 0.0, Linear, None, None),
                                (0.5, 0.2, Linear, None, None),
                            ],
                            &[],
                            &[],
                        ],
                    ))
                    .with_child(euler(
                        0,
                        [
                            &[
                                (0.0, 0.0, Linear, None, None),
                                (0.5, 0.4, Linear, None, None),
                            ],
                            &[
                                (0.0, quarter, Linear, None, None),
                                (0.5, quarter, Linear, None, None),
                            ],
                            &[
                                (0.0, 0.0, Cubic, None, Some(0.5)),
                                (0.5, -0.3, Linear, Some(0.0), None),
                            ],
                        ],
                    ))
                    .with_child(
                        folder("UpperTorso")
                            .with_child(xyz(
                                "Vector3Curve",
                                "Position",
                                [
                                    &[],
                                    &[
                                        (0.0, 0.0, Linear, None, None),
                                        (0.5, 0.1, Linear, None, None),
                                    ],
                                    &[],
                                ],
                            ))
                            .with_child(euler(
                                5,
                                [
                                    &[
                                        (0.0, 0.1, Linear, None, None),
                                        (0.5, -0.2, Linear, None, None),
                                    ],
                                    &[
                                        (0.0, near, Linear, None, None),
                                        (0.5, near, Linear, None, None),
                                    ],
                                    &[
                                        (0.0, 0.3, Linear, None, None),
                                        (0.5, 0.5, Linear, None, None),
                                    ],
                                ],
                            )),
                    ),
            ),
        )
}

fn changed_curves(dom: &WeakDom, model: Ref, tree: &super::Tree, name: &str) -> Vec<String> {
    let before = curves_by_path(dom, model, name);
    let after = curves_by_path(tree.dom(), tree.roots()[0], name);
    after
        .keys()
        .filter(|path| before.get(*path) != Some(&after[*path]))
        .cloned()
        .collect()
}

#[test]
fn an_edit_beside_turns_at_the_gimbal_lock_keeps_their_angles() {
    let (dom, model) = rig(vec![locked("Locked")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
    );
    // The waist and the chest moved: each one's angles are kept, the chest's
    // only as its outer and inner angles together, and each gets the move.
    let tree = edited(&dom, model, |nodes| {
        move_curve(
            nodes,
            "Locked",
            "LowerTorso",
            "Lcl Translation",
            0,
            10,
            0.05,
        );
        move_curve(
            nodes,
            "Locked",
            "UpperTorso",
            "Lcl Translation",
            1,
            10,
            0.05,
        );
    });
    let changed = changed_curves(&dom, model, &tree, "Locked");
    assert!(
        changed.iter().all(|path| path.contains("/Position/")),
        "{changed:?}"
    );
    assert!(
        changed
            .iter()
            .any(|path| path.contains("UpperTorso/Position")),
        "{changed:?}"
    );
    assert!(
        changed
            .iter()
            .any(|path| path.contains("LowerTorso/Position")),
        "{changed:?}"
    );
    // A turn edited at the lock, at the clip's end, is fitted again and
    // plays the edit.
    let tree = edited(&dom, model, |nodes| {
        move_curve(nodes, "Locked", "LowerTorso", "Lcl Rotation", 0, 10, 3.0);
    });
    let changed = changed_curves(&dom, model, &tree, "Locked");
    assert!(!changed.is_empty());
    assert!(
        changed
            .iter()
            .all(|path| path.contains("LowerTorso/Rotation/")),
        "{changed:?}"
    );
    for (time, degrees) in [(0.0, 0.0), (0.25, 0.0), (0.5, 3.0)] {
        let (_, stored) = joint_at(&dom, model, "Locked", "LowerTorso", time);
        let (_, fitted) = joint_at(tree.dom(), tree.roots()[0], "Locked", "LowerTorso", time);
        let apart = super::math::angle_between(
            &super::math::quat_from_mat(&stored),
            &super::math::quat_from_mat(&fitted),
        );
        assert!(
            (apart.to_degrees() - degrees).abs() < 0.01,
            "{time}: {}",
            apart.to_degrees()
        );
    }
}

#[test]
fn an_edited_take_far_from_the_origin_keeps_the_curves_it_plays() {
    let (dom, model) = rig(vec![curvy("Curvy", 0), locked("Locked")]);
    let (dom, model) = moved_far(dom, model, [3000.0, 1200.0, -2500.0]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
    );
    let tree = edited(&dom, model, |nodes| {
        move_curve(nodes, "Curvy", "UpperTorso", "Lcl Rotation", 2, 10, 4.0);
        move_curve(
            nodes,
            "Locked",
            "LowerTorso",
            "Lcl Translation",
            0,
            10,
            0.05,
        );
    });
    let changed = changed_curves(&dom, model, &tree, "Curvy");
    assert_eq!(
        changed,
        ["/HumanoidRootPart/LowerTorso/UpperTorso/Rotation"]
    );
    let changed = changed_curves(&dom, model, &tree, "Locked");
    assert_eq!(changed, ["/HumanoidRootPart/LowerTorso/Position/X"]);
}

/// A Roblox `CFrame` of a place and a turn.
fn cframe(place: Vec3, turn: &Mat3) -> rbx_dom_weak::types::CFrame {
    let row =
        |row: &Vec3| rbx_dom_weak::types::Vector3::new(row[0] as f32, row[1] as f32, row[2] as f32);
    rbx_dom_weak::types::CFrame::new(
        row(&place),
        rbx_dom_weak::types::Matrix3 {
            x: row(&turn[0]),
            y: row(&turn[1]),
            z: row(&turn[2]),
        },
    )
}

/// A `KeyframeSequence` posing the waist and the chest as [`locked`]'s
/// curves do, keyed every twentieth of a second.
fn locked_sequence(name: &str) -> InstanceBuilder {
    let quarter = std::f64::consts::FRAC_PI_2;
    let near = quarter - 0.0003;
    let zyx = curves::order_axes(5).unwrap();
    InstanceBuilder::new("KeyframeSequence")
        .with_name(name)
        .with_property("Loop", false)
        .with_property("Priority", Enum::from_u32(2))
        .with_children((0..=10).map(|key| {
            let time = f64::from(key) * 0.05;
            let waist = curves::euler_turn([0, 1, 2], &[0.8 * time, quarter, -0.6 * time]);
            let chest = curves::euler_turn(zyx, &[0.1 - 0.6 * time, near, 0.3 + 0.4 * time]);
            InstanceBuilder::new("Keyframe")
                .with_name("Keyframe")
                .with_property("Time", time as f32)
                .with_child(
                    super::takes_tests::pose("HumanoidRootPart", cframe([0.0; 3], &IDENTITY), 0.0)
                        .with_child(
                            super::takes_tests::pose(
                                "LowerTorso",
                                cframe([0.4 * time, 0.0, 0.0], &waist),
                                1.0,
                            )
                            .with_child(super::takes_tests::pose(
                                "UpperTorso",
                                cframe([0.0, 0.2 * time, 0.0], &chest),
                                1.0,
                            )),
                        ),
                )
        }))
}

const IDENTITY: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// The warnings that `name`'s take was read within Blender's float32 noise
/// near the gimbal lock.
fn noise_warnings(name: &str) -> Vec<String> {
    warnings_about(&format!(" of {name} "))
        .into_iter()
        .filter(|warning| warning.contains("can't be told from Blender's float32 noise"))
        .collect()
}

#[test]
fn a_sequence_edit_within_blender_s_gimbal_noise_is_read_as_stored_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model) = rig(vec![locked_sequence("NoisyLock")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
    assert!(noise_warnings("NoisyLock").is_empty());
    // The chest, 0.0003 radians off the lock, turned 0.02 degrees about its
    // `Lcl Rotation`'s X from key 10: within the noise allowed there, so the
    // stored sequence, with a warning naming the bone and the size.
    let tree = edited(&dom, model, |nodes| {
        move_curve(
            nodes,
            "NoisyLock",
            "UpperTorso",
            "Lcl Rotation",
            0,
            10,
            0.02,
        );
    });
    assert_eq!(
        clip_bytes(&dom, model, "NoisyLock"),
        clip_bytes(tree.dom(), tree.roots()[0], "NoisyLock")
    );
    let warned = noise_warnings("NoisyLock");
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(
        warned[0].contains("UpperTorso") && warned[0].contains("0.06"),
        "{}",
        warned[0]
    );
}

#[test]
fn a_sequence_edit_past_blender_s_gimbal_noise_or_away_from_the_lock_is_fitted() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    // 0.08 degrees about the chest's Z, past the 0.063 allowed there.
    let (dom, model) = rig(vec![locked_sequence("PastLock")]);
    let tree = edited(&dom, model, |nodes| {
        move_curve(nodes, "PastLock", "UpperTorso", "Lcl Rotation", 2, 10, 0.08);
    });
    assert!(
        clip_bytes(&dom, model, "PastLock") != clip_bytes(tree.dom(), tree.roots()[0], "PastLock")
    );
    assert!(noise_warnings("PastLock").is_empty());
    // The waist at the lock itself, where Blender's angles keep their
    // precision, turned 0.01 degrees from its second key on.
    let (dom, model) = rig(vec![locked_sequence("AtLock")]);
    let tree = edited(&dom, model, |nodes| {
        move_curve(nodes, "AtLock", "LowerTorso", "Lcl Rotation", 0, 2, 0.01);
    });
    assert!(clip_bytes(&dom, model, "AtLock") != clip_bytes(tree.dom(), tree.roots()[0], "AtLock"));
    assert!(noise_warnings("AtLock").is_empty());
    // A chest far from the lock turned 0.02 degrees.
    let (dom, model) = rig(vec![sequence(
        "AwayLock",
        &[(0.0, 0.0, 0.0), (0.5, 0.4, -0.3)],
    )]);
    let tree = edited(&dom, model, |nodes| {
        move_curve(nodes, "AwayLock", "UpperTorso", "Lcl Rotation", 0, 10, 0.02);
    });
    assert!(
        clip_bytes(&dom, model, "AwayLock") != clip_bytes(tree.dom(), tree.roots()[0], "AwayLock")
    );
    assert!(noise_warnings("AwayLock").is_empty());
}

/// A clip of the waist's position along X, its keys at `times`.
fn waist_moved(name: &str, times: &[f32]) -> InstanceBuilder {
    let keys: Vec<Key> = times
        .iter()
        .enumerate()
        .map(|(at, &time)| (time, 0.05 * at as f32, Linear, None, None))
        .collect();
    InstanceBuilder::new("CurveAnimation")
        .with_name(name)
        .with_property("Loop", false)
        .with_property("Priority", Enum::from_u32(2))
        .with_child(
            folder("HumanoidRootPart").with_child(folder("LowerTorso").with_child(xyz(
                "Vector3Curve",
                "Position",
                [&keys, &[], &[]],
            ))),
        )
}

#[test]
fn a_key_on_no_frame_puts_the_take_at_600_with_a_warning_and_comes_back_whole() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model) = rig(vec![waist_moved("OffTick", &[0.0, 1.0 / 2400.0, 0.1])]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = super::reader::read(&fbx).unwrap();
    let take = super::scene::Take {
        layers: &[],
        armature: 0,
    };
    assert_eq!(
        super::scene::read_filtered(&nodes, Some(&take))
            .unwrap()
            .fps,
        600.0
    );
    let warned = warnings_about("The CurveAnimation OffTick has a key at tick 1 (0.00042s)");
    assert_eq!(warned.len(), 1, "{:?}", warnings_about("OffTick"));
    assert!(warned[0].contains("its take is at 600"), "{}", warned[0]);
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
    assert_eq!(
        clip_bytes(&dom, model, "OffTick"),
        clip_bytes(tree.dom(), tree.roots()[0], "OffTick")
    );
}

#[test]
fn a_clip_whose_folders_are_no_joints_of_its_rig_is_generic_and_comes_back_whole() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let position = || {
        xyz(
            "Vector3Curve",
            "Position",
            [
                &[
                    (0.0, 0.0, Linear, None, None),
                    (0.5, 0.2, Linear, None, None),
                ],
                &[],
                &[],
            ],
        )
    };
    let clip = |name: &str| {
        InstanceBuilder::new("CurveAnimation")
            .with_name(name)
            .with_property("Loop", false)
            .with_property("Priority", Enum::from_u32(2))
    };
    let cases = [
        (
            curvy("FolderNotABone", 0).with_child(folder("NotABone").with_child(position())),
            "its folder NotABone is no joint of its rig: the rig has no bone of that name",
        ),
        (
            clip("FolderMisnested").with_child(
                folder("HumanoidRootPart").with_child(folder("UpperTorso").with_child(position())),
            ),
            "its folder UpperTorso is under the folder HumanoidRootPart, but its joint's bone is \
             under the bone LowerTorso",
        ),
        (
            clip("FolderSubRoot").with_child(folder("UpperTorso").with_child(position())),
            "its folder UpperTorso is under the clip itself, but its joint's bone is under the \
             bone LowerTorso",
        ),
        (
            curvy("FolderStray", 0).with_child(folder("Stray")),
            "its folder Stray is no joint of its rig: the rig has no bone of that name",
        ),
    ];
    let names = [
        "FolderNotABone",
        "FolderMisnested",
        "FolderSubRoot",
        "FolderStray",
    ];
    let messages: Vec<&str> = cases.iter().map(|&(_, message)| message).collect();
    let (dom, model) = rig(cases.into_iter().map(|(clip, _)| clip).collect());
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert!(take_names(&fbx).is_empty(), "{:?}", take_names(&fbx));
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
    for (name, message) in names.iter().zip(messages) {
        let warned = warnings_about(&format!("The CurveAnimation {name} is a generic empty"));
        assert_eq!(warned.len(), 1, "{name}: {warned:?}");
        assert!(warned[0].ends_with(message), "{name}: {}", warned[0]);
        assert_eq!(
            clip_bytes(&dom, model, name),
            clip_bytes(tree.dom(), tree.roots()[0], name),
            "{name}"
        );
    }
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
        if let Some(Variant::CFrame(cframe)) = instance.properties.get_mut(&"CFrame".into()) {
            cframe.position.x += by[0];
            cframe.position.y += by[1];
            cframe.position.z += by[2];
        }
    }
    let (dom, model) = super::parts_tests::as_read(&dom, model);
    super::parts_tests::as_read(&dom, model)
}

fn assert_clips_whole(dom: &WeakDom, model: Ref, fbx: &[u8], label: &str) {
    let tree = fbx_to_tree(fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(dom, model, &tree);
    for name in ["Curvy", "Swayed", "Locked"] {
        assert_eq!(
            clip_bytes(dom, model, name),
            clip_bytes(tree.dom(), tree.roots()[0], name),
            "{label}: {name}"
        );
    }
}

/// [`curvy_rig`] with [`locked`]'s turns at and beside the gimbal lock.
fn blender_rig() -> (WeakDom, Ref) {
    rig(vec![
        curvy("Curvy", 0),
        curvy("Swayed", 3),
        locked("Locked"),
        sequence("Walk", &[(0.0, 0.0, 0.0), (0.2, 0.4, 0.1)]),
    ])
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn curve_clips_come_back_whole_from_two_trips_through_blender_near_and_far() {
    let (near, model) = blender_rig();
    let (far_rig, far_model) = blender_rig();
    let far = moved_far(far_rig, far_model, [3000.0, 1200.0, -2500.0]);
    for (dom, model, place) in [(&near, model, "near"), (&far.0, far.1, "far")] {
        let fbx = tree_to_fbx(dom, &[model], &Assets::new()).unwrap();
        for (frame, frame_label) in [("", "frame 0"), (ON_FRAME_10, "frame 10")] {
            for (simplify, settings) in [
                ("0.000001", "the Fixture's settings"),
                ("1.0", "the default"),
            ] {
                let label = format!("{place}, {frame_label}, {settings}");
                let once = through_blender_simplified(&fbx, frame, simplify);
                assert_eq!(
                    take_names(&once).len(),
                    4,
                    "{label}: {:?}",
                    take_names(&once)
                );
                assert_clips_whole(dom, model, &once, &format!("{label}, once"));
                let twice = through_blender_simplified(&once, frame, simplify);
                assert_clips_whole(dom, model, &twice, &format!("{label}, twice"));
            }
        }
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_curve_key_moved_in_blender_comes_back_fitted_curve_by_curve() {
    let (dom, model) = curvy_rig();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    // The waist moved 0.05 along its bone's X from Blender's frame 11 (the
    // take's 10) on.
    let edit = r#"
moved = 0
for curve in curves(action("Curvy")):
    if '"LowerTorso"' in curve.data_path and "location" in curve.data_path and curve.array_index == 0:
        for point in curve.keyframe_points:
            if point.co[0] > 10.5:
                point.co[1] += 0.05
                point.handle_left[1] += 0.05
                point.handle_right[1] += 0.05
        curve.update()
        moved += 1
assert moved == 1, moved
"#;
    for (simplify, label) in [
        ("0.000001", "the Fixture's settings"),
        ("1.0", "the default"),
    ] {
        let once = through_blender_simplified(&fbx, edit, simplify);
        let tree = fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap();
        let root = tree.roots()[0];
        let before = curves_by_path(&dom, model, "Curvy");
        let after = curves_by_path(tree.dom(), root, "Curvy");
        let changed: Vec<&String> = before
            .keys()
            .filter(|path| before.get(*path) != after.get(*path))
            .collect();
        assert!(!changed.is_empty(), "{label}");
        assert!(
            changed
                .iter()
                .all(|path| path.contains("LowerTorso/Position/")),
            "{label}: {changed:?}"
        );
        for time in [0.1, 0.4] {
            let (stored, _) = joint_at(&dom, model, "Curvy", "LowerTorso", time);
            let (fitted, _) = joint_at(tree.dom(), root, "Curvy", "LowerTorso", time);
            let apart = super::math::length(&super::math::sub(&stored, &fitted));
            let expected = if time < 0.15 { 0.0 } else { 0.05 };
            assert!((apart - expected).abs() < 0.0005, "{label} {time}: {apart}");
        }
        assert_eq!(
            clip_bytes(&dom, model, "Swayed"),
            clip_bytes(tree.dom(), root, "Swayed")
        );
    }
}

/// The model of `RBX_FBX_CURVES`, `TestCurves.rbxm`, the curves we saved in
/// Studio, under the R15.
#[test]
#[ignore = "needs RBX_FBX_CURVES, TestCurves.rbxm, the curves we saved in Studio"]
fn the_curves_studio_saved_come_back_whole_as_a_generic_clip() {
    let path = std::env::var("RBX_FBX_CURVES").unwrap();
    let mut saved = model::read(&std::fs::read(path).unwrap()).unwrap();
    let clip = saved.root().children()[0];
    let mut dom = model::read(include_bytes!("../rigs/R15.rbxmx")).unwrap();
    let rig_model = dom.root().children()[0];
    saved.transfer(clip, &mut dom, rig_model);
    let (dom, model) = super::parts_tests::as_read(&dom, rig_model);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert!(take_names(&fbx).is_empty());
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
    let curves = curves_by_path(&dom, model, "TestCurves");
    assert_eq!(curves.len(), 6);
    assert_eq!(
        curves,
        curves_by_path(tree.dom(), tree.roots()[0], "TestCurves")
    );
}

/// The instance at `path` from the root of a place.
fn place_child(dom: &WeakDom, path: &[&str]) -> Ref {
    path.iter().fold(dom.root_ref(), |at, name| {
        dom.get_by_ref(at)
            .unwrap()
            .children()
            .iter()
            .copied()
            .find(|&child| dom.get_by_ref(child).unwrap().name == *name)
            .unwrap_or_else(|| panic!("no {name} in {path:?}"))
    })
}

/// The clips the Animation Editor saved in `RBX_FBX_EDITOR_CLIP`, our spare
/// place `checks3.rbxl`, on the rig they were made on, and the probe curves
/// made there with Luau.
#[test]
#[ignore = "needs RBX_FBX_EDITOR_CLIP, checks3.rbxl, the place we saved Animation Editor clips in"]
fn the_clips_the_animation_editor_saved_in_our_place_are_takes_and_come_back_whole() {
    let path = std::env::var("RBX_FBX_EDITOR_CLIP")
        .expect("RBX_FBX_EDITOR_CLIP names checks3.rbxl, the place we saved editor clips in");
    let mut place = model::read(&std::fs::read(path).unwrap()).unwrap();
    // The probes play as Studio played them.
    let probes = place_child(&place, &["ServerStorage", "Check7Probes"]);
    let mut probed = 0;
    for &probe in place.get_by_ref(probes).unwrap().children() {
        let probe = place.get_by_ref(probe).unwrap();
        let Some(Variant::BinaryString(data)) = probe.properties.get(&"ValuesAndTimes".into())
        else {
            continue;
        };
        let data: &[u8] = data.as_ref();
        let about_y = |turn: super::math::Quat| {
            let turn = if turn[0] < 0.0 {
                turn.map(|value| -value)
            } else {
                turn
            };
            (2.0 * turn[2].atan2(turn[0])).to_degrees()
        };
        match (probe.class.as_str(), probe.name.as_str()) {
            ("RotationCurve", name) => {
                let curve = curves::read_rotation(data).unwrap();
                assert_eq!(curves::write_rotation(&curve), data, "{name}");
                let half_way = about_y(curve.sample(1.0).unwrap());
                let expected: f64 = match name {
                    "Slerp200" => -80.0,
                    "CubicR1" => 67.5,
                    "Hemisphere150" => 180.0,
                    _ => continue,
                };
                assert!(
                    (half_way.abs() - expected.abs()).abs() < 1e-3
                        && (expected == 180.0 || half_way.signum() == expected.signum()),
                    "{name}: {half_way}"
                );
            }
            ("FloatCurve", name) => {
                let curve = curves::read_float(data).unwrap();
                assert_eq!(curves::write_float(&curve), data, "{name}");
                if name == "UnsetTangents" {
                    assert!((curve.sample(0.5).unwrap() - 0.5).abs() < 1e-9);
                }
            }
            _ => continue,
        }
        probed += 1;
    }
    assert_eq!(probed, 4);
    // The clips on their rig.
    let saves = place_child(&place, &["ServerStorage", "RBX_ANIMSAVES", "AERig"]);
    let clips: Vec<(Ref, String)> = place
        .get_by_ref(saves)
        .unwrap()
        .children()
        .iter()
        .map(|&clip| (clip, place.get_by_ref(clip).unwrap().name.clone()))
        .collect();
    assert_eq!(clips.len(), 2);
    let rig = place_child(&place, &["Workspace", "AERig"]);
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let root = dom.root_ref();
    place.transfer(rig, &mut dom, root);
    let model = dom.root().children()[0];
    for (clip, _) in &clips {
        place.transfer(*clip, &mut dom, model);
    }
    let (dom, model) = super::parts_tests::as_read(&dom, model);
    let (dom, model) = super::parts_tests::as_read(&dom, model);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let takes = take_names(&fbx);
    for (_, name) in &clips {
        assert!(takes.contains(name), "{name} of {takes:?}");
    }
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
    // Each clip is as it was but for its empty `Attributes`, which the
    // generic layer leaves out on a clip as on any instance.
    let mut dom = dom;
    for (_, name) in &clips {
        let clip = clip_named(&dom, model, name);
        let clip = dom.get_by_ref_mut(clip).unwrap();
        let attributes = clip.properties.get(&"Attributes".into());
        assert!(
            matches!(attributes, Some(Variant::Attributes(found)) if found.is_empty()),
            "{name}"
        );
        clip.properties.remove(&"Attributes".into());
    }
    for (_, name) in &clips {
        assert!(
            clip_bytes(&dom, model, name) == clip_bytes(tree.dom(), tree.roots()[0], name),
            "{name}"
        );
        assert_eq!(
            editor_extras(&dom, model, name),
            editor_extras(tree.dom(), tree.roots()[0], name)
        );
    }
}
