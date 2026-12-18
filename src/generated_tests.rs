//! Generated meshes, ribbons and `CharacterMesh`, slice 7 of
//! `docs/mapping.md`: a `SpecialMesh` of each `MeshType`, a `BlockMesh` and
//! a `CylinderMesh` as meshes of the part's size, a `Beam` and a `Trail`
//! between their attachments, and a `CharacterMesh` on the R6 part it
//! replaces, coming back unchanged and edited, through Blender too.

use super::{
    Assets, fbx_to_tree, geometry,
    lights_tests::{assert_same, blended, number_of, read_back, set, tree_of, turned},
    parts_tests::as_read,
    reader, scene,
    tree_tests::{child, instance_named, model_named, property},
    tree_to_fbx,
    writer::{Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{Content, Enum, Ref, Variant, Vector3},
};

/// Each `Enum.MeshType` but `FileMesh`, by name.
const MESH_TYPES: [(&str, u32); 11] = [
    ("Head", 0),
    ("Torso", 1),
    ("Wedge", 2),
    ("Sphere", 3),
    ("Cylinder", 4),
    ("Brick", 6),
    ("Prism", 7),
    ("Pyramid", 8),
    ("ParallelRamp", 9),
    ("RightAngleRamp", 10),
    ("CornerWedge", 11),
];

/// A block 4 by 2 by 6 turned 30 degrees, with a `SpecialMesh` of each
/// `MeshType` on a part of its own, a scaled and moved `BlockMesh` and a
/// `CylinderMesh`; a `Beam` and a `Trail` between two attachments in two
/// parts; and an R6 character with a `CharacterMesh` for its torso. It is
/// the tree as a file gives it, read back by `rbx_binary`.
fn generated() -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Gen"),
    );
    for (index, (name, mesh_type)) in MESH_TYPES.iter().enumerate() {
        let part = dom.insert(
            model,
            InstanceBuilder::new("Part")
                .with_name(format!("{name}Part"))
                .with_property("CFrame", turned([index as f32 * 10.0, 2.0, 4.0], 30.0))
                .with_property("Size", Vector3::new(4.0, 2.0, 6.0)),
        );
        dom.insert(
            part,
            InstanceBuilder::new("SpecialMesh")
                .with_name(format!("{name}Mesh"))
                .with_property("MeshType", Enum::from_u32(*mesh_type))
                .with_property("Scale", Vector3::new(1.0, 0.5, 2.0))
                .with_property("Offset", Vector3::new(0.0, 1.0, 0.0)),
        );
    }
    let block = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Block")
            .with_property("CFrame", turned([2.0, 3.0, 4.0], 30.0))
            .with_property("Size", Vector3::new(4.0, 2.0, 6.0)),
    );
    dom.insert(
        block,
        InstanceBuilder::new("BlockMesh")
            .with_name("Box")
            .with_property("Scale", Vector3::new(0.5, 2.0, 1.5))
            .with_property("Offset", Vector3::new(1.0, 0.0, -1.0)),
    );
    dom.insert(
        block,
        InstanceBuilder::new("CylinderMesh").with_name("Tube"),
    );

    let start = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Start")
            .with_property("CFrame", turned([20.0, 5.0, 0.0], 0.0)),
    );
    let finish = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Finish")
            .with_property("CFrame", turned([20.0, 5.0, 10.0], 0.0)),
    );
    let left = dom.insert(start, InstanceBuilder::new("Attachment").with_name("Left"));
    let right = dom.insert(
        finish,
        InstanceBuilder::new("Attachment").with_name("Right"),
    );
    let beam = dom.insert(
        start,
        InstanceBuilder::new("Beam")
            .with_name("Arc")
            .with_property("Width0", 2.0f32)
            .with_property("Width1", 0.5f32)
            .with_property("CurveSize0", 3.0f32)
            .with_property("CurveSize1", -3.0f32)
            .with_property("Segments", 6i32),
    );
    let trail = dom.insert(start, InstanceBuilder::new("Trail").with_name("Streak"));
    for effect in [beam, trail] {
        let instance = dom.get_by_ref_mut(effect).unwrap();
        instance
            .properties
            .insert("Attachment0".into(), Variant::Ref(left));
        instance
            .properties
            .insert("Attachment1".into(), Variant::Ref(right));
    }
    dom.insert(finish, InstanceBuilder::new("Beam").with_name("Loose"));

    let rig = dom.insert(model, InstanceBuilder::new("Model").with_name("Rig"));
    dom.insert(rig, InstanceBuilder::new("Humanoid"));
    for (index, name) in [
        "Head",
        "Torso",
        "Left Arm",
        "Right Arm",
        "Left Leg",
        "Right Leg",
    ]
    .iter()
    .enumerate()
    {
        dom.insert(
            rig,
            InstanceBuilder::new("Part")
                .with_name(*name)
                .with_property("CFrame", turned([40.0 + index as f32 * 3.0, 2.0, 0.0], 0.0)),
        );
    }
    dom.insert(
        rig,
        InstanceBuilder::new("CharacterMesh")
            .with_name("Chest")
            .with_property("BodyPart", Enum::from_u32(1))
            .with_property("MeshContent", Content::from_uri("rbxassetid://777")),
    );
    as_read(&dom, model)
}

