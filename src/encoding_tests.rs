//! Every encoding of `docs/mapping.md` (Values), there and back.

use super::encoding::{
    Custom, Raw, Type, decode, encode, f32_text, f64_text, read_items, read_list, write_items,
    write_list,
};
use rbx_dom_weak::types::{
    Attributes, Axes, BinaryString, BrickColor, CFrame, Color3, Color3uint8, ColorSequence,
    ColorSequenceKeypoint, Content, ContentId, CustomPhysicalProperties, Enum, EnumItem, Faces,
    Font, FontStyle, FontWeight, MaterialColors, Matrix3, NumberRange, NumberSequence,
    NumberSequenceKeypoint, PhysicalProperties, Ray, Rect, Ref, Region3, Region3int16,
    SecurityCapabilities, SharedString, Tags, TerrainMaterials, UDim, UDim2, UniqueId, Variant,
    Vector2, Vector2int16, Vector3, Vector3int16,
};
use rbx_reflection::ReflectionDatabase;

fn database() -> &'static ReflectionDatabase<'static> {
    rbx_reflection_database::get_bundled()
}

fn raw(custom: Custom) -> Raw {
    match custom {
        Custom::Text(text) => Raw::Text(text),
        Custom::Int(value) => Raw::Int(i64::from(value)),
        Custom::Double(value) => Raw::Double(value),
        Custom::Vector(values) => Raw::Vector(values),
    }
}

fn encoded(value: &Variant, enum_name: Option<&str>) -> Custom {
    encode(value, enum_name, database(), &|_| "#7".to_owned()).unwrap()
}

fn decoded(raw: &Raw, ty: &Type) -> anyhow::Result<Variant> {
    decode(raw, ty, database(), &mut |_| Ref::none())
}

/// `value` there and back, as its custom property and as a field of a list,
/// shown so that NaN is itself.
#[track_caller]
fn assert_round_trip(value: Variant) {
    let ty = Type::of_value(&value).unwrap();
    let custom = encoded(&value, None);
    let back = decoded(&raw(custom.clone()), &ty).unwrap();
    assert_eq!(format!("{back:?}"), format!("{value:?}"), "as {custom:?}");
    let field = Raw::Text(custom.into_text());
    let back = decoded(&field, &ty).unwrap();
    assert_eq!(format!("{back:?}"), format!("{value:?}"), "as {field:?}");
}

fn turned(degrees: f32) -> Matrix3 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Matrix3::new(
        Vector3::new(cos, -sin, 0.0),
        Vector3::new(sin, cos, 0.0),
        Vector3::new(0.0, 0.0, 1.0),
    )
}

