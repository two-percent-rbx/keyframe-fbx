//! Turns a KeyframeSequence into an FBX animation that the converter turns
//! back into the same motion, the way Blender's exporter writes one
//! (`docs/conversion.md`, KeyframeSequence to FBX).
//!
//! The clip is exported at the lowest frame rate at which every key is on a
//! frame and every eased segment has the frames inside it that show its
//! easing. Frame 0 is the rest, and frame 1 the sequence's time 0. Each
//! keyframe is put on its exact frame, and every joint that leaves rest is
//! keyed at every frame as Roblox plays that. A joint that a pose with weight
//! drives and that never leaves rest is held: it's listed in `roblox_held`
//! and has no keys. The FBX holds the bones the poses with weight drive and
//! the bones above them.

use super::{
    math::{self, Frame, Vec3},
    rig::Skeleton,
    scene::TICKS_PER_SECOND,
    sequence::{self, Sequence},
    writer::{self, Node, Value},
};
use anyhow::bail;
use log::warn;

/// The armature object's transform as Blender writes it: a quarter turn back
/// about X and centimetres, which Blender's importer undoes.
const ARMATURE_ROTATION: Vec3 = [-90.0, 0.0, 0.0];
const ARMATURE_SCALE: f64 = 100.0;
const ARMATURE_NAME: &str = "Skeleton";

/// Why a clip can't be exported.
pub fn export(sequence: &Sequence, skeleton: &Skeleton) -> anyhow::Result<Vec<u8>> {
    let bone_of = |pose: usize| skeleton.bone(&sequence.names[pose]);
    let checked = check(sequence, &|name: &str| {
        let bone = skeleton.bone(name)?;
        Some(
            skeleton.bones[bone]
                .parent
                .map(|parent| skeleton.bones[parent].name.clone()),
        )
    })?;
    if checked.keyed.is_empty() {
        bail!(
            "no pose takes a bone off its rest, so the FBX would have no curve, and the converter \
             takes a clip's length from its curves; a clip's face values aren't written"
        );
    }
    if !checked.faces.is_empty() {
        warn!(
            "The clip's face values (its NumberPoses) aren't written; only a tree's takes carry them"
        );
    }
    let rate = checked.rate;
    let held: Vec<&str> = checked
        .held
        .iter()
        .map(|&pose| sequence.names[pose].as_str())
        .collect();

    // Every bone of each rig a pose with weight drives, and of the rigs it
    // joins, so that the FBX imports as the whole rig. Blender's importer
    // connects a bone to its parent where it is the parent's only child and
    // straight along it, as UpperTorso is to LowerTorso without the legs, and
    // a connected bone loses its moves.
    let mut is_rig_exported = vec![false; skeleton.rig_parents.len()];
    for pose in (0..sequence.names.len()).filter(|&pose| sequence.is_driven(pose)) {
        let mut rig = bone_of(pose).map(|bone| skeleton.bones[bone].rig);
        while let Some(index) = rig {
            if is_rig_exported[index] {
                break;
            }
            is_rig_exported[index] = true;
            rig = skeleton.rig_parents[index];
        }
    }
    let is_exported: Vec<bool> = skeleton
        .bones
        .iter()
        .map(|bone| is_rig_exported[bone.rig])
        .collect();

    let (framed, last) = on_frames(sequence, rate);
    let mut channels = vec![None; skeleton.bones.len()];
    for &pose in &checked.keyed {
        let bone = bone_of(pose).unwrap();
        channels[bone] = Some(take_channels(
            &framed,
            pose,
            &skeleton.rest(bone),
            rate,
            last,
        ));
    }

    let scene = Scene {
        name: &sequence.name,
        rate,
        last,
        skeleton,
        is_exported: &is_exported,
        channels: &channels,
        is_looped: sequence.is_looped,
        priority: sequence.priority.name(),
        is_nlerp: sequence.is_nlerp,
        held: &held,
    };
    Ok(writer::write(&scene.nodes()))
}

/// A bone's translation and rotation at every frame, Euler degrees XYZ.
pub(super) type Channels = [Vec<Vec3>; 2];