/// The corner points of a mesh node's geometry, by its name.
fn bounds(fbx: &[u8], name: &str) -> ([f64; 3], [f64; 3]) {
    let nodes = reader::read(fbx).unwrap();
    let scene = scene::read_objects(&nodes).unwrap();
    let object = scene
        .objects
        .iter()
        .find(|object| object.name == name)
        .unwrap();
    let geometry = geometry::read(object.geometry.unwrap()).unwrap();
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for corner in geometry.triangles.iter().flatten() {
        for axis in 0..3 {
            low[axis] = low[axis].min(corner.position[axis]);
            high[axis] = high[axis].max(corner.position[axis]);
        }
    }
    (low, high)
}

fn extent(bounds: ([f64; 3], [f64; 3])) -> [f64; 3] {
    [0, 1, 2].map(|axis| bounds.1[axis] - bounds.0[axis])
}

fn near(found: &[f64], expected: &[f64]) -> bool {
    found
        .iter()
        .zip(expected)
        .all(|(found, expected)| (found - expected).abs() < 1e-4)
}

#[test]
fn the_generated_cards_come_back_the_same() {
    let (dom, model) = generated();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(&dom, model, &tree_of(&fbx));
}

#[test]
fn a_primitive_fills_the_part_s_size_times_scale_at_its_offset() {
    let (dom, model) = generated();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    // Blender's axes: Roblox's (x, y, z) is (-x, z, y), a size 4 by 2 by 6
    // times (1, 0.5, 2) is 4 by 1 by 12.
    for name in [
        "SphereMesh",
        "PyramidMesh",
        "PrismMesh",
        "WedgeMesh",
        "CornerWedgeMesh",
        "BrickMesh",
        "TorsoMesh",
    ] {
        assert!(
            near(&extent(bounds(&fbx, name)), &[4.0, 12.0, 1.0]),
            "{name}"
        );
        let (low, high) = bounds(&fbx, name);
        // An offset of 1 up is 1 along Blender's Z.
        assert!(near(&[(low[2] + high[2]) / 2.0], &[1.0]), "{name}");
    }
    // A round shape's length is the size along its axis and its diameter
    // the smaller of the other two: a `Head` and a `CylinderMesh` run along
    // Roblox's Y, a `Cylinder` along its X.
    for (name, expected) in [
        ("HeadMesh", [4.0, 4.0, 1.0]),
        ("CylinderMesh", [4.0, 1.0, 1.0]),
        ("Tube", [4.0, 4.0, 2.0]),
    ] {
        let size = extent(bounds(&fbx, name));
        assert!(near(&size, &expected), "{name}: {size:?}");
    }
    assert!(near(&extent(bounds(&fbx, "Box")), &[2.0, 9.0, 4.0]));
}