#[test]
fn every_type_comes_back_the_same() {
    let font = Font {
        family: "rbxasset://fonts/families/SourceSansPro.json".to_owned(),
        weight: FontWeight::SemiBold,
        style: FontStyle::Italic,
        cached_face_id: None,
    };
    let mut colours = MaterialColors::new();
    colours.set_color(TerrainMaterials::Grass, Color3uint8::new(1, 2, 3));
    // Its bytes hold every material, as a file's do.
    let colours = MaterialColors::decode(&colours.encode()).unwrap();
    let values = [
        Variant::Axes(Axes::from_bits(0b101).unwrap()),
        Variant::Axes(Axes::empty()),
        Variant::BinaryString(BinaryString::from(vec![0, 1, 254, 255])),
        Variant::BinaryString(BinaryString::from(Vec::new())),
        Variant::Bool(true),
        Variant::Bool(false),
        Variant::BrickColor(BrickColor::from_number(1032).unwrap()),
        Variant::CFrame(CFrame::new(Vector3::new(1.5, -2.0, 1e-7), turned(33.0))),
        Variant::Color3(Color3::new(0.1, 2.0, -0.5)),
        Variant::Color3uint8(Color3uint8::new(0, 128, 255)),
        Variant::ColorSequence(ColorSequence {
            keypoints: vec![
                ColorSequenceKeypoint::new(0.0, Color3::new(1.0, 0.5, 0.25)),
                ColorSequenceKeypoint::new(1.0, Color3::new(0.0, 0.0, 0.1)),
            ],
        }),
        Variant::Content(Content::none()),
        Variant::Content(Content::from_uri("rbxassetid://12345")),
        Variant::ContentId(ContentId::from("rbxasset://textures/a b.png".to_owned())),
        Variant::ContentId(ContentId::from(String::new())),
        Variant::EnumItem(EnumItem {
            ty: "Material".to_owned(),
            value: 256,
        }),
        Variant::EnumItem(EnumItem {
            ty: "NotAnEnum".to_owned(),
            value: 3,
        }),
        Variant::Faces(Faces::from_bits(0b101010).unwrap()),
        Variant::Float32(0.1),
        Variant::Float32(f32::MAX),
        Variant::Float32(f32::MIN_POSITIVE),
        Variant::Float32(f32::INFINITY),
        Variant::Float32(f32::NEG_INFINITY),
        Variant::Float32(f32::NAN),
        Variant::Float32(-0.0),
        Variant::Float64(1.0 / 3.0),
        Variant::Float64(f64::MAX),
        Variant::Float64(5e-324),
        Variant::Float64(f64::NAN),
        Variant::Float64(f64::NEG_INFINITY),
        Variant::Int32(i32::MAX),
        Variant::Int32(i32::MIN),
        Variant::Int64(i64::MAX),
        Variant::Int64(i64::MIN),
        Variant::Int64(9_007_199_254_740_993),
        Variant::NumberRange(NumberRange::new(-1.5, 2.25)),
        Variant::NumberSequence(NumberSequence {
            keypoints: vec![
                NumberSequenceKeypoint::new(0.0, 0.5, 0.0),
                NumberSequenceKeypoint::new(0.5, 1.0, 0.125),
                NumberSequenceKeypoint::new(1.0, 0.0, 0.0),
            ],
        }),
        Variant::PhysicalProperties(PhysicalProperties::Default),
        Variant::PhysicalProperties(PhysicalProperties::Custom(CustomPhysicalProperties::new(
            0.7, 0.3, 0.5, 1.0, 2.0, 0.25,
        ))),
        Variant::Ray(Ray::new(
            Vector3::new(0.0, 1.0, 2.0),
            Vector3::new(0.0, 0.0, -1.0),
        )),
        Variant::Rect(Rect::new(Vector2::new(-1.0, 0.0), Vector2::new(10.0, 20.5))),
        Variant::Ref(Ref::none()),
        Variant::Region3(Region3::new(
            Vector3::new(-1.0, -2.0, -3.0),
            Vector3::new(4.0, 5.0, 6.0),
        )),
        Variant::Region3int16(Region3int16::new(
            Vector3int16::new(i16::MIN, 0, 1),
            Vector3int16::new(i16::MAX, 2, 3),
        )),
        Variant::SharedString(SharedString::new(b"shared\0bytes".to_vec())),
        Variant::String("a, string; with \\ marks\nand lines".to_owned()),
        Variant::String("12".to_owned()),
        Variant::String("1e5".to_owned()),
        Variant::String("nan".to_owned()),
        Variant::String(String::new()),
        Variant::String(" padded ".to_owned()),
        Variant::String("nul\0inside".to_owned()),
        Variant::UDim(UDim::new(0.5, i32::MIN)),
        Variant::UDim2(UDim2::new(UDim::new(0.5, 10), UDim::new(-1.0, i32::MAX))),
        Variant::Vector2(Vector2::new(1.0, f32::MIN)),
        Variant::Vector2int16(Vector2int16::new(i16::MIN, i16::MAX)),
        Variant::Vector3(Vector3::new(1.0, -2.0, 3.5)),
        Variant::Vector3int16(Vector3int16::new(i16::MIN, 0, i16::MAX)),
        Variant::OptionalCFrame(None),
        Variant::OptionalCFrame(Some(CFrame::new(
            Vector3::new(0.0, 1.0, 0.0),
            turned(-90.0),
        ))),
        Variant::Tags(Tags::from(vec![
            "Enemy".to_owned(),
            "Fire, Ice".to_owned(),
            "Boss Room".to_owned(),
            " spaced ".to_owned(),
            "a;b\\c".to_owned(),
        ])),
        Variant::Tags(Tags::new()),
        Variant::Attributes(
            Attributes::new()
                .with("health", 87.5f64)
                .with("name", BinaryString::from(b"Bob".to_vec())),
        ),
        Variant::Font(font),
        Variant::UniqueId(UniqueId::new(7, 123_456, 987_654_321)),
        Variant::MaterialColors(colours),
        Variant::SecurityCapabilities(SecurityCapabilities::from_bits(0b1011)),
    ];
    for value in values {
        assert_round_trip(value);
    }
}

