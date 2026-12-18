//! Parts and joints, slice 2 of `docs/mapping.md`: the shapes' meshes, the
//! walk of an assembly, welds, `Motor6D` and `AnimationConstraint` bones,
//! the R15 and a model of every shape and weld through an FBX and back,
//! through Blender too, and Blender's edits.

use super::{
    Assets, compare_models, fbx_to_model, fbx_to_tree, generic, model, reader,
    scene::{self, Kind},
    tree_tests::{
        ROUND_TRIP, as_the_reader_fills, blender, bundled, child, differences, edited, fixture,
        instance_named, model_named, properties_of, property, through_blender,
    },
    tree_to_fbx,
    writer::Value,
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Content, Enum, Matrix3, Ref, Variant, Vector3},
};
use std::{collections::BTreeMap, process::Command};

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

/// A turn about X then Z, so that a frame isn't only turned about Y.
fn tilted(position: [f32; 3], x: f32, z: f32) -> CFrame {
    let (sx, cx) = x.to_radians().sin_cos();
    let (sz, cz) = z.to_radians().sin_cos();
    // Rz * Rx, by rows.
    CFrame::new(
        Vector3::new(position[0], position[1], position[2]),
        Matrix3::new(
            Vector3::new(cz, -sz * cx, sz * sx),
            Vector3::new(sz, cz * cx, -cz * sx),
            Vector3::new(0.0, sx, cx),
        ),
    )
}

fn frame(cframe: &CFrame) -> super::math::Frame {
    model::frame_of(cframe)
}

fn cframe(frame: &super::math::Frame) -> CFrame {
    super::to_model::cframe(frame)
}

/// `a * b`, as Roblox multiplies CFrames.
fn times(a: &CFrame, b: &CFrame) -> CFrame {
    cframe(&frame(a).mul(&frame(b)))
}

fn inverse(a: &CFrame) -> CFrame {
    cframe(&frame(a).inverse())
}

fn part(class: &str, name: &str, cframe: CFrame) -> InstanceBuilder {
    InstanceBuilder::new(class)
        .with_name(name)
        .with_property("CFrame", cframe)
        .with_property("Size", Vector3::new(2.0, 1.5, 3.0))
}

fn shaped(name: &str, shape: u32, cframe: CFrame) -> InstanceBuilder {
    part("Part", name, cframe).with_property("Shape", Enum::from_u32(shape))
}

/// A model of every shape and weld: `Base` welds `Ball` by a `Weld` with a
/// `C1`, `Cylinder` by a `ManualWeld`, `Wedge` by a `Snap`, `CornerWedge` by
/// a `WeldConstraint` and `WedgePart` by a `RigidConstraint`; a `Motor6D`
/// from the welded `Cylinder` moves `Arm`, an `AnimationConstraint` moves
/// `Claw` from it, and a `WeldConstraint` holds the `MeshPart` `Gem` to the
/// claw. A `TrussPart` is jointed to nothing, at -0 on X, and a `Tool`
/// holds a handle with a blade welded to it and a guard on a `Motor6D`.
/// Turns are made in float32, so a quarter turn is a little off the axes.
/// It is the tree as a file gives it, read back by `rbx_binary`.
pub(super) fn parts_model() -> (WeakDom, Ref) {
    let (dom, model) = build_parts_model();
    as_read(&dom, model)
}

fn build_parts_model() -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model")
            .with_name("Parts")
            .with_property(
                "WorldPivotData",
                Variant::OptionalCFrame(Some(turned([1.0, 2.0, 3.0], 30.0))),
            ),
    );
    let base_place = tilted([0.0, 5.0, 0.0], 10.0, 20.0);
    let base = dom.insert(model, shaped("Base", 1, base_place));
    dom.get_by_ref_mut(model)
        .unwrap()
        .properties
        .insert("PrimaryPart".into(), Variant::Ref(base));

    let weld = |dom: &mut WeakDom,
                class: &str,
                name: &str,
                part0: Ref,
                part1: Ref,
                c0: CFrame,
                c1: CFrame| {
        dom.insert(
            part1,
            InstanceBuilder::new(class)
                .with_name(name)
                .with_property("Part0", part0)
                .with_property("Part1", part1)
                .with_property("C0", c0)
                .with_property("C1", c1),
        )
    };
    let place_of = |dom: &WeakDom, part: Ref| match dom
        .get_by_ref(part)
        .unwrap()
        .properties
        .get(&"CFrame".into())
    {
        Some(Variant::CFrame(cframe)) => *cframe,
        _ => unreachable!(),
    };

    let c0 = tilted([0.0, 2.0, 0.0], 45.0, 0.0);
    let c1 = tilted([0.5, -1.0, 0.0], 0.0, -20.0);
    let ball = dom.insert(
        model,
        shaped("Ball", 0, times(&times(&base_place, &c0), &inverse(&c1))),
    );
    weld(&mut dom, "Weld", "BallWeld", base, ball, c0, c1);

    let c0 = turned([3.0, 0.0, 0.0], 0.0);
    let cylinder = dom.insert(model, shaped("Cylinder", 2, times(&base_place, &c0)));
    weld(
        &mut dom,
        "ManualWeld",
        "CylinderWeld",
        base,
        cylinder,
        c0,
        CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()),
    );

    let c0 = turned([-3.0, 0.0, 0.0], 90.0);
    let wedge = dom.insert(model, shaped("Wedge", 3, times(&base_place, &c0)));
    weld(
        &mut dom,
        "Snap",
        "WedgeSnap",
        base,
        wedge,
        c0,
        CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()),
    );

    let corner = dom.insert(
        model,
        shaped("CornerWedge", 4, tilted([0.5, 7.0, 3.0], -15.0, 5.0)),
    );
    dom.insert(
        corner,
        InstanceBuilder::new("WeldConstraint")
            .with_name("CornerWeld")
            .with_property("Part0", base)
            .with_property("Part1", corner),
    );

    let a0_place = turned([0.0, 0.0, 2.0], 0.0);
    let a1_place = turned([0.0, -0.5, 0.0], 60.0);
    let rigid_a0 = dom.insert(
        base,
        InstanceBuilder::new("Attachment")
            .with_name("RigidA0")
            .with_property("CFrame", a0_place),
    );
    let wedge_part = dom.insert(
        model,
        part(
            "WedgePart",
            "WedgePart",
            times(&times(&base_place, &a0_place), &inverse(&a1_place)),
        ),
    );
    let rigid_a1 = dom.insert(
        wedge_part,
        InstanceBuilder::new("Attachment")
            .with_name("RigidA1")
            .with_property("CFrame", a1_place),
    );
    dom.insert(
        base,
        InstanceBuilder::new("RigidConstraint")
            .with_name("Rigid")
            .with_property("Attachment0", rigid_a0)
            .with_property("Attachment1", rigid_a1),
    );

    // A Motor6D from the welded cylinder.
    let c0 = tilted([1.0, 0.0, 0.0], 0.0, 15.0);
    let c1 = turned([-0.5, 0.0, 0.0], 0.0);
    let cylinder_place = place_of(&dom, cylinder);
    let arm = dom.insert(
        model,
        part(
            "CornerWedgePart",
            "Arm",
            times(&times(&cylinder_place, &c0), &inverse(&c1)),
        ),
    );
    weld(&mut dom, "Motor6D", "Shoulder", cylinder, arm, c0, c1);

    let a0_place = turned([0.0, -1.0, 0.0], 0.0);
    let a1_place = tilted([0.0, 0.5, 0.0], 30.0, 0.0);
    let claw_a0 = dom.insert(
        arm,
        InstanceBuilder::new("Attachment")
            .with_name("ClawA0")
            .with_property("CFrame", a0_place),
    );
    let arm_place = place_of(&dom, arm);
    let claw = dom.insert(
        model,
        shaped(
            "Claw",
            1,
            times(&times(&arm_place, &a0_place), &inverse(&a1_place)),
        ),
    );
    let claw_a1 = dom.insert(
        claw,
        InstanceBuilder::new("Attachment")
            .with_name("ClawA1")
            .with_property("CFrame", a1_place),
    );
    dom.insert(
        arm,
        InstanceBuilder::new("AnimationConstraint")
            .with_name("Elbow")
            .with_property("Attachment0", claw_a0)
            .with_property("Attachment1", claw_a1),
    );

    let gem = dom.insert(
        model,
        part("MeshPart", "Gem", turned([4.0, 1.0, -2.0], 45.0))
            .with_property("MeshContent", Content::from_uri("rbxassetid://99"))
            .with_property("InitialSize", Vector3::new(1.0, 1.0, 1.0)),
    );
    dom.insert(
        gem,
        InstanceBuilder::new("WeldConstraint")
            .with_name("GemWeld")
            .with_property("Part0", claw)
            .with_property("Part1", gem),
    );

    dom.insert(
        model,
        part("TrussPart", "Truss", turned([-0.0, 1.0, -6.0], 0.0)),
    );

    let sword = dom.insert(model, InstanceBuilder::new("Tool").with_name("Sword"));
    let handle_place = turned([10.0, 1.0, 0.0], 0.0);
    let handle = dom.insert(sword, part("Part", "Handle", handle_place));
    let c0 = turned([0.0, 2.0, 0.0], 0.0);
    let blade = dom.insert(sword, part("Part", "Blade", times(&handle_place, &c0)));
    weld(
        &mut dom,
        "Weld",
        "BladeWeld",
        handle,
        blade,
        c0,
        CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()),
    );
    let c0 = turned([0.0, 1.0, 0.0], 0.0);
    let guard = dom.insert(sword, part("Part", "Guard", times(&handle_place, &c0)));
    weld(
        &mut dom,
        "Motor6D",
        "GuardJoint",
        handle,
        guard,
        c0,
        CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()),
    );
    (dom, model)
}