/// What the clip rules make of a sequence that an FBX can carry.
pub(super) struct Checked {
    /// The lowest of `FRAME_RATES` it can be exported at.
    pub rate: u32,
    /// The poses that leave rest, which are keyed.
    pub keyed: Vec<usize>,
    /// The joints held at rest, listed in `roblox_held`.
    pub held: Vec<usize>,
    /// The face controls that are ever off neutral, which are keyed.
    pub faces: Vec<usize>,
}

/// Whether an FBX can carry `sequence` on the bones `bone` knows, which
/// gives a bone's parent bone's name by its name, or `None` for no bone of
/// that name. The error says why not: a pose of no bone or under the wrong
/// pose, no frame rate, a late jump, a weight other than 0 and 1, or no pose
/// or face control that leaves rest.
pub(super) fn check(
    sequence: &Sequence,
    bone: &dyn Fn(&str) -> Option<Option<String>>,
) -> anyhow::Result<Checked> {
    let mut names: Vec<usize> = (0..sequence.names.len()).collect();
    names.sort_by(|a, b| sequence.names[*a].cmp(&sequence.names[*b]));
    for &pose in &names {
        let name = &sequence.names[pose];
        let Some(bone_parent) = bone(name) else {
            bail!("the pose {name} is no bone of the skeleton");
        };
        let pose_parent = sequence.parents[pose].map(|parent| sequence.names[parent].as_str());
        if bone_parent.as_deref() != pose_parent {
            bail!(
                "the pose {name} is under {}, its bone under {}",
                pose_parent.unwrap_or("no pose"),
                bone_parent.as_deref().unwrap_or("no bone")
            );
        }
    }
    let rate = sequence.frame_rate()?;
    if let Some((pose, time)) = sequence.late_jump() {
        bail!(
            "{} rests until its first key at {}s and jumps to it, which frames can't carry",
            sequence.names[pose],
            (time * 100_000.0).round() / 100_000.0
        );
    }
    if let Some((face, time)) = sequence.face_late_jump() {
        bail!(
            "the face control {} is neutral until its first key at {}s and jumps to it, which \
             frames can't carry",
            sequence.faces[face].name,
            (time * 100_000.0).round() / 100_000.0
        );
    }
    if let Some(problem) = sequence.weight_problem() {
        bail!(problem);
    }
    let keyed: Vec<usize> = (0..sequence.names.len())
        .filter(|&pose| sequence.leaves_rest(pose))
        .collect();
    let faces: Vec<usize> = (0..sequence.faces.len())
        .filter(|&face| sequence.face_leaves_rest(face))
        .collect();
    if keyed.is_empty() && faces.is_empty() {
        bail!(
            "no pose takes a bone off its rest, so the FBX would have no curve, and the converter \
             takes a clip's length from its curves"
        );
    }
    Ok(Checked {
        rate,
        keyed,
        held: sequence.held_joints(),
        faces,
    })
}

/// The sequence with each keyframe on its frame at `rate`, and its last
/// frame, frame 0 being the rest and frame 1 its time 0.
pub(super) fn on_frames(sequence: &Sequence, rate: u32) -> (Sequence, usize) {
    let framed = sequence.on_frames(rate);
    let last = (framed.length() * f64::from(rate)).round() as usize + 1;
    (framed, last)
}

/// A pose's bone at every frame up to `last`, its rest `rest` times the pose
/// as Roblox plays it there.
pub(super) fn take_channels(
    framed: &Sequence,
    pose: usize,
    rest: &Frame,
    rate: u32,
    last: usize,
) -> Channels {
    let mut translations = Vec::with_capacity(last + 1);
    let mut rotations: Vec<Vec3> = Vec::with_capacity(last + 1);
    for frame in 0..=last {
        let (translation, rotation) = if frame == 0 {
            sequence::REST
        } else {
            framed
                .sample(pose, (frame - 1) as f64 / f64::from(rate))
                .unwrap()
        };
        let local = rest.mul(&Frame {
            rotation: math::mat_from_quat(&rotation),
            position: translation,
        });
        translations.push(local.position);
        rotations.push(math::euler_xyz(&local.rotation, rotations.last()));
    }
    [translations, rotations]
}

