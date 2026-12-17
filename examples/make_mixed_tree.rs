//! Writes `tests/fixtures/mixed.rbxm`, the tree the generic layer's round
//! trip is tested on (`docs/mapping.md`, Slices):
//!
//! ```text
//! cargo run --example make_mixed_tree
//! ```
//!
//! A `Workspace` folder holds a `Map` with a `Door`, which the `Mixed` model
//! points at from outside, and the `Mixed` model: parts of each shape, a
//! `MeshPart` with an attachment, a bone and a part inside it, scripts, a
//! `Humanoid`, value objects, lights, GUI, effects, clothing, a class and a
//! property the reflection database doesn't know, attributes of every type,
//! tags with commas and spaces, two siblings of one name, two of no name, a
//! name past 63 bytes and names Blender would change. Every instance holds every property
//! its class serialises, from the database's defaults where nothing below
//! sets it, as a file Studio saves does.

use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{
        Attributes, Axes, BinaryString, BrickColor, CFrame, Color3, ColorSequence,
        ColorSequenceKeypoint, Content, ContentId, CustomPhysicalProperties, Enum, EnumItem, Faces,
        Font, FontStyle, FontWeight, Matrix3, NumberRange, NumberSequence, NumberSequenceKeypoint,
        PhysicalProperties, Rect, Ref, Tags, UDim, UDim2, UniqueId, Variant, Vector2, Vector3,
        Vector3int16,
    },
};
use rbx_reflection::{PropertyKind, PropertySerialization};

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

/// An instance of `class` with every property its class serialises, at the
/// database's default.
fn instance(class: &str, name: &str) -> InstanceBuilder {
    let database = rbx_reflection_database::get_bundled();
    let mut builder = InstanceBuilder::new(class).with_name(name);
    let Some(descriptor) = database.classes.get(class) else {
        return builder;
    };
    for owner in database.superclasses_iter(descriptor) {
        for (property_name, property) in &owner.properties {
            let is_serialised = matches!(
                &property.kind,
                PropertyKind::Canonical {
                    serialization: PropertySerialization::Serializes
                        | PropertySerialization::SerializesAs(_)
                }
            );
            if !is_serialised || matches!(*property_name, "Name" | "Tags" | "Attributes") {
                continue;
            }
            if builder.has_property(*property_name) {
                continue;
            }
            if let Some(default) = database.find_default_property(descriptor, property_name) {
                builder = builder.with_property(*property_name, default.clone());
            }
        }
    }
    builder
}

fn part(class: &str, name: &str, shape: Option<u32>, cframe: CFrame) -> InstanceBuilder {
    let mut part = instance(class, name)
        .with_property("CFrame", cframe)
        .with_property("Size", Vector3::new(2.0, 3.0, 4.0))
        .with_property("Color", Color3::new(0.25, 0.5, 0.75))
        .with_property("Anchored", true);
    if let Some(shape) = shape {
        part = part.with_property("Shape", Enum::from_u32(shape));
    }
    part
}

fn source() -> String {
    let mut source = String::from("-- A script with tabs, \"quotes\", é and lines\n");
    for line in 0..2000 {
        source.push_str(&format!("local value{line} = {line}\t-- line {line}\n"));
    }
    source
}

fn attributes() -> Attributes {
    let font = Font {
        family: "rbxasset://fonts/families/GothamSSm.json".to_owned(),
        weight: FontWeight::Bold,
        style: FontStyle::Italic,
        cached_face_id: None,
    };
    Attributes::new()
        .with(
            "text",
            BinaryString::from(b"a string, with; marks".to_vec()),
        )
        .with("bytes", BinaryString::from(vec![0, 159, 146, 150, 255]))
        .with("looks_like_a_number", BinaryString::from(b"12".to_vec()))
        .with("empty", BinaryString::from(Vec::new()))
        .with("made_in_code", Variant::String("a String".to_owned()))
        .with("is_open", true)
        .with("count", false)
        .with("health", 87.5f64)
        .with("tiny", f64::MIN_POSITIVE)
        .with("not_a_number", f64::NAN)
        .with("forever", f64::INFINITY)
        .with("speed", 1.25f32)
        .with("whole", 7i32)
        .with("is_level", 3i32)
        .with("offset", Vector3::new(1.0, -2.0, 3.5))
        .with("glow_color", Color3::new(1.0, 0.5, 0.0))
        .with("tint", Color3::new(0.1, 0.2, 0.3))
        .with("not_a_colour_color", Vector3::new(4.0, 5.0, 6.0))
        .with("size2", Vector2::new(1.0, 2.0))
        .with("pad", UDim::new(0.5, -4))
        .with("frame", UDim2::new(UDim::new(0.5, 10), UDim::new(1.0, -20)))
        .with("brick", BrickColor::from_number(194).unwrap())
        .with("pivot", turned([1.0, 2.0, 3.0], 30.0))
        .with(
            "material",
            EnumItem {
                ty: "Material".to_owned(),
                value: 288,
            },
        )
        .with(
            "fade",
            NumberSequence {
                keypoints: vec![
                    NumberSequenceKeypoint::new(0.0, 0.0, 0.0),
                    NumberSequenceKeypoint::new(1.0, 1.0, 0.25),
                ],
            },
        )
        .with(
            "gradient",
            ColorSequence {
                keypoints: vec![
                    ColorSequenceKeypoint::new(0.0, Color3::new(1.0, 0.0, 0.0)),
                    ColorSequenceKeypoint::new(1.0, Color3::new(0.0, 0.0, 1.0)),
                ],
            },
        )
        .with("range", NumberRange::new(1.0, 5.0))
        .with(
            "area",
            Rect::new(Vector2::new(0.0, 0.0), Vector2::new(10.0, 20.0)),
        )
        .with("font", font)
        .with("Color", Color3::new(1.0, 1.0, 1.0))
        .with("roblox_hidden", 1.0f64)
        .with("a".repeat(70), 2.0f64)
        .with("has space", 3.0f64)
}