/// A `Ball` 2 by 4 by 3 and a `Cylinder` 6 by 4 by 2, each off round, and a
/// block of 2 by 4 by 3 with a `SpecialMesh` `Sphere` and a `CylinderMesh`.
fn off_round() -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Round"),
    );
    for (name, shape, size) in [
        ("Ball", 0, Vector3::new(2.0, 4.0, 3.0)),
        ("Pipe", 2, Vector3::new(6.0, 4.0, 2.0)),
    ] {
        dom.insert(
            model,
            InstanceBuilder::new("Part")
                .with_name(name)
                .with_property("CFrame", turned([0.0, 2.0, 0.0], 30.0))
                .with_property("Shape", Enum::from_u32(shape))
                .with_property("Size", size),
        );
    }
    let block = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Block")
            .with_property("CFrame", turned([10.0, 2.0, 0.0], 30.0))
            .with_property("Size", Vector3::new(2.0, 4.0, 3.0)),
    );
    dom.insert(
        block,
        InstanceBuilder::new("SpecialMesh")
            .with_name("Egg")
            .with_property("MeshType", Enum::from_u32(3)),
    );
    dom.insert(
        block,
        InstanceBuilder::new("CylinderMesh").with_name("Tube"),
    );
    as_read(&dom, model)
}

#[test]
fn a_ball_and_a_cylinder_are_round_across_their_smaller_sides() {
    let (dom, model) = off_round();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    // Blender's axes: Roblox's (x, y, z) is (-x, z, y).
    let ball = extent(bounds(&fbx, "Ball"));
    assert!(near(&ball, &[2.0, 2.0, 2.0]), "{ball:?}");
    let pipe = extent(bounds(&fbx, "Pipe"));
    assert!(near(&pipe, &[6.0, 2.0, 2.0]), "{pipe:?}");
    // A `Sphere` fills its box, a `CylinderMesh` is round along Y.
    let egg = extent(bounds(&fbx, "Egg"));
    assert!(near(&egg, &[2.0, 3.0, 4.0]), "{egg:?}");
    let tube = extent(bounds(&fbx, "Tube"));
    assert!(near(&tube, &[2.0, 2.0, 4.0]), "{tube:?}");
}

#[test]
fn round_parts_and_primitives_come_back_the_same() {
    let (dom, model) = off_round();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(&dom, model, &tree_of(&fbx));
}

