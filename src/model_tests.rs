//! Tests of `fbx_to_model` against the model fixtures that
//! `tests/fixtures/rigged_watch.py` builds in Blender, each beside what the
//! script set (`<name>.expected.json`).

use super::*;
use math::{Frame, Mat3, Vec3};
use rbx_dom_weak::{
    Instance,
    types::{Attributes, Color3},
    ustr,
};
use serde_json::Value;
use std::{fs, path::Path};
use writer::{Node as FbxNode, Value as FbxValue};

/// Blender and the CFrames keep float32 values.
const ROUNDING: f64 = 1e-5;
/// Blender's `(x, y, z)` in Roblox's world.
const BLENDER_TO_ROBLOX: Mat3 = [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]];

fn fixture(name: &str) -> (Vec<u8>, Value) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures");
    let fbx = fs::read(path.join(format!("{name}.fbx"))).unwrap();
    let expected = fs::read_to_string(path.join(format!("{name}.expected.json"))).unwrap();
    (fbx, serde_json::from_str(&expected).unwrap())
}

/// The model as Roblox would load it: written, then read back.
fn written(model: &Model) -> WeakDom {
    rbx_binary::from_reader(model.to_rbxm().unwrap().as_slice()).unwrap()
}

fn model_instance(dom: &WeakDom) -> &Instance {
    dom.get_by_ref(dom.root().children()[0]).unwrap()
}

fn find<'a>(dom: &'a WeakDom, class: &str, name: &str) -> &'a Instance {
    dom.descendants()
        .find(|instance| instance.class == class && instance.name == name)
        .unwrap_or_else(|| panic!("No {class} named {name}"))
}

fn name_of(dom: &WeakDom, referent: Ref) -> &str {
    &dom.get_by_ref(referent).unwrap().name
}

fn parent_name<'a>(dom: &'a WeakDom, instance: &Instance) -> &'a str {
    name_of(dom, instance.parent())
}

fn referent(instance: &Instance, name: &str) -> Option<Ref> {
    match instance.properties.get(&ustr(name)) {
        Some(Variant::Ref(referent)) if referent.is_some() => Some(*referent),
        _ => None,
    }
}

fn frame_of(instance: &Instance, name: &str) -> Frame {
    match instance.properties.get(&ustr(name)) {
        Some(Variant::CFrame(cframe)) => model::frame_of(cframe),
        None => Frame::IDENTITY,
        other => panic!("{}'s {name} is {other:?}", instance.name),
    }
}

fn vector(instance: &Instance, name: &str) -> Vec3 {
    match instance.properties.get(&ustr(name)) {
        Some(Variant::Vector3(v)) => [v.x, v.y, v.z].map(f64::from),
        other => panic!("{}'s {name} is {other:?}", instance.name),
    }
}

fn attributes(instance: &Instance) -> &Attributes {
    match instance.properties.get(&ustr("Attributes")) {
        Some(Variant::Attributes(attributes)) => attributes,
        other => panic!("{}'s Attributes is {other:?}", instance.name),
    }
}

fn assert_near(what: &str, a: &[f64], b: &[f64]) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert!((x - y).abs() < ROUNDING, "{what}: {a:?} is not {b:?}");
    }
}

fn assert_frame(what: &str, actual: &Frame, expected: &Frame) {
    assert_near(
        &format!("{what}'s position"),
        &actual.position,
        &expected.position,
    );
    assert_near(
        &format!("{what}'s rotation"),
        actual.rotation.as_flattened(),
        expected.rotation.as_flattened(),
    );
}

/// An object or bone in the fixture's JSON.
fn entry<'a>(expected: &'a Value, list: &str, name: &str) -> &'a Value {
    expected[list]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == name)
        .unwrap_or_else(|| panic!("The fixture has no {name} in {list}"))
}

/// A 4x4 matrix's linear part and its move.
fn matrix(value: &Value) -> (Mat3, Vec3) {
    let number = |row: usize, col: usize| value[row][col].as_f64().unwrap();
    (
        [0, 1, 2].map(|row| [0, 1, 2].map(|col| number(row, col))),
        [0, 1, 2].map(|row| number(row, 3)),
    )
}

/// Where the script put an object or bone, in Roblox's world: a bone's own
/// axes, or an object's axes as Roblox's.
fn expected_frame(value: &Value, is_bone: bool) -> Frame {
    let (linear, position) = matrix(&value["matrix_world"]);
    let rotation = math::mul(&BLENDER_TO_ROBLOX, &math::rotation_of(&linear).unwrap());
    Frame {
        rotation: if is_bone {
            rotation
        } else {
            math::mul(&rotation, &math::transpose(&BLENDER_TO_ROBLOX))
        },
        position: math::mul_vec(&BLENDER_TO_ROBLOX, &position),
    }
}

/// A mesh's part: at its object, moved to the middle of its bounds; and its
/// bounds in studs on the part's axes.
fn expected_part(value: &Value) -> (Frame, Vec3) {
    let (linear, position) = matrix(&value["matrix_world"]);
    let bound = |side: usize| -> Vec3 {
        [0, 1, 2].map(|axis| value["bounds"][side][axis].as_f64().unwrap())
    };
    let (low, high) = (bound(0), bound(1));
    let centre = math::scale(&math::add(&low, &high), 0.5);
    let world_centre = math::add(&math::mul_vec(&linear, &centre), &position);
    let scaled: Vec3 =
        [0, 1, 2].map(|axis| math::length(&math::column(&linear, axis)) * (high[axis] - low[axis]));
    let frame = Frame {
        position: math::mul_vec(&BLENDER_TO_ROBLOX, &world_centre),
        ..expected_frame(value, false)
    };
    (
        frame,
        math::mul_vec(&BLENDER_TO_ROBLOX, &scaled).map(f64::abs),
    )
}

