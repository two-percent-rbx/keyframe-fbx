//! Lights and the camera, slice 7 of `docs/mapping.md`: a `PointLight`,
//! `SpotLight` and `SurfaceLight` as FBX lights and a `Camera` as an FBX
//! camera, coming back unchanged and edited, through Blender too.

use super::{
    Assets, Tree, fbx_to_tree,
    parts_tests::{as_read, cframe_of, near},
    reader, scene,
    tree_tests::{child, differences, instance_named, model_named, name_of, property, section},
    tree_to_fbx,
    writer::{Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Color3, Enum, Matrix3, Ref, Variant, Vector3},
};
use std::collections::BTreeMap;

pub(super) fn turned(position: [f32; 3], degrees: f32) -> CFrame {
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

/// A block turned 30 degrees and 4 by 2 by 6 with a `PointLight`, a
/// `SpotLight` out of its top, a `SurfaceLight` on its back, an attachment
/// with a `SpotLight` out of its front, and a `Camera` beside it, 55 degrees
/// wide. It is the tree as a file gives it, read back by `rbx_binary`.
pub(super) fn lit() -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Lit"),
    );
    let block = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Block")
            .with_property("CFrame", turned([2.0, 3.0, 4.0], 30.0))
            .with_property("Size", Vector3::new(4.0, 2.0, 6.0)),
    );
    dom.insert(
        block,
        InstanceBuilder::new("PointLight")
            .with_name("Glow")
            .with_property("Color", Color3::new(1.0, 0.5, 0.25))
            .with_property("Brightness", 2.5f32)
            .with_property("Range", 12.0f32)
            .with_property("Shadows", true),
    );
    dom.insert(
        block,
        InstanceBuilder::new("SpotLight")
            .with_name("Lamp")
            .with_property("Color", Color3::new(0.25, 0.5, 1.0))
            .with_property("Brightness", 3.0f32)
            .with_property("Angle", 70.0f32)
            .with_property("Face", Enum::from_u32(1)),
    );
    dom.insert(
        block,
        InstanceBuilder::new("SurfaceLight")
            .with_name("Panel")
            .with_property("Brightness", 4.0f32)
            .with_property("Angle", 120.0f32)
            .with_property("Face", Enum::from_u32(2)),
    );
    let mount = dom.insert(
        block,
        InstanceBuilder::new("Attachment")
            .with_name("Mount")
            .with_property("CFrame", turned([1.0, 0.5, -1.0], 45.0)),
    );
    dom.insert(
        mount,
        InstanceBuilder::new("SpotLight")
            .with_name("Torch")
            .with_property("Angle", 45.0f32)
            .with_property("Face", Enum::from_u32(5)),
    );
    dom.insert(
        model,
        InstanceBuilder::new("Camera")
            .with_name("Eye")
            .with_property("CFrame", turned([10.0, 5.0, -3.0], 20.0))
            .with_property("FieldOfView", 55.0f32),
    );
    as_read(&dom, model)
}

pub(super) fn assert_same(expected: &WeakDom, root: Ref, tree: &Tree) {
    assert_eq!(tree.roots().len(), 1);
    let found = differences(expected, root, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "{}", found.join("\n"));
    assert!(tree.files().is_empty());
}

pub(super) fn tree_of(fbx: &[u8]) -> Tree {
    fbx_to_tree(fbx, &BTreeMap::new(), "unused").unwrap()
}

/// The `NodeAttribute` of the light or camera `name`.
fn attribute_named<'a>(nodes: &'a mut [Node], name: &str) -> &'a mut Node {
    section(nodes, "Objects")
        .iter_mut()
        .find(|node| node.name == "NodeAttribute" && name_of(node) == name)
        .unwrap()
}

pub(super) fn set(node: &mut Node, property_name: &str, values: &[Value]) {
    let at = property(node, property_name);
    at.props.truncate(4);
    at.props.extend(values.iter().cloned());
}

pub(super) fn number_of(tree: &Tree, path: &[&str], name: &str) -> f64 {
    match instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &path[..path.len() - 1]),
        path[path.len() - 1],
    )
    .properties
    .get(&name.into())
    {
        Some(Variant::Float32(value)) => f64::from(*value),
        other => panic!("{path:?}.{name} is {other:?}"),
    }
}

fn lit_nodes() -> (WeakDom, Ref, Vec<Node>) {
    let (dom, model) = lit();
    let nodes = super::generic::nodes(&dom, &[model], super::tree_tests::bundled()).unwrap();
    (dom, model, nodes)
}

pub(super) fn read_back(nodes: &[Node]) -> Tree {
    tree_of(&super::writer::write(nodes))
}

#[test]
fn lights_and_the_camera_come_back_the_same() {
    let (dom, model) = lit();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(&dom, model, &tree_of(&fbx));
}