/// A connection, `OO`, or `OP` to `property`.
pub(super) fn connect(
    connections: &mut Vec<Node>,
    child: i64,
    parent: i64,
    property: Option<&str>,
) {
    let mut props = vec![
        Value::from(if property.is_some() { "OP" } else { "OO" }),
        child.into(),
        parent.into(),
    ];
    props.extend(property.map(Value::from));
    connections.push(Node::new("C", props));
}

/// Where a take's curve nodes and curves go.
pub(super) struct Curves<'a> {
    pub rate: u32,
    pub layer: i64,
    pub curve_nodes: &'a mut Vec<Node>,
    pub curves: &'a mut Vec<Node>,
    pub connections: &'a mut Vec<Node>,
}

/// A bone's curve nodes and curves for its channels, on the layer, as
/// Blender writes them: an axis that holds one value has no curve, and a
/// channel with none no curve node. Whether each channel, translation and
/// rotation, has one.
pub(super) fn write_curves(
    out: &mut Curves,
    model: i64,
    rest_values: &[Vec3; 2],
    channels: &Channels,
    new_id: &mut dyn FnMut() -> i64,
) -> [bool; 2] {
    let mut animated = [false; 2];
    for (channel, (letter, property)) in [("T", "Lcl Translation"), ("R", "Lcl Rotation")]
        .into_iter()
        .enumerate()
    {
        let frames = &channels[channel];
        let axes: Vec<(usize, Vec<i64>, Vec<f32>)> = (0..3)
            .filter_map(|axis| {
                let values: Vec<f32> = frames.iter().map(|value| value[axis] as f32).collect();
                curve_keys(&values, out.rate).map(|(times, values)| (axis, times, values))
            })
            .collect();
        if axes.is_empty() {
            continue;
        }
        animated[channel] = true;
        let node_id = new_id();
        let defaults = ["d|X", "d|Y", "d|Z"]
            .iter()
            .zip(rest_values[channel])
            .map(|(name, value)| p(name, "Number", "", "A", vec![value.into()]))
            .collect();
        out.curve_nodes.push(
            Node::new(
                "AnimationCurveNode",
                vec![
                    node_id.into(),
                    object_name(letter, "AnimCurveNode"),
                    "".into(),
                ],
            )
            .with(properties(defaults)),
        );
        connect(out.connections, node_id, out.layer, None);
        connect(out.connections, node_id, model, Some(property));
        for (axis, times, values) in axes {
            let curve_id = new_id();
            let count = times.len() as i32;
            out.curves.push(
                Node::new(
                    "AnimationCurve",
                    vec![curve_id.into(), object_name("", "AnimCurve"), "".into()],
                )
                .with(Node::new(
                    "Default",
                    vec![rest_values[channel][axis].into()],
                ))
                .with(Node::new("KeyVer", vec![4008i32.into()]))
                .with(Node::new("KeyTime", vec![Value::I64Array(times)]))
                .with(Node::new("KeyValueFloat", vec![Value::F32Array(values)]))
                // one run of linear keys, as Blender writes them
                .with(Node::new(
                    "KeyAttrFlags",
                    vec![Value::I32Array(vec![24836])],
                ))
                .with(Node::new(
                    "KeyAttrDataFloat",
                    vec![Value::F32Array(vec![
                        0.0,
                        0.0,
                        f32::from_bits(218_434_821),
                        0.0,
                    ])],
                ))
                .with(Node::new(
                    "KeyAttrRefCount",
                    vec![Value::I32Array(vec![count])],
                )),
            );
            connect(
                out.connections,
                curve_id,
                node_id,
                Some(["d|X", "d|Y", "d|Z"][axis]),
            );
        }
    }
    animated
}