const WATCH_PARTS: [&str; 12] = [
    "WristDevice",
    "WristDeviceGlow",
    "WristDeviceGlowRim",
    "WristDevicePlate",
    "WristDeviceStrap",
    "WristDeviceStrapEdge",
    "WristDeviceStrapStripe",
    "WristDial",
    "WristDialGlow",
    "WristDialRing",
    "WristDialRingGlow",
    "WristDialRingInset",
];

/// Each joint of the watch: its class, its Part0, and its Part1, after
/// which it's named.
const WATCH_JOINTS: [(&str, &str, &str); 11] = [
    ("Weld", "WristDevice", "WristDeviceGlow"),
    ("Weld", "WristDevice", "WristDeviceGlowRim"),
    ("Weld", "WristDevice", "WristDevicePlate"),
    ("Weld", "WristDevice", "WristDeviceStrap"),
    ("Weld", "WristDevice", "WristDeviceStrapEdge"),
    ("Weld", "WristDevice", "WristDeviceStrapStripe"),
    ("Motor6D", "WristDevice", "WristDial"),
    ("Weld", "WristDial", "WristDialGlow"),
    ("Motor6D", "WristDial", "WristDialRing"),
    ("Weld", "WristDialRing", "WristDialRingGlow"),
    ("Weld", "WristDialRing", "WristDialRingInset"),
];

const WATCH_ATTACHMENTS: [(&str, &str); 2] = [
    ("WristDevice", "LeftWristRigAttachment"),
    ("WristDial", "WristDialFaceAttachment"),
];

#[test]
fn the_watch_is_the_watch_rbxm_tree() {
    let (fbx, _) = fixture("rigged_watch");
    let model = fbx_to_model(&fbx, "watch").unwrap();
    let dom = written(&model);
    let root = model_instance(&dom);
    assert_eq!(
        (root.class.as_str(), root.name.as_str()),
        ("Model", "watch")
    );
    assert_eq!(
        referent(root, "PrimaryPart").map(|part| name_of(&dom, part)),
        Some("WristDevice")
    );

    let children: Vec<(&str, &str)> = root
        .children()
        .iter()
        .map(|&child| {
            let child = dom.get_by_ref(child).unwrap();
            (child.class.as_str(), child.name.as_str())
        })
        .collect();
    let parts: Vec<(&str, &str)> = WATCH_PARTS.map(|name| ("MeshPart", name)).to_vec();
    assert_eq!(children, parts);
    let names: Vec<&str> = model
        .parts()
        .iter()
        .map(|part| part.name.as_str())
        .collect();
    assert_eq!(names, WATCH_PARTS);

    let mut joints: Vec<(&str, &str, &str)> = dom
        .descendants()
        .filter(|instance| instance.class == "Motor6D" || instance.class == "Weld")
        .map(|joint| {
            let part0 = name_of(&dom, referent(joint, "Part0").unwrap());
            let part1 = name_of(&dom, referent(joint, "Part1").unwrap());
            assert_eq!(joint.name, part1, "a joint is named after its Part1");
            assert_eq!(
                parent_name(&dom, joint),
                part1,
                "a joint is under its Part1"
            );
            (joint.class.as_str(), part0, part1)
        })
        .collect();
    joints.sort_by_key(|joint| joint.2);
    assert_eq!(joints, WATCH_JOINTS);

    let attachments: Vec<(&str, &str)> = dom
        .descendants()
        .filter(|instance| instance.class == "Attachment")
        .map(|attachment| (parent_name(&dom, attachment), attachment.name.as_str()))
        .collect();
    assert_eq!(attachments, WATCH_ATTACHMENTS);
    assert_eq!(
        dom.descendants().count(),
        1 + 1 + WATCH_PARTS.len() + WATCH_JOINTS.len() + WATCH_ATTACHMENTS.len(),
        "the DataModel, the Model and nothing else"
    );
}

#[test]
fn parts_joints_and_attachments_are_where_the_script_put_them() {
    let (fbx, expected) = fixture("rigged_watch");
    let dom = written(&fbx_to_model(&fbx, "watch").unwrap());

    for name in WATCH_PARTS {
        let part = find(&dom, "MeshPart", name);
        let (frame, size) = expected_part(entry(&expected, "objects", name));
        assert_frame(name, &frame_of(part, "CFrame"), &frame);
        assert_near(&format!("{name}'s Size"), &vector(part, "Size"), &size);
        assert_near(
            &format!("{name}'s InitialSize"),
            &vector(part, "InitialSize"),
            &size,
        );
    }

    let part_frame = |name: &str| frame_of(find(&dom, "MeshPart", name), "CFrame");
    for (class, part0, part1) in WATCH_JOINTS {
        let joint = find(&dom, class, part1);
        let (c0, c1) = (frame_of(joint, "C0"), frame_of(joint, "C1"));
        // A joint's frame is Part0 times C0 and Part1 times C1, which for a
        // Motor6D is its bone's rest frame, and for a Weld Part1's frame.
        let joint_frame = if class == "Motor6D" {
            expected_frame(entry(&expected, "bones", part1), true)
        } else {
            part_frame(part1)
        };
        assert_frame(
            &format!("{part1}'s C0"),
            &c0,
            &part_frame(part0).inverse().mul(&joint_frame),
        );
        assert_frame(
            &format!("{part1}'s C1"),
            &c1,
            &part_frame(part1).inverse().mul(&joint_frame),
        );
        if class == "Weld" {
            assert_frame(&format!("{part1}'s C1"), &c1, &Frame::IDENTITY);
        }
    }

    for (part, name) in WATCH_ATTACHMENTS {
        let attachment = find(&dom, "Attachment", name);
        let world = expected_frame(entry(&expected, "objects", name), false);
        assert_frame(
            name,
            &frame_of(attachment, "CFrame"),
            &part_frame(part).inverse().mul(&world),
        );
    }

    // The script turned the face's empty 90 degrees about X then Z in
    // Blender, so in Roblox its axes are Blender's taken across.
    let face = expected_frame(
        entry(&expected, "objects", "WristDialFaceAttachment"),
        false,
    );
    let turned = math::mul(
        &math::mul(
            &BLENDER_TO_ROBLOX,
            &math::euler([0, 1, 2], &[90.0, 0.0, 90.0]),
        ),
        &math::transpose(&BLENDER_TO_ROBLOX),
    );
    assert_near(
        "the face",
        face.rotation.as_flattened(),
        turned.as_flattened(),
    );
}