#[test]
fn a_round_part_scaled_in_blender_comes_back_as_the_sides_blender_showed() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model) = off_round();
    let mut nodes = super::generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    // The ball is drawn 2 by 2 by 2, and scaled on Blender's X, Roblox's,
    // 4 by 2 by 2: it comes back so, not with the 4 and 3 of its `Size`.
    set(
        model_named(&mut nodes, "Ball"),
        "Lcl Scaling",
        &[Value::F64(2.0), Value::F64(1.0), Value::F64(1.0)],
    );
    // The pipe is drawn 6 long and 2 across, and scaled on Blender's Y,
    // Roblox's Z, by 1.5: 6 by 2 by 3.
    set(
        model_named(&mut nodes, "Pipe"),
        "Lcl Scaling",
        &[Value::F64(1.0), Value::F64(1.5), Value::F64(1.0)],
    );
    // The tube is drawn 2 across (its X and Z, the smaller of 2 and 3) and
    // 4 along, and scaled on X by 2: 4 by 4 by 2.
    set(
        model_named(&mut nodes, "Tube"),
        "Lcl Scaling",
        &[Value::F64(2.0), Value::F64(1.0), Value::F64(1.0)],
    );
    let tree = read_back(&nodes);
    let tube = instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &["Block"]),
        "Tube",
    );
    match tube.properties.get(&"Scale".into()) {
        Some(Variant::Vector3(scale)) => {
            assert!(
                (scale.x - 2.0).abs() < 1e-3
                    && (scale.y - 1.0).abs() < 1e-3
                    && (scale.z - 2.0 / 3.0).abs() < 1e-3,
                "{scale:?}"
            );
        }
        other => panic!("{other:?}"),
    }
    let size = |name: &str| match instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &[]),
        name,
    )
    .properties
    .get(&"Size".into())
    {
        Some(Variant::Vector3(size)) => [size.x, size.y, size.z],
        other => panic!("{other:?}"),
    };
    for (name, expected) in [("Ball", [4.0, 2.0, 2.0]), ("Pipe", [6.0, 2.0, 3.0])] {
        let found = size(name);
        for (found, expected) in found.iter().zip(expected) {
            assert!((found - expected).abs() < 1e-3, "{name}: {found:?}");
        }
        assert_eq!(
            warnings_about(&format!("{name}'s sides it is round across")).len(),
            1,
            "{name}"
        );
    }
    assert_eq!(warnings_about("Tube's sides it is round across").len(), 1);
}

#[test]
fn a_round_part_scaled_the_same_on_each_round_side_has_no_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (mut dom, model) = off_round();
    // Named apart, as the warnings are shared among the tests.
    let ball = child(&dom, model, &["Ball"]);
    dom.get_by_ref_mut(ball).unwrap().name = "Marble".to_owned();
    let mut nodes = super::generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    // The ball, drawn 2 by 2 by 2, scaled 1.5 on every side: 3 by 3 by 3.
    set(
        model_named(&mut nodes, "Marble"),
        "Lcl Scaling",
        &[Value::F64(1.5), Value::F64(1.5), Value::F64(1.5)],
    );
    let tree = read_back(&nodes);
    let ball = match instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &[]),
        "Marble",
    )
    .properties
    .get(&"Size".into())
    {
        Some(Variant::Vector3(size)) => [size.x, size.y, size.z],
        other => panic!("{other:?}"),
    };
    for (found, expected) in ball.iter().zip([3.0, 3.0, 3.0]) {
        assert!((found - expected).abs() < 1e-3, "{ball:?}");
    }
    assert!(warnings_about("Marble's sides it is round across").is_empty());
}

#[test]
fn a_part_with_a_primitive_is_hidden_and_one_without_is_not() {
    let (dom, model) = generated();
    let mut nodes = super::generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    for (name, is_hidden) in [("SpherePart", true), ("Block", true), ("Start", false)] {
        let node = model_named(&mut nodes, name);
        let found = super::tree_tests::properties_of(node)
            .iter()
            .any(|p| matches!(&p.props[0], Value::String(bytes) if bytes == b"Visibility"));
        assert_eq!(found, is_hidden, "{name}");
    }
}

#[test]
fn a_primitive_scaled_and_moved_in_blender_has_that_scale_and_offset() {
    let (dom, model) = generated();
    let mut nodes = super::generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    // Blender's (x, y, z) scaled by (2, 3, 0.5) is Roblox's x by 2, y by
    // 0.5 and z by 3.
    set(
        model_named(&mut nodes, "Box"),
        "Lcl Scaling",
        &[Value::F64(2.0), Value::F64(3.0), Value::F64(0.5)],
    );
    let tree = read_back(&nodes);
    let box_mesh = instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &["Block"]),
        "Box",
    );
    let vector = |name: &str| match box_mesh.properties.get(&name.into()) {
        Some(Variant::Vector3(value)) => [value.x, value.y, value.z],
        other => panic!("{name} is {other:?}"),
    };
    let scale = vector("Scale");
    for (found, expected) in scale.iter().zip([1.0, 1.0, 4.5]) {
        assert!((found - expected).abs() < 1e-4, "{scale:?}");
    }
    // Scaling the node scales it about its origin, which is the part's
    // middle, so the offset scales with it: (1, 0, -1) is Blender's
    // (-1, -1, 0), scaled to (-2, -3, 0), Roblox's (2, 0, -3).
    let offset = vector("Offset");
    for (found, expected) in offset.iter().zip([2.0, 0.0, -3.0]) {
        assert!((found - expected).abs() < 1e-3, "{offset:?}");
    }
    // The other cards are as they were.
    assert_eq!(
        instance_named(
            tree.dom(),
            child(tree.dom(), tree.roots()[0], &["Block"]),
            "Tube"
        )
        .properties
        .get(&"Scale".into()),
        Some(&Variant::Vector3(Vector3::new(1.0, 1.0, 1.0)))
    );
}