/// A take's `AnimationStack` and its one `AnimationLayer`, to `stop`.
pub(super) fn stack_and_layer(
    stack: i64,
    layer: i64,
    name: &str,
    layer_name: &str,
    stop: i64,
) -> [Node; 2] {
    [
        Node::new(
            "AnimationStack",
            vec![stack.into(), object_name(name, "AnimStack"), "".into()],
        )
        .with(properties(vec![
            p("LocalStop", "KTime", "Time", "", vec![stop.into()]),
            p("ReferenceStop", "KTime", "Time", "", vec![stop.into()]),
        ])),
        // With an empty block, as Blender writes it: Studio's 3D Importer
        // finds no animation timeline without it.
        Node::new(
            "AnimationLayer",
            vec![
                layer.into(),
                object_name(layer_name, "AnimLayer"),
                "".into(),
            ],
        )
        .with_empty_block(),
    ]
}

/// The FBX `TimeMode` of a frame rate, and the rate itself as its
/// `CustomFrameRate`: a standard rate's own mode, as the FBX SDK's and
/// Blender's tables have it (Studio's 3D Importer misreads the frames of 30
/// written as 14), and 14, custom, for any other rate.
pub(super) fn time_mode(rate: u32) -> (i32, f64) {
    let mode = match rate {
        120 => 1,
        100 => 2,
        60 => 3,
        50 => 4,
        48 => 5,
        30 => 6,
        25 => 10,
        24 => 11,
        96 => 15,
        72 => 16,
        _ => 14,
    };
    (mode, f64::from(rate))
}

/// The `GlobalSettings` entries of the frame rate and the time span.
pub(super) fn time_settings(rate: u32, stop: i64) -> Vec<Node> {
    let (time_mode, custom_rate) = time_mode(rate);
    vec![
        p("TimeMode", "enum", "", "", vec![Value::I32(time_mode)]),
        p("TimeSpanStart", "KTime", "Time", "", vec![0i64.into()]),
        p("TimeSpanStop", "KTime", "Time", "", vec![stop.into()]),
        p(
            "CustomFrameRate",
            "double",
            "Number",
            "",
            vec![custom_rate.into()],
        ),
    ]
}

/// The `Takes` node: each take by name and its stop, `current` the one
/// Blender opens on.
pub(super) fn takes_node(current: &str, takes: &[(&str, i64)]) -> Node {
    Node::new("Takes", vec![])
        .with(Node::new("Current", vec![current.into()]))
        .with_children(takes.iter().map(|&(name, stop)| {
            Node::new("Take", vec![name.into()])
                .with(Node::new(
                    "FileName",
                    vec![format!("{name}.tak").as_str().into()],
                ))
                .with(Node::new("LocalTime", vec![0i64.into(), stop.into()]))
                .with(Node::new("ReferenceTime", vec![0i64.into(), stop.into()]))
        }))
}

struct Scene<'a> {
    name: &'a str,
    rate: u32,
    last: usize,
    skeleton: &'a Skeleton,
    is_exported: &'a [bool],
    channels: &'a [Option<Channels>],
    is_looped: bool,
    priority: &'static str,
    is_nlerp: bool,
    held: &'a [&'a str],
}

pub(super) fn tick(frame: usize, rate: u32) -> i64 {
    (frame as f64 * TICKS_PER_SECOND / f64::from(rate)).round() as i64
}

/// A `P` node of a `Properties70`.
pub(super) fn p(name: &str, kind: &str, label: &str, flags: &str, values: Vec<Value>) -> Node {
    let mut props: Vec<Value> = vec![name.into(), kind.into(), label.into(), flags.into()];
    props.extend(values);
    Node::new("P", props)
}

pub(super) fn vector(values: &Vec3) -> Vec<Value> {
    values.iter().map(|&value| Value::F64(value)).collect()
}

pub(super) fn properties(children: Vec<Node>) -> Node {
    Node::new("Properties70", vec![]).with_children(children)
}

/// An object's name and class as FBX holds them, `name\0\x01class`.
pub(super) fn object_name(name: &str, class: &str) -> Value {
    let mut bytes = name.as_bytes().to_vec();
    bytes.extend_from_slice(b"\x00\x01");
    bytes.extend_from_slice(class.as_bytes());
    Value::String(bytes)
}