#[test]
fn custom_properties_are_attributes() {
    let (fbx, expected) = fixture("rigged_watch");
    let dom = written(&fbx_to_model(&fbx, "watch").unwrap());
    let listed = |instance: &Instance| {
        let mut list: Vec<(String, Variant)> = attributes(instance)
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        list.sort_by(|a, b| a.0.cmp(&b.0));
        list
    };

    for joint in ["WristDial", "WristDialRing"] {
        assert_eq!(
            listed(find(&dom, "Motor6D", joint)),
            [("is_rigid".to_owned(), Variant::Bool(true))]
        );
    }

    let face = entry(&expected, "objects", "WristDialFaceAttachment");
    let mut want: Vec<(String, Variant)> = Vec::new();
    for (key, value) in face["properties"].as_object().unwrap() {
        let value = match value {
            Value::Number(number) => Variant::Float64(number.as_f64().unwrap()),
            Value::Array(rgb) => {
                let [r, g, b] = [0, 1, 2].map(|index| rgb[index].as_f64().unwrap() as f32);
                Variant::Color3(Color3::new(r, g, b))
            }
            // roblox_types, which is no attribute.
            Value::String(_) => continue,
            other => panic!("{other:?}"),
        };
        want.push((key.clone(), value));
    }
    assert_eq!(want.len(), 10);
    assert_eq!(
        listed(find(&dom, "Attachment", "WristDialFaceAttachment")),
        want
    );

    assert_eq!(
        listed(find(&dom, "MeshPart", "WristDevice")),
        [(
            "grip_offset".to_owned(),
            Variant::Vector3(Vector3::new(0.1, 0.2, 0.3))
        )]
    );
    assert_eq!(
        listed(find(&dom, "MeshPart", "WristDevicePlate")),
        // A string attribute is read back as Roblox stores it, as bytes.
        [(
            "label".to_owned(),
            Variant::BinaryString(b"plate".to_vec().into())
        )]
    );
    // The armature object's are the model's.
    assert_eq!(
        listed(model_instance(&dom)),
        [("rig_version".to_owned(), Variant::Float64(2.0))]
    );
    for instance in dom.descendants() {
        if instance.class == "Weld" || instance.name == "LeftWristRigAttachment" {
            assert!(listed(instance).is_empty(), "{}", instance.name);
        }
    }
}

#[test]
fn a_part_is_its_material_colour() {
    let (fbx, expected) = fixture("rigged_watch");
    let dom = written(&fbx_to_model(&fbx, "watch").unwrap());
    for name in WATCH_PARTS {
        let part = find(&dom, "MeshPart", name);
        let colour = match part.properties.get(&ustr("Color")) {
            Some(Variant::Color3uint8(colour)) => [colour.r, colour.g, colour.b],
            other => panic!("{name}'s Color is {other:?}"),
        };
        let srgb = &entry(&expected, "objects", name)["colour"];
        let want = [0, 1, 2].map(|index| (srgb[index].as_f64().unwrap() * 255.0).round() as u8);
        assert_eq!(colour, want, "{name}");
    }
}

/// Each triangle's corners, read from the mesh file.
fn triangles(mesh: &mesh::Read) -> impl Iterator<Item = ([Vec3; 3], [Vec3; 3])> + '_ {
    mesh.faces.iter().map(|face| {
        (
            face.map(|index| mesh.positions[index]),
            face.map(|index| mesh.normals[index]),
        )
    })
}

#[test]
fn meshes_are_centred_on_their_bounds() {
    let (fbx, expected) = fixture("rigged_watch");
    let model = fbx_to_model(&fbx, "watch").unwrap();
    for part in model.parts() {
        let mesh = mesh::read(&part.mesh);
        let object = entry(&expected, "objects", &part.name);
        assert_eq!(mesh.vertex_size, 40);
        assert_eq!(
            mesh.faces.len() as u64,
            object["triangles"].as_u64().unwrap(),
            "{}'s faces",
            part.name
        );
        // A box's faces are flat, so each has its own four corners; a
        // cylinder's 16 sides have four each and its two caps 16 each.
        let corners = if mesh.faces.len() == 12 { 24 } else { 96 };
        assert_eq!(mesh.positions.len(), corners, "{}'s vertices", part.name);

        let low = [0, 1, 2].map(|axis| {
            mesh.positions
                .iter()
                .map(|p| p[axis])
                .fold(f64::INFINITY, f64::min)
        });
        let high = [0, 1, 2].map(|axis| {
            mesh.positions
                .iter()
                .map(|p| p[axis])
                .fold(f64::NEG_INFINITY, f64::max)
        });
        assert_near(
            &format!("{}'s bounds", part.name),
            &math::sub(&high, &low),
            &part.size.map(f64::from),
        );
        assert_near(
            &format!("{}'s centre", part.name),
            &math::add(&high, &low),
            &[0.0; 3],
        );
        assert_near(
            &format!("{}'s size", part.name),
            &part.size.map(f64::from),
            &expected_part(object).1,
        );
        for normal in &mesh.normals {
            assert!((math::length(normal) - 1.0).abs() < ROUNDING);
        }
    }
}