#[test]
fn each_light_and_the_camera_is_a_native_node_where_the_mapping_puts_it() {
    let (dom, model) = lit();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = reader::read(&fbx).unwrap();
    let scene = scene::read_objects(&nodes).unwrap();
    let object = |name: &str| {
        scene
            .objects
            .iter()
            .find(|object| object.name == name)
            .unwrap()
    };
    let attribute = |name: &str| object(name).attribute.as_ref().unwrap();

    // A PointLight is where its part is, a point light with the colour
    // Blender holds, linear, and ten times the brightness as FBX intensity.
    let glow = attribute("Glow");
    assert_eq!(glow.class, "Light");
    assert_eq!(glow.number("LightType"), Some(0.0));
    assert!((glow.number("Intensity").unwrap() - 250.0).abs() < 1e-3);
    assert_eq!(glow.number("CastShadows"), Some(1.0));
    let colour = &glow.numbers["Color"];
    for (found, expected) in colour.iter().zip([1.0, 0.214_041, 0.050_876]) {
        assert!((found - expected).abs() < 1e-4, "{colour:?}");
    }

    // The others are spots with the whole cone.
    let lamp = attribute("Lamp");
    assert_eq!(lamp.number("LightType"), Some(2.0));
    assert_eq!(lamp.number("OuterAngle"), Some(70.0));
    assert_eq!(attribute("Panel").number("OuterAngle"), Some(120.0));
    assert_eq!(attribute("Torch").number("OuterAngle"), Some(45.0));

    // The camera has the lens of its field of view on a 24 mm sensor.
    let eye = attribute("Eye");
    assert_eq!(eye.class, "Camera");
    let lens = eye.number("FocalLength").unwrap();
    assert!((lens - 12.0 / (55.0f64.to_radians() / 2.0).tan()).abs() < 1e-6);
}

#[test]
fn a_light_s_colour_brightness_shadows_and_cone_come_back_as_edited() {
    let (_, _, mut nodes) = lit_nodes();
    {
        let lamp = attribute_named(&mut nodes, "Lamp");
        set(
            lamp,
            "Color",
            &[Value::F64(1.0), Value::F64(1.0), Value::F64(0.0)],
        );
        set(lamp, "Intensity", &[Value::F64(750.0)]);
        set(lamp, "CastShadows", &[Value::I32(1)]);
        set(lamp, "OuterAngle", &[Value::F64(90.0)]);
    }
    let tree = read_back(&nodes);
    let colour = match instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &["Block"]),
        "Lamp",
    )
    .properties
    .get(&"Color".into())
    {
        Some(Variant::Color3(colour)) => *colour,
        other => panic!("{other:?}"),
    };
    assert_eq!((colour.r, colour.g, colour.b), (1.0, 1.0, 0.0));
    assert_eq!(number_of(&tree, &["Block", "Lamp"], "Brightness"), 7.5);
    assert_eq!(number_of(&tree, &["Block", "Lamp"], "Angle"), 90.0);
    assert_eq!(
        instance_named(
            tree.dom(),
            child(tree.dom(), tree.roots()[0], &["Block"]),
            "Lamp"
        )
        .properties
        .get(&"Shadows".into()),
        Some(&Variant::Bool(true))
    );
    // What was not edited is as it was.
    assert_eq!(number_of(&tree, &["Block", "Glow"], "Brightness"), 2.5);
    assert_eq!(number_of(&tree, &["Block", "Panel"], "Angle"), 120.0);
}

#[test]
fn a_light_turned_to_another_face_has_that_face() {
    let (_, _, mut nodes) = lit_nodes();
    // A light whose own axes are its part's Blender axes shines down the
    // part's Z, out of its front.
    set(
        model_named(&mut nodes, "Lamp"),
        "Lcl Rotation",
        &[Value::F64(0.0), Value::F64(0.0), Value::F64(0.0)],
    );
    let tree = read_back(&nodes);
    let lamp = instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &["Block"]),
        "Lamp",
    );
    assert_eq!(
        lamp.properties.get(&"Face".into()),
        Some(&Variant::Enum(Enum::from_u32(5)))
    );
}