fn r15() -> (WeakDom, Ref) {
    let dom = model::read(include_bytes!("../rigs/R15.rbxmx")).unwrap();
    let model = dom.root().children()[0];
    as_read(&dom, model)
}

/// The tree as `rbx_binary` reads it back, every property the reader fills
/// filled: what a file gives, so that a tree goes to the FBX with the
/// values a file holds. Taken once: `rbx_binary` gives a new `UniqueId` in
/// place of a zero one each time it writes.
pub(super) fn as_read(dom: &WeakDom, root: Ref) -> (WeakDom, Ref) {
    let mut read = model::read(&model::write_binary(dom, &[root]).unwrap()).unwrap();
    let read_root = read.root().children()[0];
    as_the_reader_fills(&mut read, read_root, bundled());
    (read, read_root)
}

/// That the tree came back as `expected`, a tree as a file gives it.
fn assert_same(expected: &WeakDom, root: Ref, tree: &super::Tree) {
    assert_eq!(tree.roots().len(), 1);
    let found = differences(expected, root, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "{}", found.join("\n"));
    assert!(tree.files().is_empty());
}

type Found = BTreeMap<String, Vec<(Kind, Option<String>, Option<String>)>>;

/// A file's nodes by name, a bone's as `bone <name>`: each one's kind, the
/// name of its FBX parent and its `roblox_class`.
fn nodes(fbx: &[u8]) -> Found {
    let nodes = reader::read(fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    let mut found = Found::new();
    for object in &objects.objects {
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
        let key = if object.kind == Kind::Bone {
            format!("bone {}", object.name)
        } else {
            object.name.clone()
        };
        found
            .entry(key)
            .or_default()
            .push((object.kind, parent, class));
    }
    found
}

/// The one node of a name.
fn node<'a>(nodes: &'a Found, name: &str) -> (Kind, Option<&'a str>, Option<&'a str>) {
    let [(kind, parent, class)] = nodes
        .get(name)
        .unwrap_or_else(|| panic!("no node {name}"))
        .as_slice()
    else {
        panic!("more than one node {name}")
    };
    (*kind, parent.as_deref(), class.as_deref())
}

#[test]
fn an_r15_without_a_primary_part_roots_at_its_humanoid_root_part() {
    let (mut dom, model) = r15();
    dom.get_by_ref_mut(model)
        .unwrap()
        .properties
        .insert("PrimaryPart".into(), Variant::Ref(Ref::none()));
    let nodes = nodes(&tree_to_fbx(&dom, &[model], &Assets::new()).unwrap());
    // The root's bone is a container named after it, under the model.
    assert_eq!(
        node(&nodes, "bone HumanoidRootPart"),
        (Kind::Bone, Some("R15"), Some(""))
    );
    assert_eq!(
        node(&nodes, "HumanoidRootPart"),
        (Kind::Mesh, Some("HumanoidRootPart"), Some("Part"))
    );
    // A Motor6D is a bone named after the part it moves, under the bone of
    // the part it hangs from, and carries that part's mesh.
    assert_eq!(
        node(&nodes, "bone LowerTorso"),
        (Kind::Bone, Some("HumanoidRootPart"), Some("Motor6D"))
    );
    assert_eq!(
        node(&nodes, "LowerTorso"),
        (Kind::Mesh, Some("LowerTorso"), Some("Part"))
    );
    assert_eq!(
        node(&nodes, "bone Head"),
        (Kind::Bone, Some("UpperTorso"), Some("Motor6D"))
    );
    // An attachment is under its part's mesh.
    let mut necks: Vec<_> = nodes["NeckRigAttachment"]
        .iter()
        .map(|(kind, parent, class)| (*kind, parent.as_deref(), class.as_deref()))
        .collect();
    necks.sort_by_key(|(_, parent, _)| *parent);
    assert_eq!(
        necks,
        [
            (Kind::Null, Some("Head"), Some("Attachment")),
            (Kind::Null, Some("UpperTorso"), Some("Attachment"))
        ]
    );
}

/// Parts `A`, `B` and `C` in a model, with joints made by `joints` of
/// `(class, name, part0, part1)`, each under its `Part1`, as a file gives
/// them.
fn three_parts(joints: &[(&str, &str, &str, &str)]) -> (WeakDom, Ref) {
    three_parts_and(joints, |_, _| {})
}

/// `three_parts`, with `more` adding to the model before it is written.
fn three_parts_and(
    joints: &[(&str, &str, &str, &str)],
    more: impl FnOnce(&mut WeakDom, Ref),
) -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(dom.root_ref(), InstanceBuilder::new("Model").with_name("M"));
    let mut parts = BTreeMap::new();
    for (index, name) in ["A", "B", "C"].into_iter().enumerate() {
        parts.insert(
            name,
            dom.insert(
                model,
                part("Part", name, turned([index as f32 * 3.0, 0.0, 0.0], 0.0)),
            ),
        );
    }
    for &(class, name, part0, part1) in joints {
        dom.insert(
            parts[part1],
            InstanceBuilder::new(class)
                .with_name(name)
                .with_property("Part0", parts[part0])
                .with_property("Part1", parts[part1])
                .with_property("C0", frame_between(&dom, parts[part0], parts[part1])),
        );
    }
    more(&mut dom, model);
    as_read(&dom, model)
}

/// `C0` of a joint that holds `part1` where it is on `part0`.
fn frame_between(dom: &WeakDom, part0: Ref, part1: Ref) -> CFrame {
    let place = |part: Ref| match dom
        .get_by_ref(part)
        .unwrap()
        .properties
        .get(&"CFrame".into())
    {
        Some(Variant::CFrame(cframe)) => *cframe,
        _ => unreachable!(),
    };
    times(&inverse(&place(part0)), &place(part1))
}