#[test]
fn faces_wind_counter_clockwise_seen_from_outside() {
    for name in ["rigged_watch", "unrigged"] {
        let (fbx, _) = fixture(name);
        for part in fbx_to_model(&fbx, name).unwrap().parts() {
            let mesh = mesh::read(&part.mesh);
            for (corners, normals) in triangles(&mesh) {
                let [a, b, c] = corners;
                let facing = math::cross(&math::sub(&b, &a), &math::sub(&c, &a));
                let centroid = math::scale(&math::add(&math::add(&a, &b), &c), 1.0 / 3.0);
                // Each shape is convex and centred, so its middle is inside
                // it and a face faces away from it.
                assert!(
                    math::dot3(&facing, &centroid) > 0.0,
                    "{}: a face winds inwards",
                    part.name
                );
                for normal in normals {
                    assert!(
                        math::dot3(&facing, &normal) > 0.0,
                        "{}: a face winds against its normals",
                        part.name
                    );
                }
            }
        }
    }
}

#[test]
fn an_unrigged_fbx_is_one_part_a_mesh_and_no_joints() {
    let (fbx, expected) = fixture("unrigged");
    let model = fbx_to_model(&fbx, "unrigged").unwrap();
    let dom = written(&model);
    let root = model_instance(&dom);
    // Three parts at the top, so none is the root.
    assert_eq!(referent(root, "PrimaryPart"), None);
    let classes: Vec<&str> = dom
        .descendants()
        .skip(2)
        .map(|instance| instance.class.as_str())
        .collect();
    assert_eq!(classes, ["MeshPart"; 3]);
    for object in expected["objects"].as_array().unwrap() {
        let name = object["name"].as_str().unwrap();
        let part = find(&dom, "MeshPart", name);
        let (frame, size) = expected_part(object);
        assert_frame(name, &frame_of(part, "CFrame"), &frame);
        assert_near(name, &vector(part, "Size"), &size);
        assert_eq!(parent_name(&dom, part), "unrigged");
    }
}

#[test]
fn mesh_ids_are_set_and_written() {
    let (fbx, _) = fixture("rigged_watch");
    let mut model = fbx_to_model(&fbx, "watch").unwrap();
    let unset = written(&model);
    let content = |dom: &WeakDom, name: &str| match find(dom, "MeshPart", name)
        .properties
        .get(&ustr("MeshContent"))
    {
        Some(Variant::Content(content)) => content.as_uri().map(str::to_owned),
        _ => None,
    };
    assert_eq!(content(&unset, "WristDial"), None);

    let index = model
        .parts()
        .iter()
        .position(|part| part.name == "WristDial")
        .unwrap();
    model.set_mesh_id(index, "rbxasset://watch/WristDial.mesh");
    model.set_initial_size(index, [22.62, 34.4, 34.3]);
    let set = written(&model);
    assert_eq!(
        content(&set, "WristDial").as_deref(),
        Some("rbxasset://watch/WristDial.mesh")
    );
    let part = find(&set, "MeshPart", "WristDial");
    assert_near(
        "InitialSize",
        &vector(part, "InitialSize"),
        &[22.62, 34.4, 34.3].map(|value: f32| f64::from(value)),
    );

    // The comparison with the model a mesh's upload gives leaves out what the
    // caller sets: each part's MeshId and the InitialSize of its mesh.
    let comparison = compare_models(
        &unset,
        unset.root().children()[0],
        &set,
        set.root().children()[0],
    );
    assert!(comparison.is_match(), "{:?}", comparison.differences);
}

#[test]
fn the_same_fbx_gives_the_same_bytes() {
    let (fbx, _) = fixture("rigged_watch");
    let first = fbx_to_model(&fbx, "watch").unwrap();
    let second = fbx_to_model(&fbx, "watch").unwrap();
    assert_eq!(first.to_rbxm().unwrap(), second.to_rbxm().unwrap());
    for (a, b) in first.parts().iter().zip(second.parts()) {
        assert_eq!(a.mesh, b.mesh);
    }
}

#[test]
fn a_model_is_the_same_model_as_a_binary_file_or_an_xml_one() {
    let (fbx, _) = fixture("rigged_watch");
    let model = fbx_to_model(&fbx, "watch").unwrap();
    let binary = model.to_rbxm().unwrap();
    let dom = written(&model);
    let mut xml = Vec::new();
    rbx_xml::to_writer_default(&mut xml, &dom, dom.root().children()).unwrap();
    let comparison = compare_model_files(&binary, &xml).unwrap();
    assert!(comparison.is_match(), "{:?}", comparison.differences);
    // The 12 parts, the 11 joints, the 2 attachments and the model.
    assert_eq!(comparison.instances, 26);
    assert!(comparison.values > 26 * 5);
}

fn p(name: &'static str, kind: &str, flags: &str, values: Vec<FbxValue>) -> FbxNode {
    let mut props = vec![name.into(), kind.into(), "".into(), flags.into()];
    props.extend(values);
    FbxNode::new("P", props)
}

/// A `Model` node of the kind given (`Mesh`, `LimbNode`, `Null`).
fn model_node(id: i64, name: &str, kind: &str, properties: Vec<FbxNode>) -> FbxNode {
    FbxNode::new("Model", vec![id.into(), name.into(), kind.into()])
        .with(FbxNode::new("Properties70", vec![]).with_children(properties))
}

/// A `Geometry` of one triangle, facing +Z.
fn triangle_geometry(id: i64) -> FbxNode {
    FbxNode::new("Geometry", vec![id.into(), "Tri".into(), "Mesh".into()])
        .with(FbxNode::new(
            "Vertices",
            vec![FbxValue::F32Array(vec![
                0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0,
            ])],
        ))
        .with(FbxNode::new(
            "PolygonVertexIndex",
            vec![FbxValue::I32Array(vec![0, 1, -3])],
        ))
        .with(
            FbxNode::new("LayerElementNormal", vec![0i32.into()])
                .with(FbxNode::new(
                    "MappingInformationType",
                    vec!["AllSame".into()],
                ))
                .with(FbxNode::new(
                    "ReferenceInformationType",
                    vec!["Direct".into()],
                ))
                .with(FbxNode::new(
                    "Normals",
                    vec![FbxValue::F32Array(vec![0.0, 0.0, 1.0])],
                )),
        )
}