#[test]
fn every_type_has_a_name_that_reads_back() {
    for name in [
        "Axes",
        "BinaryString",
        "Bool",
        "BrickColor",
        "CFrame",
        "Color3",
        "Color3uint8",
        "ColorSequence",
        "Content",
        "ContentId",
        "EnumItem",
        "Faces",
        "Float32",
        "Float64",
        "Int32",
        "Int64",
        "NumberRange",
        "NumberSequence",
        "PhysicalProperties",
        "Ray",
        "Rect",
        "Ref",
        "Region3",
        "Region3int16",
        "SharedString",
        "String",
        "UDim",
        "UDim2",
        "Vector2",
        "Vector2int16",
        "Vector3",
        "Vector3int16",
        "OptionalCFrame",
        "Tags",
        "Attributes",
        "Font",
        "UniqueId",
        "MaterialColors",
        "SecurityCapabilities",
        "NetAssetRef",
        "Enum.Material",
        "Enum",
    ] {
        assert_eq!(Type::parse(name).unwrap().name(), name);
    }
    assert_eq!(Type::parse("Vector4"), None);
    assert_eq!(Type::parse(""), None);
}

#[test]
fn an_enum_is_its_item_s_name_and_reads_by_name_or_number() {
    let material = Type::parse("Enum.Material").unwrap();
    let plastic = Variant::Enum(Enum::from_u32(256));
    assert_eq!(
        encoded(&plastic, Some("Material")),
        Custom::Text("Plastic".to_owned())
    );
    for text in ["Plastic", "256"] {
        let back = decoded(&Raw::Text(text.to_owned()), &material).unwrap();
        assert_eq!(back, plastic);
    }
    assert_eq!(decoded(&Raw::Int(256), &material).unwrap(), plastic);
    // A value the database has no item for stays a number.
    let unknown = Variant::Enum(Enum::from_u32(99_999));
    let custom = encoded(&unknown, Some("Material"));
    assert_eq!(custom, Custom::Text("99999".to_owned()));
    assert_eq!(decoded(&raw(custom), &material).unwrap(), unknown);
    assert!(decoded(&Raw::Text("Cheese".to_owned()), &material).is_err());
    // An enum the database doesn't name reads only as a number.
    let unnamed = Type::parse("Enum").unwrap();
    assert_eq!(
        decoded(&Raw::Int(3), &unnamed).unwrap(),
        Variant::Enum(Enum::from_u32(3))
    );
    assert!(decoded(&Raw::Text("Plastic".to_owned()), &unnamed).is_err());
}

#[test]
fn an_enum_item_reads_by_name_or_number() {
    let ty = Type::parse("EnumItem").unwrap();
    let plastic = Variant::EnumItem(EnumItem {
        ty: "Material".to_owned(),
        value: 256,
    });
    assert_eq!(
        encoded(&plastic, None),
        Custom::Text("Material.Plastic".to_owned())
    );
    for text in ["Material.Plastic", "Material.256"] {
        assert_eq!(decoded(&Raw::Text(text.to_owned()), &ty).unwrap(), plastic);
    }
    assert!(decoded(&Raw::Text("Plastic".to_owned()), &ty).is_err());
}

#[test]
fn values_are_written_as_their_custom_property_type() {
    assert_eq!(encoded(&Variant::Bool(true), None), Custom::Int(1));
    assert_eq!(encoded(&Variant::Int32(-5), None), Custom::Int(-5));
    assert_eq!(
        encoded(&Variant::Int64(i64::MAX), None),
        Custom::Text("9223372036854775807".to_owned())
    );
    assert_eq!(
        encoded(&Variant::Float32(0.1), None),
        Custom::Double(f64::from(0.1f32))
    );
    assert_eq!(
        encoded(&Variant::Vector3(Vector3::new(1.0, 2.0, 3.0)), None),
        Custom::Vector([1.0, 2.0, 3.0])
    );
    assert_eq!(
        encoded(&Variant::Color3uint8(Color3uint8::new(255, 0, 51)), None),
        Custom::Vector([1.0, 0.0, 0.2])
    );
    assert_eq!(
        encoded(
            &Variant::BrickColor(BrickColor::from_number(194).unwrap()),
            None
        ),
        Custom::Int(194)
    );
    assert_eq!(
        encoded(&Variant::Ref(Ref::new()), None),
        Custom::Text("#7".to_owned())
    );
    assert_eq!(
        encoded(&Variant::Ref(Ref::none()), None),
        Custom::Text(String::new())
    );
    assert_eq!(
        encoded(&Variant::Content(Content::from_referent(Ref::new())), None),
        Custom::Text("ref:#7".to_owned())
    );
    assert_eq!(
        encoded(&Variant::Axes(Axes::from_bits(0b101).unwrap()), None),
        Custom::Text("X,Z".to_owned())
    );
}