/// The `FbxNode` template's defaults that importers fall back on.
pub(super) fn model_template() -> Node {
    let zero = || vector(&[0.0; 3]);
    let off = || vec![Value::I32(0)];
    properties(vec![
        p("QuaternionInterpolate", "enum", "", "", off()),
        p("RotationOffset", "Vector3D", "Vector", "", zero()),
        p("RotationPivot", "Vector3D", "Vector", "", zero()),
        p("ScalingOffset", "Vector3D", "Vector", "", zero()),
        p("ScalingPivot", "Vector3D", "Vector", "", zero()),
        p("TranslationActive", "bool", "", "", off()),
        p("RotationOrder", "enum", "", "", off()),
        p("PreRotation", "Vector3D", "Vector", "", zero()),
        p("PostRotation", "Vector3D", "Vector", "", zero()),
        p("RotationActive", "bool", "", "", off()),
        p("InheritType", "enum", "", "", off()),
        p("ScalingActive", "bool", "", "", off()),
        p("GeometricTranslation", "Vector3D", "Vector", "", zero()),
        p("GeometricRotation", "Vector3D", "Vector", "", zero()),
        p(
            "GeometricScaling",
            "Vector3D",
            "Vector",
            "",
            vector(&[1.0; 3]),
        ),
        p("Show", "bool", "", "", vec![Value::I32(1)]),
        p(
            "DefaultAttributeIndex",
            "int",
            "Integer",
            "",
            vec![Value::I32(-1)],
        ),
        p("Lcl Translation", "Lcl Translation", "", "A", zero()),
        p("Lcl Rotation", "Lcl Rotation", "", "A", zero()),
        p("Lcl Scaling", "Lcl Scaling", "", "A", vector(&[1.0; 3])),
        p("Visibility", "Visibility", "", "A", vec![Value::F64(1.0)]),
        p(
            "Visibility Inheritance",
            "Visibility Inheritance",
            "",
            "",
            vec![Value::I32(1)],
        ),
    ])
}

pub(super) fn model(id: i64, name: &str, kind: &str, props: Vec<Node>) -> Node {
    Node::new(
        "Model",
        vec![id.into(), object_name(name, "Model"), kind.into()],
    )
    .with(Node::new("Version", vec![232i32.into()]))
    .with(properties(props))
    .with(Node::new("MultiLayer", vec![0i32.into()]))
    .with(Node::new("MultiTake", vec![0i32.into()]))
    .with(Node::new("Shading", vec![true.into()]))
    .with(Node::new("Culling", vec!["CullingOff".into()]))
}

/// The keys of one axis: every frame, less those inside a run of one value,
/// which a linear curve plays the same without. `None` when the axis holds one
/// value throughout, as Blender writes no curve for it.
fn curve_keys(values: &[f32], rate: u32) -> Option<(Vec<i64>, Vec<f32>)> {
    if values.iter().all(|value| *value == values[0]) {
        return None;
    }
    let last = values.len() - 1;
    let kept: Vec<usize> = (0..=last)
        .filter(|&frame| {
            frame == 0
                || frame == last
                || values[frame - 1] != values[frame]
                || values[frame + 1] != values[frame]
        })
        .collect();
    Some((
        kept.iter().map(|&frame| tick(frame, rate)).collect(),
        kept.iter().map(|&frame| values[frame]).collect(),
    ))
}