/// An FBX of `objects`, a unit of it a stud, each `(child, parent)` an `OO`
/// connection.
fn fbx_of(objects: Vec<FbxNode>, connections: &[(i64, i64)]) -> Vec<u8> {
    writer::write(&[
        FbxNode::new("GlobalSettings", vec![]).with(FbxNode::new("Properties70", vec![]).with(p(
            "UnitScaleFactor",
            "double",
            "",
            vec![100.0.into()],
        ))),
        FbxNode::new("Objects", vec![]).with_children(objects),
        FbxNode::new("Connections", vec![]).with_children(connections.iter().map(
            |&(child, parent)| FbxNode::new("C", vec!["OO".into(), child.into(), parent.into()]),
        )),
    ])
}

fn vector_property(name: &'static str, value: Vec3) -> FbxNode {
    p(
        name,
        name,
        "A",
        value.iter().map(|&value| value.into()).collect(),
    )
}

/// An FBX of one triangle in a mesh named `Tri`, its object carrying
/// `properties` and scaled by `scale`.
fn triangle_fbx(scale: Vec3, properties: Vec<FbxNode>) -> Vec<u8> {
    let mut model_properties = vec![vector_property("Lcl Scaling", scale)];
    model_properties.extend(properties);
    fbx_of(
        vec![
            model_node(1, "Tri", "Mesh", model_properties),
            triangle_geometry(2),
        ],
        &[(1, 0), (2, 1)],
    )
}

#[test]
fn a_mirrored_mesh_keeps_its_faces_outward() {
    for scale in [[1.0, 1.0, 1.0], [-1.0, 1.0, 1.0], [1.0, -2.0, 1.0]] {
        let model = fbx_to_model(&triangle_fbx(scale, vec![]), "tri").unwrap();
        let mesh = mesh::read(&model.parts()[0].mesh);
        let ([a, b, c], normals) = triangles(&mesh).next().unwrap();
        let facing = math::cross(&math::sub(&b, &a), &math::sub(&c, &a));
        assert!(
            math::dot3(&facing, &normals[0]) > 0.0,
            "scaled by {scale:?}, the face winds against its normal"
        );
        // A unit of this file is a stud.
        assert_near("size", &model.parts()[0].size.map(f64::from), &{
            let mut size = math::mul_vec(&BLENDER_TO_ROBLOX, &[scale[0], scale[1], 0.0]);
            size = size.map(|value| value.abs().max(0.001));
            size
        });
    }
}

#[test]
fn fbx_types_names_and_roblox_types_choose_the_attribute() {
    let typed = |properties: Vec<FbxNode>| {
        fbx_to_model(&triangle_fbx([1.0; 3], properties), "tri").map(|model| {
            let part = model.dom().get_by_ref(model.parts()[0].referent).unwrap();
            let mut list: Vec<(String, Variant)> = attributes(part)
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            list.sort_by(|a, b| a.0.cmp(&b.0));
            list
        })
    };

    let list = typed(vec![
        p("is_on", "bool", "A+U", vec![1i32.into()]),
        p(
            "tint",
            "ColorRGB",
            "A+U",
            vec![1.0.into(), 0.5.into(), 0.0.into()],
        ),
        p("count", "int", "A+U", vec![1i32.into()]),
        p("has_glow", "int", "A+U", vec![0i32.into()]),
        p("can_spin", "int", "A+U", vec![1i32.into()]),
        p("is_scale", "double", "A+U", vec![1.0.into()]),
        p("glow_color", "Vector", "A+U", vec![0.5.into(); 3]),
        p(
            "rim_colour",
            "Vector",
            "A+U",
            vec![1.0.into(), 0.0.into(), 0.25.into()],
        ),
        p("colour", "Vector", "A+U", vec![0.5.into(); 3]),
        p(
            "Lcl Translation",
            "Lcl Translation",
            "A",
            vec![0.0.into(); 3],
        ),
        p("roblox_note", "KString", "A+U", vec!["kept out".into()]),
        p("bad name", "int", "A+U", vec![1i32.into()]),
    ])
    .unwrap();
    assert_eq!(
        list,
        [
            ("can_spin".to_owned(), Variant::Bool(true)),
            (
                "colour".to_owned(),
                Variant::Vector3(Vector3::new(0.5, 0.5, 0.5))
            ),
            ("count".to_owned(), Variant::Float64(1.0)),
            (
                "glow_color".to_owned(),
                Variant::Color3(Color3::new(0.5, 0.5, 0.5))
            ),
            ("has_glow".to_owned(), Variant::Bool(false)),
            ("is_on".to_owned(), Variant::Bool(true)),
            ("is_scale".to_owned(), Variant::Float64(1.0)),
            (
                "rim_colour".to_owned(),
                Variant::Color3(Color3::new(1.0, 0.0, 0.25))
            ),
            (
                "tint".to_owned(),
                Variant::Color3(Color3::new(1.0, 0.5, 0.0))
            ),
        ]
    );

    let overridden = typed(vec![
        p("is_level", "int", "A+U", vec![2i32.into()]),
        p("was_hit", "int", "A+U", vec![1i32.into()]),
        p("glow_color", "Vector", "A+U", vec![0.5.into(); 3]),
        p(
            "roblox_types",
            "KString",
            "A+U",
            vec!["is_level: number, was_hit: number, glow_color: Vector3".into()],
        ),
    ])
    .unwrap();
    assert_eq!(
        overridden,
        [
            (
                "glow_color".to_owned(),
                Variant::Vector3(Vector3::new(0.5, 0.5, 0.5))
            ),
            ("is_level".to_owned(), Variant::Float64(2.0)),
            ("was_hit".to_owned(), Variant::Float64(1.0)),
        ]
    );

    let hinted = typed(vec![
        p("is_on", "int", "A+U", vec![0i32.into()]),
        p("is_off", "KString", "A+U", vec!["true".into()]),
        p("tint", "Vector", "A+U", vec![0.25.into(); 3]),
        p(
            "roblox_types",
            "KString",
            "A+U",
            vec!["is_on: bool, is_off: bool,tint:Color3".into()],
        ),
    ])
    .unwrap();
    assert_eq!(
        hinted,
        [
            ("is_off".to_owned(), Variant::Bool(true)),
            ("is_on".to_owned(), Variant::Bool(false)),
            (
                "tint".to_owned(),
                Variant::Color3(Color3::new(0.25, 0.25, 0.25))
            ),
        ]
    );

    for (properties, error) in [
        (
            vec![p("should_wait", "int", "A+U", vec![2i32.into()])],
            "should_wait is named as a bool but holds 2, not 0 or 1",
        ),
        (
            vec![
                p("level", "int", "A+U", vec![2i32.into()]),
                p("roblox_types", "KString", "A+U", vec!["level: bool".into()]),
            ],
            "level is a int and can't be a bool",
        ),
        (
            vec![p(
                "roblox_types",
                "KString",
                "A+U",
                vec!["missing: bool".into()],
            )],
            "names missing, which is no custom property here",
        ),
        (
            vec![
                p("level", "int", "A+U", vec![2i32.into()]),
                p("roblox_types", "KString", "A+U", vec!["level: int".into()]),
            ],
            "the types are bool, number, string, Vector3 and Color3",
        ),
    ] {
        let message = format!("{:#}", typed(properties).unwrap_err());
        assert!(message.contains(error), "{message}");
    }
}