#[test]
fn a_light_moved_in_blender_stays_where_its_instance_puts_it() {
    let (dom, model, mut nodes) = lit_nodes();
    set(
        model_named(&mut nodes, "Glow"),
        "Lcl Translation",
        &[Value::F64(9.0), Value::F64(9.0), Value::F64(9.0)],
    );
    let tree = read_back(&nodes);
    let found = differences(&dom, model, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_camera_s_lens_comes_back_as_its_field_of_view() {
    let (_, _, mut nodes) = lit_nodes();
    // 24 mm over a 24 mm sensor is 2 atan(12 / 24) = 53.13 degrees; the
    // other properties are as they were.
    set(
        attribute_named(&mut nodes, "Eye"),
        "FocalLength",
        &[Value::F64(24.0)],
    );
    let tree = read_back(&nodes);
    let view = number_of(&tree, &["Eye"], "FieldOfView");
    assert!(
        (view - 2.0 * 0.5f64.atan().to_degrees()).abs() < 1e-4,
        "{view}"
    );
    assert!(near(
        &cframe_of(tree.dom(), tree.roots()[0], &["Eye"]),
        &turned([10.0, 5.0, -3.0], 20.0)
    ));
}

#[test]
fn a_camera_moved_and_turned_in_blender_has_that_cframe() {
    let (dom, model, mut nodes) = lit_nodes();
    let eye = model_named(&mut nodes, "Eye");
    set(
        eye,
        "Lcl Translation",
        &[Value::F64(-10.0), Value::F64(-3.0), Value::F64(7.0)],
    );
    let tree = read_back(&nodes);
    let moved = cframe_of(tree.dom(), tree.roots()[0], &["Eye"]);
    let was = cframe_of(&dom, model, &["Eye"]);
    assert!((moved.position.y - (was.position.y + 2.0)).abs() < 1e-4);
    assert_eq!(moved.orientation, was.orientation);
}

#[test]
fn a_field_of_view_mode_other_than_vertical_keeps_the_field_of_view_as_stored() {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(dom.root_ref(), InstanceBuilder::new("Model").with_name("M"));
    dom.insert(
        model,
        InstanceBuilder::new("Camera")
            .with_name("Eye")
            .with_property("FieldOfView", 90.0f32)
            .with_property("FieldOfViewMode", Enum::from_u32(1)),
    );
    let (dom, model) = as_read(&dom, model);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(&dom, model, &tree_of(&fbx));
}

#[test]
fn a_field_of_view_outside_what_blender_holds_comes_back_the_same() {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(dom.root_ref(), InstanceBuilder::new("Model").with_name("M"));
    let part = dom.insert(model, InstanceBuilder::new("Part").with_name("P"));
    dom.insert(
        part,
        InstanceBuilder::new("SpotLight")
            .with_name("Wide")
            .with_property("Angle", 0.0f32),
    );
    dom.insert(
        part,
        InstanceBuilder::new("SpotLight")
            .with_name("Flat")
            .with_property("Angle", 400.0f32),
    );
    dom.insert(
        model,
        InstanceBuilder::new("Camera")
            .with_name("Eye")
            .with_property("FieldOfView", 0.25f32),
    );
    let (dom, model) = as_read(&dom, model);
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(&dom, model, &tree_of(&fbx));
}

/// Imports the FBX, runs `script`, exports it, and reads the result.
pub(super) fn blended(dom: &WeakDom, model: Ref, script: &str) -> Tree {
    let fbx = tree_to_fbx(dom, &[model], &Assets::new()).unwrap();
    let again = super::parts_tests::through_blender_with(&fbx, script);
    tree_of(&again)
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn lights_and_the_camera_come_back_the_same_through_blender() {
    let (dom, model) = lit();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_same(
        &dom,
        model,
        &tree_of(&super::tree_tests::through_blender(&fbx)),
    );
}

const LIGHT_EDITS: &str = r#"
import math
lamp = bpy.data.objects["Lamp"]
lamp.data.color = (1.0, 1.0, 0.0)
lamp.data.energy = 7.5
lamp.data.spot_size = math.radians(90)
lamp.data.use_shadow = True
glow = bpy.data.objects["Glow"]
glow.data.energy = 5.0
eye = bpy.data.objects["Eye"]
eye.data.lens = 24.0
eye.location.z += 2.0
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_light_and_a_camera_edited_in_blender_come_back_as_edited() {
    let (dom, model) = lit();
    let tree = blended(&dom, model, LIGHT_EDITS);
    assert_eq!(number_of(&tree, &["Block", "Lamp"], "Brightness"), 7.5);
    assert!((number_of(&tree, &["Block", "Lamp"], "Angle") - 90.0).abs() < 1e-3);
    assert_eq!(number_of(&tree, &["Block", "Glow"], "Brightness"), 5.0);
    assert!((number_of(&tree, &["Eye"], "FieldOfView") - 53.130_1).abs() < 1e-3);
    let lamp = instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &["Block"]),
        "Lamp",
    );
    assert_eq!(
        lamp.properties.get(&"Shadows".into()),
        Some(&Variant::Bool(true))
    );
    match lamp.properties.get(&"Color".into()) {
        Some(Variant::Color3(colour)) => {
            assert!((colour.r - 1.0).abs() < 1e-4 && (colour.g - 1.0).abs() < 1e-4);
            assert!(colour.b.abs() < 1e-4);
        }
        other => panic!("{other:?}"),
    }
    let moved = cframe_of(tree.dom(), tree.roots()[0], &["Eye"]);
    let was = cframe_of(&dom, model, &["Eye"]);
    assert!((moved.position.y - (was.position.y + 2.0)).abs() < 1e-3);
}