#[test]
fn a_ribbon_runs_from_its_first_attachment_to_its_second() {
    let (dom, model) = generated();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    // Seven rings of two points: 6 segments.
    let nodes = reader::read(&fbx).unwrap();
    let scene = scene::read_objects(&nodes).unwrap();
    let arc = scene.objects.iter().find(|o| o.name == "Arc").unwrap();
    let geometry = geometry::read(arc.geometry.unwrap()).unwrap();
    let mut points = std::collections::BTreeMap::new();
    for corner in geometry.triangles.iter().flatten() {
        points.insert(corner.vertex, corner.position);
    }
    assert_eq!(points.len(), 14);
    let width = |a: usize, b: usize| {
        let (a, b) = (points[&a], points[&b]);
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    assert!((width(0, 1) - 2.0).abs() < 1e-4);
    assert!((width(12, 13) - 0.5).abs() < 1e-4);
    // The ribbon is in the card node's space, at the start part: its ends
    // are the attachments, 10 studs apart along Roblox's Z, which is
    // Blender's Y.
    let middle = |a: usize, b: usize| {
        let (a, b) = (points[&a], points[&b]);
        [0, 1, 2].map(|axis| (a[axis] + b[axis]) / 2.0)
    };
    assert!(near(&middle(0, 1), &[0.0, 0.0, 0.0]));
    assert!(near(&middle(12, 13), &[0.0, 10.0, 0.0]));
}

#[test]
fn a_ribbon_scaled_in_blender_has_new_widths() {
    let (dom, model) = generated();
    let mut nodes = super::generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    set(
        model_named(&mut nodes, "Arc"),
        "Lcl Scaling",
        &[Value::F64(1.5), Value::F64(1.0), Value::F64(1.0)],
    );
    let tree = read_back(&nodes);
    // The width is across the ribbon, along Roblox's world X, Blender's
    // negated X: a scale on Blender's X is on it.
    assert!((number_of(&tree, &["Start", "Arc"], "Width0") - 3.0).abs() < 1e-3);
    assert!((number_of(&tree, &["Start", "Arc"], "Width1") - 0.75).abs() < 1e-3);
}

#[test]
fn a_beam_with_no_attachments_is_a_quad_and_comes_back_the_same() {
    let (dom, model) = generated();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert!(near(&extent(bounds(&fbx, "Loose")), &[1.0, 0.0, 1.0]));
    let tree = fbx_to_tree(&fbx, &Default::default(), "unused").unwrap();
    instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &["Finish"]),
        "Loose",
    );
}

#[test]
fn a_character_mesh_hangs_from_the_part_it_replaces_and_hides_it() {
    let (dom, model) = generated();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = reader::read(&fbx).unwrap();
    let scene = scene::read_objects(&nodes).unwrap();
    let chest = scene.objects.iter().find(|o| o.name == "Chest").unwrap();
    assert_eq!(scene.objects[chest.parent.unwrap()].name, "Torso");
    let mut nodes: Vec<Node> =
        super::generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    let torso = model_named(&mut nodes, "Torso");
    let _ = property(torso, "Visibility");
    let tree = fbx_to_tree(&fbx, &Default::default(), "unused").unwrap();
    let rig = child(tree.dom(), tree.roots()[0], &["Rig"]);
    assert_eq!(instance_named(tree.dom(), rig, "Chest").parent(), rig);
}