fn main() {
    let database = rbx_reflection_database::get_bundled();
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let workspace = dom.insert(dom.root_ref(), instance("Folder", "Workspace"));
    let map = dom.insert(workspace, instance("Folder", "Map"));
    let door = dom.insert(
        map,
        part("Part", "Door", Some(1), turned([40.0, 5.0, -12.0], 0.0)),
    );

    let tags: Tags = vec![
        "Enemy".to_owned(),
        "Fire, Ice".to_owned(),
        "Boss Room".to_owned(),
        "semi;colon\\slash".to_owned(),
    ]
    .into();
    let model = dom.insert(
        workspace,
        instance("Model", "Mixed")
            .with_property(
                "WorldPivotData",
                Variant::OptionalCFrame(Some(turned([3.0, 4.0, 5.0], 45.0))),
            )
            .with_property("Attributes", attributes())
            .with_property("Tags", tags),
    );

    let shapes = [
        ("Block", 1),
        ("Ball", 0),
        ("Cylinder", 2),
        ("Wedge", 3),
        ("CornerWedge", 4),
    ];
    let mut block = Ref::none();
    for (index, (name, shape)) in shapes.into_iter().enumerate() {
        let referent = dom.insert(
            model,
            part(
                "Part",
                name,
                Some(shape),
                turned([index as f32 * 5.0, 2.5, 1.0], index as f32 * 17.5),
            ),
        );
        if index == 0 {
            block = referent;
        }
    }
    dom.get_by_ref_mut(model)
        .unwrap()
        .properties
        .insert("PrimaryPart".into(), Variant::Ref(block));
    for (class, x) in [
        ("WedgePart", 30.0),
        ("CornerWedgePart", 35.0),
        ("TrussPart", 40.0),
    ] {
        dom.insert(
            model,
            part(class, class, None, turned([x, 1.0, -3.0], -60.0)),
        );
    }
    let mesh = dom.insert(
        model,
        part("MeshPart", "Mesh", None, turned([-8.0, 6.0, 2.0], 90.0))
            .with_property("MeshContent", Content::from_uri("rbxassetid://1234567890"))
            .with_property("InitialSize", Vector3::new(1.0, 1.5, 2.0))
            .with_property(
                "CustomPhysicalProperties",
                PhysicalProperties::Custom(CustomPhysicalProperties::new(
                    0.7, 0.3, 0.5, 1.0, 1.0, 1.0,
                )),
            )
            .with_property("UniqueId", UniqueId::new(7, 123456, 987654321)),
    );
    dom.insert(
        mesh,
        instance("Attachment", "Grip").with_property("CFrame", turned([0.0, 1.0, -0.5], 120.0)),
    );
    let bone = dom.insert(
        mesh,
        instance("Bone", "Root").with_property("CFrame", turned([0.0, -1.0, 0.0], 0.0)),
    );
    dom.insert(
        bone,
        instance("Bone", "Tip").with_property("CFrame", turned([0.0, 2.0, 0.0], 10.0)),
    );
    dom.insert(
        mesh,
        part("Part", "Inner", Some(1), turned([-8.0, 7.0, 2.0], 5.0)),
    );
    dom.insert(
        block,
        instance("PointLight", "Glow").with_property("Color", Color3::new(1.0, 0.8, 0.6)),
    );
    dom.insert(block, instance("SpotLight", "Beam light"));
    dom.insert(block, instance("SurfaceLight", "Panel"));
    dom.insert(
        block,
        instance("Decal", "Sticker")
            .with_property("TextureContent", Content::from_uri("rbxassetid://42"))
            .with_property("Face", Enum::from_u32(5)),
    );
    dom.insert(
        block,
        instance("ParticleEmitter", "Sparks")
            .with_property(
                "Color",
                ColorSequence {
                    keypoints: vec![
                        ColorSequenceKeypoint::new(0.0, Color3::new(1.0, 1.0, 0.0)),
                        ColorSequenceKeypoint::new(1.0, Color3::new(1.0, 0.0, 0.0)),
                    ],
                },
            )
            .with_property("Lifetime", NumberRange::new(0.5, 1.5)),
    );

    let scripts = dom.insert(model, instance("Folder", "Scripts"));
    dom.insert(
        scripts,
        instance("Script", "Brain").with_property("Source", source()),
    );
    dom.insert(
        scripts,
        instance("LocalScript", "Input").with_property("Source", "print(\"hi\")\n".to_owned()),
    );
    dom.insert(
        scripts,
        instance("ModuleScript", "Shared").with_property("Source", "return {}\n".to_owned()),
    );

    dom.insert(
        model,
        instance("Humanoid", "Humanoid").with_property("WalkSpeed", 20.0f32),
    );
    dom.insert(
        model,
        instance("Shirt", "Shirt")
            .with_property(
                "ShirtTemplate",
                ContentId::from("rbxassetid://55".to_owned()),
            )
            .with_property("ShirtTemplateContent", Content::from_uri("rbxassetid://55")),
    );

    let values = dom.insert(model, instance("Folder", "Values"));
    dom.insert(
        values,
        instance("ObjectValue", "Inside").with_property("Value", Variant::Ref(block)),
    );
    dom.insert(
        values,
        instance("ObjectValue", "Outside").with_property("Value", Variant::Ref(door)),
    );
    dom.insert(
        values,
        instance("StringValue", "Text")
            .with_property("Value", "nul\0tab\tline\nend, 12; \\".to_owned()),
    );
    dom.insert(
        values,
        instance("StringValue", "Number").with_property("Value", "1e5".to_owned()),
    );
    dom.insert(
        values,
        instance("IntValue", "Big").with_property("Value", 9_007_199_254_740_993i64),
    );
    dom.insert(
        values,
        instance("NumberValue", "Third").with_property("Value", 1.0f64 / 3.0),
    );
    dom.insert(
        values,
        instance("BoolValue", "Flag").with_property("Value", true),
    );
    dom.insert(
        values,
        instance("Vector3Value", "Where").with_property("Value", Vector3::new(1.5, -2.0, 1e-7)),
    );
    dom.insert(
        values,
        instance("CFrameValue", "Turn").with_property("Value", turned([1.0, 2.0, 3.0], 33.0)),
    );
    dom.insert(
        values,
        instance("Color3Value", "Shade").with_property("Value", Color3::new(0.1, 0.2, 0.3)),
    );
    dom.insert(
        values,
        instance("BrickColorValue", "Brick")
            .with_property("Value", BrickColor::from_number(21).unwrap()),
    );

    let gui = dom.insert(model, instance("SurfaceGui", "Sign"));
    let frame = dom.insert(
        gui,
        instance("Frame", "Panel")
            .with_property("Size", UDim2::new(UDim::new(0.5, 4), UDim::new(1.0, -8))),
    );
    dom.insert(
        frame,
        instance("TextLabel", "Label").with_property("Text", "Hello".to_owned()),
    );
    dom.insert(
        model,
        instance("Sound", "Chime").with_property("Volume", 0.25f32),
    );
    dom.insert(
        model,
        instance("Handles", "Handles").with_property("Faces", Faces::from_bits(0b101101).unwrap()),
    );
    dom.insert(
        model,
        instance("ArcHandles", "Arcs").with_property("Axes", Axes::from_bits(0b101).unwrap()),
    );

    dom.insert(model, instance("Folder", "Twin"));
    dom.insert(model, instance("Folder", "Twin"));
    dom.insert(
        model,
        instance(
            "Folder",
            "A folder whose name is longer than Blender keeps é é é é é é é é",
        ),
    );
    dom.insert(model, instance("Folder", "Copy.001"));
    dom.insert(model, instance("Folder", "Copy.1234"));
    dom.insert(model, instance("Folder", ""));
    dom.insert(model, instance("Folder", ""));
    dom.insert(model, instance("Folder", "Object"));
    dom.insert(model, instance("Folder", "slash/hash#back\\"));
    dom.insert(model, instance("Folder", "nul\0name"));

    dom.insert(
        model,
        InstanceBuilder::new("FutureGadget")
            .with_name("Gadget")
            .with_property("Glow", 0.5f32)
            .with_property("Cells", Vector3int16::new(1, -2, 300)),
    );
    let future_part = dom.insert(
        model,
        part("Part", "Future", Some(1), turned([0.0, -5.0, 0.0], 0.0)),
    );
    dom.get_by_ref_mut(future_part).unwrap().properties.insert(
        "FutureProperty".into(),
        Variant::String("from a newer Roblox".to_owned()),
    );

    let mut bytes = Vec::new();
    rbx_binary::Serializer::new()
        .reflection_database(database)
        .serialize(&mut bytes, &dom, &[workspace])
        .expect("the tree is written");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mixed.rbxm");
    std::fs::write(&path, bytes).expect("the fixture is written");
    println!("Wrote {}", path.display());
}