#[test]
fn a_reversed_joint_and_a_second_one_stay_generic() {
    // C moves B, B moves A, and A moves B too, a second joint on B
    // against the walk.
    let (dom, model) = three_parts(&[
        ("Motor6D", "AB", "A", "B"),
        ("Motor6D", "CB", "C", "B"),
        ("Motor6D", "BA", "B", "A"),
    ]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = nodes(&fbx);
    // A and B are each Part1 of a joint, so the walk roots at C, which is
    // Part1 of none, and reaches B and then A; A's joint to B finds B
    // reached and stays an empty.
    assert_eq!(node(&nodes, "bone C"), (Kind::Bone, Some("M"), Some("")));
    assert_eq!(
        node(&nodes, "bone B"),
        (Kind::Bone, Some("C"), Some("Motor6D"))
    );
    assert_eq!(
        node(&nodes, "bone A"),
        (Kind::Bone, Some("B"), Some("Motor6D"))
    );
    assert_eq!(node(&nodes, "AB"), (Kind::Null, Some("B"), Some("Motor6D")));
    assert_eq!(node(&nodes, "A"), (Kind::Mesh, Some("A"), Some("Part")));
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
}

#[test]
fn a_reversed_joint_in_a_circle_stays_generic() {
    let (dom, model) = three_parts(&[("Motor6D", "AB", "A", "B"), ("Motor6D", "BA", "B", "A")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = nodes(&fbx);
    // Each is Part1 of a joint, so the first part in the model is the root.
    assert_eq!(node(&nodes, "bone A"), (Kind::Bone, Some("M"), Some("")));
    assert_eq!(
        node(&nodes, "bone B"),
        (Kind::Bone, Some("A"), Some("Motor6D"))
    );
    assert_eq!(node(&nodes, "BA"), (Kind::Null, Some("A"), Some("Motor6D")));
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
}

#[test]
fn a_weld_hangs_the_moved_part_from_the_other_either_way() {
    // B welded to A, and C welded to B with C as Part0.
    let (dom, model) = three_parts(&[("Weld", "AB", "A", "B"), ("Weld", "CB", "C", "B")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = nodes(&fbx);
    assert_eq!(node(&nodes, "A"), (Kind::Mesh, Some("M"), Some("Part")));
    assert_eq!(node(&nodes, "B"), (Kind::Mesh, Some("A"), Some("Part")));
    assert_eq!(node(&nodes, "AB"), (Kind::Null, Some("B"), Some("Weld")));
    // C is the weld's Part0, reached from B.
    assert_eq!(node(&nodes, "C"), (Kind::Mesh, Some("B"), Some("Part")));
    assert_eq!(node(&nodes, "CB"), (Kind::Null, Some("C"), Some("Weld")));
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
}

#[test]
fn a_legacy_joint_that_holds_its_parts_hangs_the_moved_part_as_a_weld_does() {
    for class in [
        "Glue",
        "ManualGlue",
        "Rotate",
        "RotateP",
        "RotateV",
        "VelocityMotor",
    ] {
        let (dom, model) = three_parts(&[(class, "AB", "A", "B")]);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        let nodes = nodes(&fbx);
        assert_eq!(
            node(&nodes, "B"),
            (Kind::Mesh, Some("A"), Some("Part")),
            "{class}"
        );
        assert_eq!(
            node(&nodes, "AB"),
            (Kind::Null, Some("B"), Some(class)),
            "{class}"
        );
        assert!(!nodes.contains_key("bone B"), "{class}");
        let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        assert_same(&dom, model, &tree);
    }
}

#[test]
fn a_plain_motor_is_a_bone_as_a_motor6d_is() {
    let (dom, model) = three_parts(&[("Motor", "AB", "A", "B")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = nodes(&fbx);
    assert_eq!(node(&nodes, "bone A"), (Kind::Bone, Some("M"), Some("")));
    assert_eq!(
        node(&nodes, "bone B"),
        (Kind::Bone, Some("A"), Some("Motor"))
    );
    assert_eq!(node(&nodes, "B"), (Kind::Mesh, Some("B"), Some("Part")));
    assert!(!nodes.contains_key("AB"));
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
}

#[test]
fn a_vehicle_seat_is_a_block_of_its_size() {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(dom.root_ref(), InstanceBuilder::new("Model").with_name("M"));
    dom.insert(
        model,
        part("VehicleSeat", "Seat", turned([1.0, 2.0, 3.0], 30.0)),
    );
    let (dom, model) = as_read(&dom, model);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = nodes(&fbx);
    assert_eq!(
        node(&nodes, "Seat"),
        (Kind::Mesh, Some("M"), Some("VehicleSeat"))
    );
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
}

/// A model `M` with a `Camera` `Cam` at `cframe`.
fn model_with_a_camera(cframe: CFrame) -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(dom.root_ref(), InstanceBuilder::new("Model").with_name("M"));
    dom.insert(
        model,
        InstanceBuilder::new("Camera")
            .with_name("Cam")
            .with_property("CFrame", cframe),
    );
    as_read(&dom, model)
}

#[test]
fn a_camera_s_node_is_at_its_cframe() {
    let (dom, model) = model_with_a_camera(turned([3.0, 4.0, 5.0], 30.0));
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = reader::read(&fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    let camera = objects
        .objects
        .iter()
        .find(|object| object.name == "Cam")
        .unwrap();
    let place = &objects.objects[camera.parent.unwrap()];
    assert_eq!(place.name, "M");
    // Its place as the file gives a part's: Blender's axes, Z up, and the
    // world turned half a turn about Y.
    let at = camera.local.translation;
    for (found, expected) in at.iter().zip([-3.0, 5.0, 4.0]) {
        assert!((found - expected).abs() < 1e-4, "{at:?}");
    }
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, model, &tree);
}

#[test]
fn a_camera_moved_in_blender_has_a_new_cframe() {
    let (dom, model) = model_with_a_camera(turned([3.0, 4.0, 5.0], 30.0));
    let tree = edited(&dom, &[model], |nodes| {
        let camera = model_named(nodes, "Cam");
        let Value::F64(z) = property(camera, "Lcl Translation").props[6] else {
            panic!("a translation is three doubles")
        };
        property(camera, "Lcl Translation").props[6] = Value::F64(z + 2.0);
    });
    let moved = cframe_of(tree.dom(), tree.roots()[0], &["Cam"]);
    let was = times(
        &turned([0.0, 2.0, 0.0], 0.0),
        &cframe_of(&dom, model, &["Cam"]),
    );
    assert!(near(&moved, &was), "{moved:?} isn't {was:?}");
}

#[test]
fn the_parts_model_has_its_joints_where_the_mapping_puts_them() {
    let (dom, model) = parts_model();
    let nodes = nodes(&tree_to_fbx(&dom, &[model], &Assets::new()).unwrap());
    // The model holds the sword's armature too, so its own is a container
    // under it, as Blender would make the sword's empty a bone of it.
    assert_eq!(
        node(&nodes, "Armature"),
        (Kind::Null, Some("Parts"), Some(""))
    );
    assert_eq!(
        node(&nodes, "bone Base"),
        (Kind::Bone, Some("Armature"), Some(""))
    );
    assert_eq!(
        node(&nodes, "Base"),
        (Kind::Mesh, Some("Base"), Some("Part"))
    );
    for (part, weld, class) in [
        ("Ball", "BallWeld", "Weld"),
        ("Cylinder", "CylinderWeld", "ManualWeld"),
        ("Wedge", "WedgeSnap", "Snap"),
        ("CornerWedge", "CornerWeld", "WeldConstraint"),
    ] {
        assert_eq!(node(&nodes, part), (Kind::Mesh, Some("Base"), Some("Part")));
        assert_eq!(node(&nodes, weld), (Kind::Null, Some(part), Some(class)));
    }
    assert_eq!(
        node(&nodes, "WedgePart"),
        (Kind::Mesh, Some("Base"), Some("WedgePart"))
    );
    assert_eq!(
        node(&nodes, "Rigid"),
        (Kind::Null, Some("WedgePart"), Some("RigidConstraint"))
    );
    // The Motor6D from the welded cylinder hangs from the base's bone, as
    // the cylinder moves with the base.
    assert_eq!(
        node(&nodes, "bone Arm"),
        (Kind::Bone, Some("Base"), Some("Motor6D"))
    );
    assert_eq!(
        node(&nodes, "Arm"),
        (Kind::Mesh, Some("Arm"), Some("CornerWedgePart"))
    );
    assert_eq!(
        node(&nodes, "bone Claw"),
        (Kind::Bone, Some("Arm"), Some("AnimationConstraint"))
    );
    assert_eq!(
        node(&nodes, "Gem"),
        (Kind::Mesh, Some("Claw"), Some("MeshPart"))
    );
    assert_eq!(
        node(&nodes, "Truss"),
        (Kind::Mesh, Some("Parts"), Some("TrussPart"))
    );
    // The tool's assembly has its armature on the tool.
    assert_eq!(
        node(&nodes, "bone Handle"),
        (Kind::Bone, Some("Sword"), Some(""))
    );
    assert_eq!(
        node(&nodes, "bone Guard"),
        (Kind::Bone, Some("Handle"), Some("Motor6D"))
    );
    assert_eq!(
        node(&nodes, "Blade"),
        (Kind::Mesh, Some("Handle"), Some("Part"))
    );
}

#[test]
fn the_r15_comes_back_the_same() {
    let (dom, model) = r15();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
    );
}

#[test]
fn the_parts_model_comes_back_the_same() {
    let (dom, model) = parts_model();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
    );
}

#[test]
fn a_model_to_model_builds_comes_back_the_same() {
    let watch = std::fs::read(fixture("rigged_watch.fbx")).unwrap();
    let built = fbx_to_model(&watch, "watch").unwrap();
    let dom = model::read(&built.to_rbxm().unwrap()).unwrap();
    let (dom, root) = as_read(&dom, dom.root().children()[0]);
    let fbx = tree_to_fbx(&dom, &[root], &Assets::new()).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_same(&dom, root, &tree);
    let comparison = compare_models(&dom, root, tree.dom(), tree.roots()[0]);
    assert!(comparison.is_match(), "{:#?}", comparison.differences);
}

pub(super) fn cframe_of(dom: &WeakDom, root: Ref, path: &[&str]) -> CFrame {
    match dom
        .get_by_ref(child(dom, root, path))
        .unwrap()
        .properties
        .get(&"CFrame".into())
    {
        Some(Variant::CFrame(cframe)) => *cframe,
        other => panic!("{path:?} has the CFrame {other:?}"),
    }
}

pub(super) fn near(a: &CFrame, b: &CFrame) -> bool {
    let (a, b) = (frame(a), frame(b));
    let position = (0..3).all(|axis| (a.position[axis] - b.position[axis]).abs() < 1e-4);
    let turn = (0..3)
        .all(|row| (0..3).all(|col| (a.rotation[row][col] - b.rotation[row][col]).abs() < 1e-5));
    position && turn
}

#[test]
fn a_part_moved_in_blender_moves_what_is_jointed_to_it() {
    let (dom, model) = parts_model();
    let tree = edited(&dom, &[model], |nodes| {
        // The base's bone up 2 studs: its parent is the model's empty,
        // whose axes are Blender's, Z up, and which is turned only about Y.
        let bone = super::tree_tests::section(nodes, "Objects")
            .iter_mut()
            .find(|node| {
                node.name == "Model"
                    && super::tree_tests::name_of(node) == "Base"
                    && matches!(&node.props[2], Value::String(kind) if kind == b"LimbNode")
            })
            .unwrap();
        let Value::F64(z) = property(bone, "Lcl Translation").props[6] else {
            panic!("a translation is three doubles")
        };
        property(bone, "Lcl Translation").props[6] = Value::F64(z + 2.0);
    });
    let root = tree.roots()[0];
    let up = turned([0.0, 2.0, 0.0], 0.0);
    for path in [&["Base"][..], &["Ball"], &["Arm"], &["Claw"], &["Gem"]] {
        let moved = cframe_of(tree.dom(), root, path);
        let was = times(&up, &cframe_of(&dom, model, path));
        assert!(near(&moved, &was), "{path:?}: {moved:?} isn't {was:?}");
    }
    // The truss and the sword are jointed to nothing that moved.
    for path in [&["Truss"][..], &["Sword", "Handle"]] {
        assert_eq!(
            cframe_of(tree.dom(), root, path),
            cframe_of(&dom, model, path)
        );
    }
    // Their joints are as they were.
    let shoulder = instance_named(tree.dom(), child(tree.dom(), root, &["Arm"]), "Shoulder");
    let was = instance_named(&dom, child(&dom, model, &["Arm"]), "Shoulder");
    for property in ["C0", "C1"] {
        assert_eq!(
            shoulder.properties.get(&property.into()),
            was.properties.get(&property.into())
        );
    }
}

/// A model of one block, `Box`, turned and off the axes, jointed to
/// nothing.
fn one_box() -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Crate"),
    );
    dom.insert(
        model,
        shaped("Box", 1, tilted([3.7, 1.3, -2.9], 10.0, 20.0))
            .with_property("Size", Vector3::new(1.3, 2.7, 0.9)),
    );
    as_read(&dom, model)
}

/// The values of a part's `Size` and `CFrame`, each number as it is stored.
fn size_and_place(dom: &WeakDom, root: Ref, name: &str) -> ([f32; 3], [f32; 12]) {
    let part = dom.get_by_ref(child(dom, root, &[name])).unwrap();
    let Some(Variant::Vector3(size)) = part.properties.get(&"Size".into()) else {
        panic!("{name} has a Size")
    };
    let cframe = cframe_of(dom, root, &[name]);
    let (position, turn) = (cframe.position, cframe.orientation);
    (
        [size.x, size.y, size.z],
        [
            position.x, position.y, position.z, turn.x.x, turn.x.y, turn.x.z, turn.y.x, turn.y.y,
            turn.y.z, turn.z.x, turn.z.y, turn.z.z,
        ],
    )
}

#[test]
fn a_part_scaled_and_moved_along_one_axis_keeps_the_others_as_stored() {
    let (dom, model) = one_box();
    let tree = edited(&dom, &[model], |nodes| {
        // Doubled along one axis, moved a stud along another, and off by
        // float noise on the rest and in its turn.
        let mesh = model_named(nodes, "Box");
        let scaling = property(mesh, "Lcl Scaling");
        for (at, factor) in [(4, 2.0), (5, 1.000_000_1), (6, 0.999_999_9)] {
            let Value::F64(value) = scaling.props[at] else {
                panic!("a scaling is three doubles")
            };
            scaling.props[at] = Value::F64(value * factor);
        }
        let translation = property(mesh, "Lcl Translation");
        for (at, offset) in [(4, 1e-7), (5, -1e-7), (6, 1.0)] {
            let Value::F64(value) = translation.props[at] else {
                panic!("a translation is three doubles")
            };
            translation.props[at] = Value::F64(value + offset);
        }
        let rotation = property(mesh, "Lcl Rotation");
        let Value::F64(value) = rotation.props[4] else {
            panic!("a rotation is three doubles")
        };
        rotation.props[4] = Value::F64(value + 0.000_01);
    });
    let (size, place) = size_and_place(tree.dom(), tree.roots()[0], "Box");
    let (size_was, place_was) = size_and_place(&dom, model, "Box");
    let changed = |now: &[f32], was: &[f32]| {
        now.iter()
            .zip(was)
            .enumerate()
            .filter(|(_, (now, was))| now.to_bits() != was.to_bits())
            .map(|(at, _)| at)
            .collect::<Vec<_>>()
    };
    let resized = changed(&size, &size_was);
    assert_eq!(resized.len(), 1, "{size:?} {size_was:?}");
    let axis = resized[0];
    assert!(
        (size[axis] - 2.0 * size_was[axis]).abs() < 1e-4,
        "{size:?} {size_was:?}"
    );
    let moved = changed(&place, &place_was);
    assert_eq!(moved.len(), 1, "{place:?} {place_was:?}");
    assert!(moved[0] < 3, "{place:?} {place_was:?}");
    assert!(
        ((place[moved[0]] - place_was[moved[0]]).abs() - 1.0).abs() < 1e-4,
        "{place:?} {place_was:?}"
    );
}

/// Turns `B` and `C` a quarter turn about Blender's Z, Roblox's Y, each
/// about a corner of its bounds.
const ABOUT_A_CORNER: &str = r#"
import math
from mathutils import Matrix, Vector
for name in ["B", "C"]:
    part = bpy.data.objects[name]
    corner = part.matrix_world @ Vector(part.bound_box[0])
    turn = Matrix.Translation(corner) @ Matrix.Rotation(math.radians(90.0), 4, "Z") @ Matrix.Translation(-corner)
    part.matrix_world = turn @ part.matrix_world
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_jointed_part_turned_about_a_corner_in_blender_is_held_where_it_was_turned_to() {
    // B welded to A, and C on a Motor6D from A.
    let (dom, model) = three_parts(&[("Weld", "AB", "A", "B"), ("Motor6D", "AC", "A", "C")]);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let again = through_blender_with(&fbx, ABOUT_A_CORNER);
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let root = tree.roots()[0];
    for (part, joint) in [("B", "AB"), ("C", "AC")] {
        let [part0, c0, c1, part1] = joint_places(tree.dom(), root, part, joint);
        let held = times(&times(&part0, &c0), &inverse(&c1));
        assert!(near(&held, &part1), "{joint}: {held:?} isn't {part1:?}");
        // A quarter turn about Y, about a corner: the centre moves by the
        // corner's distance across, 1 and 1.5 studs, times the square root
        // of 2.
        let was = cframe_of(&dom, model, &[part]);
        let (now, then) = (frame(&part1), frame(&was));
        let turn = super::math::mul(&super::math::transpose(&then.rotation), &now.rotation);
        assert!(
            (turn[0][0].abs() + turn[2][2].abs()) < 1e-5 && (turn[1][1] - 1.0).abs() < 1e-5,
            "{part}: {turn:?}"
        );
        let moved = (0..3)
            .map(|axis| (now.position[axis] - then.position[axis]).powi(2))
            .sum::<f64>()
            .sqrt();
        let expected = 2f64.sqrt() * (1.0f64 + 1.5 * 1.5).sqrt();
        assert!((moved - expected).abs() < 1e-3, "{part}: {moved}");
    }
    // A, the part both hang from, is as it was.
    assert_eq!(
        cframe_of(tree.dom(), root, &["A"]),
        cframe_of(&dom, model, &["A"])
    );
}

/// Doubles `Box` along its object's X and moves it along its parent's Z,
/// and moves the attachment `Grip` along its part's X.
const ONE_AXIS: &str = r#"
box = bpy.data.objects["Box"]
box.scale.x *= 2.0
box.location.z += 1.0
bpy.data.objects["Grip"].location.x += 0.5
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_part_scaled_and_moved_along_one_axis_in_blender_keeps_the_others_as_stored() {
    let (mut dom, model) = one_box();
    let plate = dom.insert(model, shaped("Plate", 1, turned([-4.1, 0.7, 2.3], 35.0)));
    dom.insert(
        plate,
        InstanceBuilder::new("Attachment")
            .with_name("Grip")
            .with_property("CFrame", tilted([0.3, 0.6, -0.2], 15.0, 40.0)),
    );
    let (dom, model) = as_read(&dom, model);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let again = through_blender_with(&fbx, ONE_AXIS);
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let root = tree.roots()[0];
    let changed = |now: &[f32], was: &[f32]| {
        now.iter()
            .zip(was)
            .enumerate()
            .filter(|(_, (now, was))| now.to_bits() != was.to_bits())
            .map(|(at, _)| at)
            .collect::<Vec<_>>()
    };
    let (size, place) = size_and_place(tree.dom(), root, "Box");
    let (size_was, place_was) = size_and_place(&dom, model, "Box");
    let resized = changed(&size, &size_was);
    assert_eq!(resized.len(), 1, "{size:?} {size_was:?}");
    assert!(
        (size[resized[0]] - 2.0 * size_was[resized[0]]).abs() < 1e-4,
        "{size:?} {size_was:?}"
    );
    let moved = changed(&place, &place_was);
    assert_eq!(moved.len(), 1, "{place:?} {place_was:?}");
    assert!(moved[0] < 3, "{place:?} {place_was:?}");

    // The attachment moved along one of its part's axes, and its part, and
    // everything else, is as it was.
    let grip = |dom: &WeakDom, root: Ref| {
        let attachment = instance_named(dom, child(dom, root, &["Plate"]), "Grip");
        let Some(Variant::CFrame(cframe)) = attachment.properties.get(&"CFrame".into()) else {
            panic!("Grip has a CFrame")
        };
        let (position, turn) = (cframe.position, cframe.orientation);
        [
            position.x, position.y, position.z, turn.x.x, turn.x.y, turn.x.z, turn.y.x, turn.y.y,
            turn.y.z, turn.z.x, turn.z.y, turn.z.z,
        ]
    };
    let (now, was) = (grip(tree.dom(), root), grip(&dom, model));
    let moved = changed(&now, &was);
    assert_eq!(moved.len(), 1, "{now:?} {was:?}");
    assert!(moved[0] < 3, "{now:?} {was:?}");
    let comparison = compare_models(&dom, model, tree.dom(), root);
    for difference in &comparison.differences {
        assert!(
            ["Box", "Plate.Grip"].contains(&difference.path.as_str()),
            "{:#?}",
            comparison.differences
        );
    }
}

/// A joint's `Part0`, `C0`, `C1` and `Part1`'s `CFrame`, by the joint's
/// name, in the tree under `root`.
fn joint_places(dom: &WeakDom, root: Ref, part1: &str, name: &str) -> [CFrame; 4] {
    let joint = instance_named(dom, child(dom, root, &[part1]), name);
    let cframe = |property: &str| match joint.properties.get(&property.into()) {
        Some(Variant::CFrame(cframe)) => *cframe,
        _ => CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()),
    };
    let Some(Variant::Ref(part0)) = joint.properties.get(&"Part0".into()) else {
        panic!("{name} has a Part0")
    };
    let part0 = dom.get_by_ref(*part0).unwrap();
    let Some(Variant::CFrame(part0)) = part0.properties.get(&"CFrame".into()) else {
        panic!("{name}'s Part0 has a CFrame")
    };
    [
        *part0,
        cframe("C0"),
        cframe("C1"),
        cframe_of(dom, root, &[part1]),
    ]
}

#[test]
fn a_weld_s_c0_keeps_what_agrees_when_its_part_moves_along_one_axis() {
    let (dom, model) = three_parts(&[("Weld", "AB", "A", "B")]);
    let tree = edited(&dom, &[model], |nodes| {
        // B's mesh, under A's, a stud along one axis and off by float
        // noise along the others and in its turn.
        let mesh = super::tree_tests::section(nodes, "Objects")
            .iter_mut()
            .find(|node| {
                node.name == "Model"
                    && super::tree_tests::name_of(node) == "B"
                    && matches!(&node.props[2], Value::String(kind) if kind == b"Mesh")
            })
            .unwrap();
        let translation = property(mesh, "Lcl Translation");
        for (at, offset) in [(4, 1e-7), (5, -1e-7), (6, 1.0)] {
            let Value::F64(value) = translation.props[at] else {
                panic!("a translation is three doubles")
            };
            translation.props[at] = Value::F64(value + offset);
        }
        let rotation = property(mesh, "Lcl Rotation");
        let Value::F64(value) = rotation.props[5] else {
            panic!("a rotation is three doubles")
        };
        rotation.props[5] = Value::F64(value + 0.000_01);
    });
    let [part0, c0, c1, part1] = joint_places(tree.dom(), tree.roots()[0], "B", "AB");
    let [_, c0_was, c1_was, _] = joint_places(&dom, model, "B", "AB");
    assert_eq!(c1, c1_was);
    assert_eq!(c0.orientation, c0_was.orientation);
    let (now, was) = (c0.position, c0_was.position);
    let moved: Vec<f32> = [now.x - was.x, now.y - was.y, now.z - was.z]
        .into_iter()
        .filter(|difference| *difference != 0.0)
        .collect();
    assert_eq!(moved.len(), 1, "{now:?} {was:?}");
    assert!((moved[0].abs() - 1.0).abs() < 1e-5, "{now:?} {was:?}");
    let held = times(&times(&part0, &c0), &inverse(&c1));
    assert!(near(&held, &part1), "{held:?} isn't {part1:?}");
}

#[test]
fn a_part_moved_off_its_bone_gets_a_new_joint() {
    let (dom, model) = r15();
    let tree = edited(&dom, &[model], |nodes| {
        // The head's mesh a stud along an axis of its bone.
        let head = super::tree_tests::section(nodes, "Objects")
            .iter_mut()
            .find(|node| {
                node.name == "Model"
                    && super::tree_tests::name_of(node) == "Head"
                    && matches!(&node.props[2], Value::String(kind) if kind == b"Mesh")
            })
            .unwrap();
        let Value::F64(x) = property(head, "Lcl Translation").props[4] else {
            panic!("a translation is three doubles")
        };
        property(head, "Lcl Translation").props[4] = Value::F64(x + 1.0);
    });
    let root = tree.roots()[0];
    let head = cframe_of(tree.dom(), root, &["Head"]);
    let head_was = cframe_of(&dom, model, &["Head"]);
    let moved = frame(&head).position;
    let was_at = frame(&head_was).position;
    let distance = (0..3)
        .map(|axis| (moved[axis] - was_at[axis]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((distance - 1.0).abs() < 1e-5, "{distance}");
    let neck = instance_named(tree.dom(), child(tree.dom(), root, &["Head"]), "Neck");
    let was = instance_named(&dom, child(&dom, model, &["Head"]), "Neck");
    let value =
        |instance: &rbx_dom_weak::Instance, name: &str| match instance.properties.get(&name.into())
        {
            Some(Variant::CFrame(cframe)) => *cframe,
            _ => panic!("no {name}"),
        };
    // C0 on the torso is as it was, and C1 holds the head where it was
    // moved to.
    assert!(near(&value(neck, "C0"), &value(was, "C0")));
    let torso = cframe_of(tree.dom(), root, &["UpperTorso"]);
    let held = times(
        &times(&torso, &value(neck, "C0")),
        &inverse(&value(neck, "C1")),
    );
    assert!(near(&held, &head), "{held:?} isn't {head:?}");
    assert_eq!(
        neck.properties.get(&"Part0".into()),
        Some(&Variant::Ref(child(tree.dom(), root, &["UpperTorso"])))
    );
}

#[test]
fn a_renamed_bone_renames_nothing() {
    let (dom, model) = r15();
    let tree = edited(&dom, &[model], |nodes| {
        let bone = super::tree_tests::section(nodes, "Objects")
            .iter_mut()
            .find(|node| {
                node.name == "Model"
                    && super::tree_tests::name_of(node) == "Head"
                    && matches!(&node.props[2], Value::String(kind) if kind == b"LimbNode")
            })
            .unwrap();
        super::tree_tests::set_name(bone, "Skull");
    });
    let root = tree.roots()[0];
    let head = child(tree.dom(), root, &["Head"]);
    assert_eq!(
        tree.dom().get_by_ref(head).unwrap().children().len(),
        instance_named(&dom, model, "Head").children().len()
    );
    instance_named(tree.dom(), head, "Neck");
}

#[test]
fn a_part_whose_class_is_deleted_is_a_mesh_part_of_its_mesh() {
    let (dom, model) = parts_model();
    let tree = edited(&dom, &[model], |nodes| {
        properties_of(model_named(nodes, "Truss")).retain(
            |p| !matches!(&p.props[0], Value::String(name) if name == generic::CLASS.as_bytes()),
        );
        properties_of(model_named(nodes, "Ball")).retain(
            |p| !matches!(&p.props[0], Value::String(name) if name == generic::CLASS.as_bytes()),
        );
    });
    let root = tree.roots()[0];
    for name in ["Truss", "Ball"] {
        let part = instance_named(tree.dom(), root, name);
        assert_eq!(part.class, "MeshPart");
        assert!(!part.properties.contains_key(&"Shape".into()), "{name}");
        assert!(
            part.properties.get(&"Attributes".into()).is_none_or(
                |attributes| matches!(attributes, Variant::Attributes(a) if a.is_empty())
            ),
            "{name}"
        );
        let file = tree
            .files()
            .iter()
            .find(|file| file.instance == part.referent())
            .unwrap();
        assert_eq!(file.property, "MeshContent");
        assert!(file.bytes.starts_with(b"version 2.00\n"));
        assert_eq!(
            part.properties.get(&"MeshContent".into()),
            Some(&Variant::Content(Content::none()))
        );
        assert_eq!(
            part.properties.get(&"InitialSize".into()),
            part.properties.get(&"Size".into())
        );
    }
    // The ball is still welded to the base.
    let ball = child(tree.dom(), root, &["Ball"]);
    instance_named(tree.dom(), ball, "BallWeld");
    assert_eq!(tree.files().len(), 2);
}

/// Imports the FBX, runs `script` on the scene, and exports it again.
pub(super) fn through_blender_with(fbx: &[u8], script: &str) -> Vec<u8> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("edit.py");
    let source = folder.path().join("tree.fbx");
    let destination = folder.path().join("tree_again.fbx");
    let round_trip = ROUND_TRIP.replace(
        "bpy.ops.export_scene.fbx(",
        &format!("{script}\nbpy.ops.export_scene.fbx("),
    );
    std::fs::write(&path, round_trip).unwrap();
    std::fs::write(&source, fbx).unwrap();
    let output = Command::new(blender())
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "--python-exit-code",
            "1",
            "--python",
        ])
        .arg(&path)
        .arg("--")
        .arg(&source)
        .arg(&destination)
        .output()
        .expect("Blender runs; set BLENDER to its path");
    assert!(
        output.status.success(),
        "Blender failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read(destination).unwrap()
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn the_r15_and_the_parts_model_come_back_the_same_through_blender() {
    for (dom, model) in [r15(), parts_model()] {
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        let once = through_blender(&fbx);
        assert_same(
            &dom,
            model,
            &fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
        );
        let twice = through_blender(&once);
        assert_same(
            &dom,
            model,
            &fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap(),
        );
    }
}

/// Poses the R15's `UpperTorso` bone, its waist, and checks that the parts
/// above the waist move with it and the rest don't.
const POSE: &str = r#"
import mathutils
rig = bpy.data.objects["R15"]
assert rig.type == "ARMATURE", rig.type
before = {o.name: o.matrix_world.copy() for o in bpy.data.objects if o.type == "MESH"}
rig.pose.bones["UpperTorso"].rotation_mode = "XYZ"
rig.pose.bones["UpperTorso"].rotation_euler = (0.5, 0.0, 0.0)
bpy.context.view_layer.update()
def moved(name):
    return (bpy.data.objects[name].matrix_world.translation - before[name].translation).length > 0.01
for name in ["Head", "LeftHand", "RightUpperArm"]:
    assert moved(name), name
for name in ["HumanoidRootPart", "LowerTorso", "LeftUpperLeg", "RightFoot"]:
    assert not moved(name), name
rig.pose.bones["UpperTorso"].rotation_euler = (0.0, 0.0, 0.0)
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn the_legacy_joints_the_vehicle_seat_and_the_camera_come_back_the_same_through_blender() {
    for class in [
        "Glue",
        "ManualGlue",
        "Motor",
        "Rotate",
        "RotateP",
        "RotateV",
        "VelocityMotor",
    ] {
        let (dom, model) = three_parts_and(&[(class, "AB", "A", "B")], |dom, model| {
            dom.insert(
                model,
                part("VehicleSeat", "Seat", turned([0.0, 4.0, 0.0], 30.0)),
            );
            dom.insert(
                model,
                InstanceBuilder::new("Camera")
                    .with_name("Cam")
                    .with_property("CFrame", turned([3.0, 4.0, 5.0], 30.0)),
            );
        });
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        let once = through_blender(&fbx);
        assert_same(
            &dom,
            model,
            &fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
        );
        let twice = through_blender(&once);
        assert_same(
            &dom,
            model,
            &fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap(),
        );
    }
}

#[test]
fn two_places_near_the_origin_agree_within_the_floor() {
    let at = |x: f64| super::math::Frame {
        rotation: super::math::IDENTITY,
        position: [x, 0.0, -0.0],
    };
    let noise = generic::Noise::default();
    assert!(generic::agree_at(&at(0.0), &at(-0.0), noise));
    assert!(generic::agree_at(&at(0.0), &at(-6.8e-21), noise));
    assert!(generic::agree_at(&at(0.0), &at(0.000_009), noise));
    assert!(!generic::agree_at(&at(0.0), &at(0.000_02), noise));
    assert!(!generic::agree_at(&at(0.0), &at(0.001), noise));
}

/// `A`, `B` and `C` jointed by a `Motor6D` and a `Motor` from `A`, the root,
/// which `at` puts at the origin, or at -0.0, through Blender twice.
fn assert_an_assembly_at_the_origin_comes_back_the_same(at: [f32; 3]) {
    let (dom, model) = three_parts_and(
        &[("Motor6D", "AB", "A", "B"), ("Motor", "AC", "A", "C")],
        |dom, model| {
            let root = child(dom, model, &["A"]);
            dom.get_by_ref_mut(root)
                .unwrap()
                .properties
                .insert("CFrame".into(), turned(at, 0.0).into());
        },
    );
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let once = through_blender(&fbx);
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
    );
    let twice = through_blender(&once);
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap(),
    );
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_assembly_whose_root_is_at_the_origin_comes_back_the_same_through_blender() {
    assert_an_assembly_at_the_origin_comes_back_the_same([0.0, 0.0, 0.0]);
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_assembly_whose_root_is_at_minus_zero_comes_back_the_same_through_blender() {
    assert_an_assembly_at_the_origin_comes_back_the_same([-0.0, 0.0, -0.0]);
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn posing_a_bone_in_blender_moves_the_parts_its_joint_moves() {
    let (dom, model) = r15();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let again = through_blender_with(&fbx, POSE);
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap(),
    );
}

/// Moves the R15's head up a stud, renames the `LeftHand` bone, and deletes
/// the `roblox_class` of `RightFoot`.
const EDITS: &str = r#"
head = bpy.data.objects["Head"]
head.matrix_world.translation.z += 1.0
rig = bpy.data.objects["R15"]
bpy.context.view_layer.objects.active = rig
bpy.ops.object.mode_set(mode="EDIT")
rig.data.edit_bones["LeftHand"].name = "Claw"
bpy.ops.object.mode_set(mode="OBJECT")
del bpy.data.objects["RightFoot"]["roblox_class"]
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn blender_s_edits_come_back_as_the_mapping_says() {
    let (dom, model) = r15();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let again = through_blender_with(&fbx, EDITS);
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let root = tree.roots()[0];

    // The head is a stud higher, and its neck's C1 a stud lower on it.
    let head = cframe_of(tree.dom(), root, &["Head"]);
    let was = cframe_of(&dom, model, &["Head"]);
    assert!(
        near(&head, &times(&turned([0.0, 1.0, 0.0], 0.0), &was)),
        "{head:?}"
    );
    let neck = instance_named(tree.dom(), child(tree.dom(), root, &["Head"]), "Neck");
    let neck_was = instance_named(&dom, child(&dom, model, &["Head"]), "Neck");
    let value =
        |instance: &rbx_dom_weak::Instance, name: &str| match instance.properties.get(&name.into())
        {
            Some(Variant::CFrame(cframe)) => *cframe,
            _ => panic!("no {name}"),
        };
    assert!(near(&value(neck, "C0"), &value(neck_was, "C0")));
    assert!(near(
        &value(neck, "C1"),
        &times(&turned([0.0, -1.0, 0.0], 0.0), &value(neck_was, "C1"))
    ));
    // Only C1's height changed: its turn and the rest are as stored.
    let (c1, c1_was) = (value(neck, "C1"), value(neck_was, "C1"));
    assert_eq!(c1.orientation, c1_was.orientation);
    assert_eq!(
        (c1.position.x, c1.position.z),
        (c1_was.position.x, c1_was.position.z)
    );

    // The renamed bone's joint keeps its name and parts.
    let hand = child(tree.dom(), root, &["LeftHand"]);
    let wrist = instance_named(tree.dom(), hand, "LeftWrist");
    assert_eq!(
        wrist.properties.get(&"Part1".into()),
        Some(&Variant::Ref(hand))
    );

    // The foot is a MeshPart of its mesh, still jointed to its leg.
    let foot = instance_named(tree.dom(), root, "RightFoot");
    assert_eq!(foot.class, "MeshPart");
    assert!(!foot.properties.contains_key(&"Shape".into()));
    assert!(
        tree.files()
            .iter()
            .any(|file| file.instance == foot.referent())
    );
    let ankle = instance_named(tree.dom(), foot.referent(), "RightAnkle");
    assert_eq!(
        ankle.properties.get(&"Part1".into()),
        Some(&Variant::Ref(foot.referent()))
    );

    // Everything else is as it was.
    let comparison = compare_models(&dom, model, tree.dom(), root);
    let differing: Vec<&str> = comparison
        .differences
        .iter()
        .map(|difference| difference.path.as_str())
        .collect();
    for path in &differing {
        assert!(
            ["Head", "Head.Neck", "RightFoot"]
                .iter()
                .any(|allowed| path == allowed),
            "{path}: {:#?}",
            comparison.differences
        );
    }
}

/// The joints of an FBX made in Blender, with no `roblox_class`, as
/// `to-model` builds them: each bone that carries a mesh a `Motor6D` from
/// the part above it to the one it carries.
#[test]
fn a_file_made_in_blender_has_the_joints_to_model_gives_it() {
    let watch = std::fs::read(fixture("rigged_watch.fbx")).unwrap();
    let built = fbx_to_model(&watch, "watch").unwrap();
    let model = model::read(&built.to_rbxm().unwrap()).unwrap();
    let tree = fbx_to_tree(&watch, &BTreeMap::new(), "unused").unwrap();
    let joints = |dom: &WeakDom| {
        let mut found: Vec<[String; 5]> = dom
            .descendants()
            .filter(|instance| instance.class == "Motor6D")
            .map(|joint| {
                let value = |name: &str| match joint.properties.get(&name.into()) {
                    Some(Variant::Ref(referent)) => dom
                        .get_by_ref(*referent)
                        .map_or_else(String::new, |part| part.name.clone()),
                    Some(Variant::CFrame(cframe)) => {
                        let frame = frame(cframe);
                        let rounded = |value: f64| {
                            let shown = format!("{value:.4}");
                            if shown == "-0.0000" {
                                "0.0000".to_owned()
                            } else {
                                shown
                            }
                        };
                        frame
                            .position
                            .iter()
                            .chain(frame.rotation.iter().flatten())
                            .map(|value| rounded(*value))
                            .collect::<Vec<_>>()
                            .join(" ")
                    }
                    _ => String::new(),
                };
                [
                    joint.name.clone(),
                    value("Part0"),
                    value("Part1"),
                    value("C0"),
                    value("C1"),
                ]
            })
            .collect();
        found.sort();
        found
    };
    let expected = joints(&model);
    assert!(!expected.is_empty());
    assert_eq!(joints(tree.dom()), expected);
}

/// Copies the truss in place, with its own copy of its mesh, and names the
/// copy so that it sorts before the original.
const COPY: &str = r#"
truss = bpy.data.objects["Truss"]
copy = truss.copy()
copy.data = truss.data.copy()
copy.name = "Alpha"
for collection in truss.users_collection:
    collection.objects.link(copy)
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_copy_left_in_place_gives_up_the_id_by_its_geometry_s_name() {
    let (mut dom, model) = parts_model();
    let truss = instance_named(&dom, model, "Truss").referent();
    let id = Variant::UniqueId(rbx_dom_weak::types::UniqueId::new(7, 8, 9));
    dom.get_by_ref_mut(truss)
        .unwrap()
        .properties
        .insert("UniqueId".into(), id.clone());
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let tree = fbx_to_tree(
        &through_blender_with(&fbx, COPY),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    let root = tree.roots()[0];
    let truss = instance_named(tree.dom(), root, "Truss");
    // The original keeps its id, and with it its UniqueId.
    assert_eq!(truss.properties.get(&"UniqueId".into()), Some(&id));
    let copy = instance_named(tree.dom(), root, "Alpha");
    assert_eq!(copy.class, "TrussPart");
    assert_ne!(copy.properties.get(&"UniqueId".into()), Some(&id));
}

/// The parts model as a file gives it still has the values a file can hold
/// that a tree built in code tends not to, so its round trips test them.
#[test]
fn the_parts_model_holds_minus_zero_and_a_turn_just_off_the_axes() {
    let (dom, model) = parts_model();
    let truss = cframe_of(&dom, model, &["Truss"]);
    assert!(truss.position.x == 0.0 && truss.position.x.is_sign_negative());
    let wedge = cframe_of(&dom, model, &["Wedge"]);
    assert!(wedge.orientation.z.z != 0.0 && wedge.orientation.z.z.abs() < 1e-6);
}

#[test]
fn a_disabled_joint_places_nothing_and_stays_generic() {
    // A disabled Weld and a disabled Motor6D whose C0 is the identity would
    // put B and C inside A.
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(dom.root_ref(), InstanceBuilder::new("Model").with_name("M"));
    let a = dom.insert(model, part("Part", "A", turned([0.0, 0.0, 0.0], 0.0)));
    for (class, name, x) in [("Weld", "B", 10.0), ("Motor6D", "C", 20.0)] {
        let moved = dom.insert(model, part("Part", name, turned([x, 0.0, 0.0], 0.0)));
        dom.insert(
            moved,
            InstanceBuilder::new(class)
                .with_name(format!("{name}Joint"))
                .with_property("Part0", a)
                .with_property("Part1", moved)
                .with_property("Enabled", false),
        );
    }
    let (dom, model) = as_read(&dom, model);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = nodes(&fbx);
    assert_eq!(node(&nodes, "B"), (Kind::Mesh, Some("M"), Some("Part")));
    assert_eq!(node(&nodes, "C"), (Kind::Mesh, Some("M"), Some("Part")));
    assert_eq!(
        node(&nodes, "BJoint"),
        (Kind::Null, Some("B"), Some("Weld"))
    );
    assert_eq!(
        node(&nodes, "CJoint"),
        (Kind::Null, Some("C"), Some("Motor6D"))
    );
    assert!(!nodes.contains_key("bone C"));
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
    );
}

/// Poses the R15's waist and exports it posed.
const POSED: &str = r#"
rig = bpy.data.objects["R15"]
rig.pose.bones["UpperTorso"].rotation_mode = "XYZ"
rig.pose.bones["UpperTorso"].rotation_euler = (0.5, 0.0, 0.0)
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_export_made_posed_keeps_the_pose_as_the_joints_rest() {
    let (dom, model) = r15();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let tree = fbx_to_tree(
        &through_blender_with(&fbx, POSED),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    let root = tree.roots()[0];
    let value = |dom: &WeakDom, root: Ref, path: &[&str], name: &str| match dom
        .get_by_ref(child(dom, root, path))
        .unwrap()
        .properties
        .get(&name.into())
    {
        Some(Variant::CFrame(cframe)) => *cframe,
        other => panic!("{path:?}.{name} is {other:?}"),
    };
    let waist = ["UpperTorso", "Waist"];
    // C0 is the old one turned by the pose, half a radian about its own
    // origin, and C1 is as it was.
    let turn = frame(&inverse(&value(&dom, model, &waist, "C0"))).mul(&frame(&value(
        tree.dom(),
        root,
        &waist,
        "C0",
    )));
    assert!(
        turn.position.iter().all(|value| value.abs() < 1e-5),
        "{turn:?}"
    );
    let rotation = &turn.rotation;
    let angle = ((rotation[0][0] + rotation[1][1] + rotation[2][2] - 1.0) / 2.0).acos();
    assert!((angle - 0.5).abs() < 1e-5, "{angle}");
    assert_eq!(
        value(tree.dom(), root, &waist, "C1"),
        value(&dom, model, &waist, "C1")
    );
    // The parts above the waist moved, the rest didn't, and the joints
    // still hold them.
    for path in [&["UpperTorso"][..], &["Head"], &["LeftHand"]] {
        let moved = cframe_of(tree.dom(), root, path);
        assert!(!near(&moved, &cframe_of(&dom, model, path)), "{path:?}");
    }
    for path in [&["LowerTorso"][..], &["LeftFoot"], &["HumanoidRootPart"]] {
        assert_eq!(
            cframe_of(tree.dom(), root, path),
            cframe_of(&dom, model, path)
        );
    }
    let held = times(
        &times(
            &cframe_of(tree.dom(), root, &["LowerTorso"]),
            &value(tree.dom(), root, &waist, "C0"),
        ),
        &inverse(&value(tree.dom(), root, &waist, "C1")),
    );
    assert!(near(&held, &cframe_of(tree.dom(), root, &["UpperTorso"])));
    let neck = ["Head", "Neck"];
    for property in ["C0", "C1"] {
        assert_eq!(
            value(tree.dom(), root, &neck, property),
            value(&dom, model, &neck, property)
        );
    }
}

#[test]
fn an_edited_placeholder_is_a_new_mesh() {
    let (mut dom, model) = parts_model();
    let gem = instance_named(&dom, model, "Gem").referent();
    dom.get_by_ref_mut(gem).unwrap().properties.insert(
        "PhysicsData".into(),
        Variant::BinaryString(vec![1, 2, 3].into()),
    );
    let mut gem_id = 0;
    let tree = edited(&dom, &[model], |nodes| {
        // A corner of the box pulled out.
        let Value::I32(id) = property(model_named(nodes, "Gem"), generic::ID).props[4] else {
            panic!("roblox_id is an int")
        };
        gem_id = id;
        let geometry = super::tree_tests::section(nodes, "Objects")
            .iter_mut()
            .find(|node| {
                node.name == "Geometry" && super::tree_tests::name_of(node) == format!("#{id}")
            })
            .unwrap();
        let vertices = geometry
            .children
            .iter_mut()
            .find(|child| child.name == "Vertices")
            .unwrap();
        let Value::F64Array(points) = &mut vertices.props[0] else {
            panic!("a mesh's vertices are doubles")
        };
        points[0] += 0.5 * points[0].signum();
    });
    let root = tree.roots()[0];
    let gem = instance_named(tree.dom(), root, "Gem");
    let [file] = tree.files() else {
        panic!("one file, not {}", tree.files().len())
    };
    assert_eq!(file.instance, gem.referent());
    assert_eq!(file.name, format!("{gem_id}.MeshContent.mesh"));
    assert_eq!(file.property, "MeshContent");
    assert_eq!(file.previous.as_deref(), Some("rbxassetid://99"));
    assert!(file.bytes.starts_with(b"version 2.00\n"));
    assert_eq!(
        gem.properties.get(&"MeshContent".into()),
        Some(&Variant::Content(Content::none()))
    );
    // Half a stud wider on X, the size the mesh's bounds give.
    let Some(Variant::Vector3(size)) = gem.properties.get(&"Size".into()) else {
        panic!("the Gem has a Size")
    };
    assert!((size.x - 2.5).abs() < 1e-5, "{size:?}");
    assert_eq!(
        gem.properties.get(&"InitialSize".into()),
        gem.properties.get(&"Size".into())
    );
    let database = bundled();
    let descriptor = &database.classes["MeshPart"];
    for property in ["PhysicsData", "PhysicalConfigData", "VertexCount"] {
        assert_eq!(
            gem.properties.get(&property.into()),
            database.find_default_property(descriptor, property),
            "{property}"
        );
    }
}

/// The R15 with a model of its own joints inside its `UpperTorso`: `Pack`,
/// whose `Strap` moves its `Lid` on a `Motor6D`.
fn r15_with_a_pack() -> (WeakDom, Ref) {
    let (mut dom, model) = r15();
    let torso = child(&dom, model, &["UpperTorso"]);
    let place = cframe_of(&dom, model, &["UpperTorso"]);
    let pack = dom.insert(torso, InstanceBuilder::new("Model").with_name("Pack"));
    let strap_place = times(&place, &turned([0.0, 0.0, 1.0], 0.0));
    let strap = dom.insert(pack, part("Part", "Strap", strap_place));
    let c0 = tilted([0.0, 1.0, 0.0], 30.0, 0.0);
    let lid = dom.insert(pack, part("Part", "Lid", times(&strap_place, &c0)));
    dom.insert(
        lid,
        InstanceBuilder::new("Motor6D")
            .with_name("Hinge")
            .with_property("Part0", strap)
            .with_property("Part1", lid)
            .with_property("C0", c0),
    );
    as_read(&dom, model)
}

#[test]
fn an_assembly_in_a_part_under_another_armature_has_its_own() {
    let (dom, model) = r15_with_a_pack();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = nodes(&fbx);
    // The pack's model stays under the torso's mesh, and its armature is a
    // container under the R15, beside the R15's own: Blender would make
    // every node between an armature in the torso and the R15's a bone.
    assert_eq!(
        node(&nodes, "Pack"),
        (Kind::Null, Some("UpperTorso"), Some("Model"))
    );
    assert_eq!(
        nodes["Armature"],
        [
            (Kind::Null, Some("R15".to_owned()), Some(String::new())),
            (Kind::Null, Some("R15".to_owned()), Some(String::new()))
        ]
    );
    assert_eq!(
        node(&nodes, "bone Strap"),
        (Kind::Bone, Some("Armature"), Some(""))
    );
    assert_eq!(
        node(&nodes, "bone Lid"),
        (Kind::Bone, Some("Strap"), Some("Motor6D"))
    );
    assert_eq!(
        node(&nodes, "Strap"),
        (Kind::Mesh, Some("Strap"), Some("Part"))
    );
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
    );
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_assembly_in_a_part_under_another_armature_comes_back_through_blender() {
    let (dom, model) = r15_with_a_pack();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let once = through_blender(&fbx);
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
    );
    let twice = through_blender(&once);
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap(),
    );
}

/// A turn about an axis, 0 for X, 1 for Y and 2 for Z, by degrees.
fn about(axis: usize, degrees: f64) -> super::math::Mat3 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    match axis {
        0 => [[1.0, 0.0, 0.0], [0.0, cos, -sin], [0.0, sin, cos]],
        1 => [[cos, 0.0, sin], [0.0, 1.0, 0.0], [-sin, 0.0, cos]],
        _ => [[cos, -sin, 0.0], [sin, cos, 0.0], [0.0, 0.0, 1.0]],
    }
}