#[test]
fn an_fbx_without_a_mesh_is_refused() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/prime.fbx");
    let fbx = fs::read(path).unwrap();
    let message = format!("{:#}", fbx_to_model(&fbx, "prime").unwrap_err());
    assert!(message.contains("no mesh"), "{message}");
}

/// Checks a model FBX outside the repository against the measurements beside
/// it, `<name>.json` with each mesh's `centre` and `size` in studs under
/// `pieces`, as the game this tool was made for keeps its forms' (such as
/// `assets/models/shard.fbx`). Run with `RBX_FBX_MEASURED` set to the FBX:
/// `cargo test measured -- --ignored`.
#[test]
#[ignore = "needs RBX_FBX_MEASURED, an FBX outside the repository"]
fn a_measured_model_is_where_its_measurements_say() {
    let path = std::path::PathBuf::from(std::env::var("RBX_FBX_MEASURED").unwrap());
    let fbx = fs::read(&path).unwrap();
    let measured: Value =
        serde_json::from_str(&fs::read_to_string(path.with_extension("json")).unwrap()).unwrap();
    let pieces = measured["pieces"].as_object().unwrap();
    let model = fbx_to_model(&fbx, "measured").unwrap();
    let dom = model.dom();
    assert_eq!(model.parts().len(), pieces.len());
    for part in model.parts() {
        let piece = &pieces[&part.name];
        let numbers = |key: &str| [0, 1, 2].map(|axis| piece[key][axis].as_f64().unwrap());
        let instance = dom.get_by_ref(part.referent).unwrap();
        let frame = frame_of(instance, "CFrame");
        assert_near(&part.name, &frame.position, &numbers("centre"));
        assert_near(&part.name, &part.size.map(f64::from), &numbers("size"));
        assert!(
            dom.descendants_of(part.referent)
                .all(|instance| instance.class == "MeshPart"),
            "{} is joined to something",
            part.name
        );
    }
}

/// Checks the model of a model FBX outside the repository against the model
/// beside it, `<name>.rbxm`, which it replaces: Roblox's own import of the
/// FBX, or the model the game had. Run with `RBX_FBX_REPLACED` set to the
/// FBX: `cargo test model_it_replaces -- --ignored`.
#[test]
#[ignore = "needs RBX_FBX_REPLACED, an FBX and its model outside the repository"]
fn a_built_model_is_the_model_it_replaces() {
    let path = std::path::PathBuf::from(std::env::var("RBX_FBX_REPLACED").unwrap());
    let fbx = fs::read(&path).unwrap();
    let expected = fs::read(path.with_extension("rbxm")).unwrap();
    let name = path.file_stem().unwrap().to_str().unwrap();
    let built = fbx_to_model(&fbx, name).unwrap().to_rbxm().unwrap();
    let comparison = compare_model_files(&expected, &built).unwrap();
    let differences: Vec<String> = comparison
        .differences
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(comparison.is_match(), "{}", differences.join("\n"));
}

fn material_item(name: &str) -> Variant {
    let items = &rbx_reflection_database::get_bundled().enums["Material"].items;
    Variant::Enum(rbx_dom_weak::types::Enum::from_u32(items[name]))
}