#[test]
fn a_ref_reads_through_the_caller_and_an_empty_one_is_none() {
    let target = Ref::new();
    let mut asked = Vec::new();
    let mut refs = |text: &str| {
        asked.push(text.to_owned());
        target
    };
    let ty = Type::parse("Ref").unwrap();
    assert_eq!(
        decode(&Raw::Text("#3".to_owned()), &ty, database(), &mut refs).unwrap(),
        Variant::Ref(target)
    );
    assert_eq!(
        decode(&Raw::Text(String::new()), &ty, database(), &mut refs).unwrap(),
        Variant::Ref(Ref::none())
    );
    let content = Type::parse("Content").unwrap();
    assert_eq!(
        decode(
            &Raw::Text("ref:/A/B".to_owned()),
            &content,
            database(),
            &mut refs
        )
        .unwrap(),
        Variant::Content(Content::from_referent(target))
    );
    assert_eq!(asked, ["#3", "/A/B"]);
    // A Content whose instance isn't found is none.
    let missing = decode(
        &Raw::Text("ref:#9".to_owned()),
        &content,
        database(),
        &mut |_| Ref::none(),
    )
    .unwrap();
    assert_eq!(missing, Variant::Content(Content::none()));
}

#[test]
fn numbers_are_read_from_whichever_type_blender_left() {
    let float = Type::FLOAT64;
    for raw in [
        Raw::Double(2.0),
        Raw::Int(2),
        Raw::Text("2".to_owned()),
        Raw::Text(" 2.0 ".to_owned()),
    ] {
        assert_eq!(decoded(&raw, &float).unwrap(), Variant::Float64(2.0));
    }
    let int = Type::parse("Int32").unwrap();
    assert_eq!(decoded(&Raw::Double(3.0), &int).unwrap(), Variant::Int32(3));
    assert!(decoded(&Raw::Double(3.5), &int).is_err());
    assert!(decoded(&Raw::Text("three".to_owned()), &int).is_err());
    assert!(decoded(&Raw::Vector([1.0, 2.0, 3.0]), &float).is_err());
    let vector = Type::VECTOR3;
    assert_eq!(
        decoded(&Raw::Text("1 2 3".to_owned()), &vector).unwrap(),
        Variant::Vector3(Vector3::new(1.0, 2.0, 3.0))
    );
    assert!(decoded(&Raw::Text("1 2".to_owned()), &vector).is_err());
    assert!(decoded(&Raw::Double(1.0), &vector).is_err());
    // Text that looks like a number is still text for a string.
    assert_eq!(
        decoded(&Raw::Text("12".to_owned()), &Type::STRING).unwrap(),
        Variant::String("12".to_owned())
    );
    assert!(decoded(&Raw::Int(12), &Type::STRING).is_err());
}

#[test]
fn a_bool_is_zero_or_one() {
    for (raw, value) in [
        (Raw::Int(0), false),
        (Raw::Int(1), true),
        (Raw::Double(1.0), true),
        (Raw::Text("true".to_owned()), true),
        (Raw::Text("false".to_owned()), false),
        (Raw::Text("0".to_owned()), false),
    ] {
        assert_eq!(decoded(&raw, &Type::BOOL).unwrap(), Variant::Bool(value));
    }
    assert!(decoded(&Raw::Int(2), &Type::BOOL).is_err());
    assert!(decoded(&Raw::Text("yes".to_owned()), &Type::BOOL).is_err());
}