impl Scene<'_> {
    fn nodes(&self) -> Vec<Node> {
        let stop = tick(self.last, self.rate);
        let mut next_id = 1000i64;
        let mut new_id = || {
            next_id += 1;
            next_id
        };

        let mut objects = Vec::new();
        let mut connections = Vec::new();

        let armature = new_id();
        let armature_attribute = new_id();
        let mut armature_props = vec![
            p(
                "Lcl Rotation",
                "Lcl Rotation",
                "",
                "A",
                vector(&ARMATURE_ROTATION),
            ),
            p(
                "Lcl Scaling",
                "Lcl Scaling",
                "",
                "A",
                vector(&[ARMATURE_SCALE; 3]),
            ),
            p(
                "DefaultAttributeIndex",
                "int",
                "Integer",
                "",
                vec![0i32.into()],
            ),
            p("InheritType", "enum", "", "", vec![1i32.into()]),
            p(
                "roblox_looped",
                "int",
                "Integer",
                "A+U",
                vec![i32::from(self.is_looped).into()],
            ),
            p(
                "roblox_priority",
                "KString",
                "",
                "A+U",
                vec![self.priority.into()],
            ),
            p(
                "roblox_nlerp",
                "int",
                "Integer",
                "A+U",
                vec![i32::from(self.is_nlerp).into()],
            ),
        ];
        if !self.held.is_empty() {
            armature_props.push(p(
                "roblox_held",
                "KString",
                "",
                "A+U",
                vec![self.held.join(",").as_str().into()],
            ));
        }
        objects.push(
            Node::new(
                "NodeAttribute",
                vec![
                    armature_attribute.into(),
                    object_name(ARMATURE_NAME, "NodeAttribute"),
                    "Null".into(),
                ],
            )
            .with(Node::new("TypeFlags", vec!["Null".into()]))
            .with(properties(vec![
                p("Size", "double", "Number", "", vec![100.0.into()]),
                p("Look", "enum", "", "", vec![1i32.into()]),
            ])),
        );
        objects.push(model(armature, ARMATURE_NAME, "Null", armature_props));
        connect(&mut connections, armature, 0, None);
        connect(&mut connections, armature_attribute, armature, None);

        let stack = new_id();
        let layer = new_id();
        let mut bone_ids = vec![0i64; self.skeleton.bones.len()];
        let mut curve_nodes = Vec::new();
        let mut curves = Vec::new();
        let mut attribute_count = 1;
        let mut model_count = 1;
        for (index, bone) in self.skeleton.bones.iter().enumerate() {
            if !self.is_exported[index] {
                continue;
            }
            let id = new_id();
            let attribute = new_id();
            bone_ids[index] = id;
            let rest = self.skeleton.rest(index);
            let rest_values = [rest.position, math::euler_xyz(&rest.rotation, None)];
            let animated = match self.channels[index].as_ref() {
                Some(channels) => write_curves(
                    &mut Curves {
                        rate: self.rate,
                        layer,
                        curve_nodes: &mut curve_nodes,
                        curves: &mut curves,
                        connections: &mut connections,
                    },
                    id,
                    &rest_values,
                    channels,
                    &mut new_id,
                ),
                None => [false; 2],
            };
            let flags = |is_animated: bool| if is_animated { "A+" } else { "A" };
            objects.push(model(
                id,
                &bone.name,
                "LimbNode",
                vec![
                    p(
                        "Lcl Translation",
                        "Lcl Translation",
                        "",
                        flags(animated[0]),
                        vector(&rest_values[0]),
                    ),
                    p(
                        "Lcl Rotation",
                        "Lcl Rotation",
                        "",
                        flags(animated[1]),
                        vector(&rest_values[1]),
                    ),
                    p("Lcl Scaling", "Lcl Scaling", "", "A", vector(&[1.0; 3])),
                    p(
                        "DefaultAttributeIndex",
                        "int",
                        "Integer",
                        "",
                        vec![0i32.into()],
                    ),
                    p("InheritType", "enum", "", "", vec![1i32.into()]),
                ],
            ));
            objects.push(
                Node::new(
                    "NodeAttribute",
                    vec![
                        attribute.into(),
                        object_name(&bone.name, "NodeAttribute"),
                        "LimbNode".into(),
                    ],
                )
                .with(Node::new("TypeFlags", vec!["Skeleton".into()]))
                .with(properties(vec![p(
                    "Size",
                    "double",
                    "Number",
                    "",
                    vec![1.0.into()],
                )])),
            );
            let parent = bone.parent.map_or(armature, |parent| bone_ids[parent]);
            connect(&mut connections, id, parent, None);
            connect(&mut connections, attribute, id, None);
            attribute_count += 1;
            model_count += 1;
        }
        connect(&mut connections, layer, stack, None);
        let curve_node_count = curve_nodes.len();
        let curve_count = curves.len();
        objects.extend(stack_and_layer(stack, layer, self.name, "BaseLayer", stop));
        objects.extend(curve_nodes);
        objects.extend(curves);

        let int = |name: &str, value: i32| p(name, "int", "Integer", "", vec![value.into()]);
        let object_type = |name: &str, count: usize| {
            Node::new("ObjectType", vec![name.into()])
                .with(Node::new("Count", vec![(count as i32).into()]))
        };
        let definitions =
            Node::new("Definitions", vec![])
                .with(Node::new("Version", vec![100i32.into()]))
                .with(Node::new(
                    "Count",
                    vec![
                        ((1 + attribute_count + model_count + 2 + curve_node_count + curve_count)
                            as i32)
                            .into(),
                    ],
                ))
                .with(object_type("GlobalSettings", 1))
                .with(object_type("NodeAttribute", attribute_count))
                .with(object_type("Model", model_count).with(
                    Node::new("PropertyTemplate", vec!["FbxNode".into()]).with(model_template()),
                ))
                .with(object_type("AnimationStack", 1))
                .with(object_type("AnimationLayer", 1))
                .with(
                    object_type("AnimationCurveNode", curve_node_count).with(
                        Node::new("PropertyTemplate", vec!["FbxAnimCurveNode".into()])
                            .with(properties(vec![p("d", "Compound", "", "", vec![])])),
                    ),
                )
                .with(object_type("AnimationCurve", curve_count));

        // No version, so that a release doesn't change the bytes of every FBX.
        let creator = "rbx-fbx";
        vec![
            Node::new("FBXHeaderExtension", vec![])
                .with(Node::new("FBXHeaderVersion", vec![1003i32.into()]))
                .with(Node::new(
                    "FBXVersion",
                    vec![(writer::VERSION as i32).into()],
                ))
                .with(Node::new("EncryptionType", vec![0i32.into()]))
                .with(
                    Node::new("CreationTimeStamp", vec![]).with_children(
                        [
                            ("Version", 1000),
                            ("Year", 1970),
                            ("Month", 1),
                            ("Day", 1),
                            ("Hour", 10),
                            ("Minute", 0),
                            ("Second", 0),
                            ("Millisecond", 0),
                        ]
                        .map(|(name, value)| Node::new(name, vec![Value::I32(value)])),
                    ),
                )
                .with(Node::new("Creator", vec![creator.into()])),
            Node::new("FileId", vec![Value::Raw(writer::FILE_ID.to_vec())]),
            Node::new("CreationTime", vec![writer::CREATION_TIME.into()]),
            Node::new("Creator", vec![creator.into()]),
            Node::new("GlobalSettings", vec![])
                .with(Node::new("Version", vec![1000i32.into()]))
                .with(properties(
                    vec![
                        int("UpAxis", 1),
                        int("UpAxisSign", 1),
                        int("FrontAxis", 2),
                        int("FrontAxisSign", 1),
                        int("CoordAxis", 0),
                        int("CoordAxisSign", 1),
                        int("OriginalUpAxis", -1),
                        int("OriginalUpAxisSign", 1),
                        p("UnitScaleFactor", "double", "Number", "", vec![1.0.into()]),
                        p(
                            "OriginalUnitScaleFactor",
                            "double",
                            "Number",
                            "",
                            vec![1.0.into()],
                        ),
                    ]
                    .into_iter()
                    .chain(time_settings(self.rate, stop))
                    .collect(),
                )),
            Node::new("Documents", vec![])
                .with(Node::new("Count", vec![1i32.into()]))
                .with(
                    Node::new(
                        "Document",
                        vec![1000i64.into(), "Scene".into(), "Scene".into()],
                    )
                    .with(properties(vec![
                        p("SourceObject", "object", "", "", vec![]),
                        p(
                            "ActiveAnimStackName",
                            "KString",
                            "",
                            "",
                            vec![self.name.into()],
                        ),
                    ]))
                    .with(Node::new("RootNode", vec![0i64.into()])),
                ),
            Node::new("References", vec![]),
            definitions,
            Node::new("Objects", vec![]).with_children(objects),
            Node::new("Connections", vec![]).with_children(connections),
            takes_node(self.name, &[(self.name, stop)]),
        ]
    }
}