#[test]
fn a_turn_near_blender_s_gimbal_lock_allows_its_euler_noise() {
    use super::{generic::Noise, math};
    let turn_tolerance = 0.000_005;
    // Blender's XYZ Euler: Y near 90 degrees is the lock.
    assert!(generic::euler_noise(&math::IDENTITY) < turn_tolerance);
    assert!(generic::euler_noise(&about(0, 50.0)) < turn_tolerance);
    assert_eq!(generic::euler_noise(&about(1, 90.0)), 0.0);
    let near = math::mul(&about(1, 89.42), &about(0, 30.0));
    let noise = generic::euler_noise(&near);
    assert!((0.000_04..0.000_05).contains(&noise), "{noise}");
    assert_eq!(generic::euler_noise(&about(1, 89.999)), 0.001);
    // Scaled, as a node's transform may be.
    let scaled = near.map(|row| [row[0] * 3.0, row[1] * 0.5, row[2]]);
    assert!((generic::euler_noise(&scaled) - noise).abs() < 1e-12);

    // Turned by 0.000019 radians, as Blender turned cinder's Lava.106: noise
    // near the lock, an edit away from it.
    let at = |rotation| math::Frame {
        rotation,
        position: [1.0, 2.0, 3.0],
    };
    let turned = math::mul(&near, &about(2, 0.000_019_f64.to_degrees()));
    let near_noise = Noise {
        turn: noise,
        ..Noise::default()
    };
    assert!(generic::agree_at(&at(near), &at(turned), near_noise));
    assert!(!generic::agree_at(&at(near), &at(turned), Noise::default()));
    let far = math::mul(&about(1, 30.0), &about(0, 30.0));
    let far_turned = math::mul(&far, &about(2, 0.000_019_f64.to_degrees()));
    let far_noise = Noise {
        turn: generic::euler_noise(&far),
        ..Noise::default()
    };
    assert!(!generic::agree_at(&at(far), &at(far_turned), far_noise));
}