#[test]
fn custom_properties_named_after_roblox_properties_set_them() {
    let (fbx, _) = fixture("rigged_watch");
    let dom = written(&fbx_to_model(&fbx, "watch").unwrap());
    let property = |instance: &Instance, name: &str| {
        instance
            .properties
            .get(&ustr(name))
            .cloned()
            .unwrap_or_else(|| panic!("{} has no {name}", instance.name))
    };
    // The watch.rbxm's parts, set once on the armature object.
    for name in WATCH_PARTS {
        let part = find(&dom, "MeshPart", name);
        for (key, value) in [
            ("CanCollide", false),
            ("CanQuery", false),
            ("CanTouch", false),
            ("Massless", true),
            ("CastShadow", false),
        ] {
            assert_eq!(property(part, key), Variant::Bool(value), "{name}'s {key}");
        }
        // A glow's own Material overrides the armature's.
        let material = if name.ends_with("Glow") {
            "Neon"
        } else {
            "SmoothPlastic"
        };
        assert_eq!(
            property(part, "Material"),
            material_item(material),
            "{name}"
        );
    }
    let root = model_instance(&dom);
    assert!(!root.properties.contains_key(&ustr("CanCollide")));

    let set = |properties: Vec<FbxNode>| fbx_to_model(&triangle_fbx([1.0; 3], properties), "tri");
    let model = set(vec![
        p("Transparency", "double", "A+U", vec![0.5.into()]),
        p("Material", "KString", "A+U", vec!["Glass".into()]),
        p(
            "Color",
            "Vector",
            "A+U",
            vec![1.0.into(), 0.0.into(), 0.0.into()],
        ),
    ])
    .unwrap();
    let part = model.dom().get_by_ref(model.parts()[0].referent).unwrap();
    assert_eq!(property(part, "Transparency"), Variant::Float32(0.5));
    assert_eq!(property(part, "Material"), material_item("Glass"));
    assert_eq!(
        property(part, "Color"),
        Variant::Color3(Color3::new(1.0, 0.0, 0.0))
    );
    assert!(attributes(part).iter().next().is_none());

    for (properties, error) in [
        (
            vec![p("Material", "KString", "A+U", vec!["Nope".into()])],
            "can't be an Enum.Material item's name",
        ),
        (
            vec![p("Size", "Vector", "A+U", vec![1.0.into(); 3])],
            "Size is a property of MeshPart that a custom property can't set",
        ),
        (
            vec![p("Anchored", "int", "A+U", vec![2i32.into()])],
            "Anchored is a int and can't be a Bool",
        ),
    ] {
        let message = format!("{:#}", set(properties).unwrap_err());
        assert!(message.contains(error), "{message}");
    }
}

#[test]
fn the_dom_can_be_changed() {
    let (fbx, _) = fixture("rigged_watch");
    let mut model = fbx_to_model(&fbx, "watch").unwrap();
    let referent = model.parts()[0].referent;
    model
        .dom_mut()
        .get_by_ref_mut(referent)
        .unwrap()
        .properties
        .insert("Anchored".into(), Variant::Bool(true));
    let dom = written(&model);
    assert_eq!(
        find(&dom, "MeshPart", "WristDevice")
            .properties
            .get(&ustr("Anchored")),
        Some(&Variant::Bool(true))
    );
}

#[test]
fn an_armature_exported_posed_is_built_in_its_pose() {
    // With no BindPose, a file holds only the pose it was exported in: the
    // script turned WristDialRing 30 degrees about its X, and exported it
    // once at rest and once posed.
    let rest = written(&fbx_to_model(&fixture("rigged_watch").0, "watch").unwrap());
    let posed_fbx = fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rigged_watch_posed.fbx"),
    )
    .unwrap();
    let posed = written(&fbx_to_model(&posed_fbx, "watch").unwrap());

    let joint = |dom: &WeakDom| {
        let motor = find(dom, "Motor6D", "WristDialRing");
        (frame_of(motor, "C0"), frame_of(motor, "C1"))
    };
    let (rest_c0, rest_c1) = joint(&rest);
    let (posed_c0, posed_c1) = joint(&posed);
    let turned = Frame {
        rotation: math::axis_rotation(0, 30.0),
        position: [0.0; 3],
    };
    assert_frame("the posed C0", &posed_c0, &rest_c0.mul(&turned));
    assert_frame("the posed C1", &posed_c1, &rest_c1);
    // The rest export is the one the other tests check against the script.
    assert!(
        rest_c0.rotation != posed_c0.rotation,
        "the two exports are the same"
    );

    // The comparison finds the ring's joint and where the ring and what hangs
    // from it are put, and nothing else.
    let comparison = compare_models(
        &rest,
        rest.root().children()[0],
        &posed,
        posed.root().children()[0],
    );
    let differing: Vec<(&str, Option<&str>)> = comparison
        .differences
        .iter()
        .map(|difference| (difference.path.as_str(), difference.property.as_deref()))
        .collect();
    assert_eq!(
        differing,
        [
            ("WristDialRing", Some("CFrame")),
            ("WristDialRing.WristDialRing", Some("C0")),
            ("WristDialRingGlow", Some("CFrame")),
            ("WristDialRingInset", Some("CFrame")),
        ]
    );
}

/// An FBX of two bones, Root and Arm above it, each carrying a triangle
/// named after it. Arm is turned `turn` degrees about Z in its `Lcl`
/// values, and a BindPose holds both bones unturned where `has_bind_pose`.
fn bound_fbx(turn: f64, has_bind_pose: bool) -> Vec<u8> {
    let mut objects = vec![
        model_node(1, "Root", "LimbNode", vec![]),
        model_node(
            2,
            "Arm",
            "LimbNode",
            vec![
                vector_property("Lcl Translation", [0.0, 1.0, 0.0]),
                vector_property("Lcl Rotation", [0.0, 0.0, turn]),
            ],
        ),
        model_node(10, "Root", "Mesh", vec![]),
        triangle_geometry(11),
        model_node(
            20,
            "Arm",
            "Mesh",
            vec![vector_property("Lcl Translation", [0.5, 0.0, 0.0])],
        ),
        triangle_geometry(21),
    ];
    if has_bind_pose {
        let pose_node = |id: i64, y: f64| {
            let mut matrix = vec![0.0; 16];
            for axis in 0..4 {
                matrix[axis * 5] = 1.0;
            }
            matrix[13] = y;
            FbxNode::new("PoseNode", vec![])
                .with(FbxNode::new("Node", vec![id.into()]))
                .with(FbxNode::new("Matrix", vec![FbxValue::F64Array(matrix)]))
        };
        objects.push(
            FbxNode::new("Pose", vec![30i64.into(), "Pose".into(), "BindPose".into()])
                .with(pose_node(1, 0.0))
                .with(pose_node(2, 1.0)),
        );
    }
    fbx_of(
        objects,
        &[(1, 0), (2, 1), (10, 1), (11, 10), (20, 2), (21, 20)],
    )
}