const EDITS: &str = r#"
import bpy
box = bpy.data.objects["Box"]
box.scale = (2.0, 1.0, 1.0)
arc = bpy.data.objects["Arc"]
for vertex in arc.data.vertices:
    if vertex.index < 2:
        vertex.co.x *= 2.0
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn the_generated_cards_come_back_the_same_through_blender() {
    let (dom, model) = generated();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &tree_of(&super::tree_tests::through_blender(&fbx)),
    );
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn round_parts_and_primitives_come_back_the_same_through_blender() {
    let (dom, model) = off_round();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &tree_of(&super::tree_tests::through_blender(&fbx)),
    );
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_primitive_scaled_and_a_ribbon_widened_in_blender_come_back_as_edited() {
    let (dom, model) = generated();
    let tree = blended(&dom, model, EDITS);
    let box_mesh = instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &["Block"]),
        "Box",
    );
    match box_mesh.properties.get(&"Scale".into()) {
        Some(Variant::Vector3(scale)) => {
            assert!((scale.x - 1.0).abs() < 1e-3, "{scale:?}");
            assert!((scale.y - 2.0).abs() < 1e-3);
            assert!((scale.z - 1.5).abs() < 1e-3);
        }
        other => panic!("{other:?}"),
    }
    match box_mesh.properties.get(&"Offset".into()) {
        Some(Variant::Vector3(offset)) => {
            assert!(
                (offset.x - 2.0).abs() < 1e-3 && offset.y.abs() < 1e-3,
                "{offset:?}"
            );
            assert!((offset.z + 1.0).abs() < 1e-3);
        }
        other => panic!("{other:?}"),
    }
    assert!((number_of(&tree, &["Start", "Arc"], "Width0") - 4.0).abs() < 1e-3);
    assert!((number_of(&tree, &["Start", "Arc"], "Width1") - 0.5).abs() < 1e-3);
}

static WARNINGS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub(super) struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        if record.level() == log::Level::Warn {
            WARNINGS.lock().unwrap().push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// The warnings so far that name `name`.
pub(super) fn warnings_about(name: &str) -> Vec<String> {
    WARNINGS
        .lock()
        .unwrap()
        .iter()
        .filter(|warning| warning.contains(name))
        .cloned()
        .collect()
}

#[test]
fn a_ribbon_edited_along_its_course_is_left_out_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model) = generated();
    let mut nodes = super::generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    let Value::I32(id) = property(model_named(&mut nodes, "Arc"), super::generic::ID).props[4]
    else {
        panic!("roblox_id is an int")
    };
    let geometry = super::tree_tests::section(&mut nodes, "Objects")
        .iter_mut()
        .find(|node| {
            node.name == "Geometry" && super::tree_tests::name_of(node) == format!("#{id}")
        })
        .unwrap();
    let Value::F64Array(points) = &mut geometry
        .children
        .iter_mut()
        .find(|child| child.name == "Vertices")
        .unwrap()
        .props[0]
    else {
        panic!("a mesh's vertices are doubles")
    };
    // The middle rings, moved up Blender's Z.
    for vertex in 4..8 {
        points[vertex * 3 + 2] += 1.5;
    }
    let tree = read_back(&nodes);
    assert_eq!(number_of(&tree, &["Start", "Arc"], "Width0"), 2.0);
    assert_eq!(number_of(&tree, &["Start", "Arc"], "Width1"), 0.5);
    let found = warnings_about("Arc's ribbon was edited");
    assert_eq!(found.len(), 1, "{found:?}");
}