/// A part at each turn near Blender's gimbal lock: cinder's Lava.106's, and
/// each quarter turn, each a little off it about each axis.
fn gimbal_parts() -> (WeakDom, Ref) {
    let mut turns: Vec<(String, super::math::Mat3)> = vec![(
        "Lava".to_owned(),
        [
            [-9.8532293e-14, 0.0, -1.0],
            [0.9999486, -0.0101409955, 4.9240244e-14],
            [-0.010140996, -0.9999486, 0.0],
        ],
    )];
    for first in [0.0, 90.0, 180.0, 270.0] {
        for (axis, second) in [
            (1, 0.0),
            (1, 90.0),
            (1, 180.0),
            (1, 270.0),
            (2, 90.0),
            (2, 270.0),
        ] {
            for (off_axis, off) in [
                (0, 0.0),
                (0, 0.01),
                (0, 0.58),
                (1, 0.58),
                (2, 0.01),
                (2, 0.58),
                (2, 3.0),
            ] {
                let turn = super::math::mul(
                    &super::math::mul(&about(0, first), &about(axis, second)),
                    &about(off_axis, off),
                );
                turns.push((
                    format!("Turn {first} {axis}:{second} {off_axis}:{off}"),
                    turn,
                ));
            }
        }
    }
    turns.push(("Edited".to_owned(), about(1, 35.0)));
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Turns"),
    );
    for (at, (name, turn)) in turns.into_iter().enumerate() {
        let row = |row: usize| {
            Vector3::new(
                turn[row][0] as f32,
                turn[row][1] as f32,
                turn[row][2] as f32,
            )
        };
        dom.insert(
            model,
            part(
                "Part",
                &name,
                CFrame::new(
                    Vector3::new(at as f32 * 3.0, 1.0, -2.0),
                    Matrix3::new(row(0), row(1), row(2)),
                ),
            )
            .with_property("Size", Vector3::new(1.0, 0.2, 0.6)),
        );
    }
    as_read(&dom, model)
}

const TURN_TWO: &str = r#"
bpy.data.objects["Edited"].rotation_euler.z += 0.0001
bpy.data.objects["Lava"].rotation_euler.x += 0.001
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_part_near_gimbal_lock_comes_back_unturned_through_blender_and_an_edit_is_seen() {
    let (dom, model) = gimbal_parts();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &fbx_to_tree(&through_blender(&fbx), &BTreeMap::new(), "unused").unwrap(),
    );
    let tree = fbx_to_tree(
        &through_blender_with(&fbx, TURN_TWO),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    let found = differences(&dom, model, tree.dom(), tree.roots()[0]);
    let turned: Vec<&str> = found
        .iter()
        .map(|line| line.split(':').next().unwrap())
        .collect();
    assert_eq!(
        turned,
        ["/Turns/Edited.CFrame", "/Turns/Lava.CFrame"],
        "{found:#?}"
    );
}