#[test]
fn a_bind_pose_is_the_rest() {
    let model = |fbx: &[u8]| written(&fbx_to_model(fbx, "arm").unwrap());
    let at_rest = model(&bound_fbx(0.0, false));
    let bound = model(&bound_fbx(45.0, true));
    for (class, name) in [
        ("MeshPart", "Root"),
        ("MeshPart", "Arm"),
        ("Motor6D", "Arm"),
    ] {
        let (a, b) = (find(&at_rest, class, name), find(&bound, class, name));
        for property in ["CFrame", "C0", "C1"] {
            if a.properties.contains_key(&ustr(property)) {
                assert_frame(
                    &format!("{name}'s {property}"),
                    &frame_of(b, property),
                    &frame_of(a, property),
                );
            }
        }
    }

    // The posed bone is the one the conversion warns of.
    let posed = |fbx: &[u8]| {
        let nodes = reader::read(fbx).unwrap();
        let objects = scene::read_objects(&nodes).unwrap();
        let world = objects.world().unwrap();
        world
            .posed
            .iter()
            .map(|&index| objects.objects[index].name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(posed(&bound_fbx(45.0, true)), ["Arm"]);
    assert!(posed(&bound_fbx(0.0, true)).is_empty());
}

#[test]
fn a_skinned_mesh_is_refused() {
    // A Skin deformer joined to the mesh's geometry bends it by weights.
    let mut objects = vec![
        model_node(1, "Root", "LimbNode", vec![]),
        model_node(10, "Body", "Mesh", vec![]),
        triangle_geometry(11),
    ];
    objects.push(FbxNode::new(
        "Deformer",
        vec![40i64.into(), "Skin".into(), "Skin".into()],
    ));
    let fbx = fbx_of(objects, &[(1, 0), (10, 0), (11, 10), (40, 11)]);
    let message = format!("{:#}", fbx_to_model(&fbx, "body").unwrap_err());
    assert!(
        message.contains("The mesh Body is skinned")
            && message.contains("parent each mesh to its bone"),
        "{message}"
    );
}

#[test]
fn part_names_differ_by_more_than_case() {
    let fbx = fbx_of(
        vec![
            model_node(1, "Tri", "Mesh", vec![]),
            triangle_geometry(2),
            model_node(3, "TRI", "Mesh", vec![]),
            triangle_geometry(4),
        ],
        &[(1, 0), (2, 1), (3, 0), (4, 3)],
    );
    let message = format!("{:#}", fbx_to_model(&fbx, "tri").unwrap_err());
    assert!(message.contains("TRI and Tri"), "{message}");
}

#[test]
fn a_property_a_model_has_is_the_model_s() {
    // Archivable is every Instance's, so on the armature object it's the
    // model's, and no part's: a part that isn't archivable is lost when the
    // model is cloned. CastShadow is only a part's.
    let fbx = fbx_of(
        vec![
            model_node(
                1,
                "Armature",
                "Null",
                vec![
                    p("Archivable", "int", "A+U", vec![0i32.into()]),
                    p("CastShadow", "int", "A+U", vec![0i32.into()]),
                ],
            ),
            model_node(2, "Tri", "Mesh", vec![]),
            triangle_geometry(3),
        ],
        &[(1, 0), (2, 1), (3, 2)],
    );
    let model = fbx_to_model(&fbx, "tri").unwrap();
    let dom = model.dom();
    let root = dom.get_by_ref(model.root()).unwrap();
    let part = dom.get_by_ref(model.parts()[0].referent).unwrap();
    assert_eq!(
        root.properties.get(&ustr("Archivable")),
        Some(&Variant::Bool(false))
    );
    assert!(!root.properties.contains_key(&ustr("CastShadow")));
    assert!(!part.properties.contains_key(&ustr("Archivable")));
    assert_eq!(
        part.properties.get(&ustr("CastShadow")),
        Some(&Variant::Bool(false))
    );
}

#[test]
fn integers_and_deprecated_properties_are_checked() {
    let set = |value: FbxValue| {
        fbx_to_model(
            &triangle_fbx(
                [1.0; 3],
                vec![p("RootPriority", "double", "A+U", vec![value])],
            ),
            "tri",
        )
    };
    let model = set(7.0.into()).unwrap();
    let part = model.dom().get_by_ref(model.parts()[0].referent).unwrap();
    assert_eq!(
        part.properties.get(&ustr("RootPriority")),
        Some(&Variant::Int32(7))
    );
    for value in [5e9, 2.5, -3e9] {
        let message = format!("{:#}", set(value.into()).unwrap_err());
        assert!(message.contains("can't be a Int32"), "{value}: {message}");
    }

    // `archivable` is a deprecated alias of `Archivable`, which isn't.
    for (name, property) in [
        (
            "Velocity",
            p("Velocity", "Vector", "A+U", vec![1.0.into(); 3]),
        ),
        (
            "archivable",
            p("archivable", "int", "A+U", vec![0i32.into()]),
        ),
    ] {
        let message = format!(
            "{:#}",
            fbx_to_model(&triangle_fbx([1.0; 3], vec![property]), "tri").unwrap_err()
        );
        assert!(
            message.contains(&format!("{name} is a deprecated property")),
            "{message}"
        );
    }
}
