//! Lights, the camera, generated meshes and ribbons far from the origin: a
//! place worked out there is as noisy as float32 is at its distance, so a
//! model unedited comes back exactly through Blender at any distance.

use super::{
    Assets, fbx_to_tree,
    lights_tests::turned,
    parts_tests::as_read,
    tree_tests::{differences, through_blender},
    tree_to_fbx,
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{Color3, Enum, Ref, Variant, Vector3},
};
use std::collections::BTreeMap;

fn assert_same_through_blender(dom: &WeakDom, model: Ref, at: [f32; 3]) {
    let fbx = tree_to_fbx(dom, &[model], &Assets::new()).unwrap();
    for (label, fbx) in [
        ("directly", fbx.clone()),
        ("through Blender", through_blender(&fbx)),
    ] {
        let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        let found = differences(dom, model, tree.dom(), tree.roots()[0]);
        assert!(found.is_empty(), "{at:?} {label}:\n{}", found.join("\n"));
    }
}

/// A light's class, name, brightness, colour, shadows, angle and face.
type LightSpec = (&'static str, &'static str, f32, [f32; 3], bool, f32, u32);

fn lights_dom(at: [f32; 3]) -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Odd"),
    );
    let block = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Block")
            .with_property("CFrame", turned(at, 17.0))
            .with_property("Size", Vector3::new(3.3, 1.7, 5.1)),
    );
    let lights: Vec<LightSpec> = vec![
        ("PointLight", "P1", 0.3, [0.1, 0.2, 0.3], true, 0.0, 0),
        ("PointLight", "P2", 13.7, [0.9, 0.33, 0.07], false, 0.0, 0),
        ("PointLight", "P3", 1.0, [1.0, 1.0, 1.0], false, 0.0, 0),
        ("PointLight", "P4", 1.0, [1.0, 1.0, 1.0], true, 0.0, 0),
        ("PointLight", "P5", 0.0, [0.0, 0.0, 0.0], true, 0.0, 0),
        ("SpotLight", "S1", 1.0, [1.0, 1.0, 1.0], false, 90.0, 5),
        ("SpotLight", "S2", 2.2, [0.5, 0.5, 0.5], true, 0.5, 0),
        (
            "SpotLight",
            "S3",
            0.7,
            [0.123, 0.456, 0.789],
            false,
            179.9,
            4,
        ),
        ("SpotLight", "S4", 1.0, [1.0, 1.0, 1.0], true, 33.3, 3),
        ("SpotLight", "S5", 1.0, [1.0, 1.0, 1.0], true, 45.0, 2),
        ("SurfaceLight", "U1", 5.5, [0.01, 0.99, 0.5], true, 61.7, 1),
    ];
    for (class, name, brightness, colour, shadows, angle, face) in lights {
        let mut b = InstanceBuilder::new(class)
            .with_name(name)
            .with_property("Brightness", brightness)
            .with_property("Color", Color3::new(colour[0], colour[1], colour[2]))
            .with_property("Shadows", shadows)
            .with_property("Range", 7.3f32);
        if class != "PointLight" {
            b = b
                .with_property("Angle", angle)
                .with_property("Face", Enum::from_u32(face));
        }
        dom.insert(block, b);
    }
    for (index, view) in [1.0f32, 70.3, 120.0, 55.55, 2.5, 119.9].iter().enumerate() {
        dom.insert(
            model,
            InstanceBuilder::new("Camera")
                .with_name(format!("Cam{index}"))
                .with_property(
                    "CFrame",
                    turned(
                        [at[0] + index as f32, at[1] + 5.0, at[2] - 3.0],
                        20.0 + index as f32,
                    ),
                )
                .with_property("FieldOfView", *view),
        );
    }
    as_read(&dom, model)
}

fn primitives_dom(at: [f32; 3]) -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Gen"),
    );
    for (index, mesh_type) in [0u32, 1, 2, 3, 4, 6, 7, 8, 9, 10, 11].iter().enumerate() {
        let part = dom.insert(
            model,
            InstanceBuilder::new("Part")
                .with_name(format!("Part{mesh_type}"))
                .with_property(
                    "CFrame",
                    turned([at[0] + index as f32 * 7.0, at[1], at[2]], 23.0),
                )
                .with_property("Size", Vector3::new(3.3, 1.7, 5.1))
                .with_property("Color", Color3::new(0.3, 0.6, 0.9))
                .with_property("Transparency", 0.35f32)
                .with_property("Material", Enum::from_u32(1088)),
        );
        dom.insert(
            part,
            InstanceBuilder::new("SpecialMesh")
                .with_name("Mesh")
                .with_property("MeshType", Enum::from_u32(*mesh_type))
                .with_property("Scale", Vector3::new(1.3, 0.7, 2.1))
                .with_property("Offset", Vector3::new(0.0, 0.0, 0.0)),
        );
    }
    let start = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Start")
            .with_property("CFrame", turned([at[0], at[1] + 5.0, at[2]], 0.0)),
    );
    let finish = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Finish")
            .with_property("CFrame", turned([at[0], at[1] + 5.0, at[2] + 10.0], 0.0)),
    );
    let left = dom.insert(start, InstanceBuilder::new("Attachment").with_name("Left"));
    let right = dom.insert(
        finish,
        InstanceBuilder::new("Attachment").with_name("Right"),
    );
    for (name, w0, w1) in [
        ("Arc", 2.0f32, 0.5f32),
        ("Taper", 0.0, 1.3),
        ("Thin", 0.0004, 0.2),
    ] {
        let beam = dom.insert(
            start,
            InstanceBuilder::new("Beam")
                .with_name(name)
                .with_property("Width0", w0)
                .with_property("Width1", w1)
                .with_property("CurveSize0", 3.0f32)
                .with_property("CurveSize1", -3.0f32)
                .with_property("Segments", 6i32),
        );
        let instance = dom.get_by_ref_mut(beam).unwrap();
        instance
            .properties
            .insert("Attachment0".into(), Variant::Ref(left));
        instance
            .properties
            .insert("Attachment1".into(), Variant::Ref(right));
    }
    as_read(&dom, model)
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn lights_and_cameras_come_back_the_same_at_any_distance_through_blender() {
    for at in [
        [2.0, 3.0, 4.0],
        [1000.0, 50.0, 700.0],
        [5000.0, 50.0, 3500.0],
    ] {
        let (dom, model) = lights_dom(at);
        assert_same_through_blender(&dom, model, at);
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn primitives_and_ribbons_come_back_the_same_at_any_distance_through_blender() {
    for at in [
        [2.0, 3.0, 4.0],
        [1000.0, 50.0, 700.0],
        [5000.0, 50.0, 3500.0],
    ] {
        let (dom, model) = primitives_dom(at);
        assert_same_through_blender(&dom, model, at);
    }
}