#[test]
fn whole_numbers_keep_to_their_bounds() {
    let int32 = Type::parse("Int32").unwrap();
    assert_eq!(
        decoded(&Raw::Int(i64::from(i32::MAX)), &int32).unwrap(),
        Variant::Int32(i32::MAX)
    );
    assert!(decoded(&Raw::Int(i64::from(i32::MAX) + 1), &int32).is_err());
    assert!(decoded(&Raw::Int(i64::from(i32::MIN) - 1), &int32).is_err());
    let int16 = Type::parse("Vector3int16").unwrap();
    assert!(decoded(&Raw::Vector([32_768.0, 0.0, 0.0]), &int16).is_err());
    assert!(decoded(&Raw::Vector([0.5, 0.0, 0.0]), &int16).is_err());
    let int2 = Type::parse("Vector2int16").unwrap();
    assert!(decoded(&Raw::Text("-32769 0".to_owned()), &int2).is_err());
    let udim = Type::parse("UDim").unwrap();
    assert!(decoded(&Raw::Text("0.5 2147483648".to_owned()), &udim).is_err());
    let brick = Type::parse("BrickColor").unwrap();
    assert!(decoded(&Raw::Int(-1), &brick).is_err());
    assert!(decoded(&Raw::Int(65_536), &brick).is_err());
    let colour = Type::parse("Color3uint8").unwrap();
    assert!(decoded(&Raw::Vector([1.1, 0.0, 0.0]), &colour).is_err());
    assert!(decoded(&Raw::Vector([-0.01, 0.0, 0.0]), &colour).is_err());
    assert_eq!(
        decoded(&Raw::Vector([1.0, 0.5, 0.0]), &colour).unwrap(),
        Variant::Color3uint8(Color3uint8::new(255, 128, 0))
    );
}

#[test]
fn a_brick_colour_reads_by_name_too() {
    let brick = Type::parse("BrickColor").unwrap();
    assert_eq!(
        decoded(&Raw::Text("Medium stone grey".to_owned()), &brick).unwrap(),
        Variant::BrickColor(BrickColor::from_number(194).unwrap())
    );
}

#[test]
fn physical_properties_of_an_older_file_have_their_acoustics_at_one() {
    let ty = Type::parse("PhysicalProperties").unwrap();
    assert_eq!(
        decoded(&Raw::Text("0.7 0.3 0.5 1 2".to_owned()), &ty).unwrap(),
        Variant::PhysicalProperties(PhysicalProperties::Custom(CustomPhysicalProperties::new(
            0.7, 0.3, 0.5, 1.0, 2.0, 1.0
        )))
    );
    assert!(decoded(&Raw::Text("0.7 0.3".to_owned()), &ty).is_err());
}

#[test]
fn a_sequence_has_whole_keypoints() {
    let ty = Type::parse("NumberSequence").unwrap();
    assert!(decoded(&Raw::Text("0 1 0 1".to_owned()), &ty).is_err());
    let ty = Type::parse("ColorSequence").unwrap();
    assert!(decoded(&Raw::Text("0 1 1 1".to_owned()), &ty).is_err());
}

#[test]
fn a_binary_string_is_base64() {
    assert_eq!(
        encoded(
            &Variant::BinaryString(BinaryString::from(b"Bob".to_vec())),
            None
        ),
        Custom::Text("Qm9i".to_owned())
    );
    assert!(decoded(&Raw::Text("not base64!".to_owned()), &Type::BINARY_STRING).is_err());
}

#[test]
fn a_type_holds_its_values() {
    assert!(Type::FLOAT64.holds(&Variant::Float64(1.0)));
    assert!(!Type::FLOAT64.holds(&Variant::Float32(1.0)));
    let material = Type::parse("Enum.Material").unwrap();
    assert!(material.holds(&Variant::Enum(Enum::from_u32(256))));
}

#[test]
fn special_numbers_have_names() {
    assert_eq!(f32_text(f32::NAN), "nan");
    assert_eq!(f32_text(f32::INFINITY), "inf");
    assert_eq!(f32_text(f32::NEG_INFINITY), "-inf");
    assert_eq!(f64_text(f64::NAN), "nan");
    assert_eq!(f64_text(0.1), "0.1");
    assert_eq!(f32_text(0.1), "0.1");
    assert_eq!(f64_text(-0.0), "-0");
}

#[test]
fn a_list_keeps_commas_spaces_and_semicolons() {
    let items = ["Fire, Ice", " spaced ", "a;b", "back\\slash", "", "plain"];
    let text = write_list(items);
    assert_eq!(read_list(&text), items);
    assert_eq!(read_list(""), Vec::<String>::new());
    assert_eq!(read_list("a, b,c"), ["a", " b", "c"]);

    let rows = vec![
        vec!["Name".to_owned(), "String".to_owned(), "a; b, c".to_owned()],
        vec!["Value".to_owned(), "Float64".to_owned(), "1".to_owned()],
    ];
    let text = write_items(rows.iter().map(|row| row.iter()));
    assert_eq!(read_items(&text), rows);
    assert_eq!(read_items(""), Vec::<Vec<String>>::new());
}
