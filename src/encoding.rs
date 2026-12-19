//! The generic layer's encodings (`docs/mapping.md`, Encodings): each Roblox
//! value as one of the four custom property types Blender keeps through a
//! trip, `KString`, `int`, `double` and `Vector`, and back.

use super::{reader::Property, scene::UserProperty};
use anyhow::{Context, bail, ensure};
use log::warn;
use rbx_dom_weak::types::{
    Attributes, Axes, BinaryString, BrickColor, CFrame, Color3, Color3uint8, ColorSequence,
    ColorSequenceKeypoint, Content, ContentId, ContentType, CustomPhysicalProperties, Enum,
    EnumItem, Faces, Font, FontStyle, FontWeight, MaterialColors, Matrix3, NetAssetRef,
    NumberRange, NumberSequence, NumberSequenceKeypoint, PhysicalProperties, Ray, Rect, Ref,
    Region3, Region3int16, SecurityCapabilities, SharedString, Tags, UDim, UDim2, UniqueId,
    Variant, VariantType, Vector2, Vector2int16, Vector3, Vector3int16,
};
use rbx_reflection::{DataType, ReflectionDatabase};

/// A custom property's value as the generic layer writes it.
#[derive(Debug, Clone, PartialEq)]
pub enum Custom {
    Text(String),
    Int(i32),
    Double(f64),
    Vector([f64; 3]),
}

impl Custom {
    /// The value as text, for a field of a list such as `roblox_attributes`.
    pub fn into_text(self) -> String {
        match self {
            Custom::Text(text) => text,
            Custom::Int(value) => value.to_string(),
            Custom::Double(value) => f64_text(value),
            Custom::Vector(values) => values.map(f64_text).join(" "),
        }
    }
}

/// A custom property's value as read: from the FBX, as whichever of its
/// types it has, or from a field of a list, as text.
#[derive(Debug, Clone, PartialEq)]
pub enum Raw {
    Text(String),
    Int(i64),
    Double(f64),
    Vector([f64; 3]),
}

impl Raw {
    /// A custom property's value, by its FBX type, or else by the values it
    /// holds. `None` for a value of none of the four types.
    pub fn of(property: &UserProperty) -> Option<Raw> {
        let values = property.values;
        let numbers = || -> Option<Vec<f64>> { values.iter().map(Property::as_f64).collect() };
        match property.kind.as_str() {
            "KString" => {
                let bytes = values.first()?.as_bytes()?;
                Some(Raw::Text(String::from_utf8_lossy(bytes).into_owned()))
            }
            "int" | "Integer" | "bool" | "Bool" | "enum" => values.first()?.as_i64().map(Raw::Int),
            "double" | "Number" | "Double" | "float" | "Float" => {
                values.first()?.as_f64().map(Raw::Double)
            }
            "Vector" | "Vector3D" | "Color" | "ColorRGB" => match numbers()?.as_slice() {
                [x, y, z] => Some(Raw::Vector([*x, *y, *z])),
                _ => None,
            },
            _ => match values {
                [value] => match value {
                    Property::String(bytes) | Property::Raw(bytes) => {
                        Some(Raw::Text(String::from_utf8_lossy(bytes).into_owned()))
                    }
                    Property::F32(_) | Property::F64(_) => value.as_f64().map(Raw::Double),
                    _ => value.as_i64().map(Raw::Int),
                },
                _ => match numbers()?.as_slice() {
                    [x, y, z] => Some(Raw::Vector([*x, *y, *z])),
                    _ => None,
                },
            },
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Raw::Text(_) => "text",
            Raw::Int(_) => "an int",
            Raw::Double(_) => "a double",
            Raw::Vector(_) => "a vector",
        }
    }

    pub fn text(&self) -> anyhow::Result<&str> {
        match self {
            Raw::Text(text) => Ok(text),
            other => bail!("is {}, not text", other.kind()),
        }
    }

    pub fn int(&self) -> anyhow::Result<i64> {
        match self {
            Raw::Int(value) => Ok(*value),
            Raw::Double(value) if value.fract() == 0.0 && value.abs() < 2f64.powi(63) => {
                Ok(*value as i64)
            }
            Raw::Text(text) => text
                .trim()
                .parse()
                .with_context(|| format!("{text:?} is not a whole number")),
            other => bail!("is {}, not a whole number", other.kind()),
        }
    }

    pub fn number(&self) -> anyhow::Result<f64> {
        match self {
            Raw::Int(value) => Ok(*value as f64),
            Raw::Double(value) => Ok(*value),
            Raw::Text(text) => parse_f64(text.trim()),
            other => bail!("is {}, not a number", other.kind()),
        }
    }

    pub fn vector(&self) -> anyhow::Result<[f64; 3]> {
        match self {
            Raw::Vector(values) => Ok(*values),
            Raw::Text(text) => {
                let values = f64s(text)?;
                match values[..] {
                    [x, y, z] => Ok([x, y, z]),
                    _ => bail!("{text:?} is not three numbers"),
                }
            }
            other => bail!("is {}, not three numbers", other.kind()),
        }
    }
}

/// A property's or an attribute's type: a variant's, or an enum's by name,
/// `None` where it isn't known.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Type {
    Value(TypeName),
    Enum(Option<String>),
}

/// A variant's type by the name the generic layer writes it as. A wrapper,
/// so that a type orders and compares by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TypeName(&'static str);

/// Every variant of `rbx_types` 3.1.0 but `Enum`, which is [`Type::Enum`],
/// by the name `docs/mapping.md` gives it.
const TYPES: &[(VariantType, &str)] = &[
    (VariantType::Axes, "Axes"),
    (VariantType::BinaryString, "BinaryString"),
    (VariantType::Bool, "Bool"),
    (VariantType::BrickColor, "BrickColor"),
    (VariantType::CFrame, "CFrame"),
    (VariantType::Color3, "Color3"),
    (VariantType::Color3uint8, "Color3uint8"),
    (VariantType::ColorSequence, "ColorSequence"),
    (VariantType::Content, "Content"),
    (VariantType::ContentId, "ContentId"),
    (VariantType::EnumItem, "EnumItem"),
    (VariantType::Faces, "Faces"),
    (VariantType::Float32, "Float32"),
    (VariantType::Float64, "Float64"),
    (VariantType::Int32, "Int32"),
    (VariantType::Int64, "Int64"),
    (VariantType::NumberRange, "NumberRange"),
    (VariantType::NumberSequence, "NumberSequence"),
    (VariantType::PhysicalProperties, "PhysicalProperties"),
    (VariantType::Ray, "Ray"),
    (VariantType::Rect, "Rect"),
    (VariantType::Ref, "Ref"),
    (VariantType::Region3, "Region3"),
    (VariantType::Region3int16, "Region3int16"),
    (VariantType::SharedString, "SharedString"),
    (VariantType::String, "String"),
    (VariantType::UDim, "UDim"),
    (VariantType::UDim2, "UDim2"),
    (VariantType::Vector2, "Vector2"),
    (VariantType::Vector2int16, "Vector2int16"),
    (VariantType::Vector3, "Vector3"),
    (VariantType::Vector3int16, "Vector3int16"),
    (VariantType::OptionalCFrame, "OptionalCFrame"),
    (VariantType::Tags, "Tags"),
    (VariantType::Attributes, "Attributes"),
    (VariantType::Font, "Font"),
    (VariantType::UniqueId, "UniqueId"),
    (VariantType::MaterialColors, "MaterialColors"),
    (VariantType::SecurityCapabilities, "SecurityCapabilities"),
    (VariantType::NetAssetRef, "NetAssetRef"),
];

impl Type {
    pub const BOOL: Type = Type::Value(TypeName("Bool"));
    pub const FLOAT64: Type = Type::Value(TypeName("Float64"));
    pub const STRING: Type = Type::Value(TypeName("String"));
    pub const BINARY_STRING: Type = Type::Value(TypeName("BinaryString"));
    pub const VECTOR3: Type = Type::Value(TypeName("Vector3"));
    pub const COLOR3: Type = Type::Value(TypeName("Color3"));

    /// The type of a variant type. An error for a variant after `rbx_types`
    /// 3.1.0, which the generic layer has no encoding for.
    pub fn of_variant(ty: VariantType) -> anyhow::Result<Type> {
        if ty == VariantType::Enum {
            return Ok(Type::Enum(None));
        }
        match TYPES.iter().find(|(variant, _)| *variant == ty) {
            Some((_, name)) => Ok(Type::Value(TypeName(name))),
            None => bail!("a {ty:?} value, which rbx-fbx has no encoding for"),
        }
    }

    pub fn of_data_type(data_type: &DataType) -> anyhow::Result<Type> {
        match data_type {
            DataType::Enum(name) => Ok(Type::Enum(Some((*name).to_owned()))),
            DataType::Value(ty) => Type::of_variant(*ty),
            _ => bail!("a type rbx-fbx doesn't know"),
        }
    }

    pub fn of_value(value: &Variant) -> anyhow::Result<Type> {
        Type::of_variant(value.ty())
    }

    /// The type by its name: a variant's (`CFrame`), `Enum` or `Enum.` and an
    /// enum's name (`Enum.Material`).
    pub fn parse(name: &str) -> Option<Type> {
        if name == "Enum" {
            return Some(Type::Enum(None));
        }
        if let Some(enum_name) = name.strip_prefix("Enum.") {
            return Some(Type::Enum(Some(enum_name.to_owned())));
        }
        TYPES
            .iter()
            .find(|(_, known)| *known == name)
            .map(|(_, known)| Type::Value(TypeName(known)))
    }

    pub fn name(&self) -> String {
        match self {
            Type::Value(TypeName(name)) => (*name).to_owned(),
            Type::Enum(None) => "Enum".to_owned(),
            Type::Enum(Some(name)) => format!("Enum.{name}"),
        }
    }

    fn variant(&self) -> VariantType {
        match self {
            Type::Value(TypeName(name)) => {
                TYPES
                    .iter()
                    .find(|(_, known)| known == name)
                    .expect("a type's name is one of TYPES")
                    .0
            }
            Type::Enum(_) => VariantType::Enum,
        }
    }

    /// Whether a value is of this type.
    pub fn holds(&self, value: &Variant) -> bool {
        value.ty() == self.variant()
    }
}

/// A number as the shortest decimal that reads back to it, `inf`, `-inf` or
/// `nan`.
pub fn f32_text(value: f32) -> String {
    if value.is_nan() {
        "nan".to_owned()
    } else {
        format!("{value}")
    }
}

pub fn f64_text(value: f64) -> String {
    if value.is_nan() {
        "nan".to_owned()
    } else {
        format!("{value}")
    }
}

fn parse_f64(text: &str) -> anyhow::Result<f64> {
    match text {
        "nan" | "NaN" => Ok(f64::NAN),
        "inf" => Ok(f64::INFINITY),
        "-inf" => Ok(f64::NEG_INFINITY),
        _ => text
            .parse()
            .with_context(|| format!("{text:?} is not a number")),
    }
}

fn parse_f32(text: &str) -> anyhow::Result<f32> {
    match text {
        "nan" | "NaN" => Ok(f32::NAN),
        "inf" => Ok(f32::INFINITY),
        "-inf" => Ok(f32::NEG_INFINITY),
        _ => text
            .parse()
            .with_context(|| format!("{text:?} is not a number")),
    }
}

fn f64s(text: &str) -> anyhow::Result<Vec<f64>> {
    text.split(' ')
        .filter(|part| !part.is_empty())
        .map(parse_f64)
        .collect()
}

/// Numbers split by spaces, exactly `count` of them, or a multiple of it
/// where `is_repeated`.
fn f32s(text: &str, count: usize, is_repeated: bool) -> anyhow::Result<Vec<f32>> {
    let values: Vec<f32> = text
        .split(' ')
        .filter(|part| !part.is_empty())
        .map(parse_f32)
        .collect::<anyhow::Result<_>>()?;
    let is_right = if is_repeated {
        values.len().is_multiple_of(count)
    } else {
        values.len() == count
    };
    ensure!(
        is_right,
        "{text:?} is {} numbers, not {}{count}",
        values.len(),
        if is_repeated { "a multiple of " } else { "" }
    );
    Ok(values)
}

fn whole<T: TryFrom<i64>>(text: &str, count: usize) -> anyhow::Result<Vec<T>> {
    let values: Vec<i64> = text
        .split(' ')
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.parse()
                .with_context(|| format!("{part:?} is not a whole number"))
        })
        .collect::<anyhow::Result<_>>()?;
    ensure!(
        values.len() == count,
        "{text:?} is {} numbers, not {count}",
        values.len()
    );
    values
        .into_iter()
        .map(|value| {
            T::try_from(value)
                .ok()
                .with_context(|| format!("{value} is past the type's bounds"))
        })
        .collect()
}

fn join(values: impl IntoIterator<Item = f32>) -> String {
    values
        .into_iter()
        .map(f32_text)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A field of a list, with `\`, `,` and `;` escaped.
pub fn escape(field: &str) -> String {
    let mut escaped = String::with_capacity(field.len());
    for char in field.chars() {
        if matches!(char, '\\' | ',' | ';') {
            escaped.push('\\');
        }
        escaped.push(char);
    }
    escaped
}

/// A field with its escapes undone.
pub fn unescape(field: &str) -> String {
    let mut text = String::with_capacity(field.len());
    let mut chars = field.chars();
    while let Some(char) = chars.next() {
        if char == '\\' {
            if let Some(next) = chars.next() {
                text.push(next);
            }
        } else {
            text.push(char);
        }
    }
    text
}

/// The text split at each `separator` that isn't escaped, the parts with
/// their escapes kept. Empty text is no parts.
pub fn split(text: &str, separator: char) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut parts = Vec::new();
    let mut start = 0;
    let mut is_escaped = false;
    for (index, char) in text.char_indices() {
        if is_escaped {
            is_escaped = false;
        } else if char == '\\' {
            is_escaped = true;
        } else if char == separator {
            parts.push(&text[start..index]);
            start = index + char.len_utf8();
        }
    }
    parts.push(&text[start..]);
    parts
}

/// A list of single fields (tags, axes), as `Enemy,Fire\, Ice`.
pub fn write_list<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> String {
    items
        .into_iter()
        .map(|item| escape(item.as_ref()))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn read_list(text: &str) -> Vec<String> {
    split(text, ',').into_iter().map(unescape).collect()
}

/// A list of items of fields, as `name;Type;value,name;Type;value`.
pub fn write_items<I, S>(items: impl IntoIterator<Item = I>) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    items
        .into_iter()
        .map(|fields| {
            fields
                .into_iter()
                .map(|field| escape(field.as_ref()))
                .collect::<Vec<_>>()
                .join(";")
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub fn read_items(text: &str) -> Vec<Vec<String>> {
    split(text, ',')
        .into_iter()
        .map(|item| split(item, ';').into_iter().map(unescape).collect())
        .collect()
}

fn base64(bytes: &[u8]) -> String {
    base64::encode(bytes)
}

fn from_base64(text: &str) -> anyhow::Result<Vec<u8>> {
    base64::decode(text).context("is not base64")
}

const AXES: [(Axes, &str); 3] = [(Axes::X, "X"), (Axes::Y, "Y"), (Axes::Z, "Z")];

const FACES: [(Faces, &str); 6] = [
    (Faces::RIGHT, "Right"),
    (Faces::TOP, "Top"),
    (Faces::BACK, "Back"),
    (Faces::LEFT, "Left"),
    (Faces::BOTTOM, "Bottom"),
    (Faces::FRONT, "Front"),
];

const WEIGHTS: [(FontWeight, &str); 9] = [
    (FontWeight::Thin, "Thin"),
    (FontWeight::ExtraLight, "ExtraLight"),
    (FontWeight::Light, "Light"),
    (FontWeight::Regular, "Regular"),
    (FontWeight::Medium, "Medium"),
    (FontWeight::SemiBold, "SemiBold"),
    (FontWeight::Bold, "Bold"),
    (FontWeight::ExtraBold, "ExtraBold"),
    (FontWeight::Heavy, "Heavy"),
];

const STYLES: [(FontStyle, &str); 2] =
    [(FontStyle::Normal, "Normal"), (FontStyle::Italic, "Italic")];

fn cframe_text(cframe: &CFrame) -> String {
    let rows = [
        &cframe.orientation.x,
        &cframe.orientation.y,
        &cframe.orientation.z,
    ];
    join(
        [cframe.position.x, cframe.position.y, cframe.position.z]
            .into_iter()
            .chain(rows.iter().flat_map(|row| [row.x, row.y, row.z])),
    )
}

/// How far a stored rotation's rows may be from unit and square, which
/// float32 noise puts them, and still be one.
const ROTATION_NOISE: f32 = 1e-5;

fn read_cframe(text: &str) -> anyhow::Result<CFrame> {
    let values = f32s(text, 12, false)?;
    let vector = |at: usize| Vector3::new(values[at], values[at + 1], values[at + 2]);
    let cframe = CFrame::new(vector(0), Matrix3::new(vector(3), vector(6), vector(9)));
    let rows = [vector(3), vector(6), vector(9)];
    let dot = |a: &Vector3, b: &Vector3| a.x * b.x + a.y * b.y + a.z * b.z;
    let is_rotation = (0..3).all(|row| {
        (0..3).all(|other| {
            let expected = if row == other { 1.0 } else { 0.0 };
            (dot(&rows[row], &rows[other]) - expected).abs() <= ROTATION_NOISE
        })
    });
    if !is_rotation {
        warn!("The CFrame {text:?} turns by a matrix that isn't a rotation");
    }
    Ok(cframe)
}

fn font_text(font: &Font) -> anyhow::Result<String> {
    let weight = WEIGHTS
        .iter()
        .find(|(weight, _)| *weight == font.weight)
        .map(|(_, name)| *name)
        .context("a font weight rbx-fbx doesn't know")?;
    let style = STYLES
        .iter()
        .find(|(style, _)| *style == font.style)
        .map(|(_, name)| *name)
        .context("a font style rbx-fbx doesn't know")?;
    let mut fields = vec![font.family.as_str(), weight, style];
    if let Some(face) = &font.cached_face_id {
        fields.push(face);
    }
    Ok(fields.into_iter().map(escape).collect::<Vec<_>>().join(";"))
}

fn read_font(text: &str) -> anyhow::Result<Font> {
    let fields: Vec<String> = split(text, ';').into_iter().map(unescape).collect();
    let (family, weight, style, face) = match &fields[..] {
        [family, weight, style] => (family, weight, style, None),
        [family, weight, style, face] => (family, weight, style, Some(face.clone())),
        _ => bail!("{text:?} is not family;weight;style or family;weight;style;cachedFaceId"),
    };
    let weight = WEIGHTS
        .iter()
        .find(|(_, name)| name == weight)
        .map(|(weight, _)| *weight)
        .with_context(|| format!("{weight:?} is no font weight"))?;
    let style = STYLES
        .iter()
        .find(|(_, name)| name == style)
        .map(|(style, _)| *style)
        .with_context(|| format!("{style:?} is no font style"))?;
    let mut font = Font::new(family, weight, style);
    font.cached_face_id = face;
    Ok(font)
}

/// The name of an enum's item of `value`, the first by name where several
/// share it.
fn item_name<'a>(database: &'a ReflectionDatabase, enum_name: &str, value: u32) -> Option<&'a str> {
    database
        .enums
        .get(enum_name)?
        .items
        .iter()
        .filter(|(_, item)| **item == value)
        .map(|(name, _)| *name)
        .min()
}

fn item_value(database: &ReflectionDatabase, enum_name: &str, item: &str) -> anyhow::Result<u32> {
    let descriptor = database
        .enums
        .get(enum_name)
        .with_context(|| format!("the database has no Enum.{enum_name}"))?;
    descriptor
        .items
        .get(item)
        .copied()
        .with_context(|| format!("Enum.{enum_name} has no item {item:?}"))
}

/// A value as a custom property. `enum_name` names the enum of an `Enum`,
/// and `refs` writes a Ref.
pub fn encode(
    value: &Variant,
    enum_name: Option<&str>,
    database: &ReflectionDatabase,
    refs: &dyn Fn(Ref) -> String,
) -> anyhow::Result<Custom> {
    let text = |text: String| Ok(Custom::Text(text));
    match value {
        Variant::Axes(axes) => text(write_list(
            AXES.iter()
                .filter(|(axis, _)| axes.contains(*axis))
                .map(|(_, name)| *name),
        )),
        Variant::BinaryString(bytes) => text(base64(bytes.as_ref())),
        Variant::Bool(value) => Ok(Custom::Int(i32::from(*value))),
        Variant::BrickColor(colour) => Ok(Custom::Int(i32::from(*colour as u16))),
        Variant::CFrame(cframe) => text(cframe_text(cframe)),
        Variant::Color3(colour) => Ok(Custom::Vector(
            [colour.r, colour.g, colour.b].map(f64::from),
        )),
        Variant::Color3uint8(colour) => Ok(Custom::Vector(
            [colour.r, colour.g, colour.b].map(|channel| f64::from(channel) / 255.0),
        )),
        Variant::ColorSequence(sequence) => {
            text(join(sequence.keypoints.iter().flat_map(|keypoint| {
                [
                    keypoint.time,
                    keypoint.color.r,
                    keypoint.color.g,
                    keypoint.color.b,
                    0.0,
                ]
            })))
        }
        Variant::Content(content) => text(match content.value() {
            ContentType::None => String::new(),
            ContentType::Uri(uri) => uri.clone(),
            ContentType::Object(referent) => format!("ref:{}", refs(*referent)),
            _ => bail!("a Content of a kind rbx-fbx doesn't know"),
        }),
        Variant::ContentId(id) => text(id.as_str().to_owned()),
        Variant::Enum(value) => {
            let value = value.to_u32();
            text(
                enum_name
                    .and_then(|name| item_name(database, name, value))
                    .map_or_else(|| value.to_string(), str::to_owned),
            )
        }
        Variant::EnumItem(item) => text(match item_name(database, &item.ty, item.value) {
            Some(name) => format!("{}.{name}", item.ty),
            None => format!("{}.{}", item.ty, item.value),
        }),
        Variant::Faces(faces) => text(write_list(
            FACES
                .iter()
                .filter(|(face, _)| faces.contains(*face))
                .map(|(_, name)| *name),
        )),
        Variant::Float32(value) => Ok(Custom::Double(f64::from(*value))),
        Variant::Float64(value) => Ok(Custom::Double(*value)),
        Variant::Int32(value) => Ok(Custom::Int(*value)),
        Variant::Int64(value) => text(value.to_string()),
        Variant::NumberRange(range) => text(join([range.min, range.max])),
        Variant::NumberSequence(sequence) => {
            text(join(sequence.keypoints.iter().flat_map(|keypoint| {
                [keypoint.time, keypoint.value, keypoint.envelope]
            })))
        }
        Variant::PhysicalProperties(properties) => text(match properties {
            PhysicalProperties::Default => "Default".to_owned(),
            PhysicalProperties::Custom(custom) => join([
                custom.density(),
                custom.friction(),
                custom.elasticity(),
                custom.friction_weight(),
                custom.elasticity_weight(),
                custom.acoustic_absorption(),
            ]),
        }),
        Variant::Ray(ray) => text(join([
            ray.origin.x,
            ray.origin.y,
            ray.origin.z,
            ray.direction.x,
            ray.direction.y,
            ray.direction.z,
        ])),
        Variant::Rect(rect) => text(join([rect.min.x, rect.min.y, rect.max.x, rect.max.y])),
        Variant::Ref(referent) => text(if referent.is_none() {
            String::new()
        } else {
            refs(*referent)
        }),
        Variant::Region3(region) => text(join([
            region.min.x,
            region.min.y,
            region.min.z,
            region.max.x,
            region.max.y,
            region.max.z,
        ])),
        Variant::Region3int16(region) => text(
            [
                region.min.x,
                region.min.y,
                region.min.z,
                region.max.x,
                region.max.y,
                region.max.z,
            ]
            .map(|value| value.to_string())
            .join(" "),
        ),
        Variant::SharedString(shared) => text(base64(shared.data())),
        Variant::String(string) => text(string.clone()),
        Variant::UDim(udim) => text(format!("{} {}", f32_text(udim.scale), udim.offset)),
        Variant::UDim2(udim) => text(format!(
            "{} {} {} {}",
            f32_text(udim.x.scale),
            udim.x.offset,
            f32_text(udim.y.scale),
            udim.y.offset
        )),
        Variant::Vector2(vector) => text(join([vector.x, vector.y])),
        Variant::Vector2int16(vector) => text(format!("{} {}", vector.x, vector.y)),
        Variant::Vector3(vector) => Ok(Custom::Vector(
            [vector.x, vector.y, vector.z].map(f64::from),
        )),
        Variant::Vector3int16(vector) => Ok(Custom::Vector(
            [vector.x, vector.y, vector.z].map(f64::from),
        )),
        Variant::OptionalCFrame(cframe) => {
            text(cframe.as_ref().map_or_else(String::new, cframe_text))
        }
        Variant::Tags(tags) => text(write_list(tags.iter())),
        Variant::Attributes(attributes) => {
            let mut bytes = Vec::new();
            attributes
                .to_writer(&mut bytes)
                .context("Failed to write the attributes")?;
            text(base64(&bytes))
        }
        Variant::Font(font) => text(font_text(font)?),
        Variant::UniqueId(id) => text(id.to_string()),
        Variant::MaterialColors(colours) => text(base64(&colours.encode())),
        Variant::SecurityCapabilities(capabilities) => text(capabilities.bits().to_string()),
        Variant::NetAssetRef(asset) => text(base64(asset.data())),
        other => bail!(
            "a {:?} value, which rbx-fbx has no encoding for",
            other.ty()
        ),
    }
}

/// A custom property's value as a value of `ty`. `refs` gives the instance a
/// Ref names, or none where it can't.
pub fn decode(
    raw: &Raw,
    ty: &Type,
    database: &ReflectionDatabase,
    refs: &mut dyn FnMut(&str) -> Ref,
) -> anyhow::Result<Variant> {
    let enum_name = match ty {
        Type::Enum(name) => Some(name),
        Type::Value(_) => None,
    };
    if let Some(enum_name) = enum_name {
        let value = match raw {
            Raw::Text(text) => match text.trim().parse::<u32>() {
                Ok(value) => value,
                Err(_) => match enum_name {
                    Some(enum_name) => item_value(database, enum_name, text)?,
                    None => bail!("{text:?} is no enum value"),
                },
            },
            other => u32::try_from(other.int()?).context("is no enum value")?,
        };
        return Ok(Variant::Enum(Enum::from_u32(value)));
    }
    Ok(match ty.variant() {
        VariantType::Axes => {
            let mut bits = 0;
            for item in read_list(raw.text()?) {
                let (axis, _) = AXES
                    .iter()
                    .find(|(_, name)| *name == item)
                    .with_context(|| format!("{item:?} is no axis"))?;
                bits |= axis.bits();
            }
            Variant::Axes(Axes::from_bits(bits).context("Bad axes")?)
        }
        VariantType::BinaryString => {
            Variant::BinaryString(BinaryString::from(from_base64(raw.text()?)?))
        }
        VariantType::Bool => match raw {
            Raw::Text(text) if text == "true" => Variant::Bool(true),
            Raw::Text(text) if text == "false" => Variant::Bool(false),
            _ => match raw.number()? {
                0.0 => Variant::Bool(false),
                1.0 => Variant::Bool(true),
                other => bail!("{other} is not 0 or 1"),
            },
        },
        VariantType::BrickColor => {
            let colour = match raw {
                Raw::Text(text) => match text.trim().parse::<u16>() {
                    Ok(number) => BrickColor::from_number(number),
                    Err(_) => BrickColor::from_name(text),
                },
                other => u16::try_from(other.int()?)
                    .ok()
                    .and_then(BrickColor::from_number),
            };
            Variant::BrickColor(colour.context("is no BrickColor")?)
        }
        VariantType::CFrame => Variant::CFrame(read_cframe(raw.text()?)?),
        VariantType::Color3 => {
            let [r, g, b] = raw.vector()?.map(|value| value as f32);
            Variant::Color3(Color3::new(r, g, b))
        }
        VariantType::Color3uint8 => {
            let channels = raw.vector()?.map(|value| (value * 255.0).round());
            ensure!(
                channels.iter().all(|value| (0.0..=255.0).contains(value)),
                "{channels:?} is past 0 to 255"
            );
            let [r, g, b] = channels.map(|value| value as u8);
            Variant::Color3uint8(Color3uint8::new(r, g, b))
        }
        VariantType::ColorSequence => {
            let values = f32s(raw.text()?, 5, true)?;
            Variant::ColorSequence(ColorSequence {
                keypoints: values
                    .chunks(5)
                    .map(|keypoint| {
                        ColorSequenceKeypoint::new(
                            keypoint[0],
                            Color3::new(keypoint[1], keypoint[2], keypoint[3]),
                        )
                    })
                    .collect(),
            })
        }
        VariantType::Content => {
            let text = raw.text()?;
            Variant::Content(if text.is_empty() {
                Content::none()
            } else if let Some(reference) = text.strip_prefix("ref:") {
                let referent = refs(reference);
                if referent.is_none() {
                    Content::none()
                } else {
                    Content::from_referent(referent)
                }
            } else {
                Content::from_uri(text)
            })
        }
        VariantType::ContentId => Variant::ContentId(ContentId::from(raw.text()?.to_owned())),
        VariantType::EnumItem => {
            let text = raw.text()?;
            let (ty, item) = text
                .split_once('.')
                .with_context(|| format!("{text:?} is not Type.Item"))?;
            let value = match item.parse::<u32>() {
                Ok(value) => value,
                Err(_) => item_value(database, ty, item)?,
            };
            Variant::EnumItem(EnumItem {
                ty: ty.to_owned(),
                value,
            })
        }
        VariantType::Faces => {
            let mut bits = 0;
            for item in read_list(raw.text()?) {
                let (face, _) = FACES
                    .iter()
                    .find(|(_, name)| *name == item)
                    .with_context(|| format!("{item:?} is no face"))?;
                bits |= face.bits();
            }
            Variant::Faces(Faces::from_bits(bits).context("Bad faces")?)
        }
        VariantType::Float32 => Variant::Float32(raw.number()? as f32),
        VariantType::Float64 => Variant::Float64(raw.number()?),
        VariantType::Int32 => Variant::Int32(
            i32::try_from(raw.int()?).context("is past the bounds of a 32-bit integer")?,
        ),
        VariantType::Int64 => Variant::Int64(raw.int()?),
        VariantType::NumberRange => {
            let values = f32s(raw.text()?, 2, false)?;
            Variant::NumberRange(NumberRange::new(values[0], values[1]))
        }
        VariantType::NumberSequence => {
            let values = f32s(raw.text()?, 3, true)?;
            Variant::NumberSequence(NumberSequence {
                keypoints: values
                    .chunks(3)
                    .map(|keypoint| {
                        NumberSequenceKeypoint::new(keypoint[0], keypoint[1], keypoint[2])
                    })
                    .collect(),
            })
        }
        VariantType::PhysicalProperties => {
            let text = raw.text()?;
            if text == "Default" {
                Variant::PhysicalProperties(PhysicalProperties::Default)
            } else {
                let mut values = f32s(text, 1, true)?;
                // An older file's, before acousticAbsorption, which reads as 1.
                if values.len() == 5 {
                    values.push(1.0);
                }
                ensure!(
                    values.len() == 6,
                    "{text:?} is not Default, or five or six numbers"
                );
                Variant::PhysicalProperties(PhysicalProperties::Custom(
                    CustomPhysicalProperties::new(
                        values[0], values[1], values[2], values[3], values[4], values[5],
                    ),
                ))
            }
        }
        VariantType::Ray => {
            let values = f32s(raw.text()?, 6, false)?;
            Variant::Ray(Ray::new(
                Vector3::new(values[0], values[1], values[2]),
                Vector3::new(values[3], values[4], values[5]),
            ))
        }
        VariantType::Rect => {
            let values = f32s(raw.text()?, 4, false)?;
            Variant::Rect(Rect::new(
                Vector2::new(values[0], values[1]),
                Vector2::new(values[2], values[3]),
            ))
        }
        VariantType::Ref => {
            let text = raw.text()?;
            Variant::Ref(if text.is_empty() {
                Ref::none()
            } else {
                refs(text)
            })
        }
        VariantType::Region3 => {
            let values = f32s(raw.text()?, 6, false)?;
            Variant::Region3(Region3::new(
                Vector3::new(values[0], values[1], values[2]),
                Vector3::new(values[3], values[4], values[5]),
            ))
        }
        VariantType::Region3int16 => {
            let values: Vec<i16> = whole(raw.text()?, 6)?;
            Variant::Region3int16(Region3int16::new(
                Vector3int16::new(values[0], values[1], values[2]),
                Vector3int16::new(values[3], values[4], values[5]),
            ))
        }
        VariantType::SharedString => {
            Variant::SharedString(SharedString::new(from_base64(raw.text()?)?))
        }
        VariantType::String => Variant::String(raw.text()?.to_owned()),
        VariantType::UDim => {
            let text = raw.text()?;
            let parts: Vec<&str> = text.split(' ').filter(|part| !part.is_empty()).collect();
            let [scale, offset] = parts[..] else {
                bail!("{text:?} is not scale offset");
            };
            Variant::UDim(UDim::new(parse_f32(scale)?, whole(offset, 1)?[0]))
        }
        VariantType::UDim2 => {
            let text = raw.text()?;
            let parts: Vec<&str> = text.split(' ').filter(|part| !part.is_empty()).collect();
            let [x_scale, x_offset, y_scale, y_offset] = parts[..] else {
                bail!("{text:?} is not xScale xOffset yScale yOffset");
            };
            Variant::UDim2(UDim2::new(
                UDim::new(parse_f32(x_scale)?, whole(x_offset, 1)?[0]),
                UDim::new(parse_f32(y_scale)?, whole(y_offset, 1)?[0]),
            ))
        }
        VariantType::Vector2 => {
            let values = f32s(raw.text()?, 2, false)?;
            Variant::Vector2(Vector2::new(values[0], values[1]))
        }
        VariantType::Vector2int16 => {
            let values: Vec<i16> = whole(raw.text()?, 2)?;
            Variant::Vector2int16(Vector2int16::new(values[0], values[1]))
        }
        VariantType::Vector3 => {
            let [x, y, z] = raw.vector()?.map(|value| value as f32);
            Variant::Vector3(Vector3::new(x, y, z))
        }
        VariantType::Vector3int16 => {
            let values = raw.vector()?;
            let [x, y, z] = values.map(|value| {
                if value.fract() == 0.0
                    && (f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(&value)
                {
                    Some(value as i16)
                } else {
                    None
                }
            });
            match (x, y, z) {
                (Some(x), Some(y), Some(z)) => Variant::Vector3int16(Vector3int16::new(x, y, z)),
                _ => bail!("{values:?} is not three whole numbers of 16 bits"),
            }
        }
        VariantType::OptionalCFrame => {
            let text = raw.text()?;
            Variant::OptionalCFrame(if text.is_empty() {
                None
            } else {
                Some(read_cframe(text)?)
            })
        }
        VariantType::Tags => Variant::Tags(Tags::from(read_list(raw.text()?))),
        VariantType::Attributes => Variant::Attributes(
            Attributes::from_reader(from_base64(raw.text()?)?.as_slice())
                .context("is not attributes")?,
        ),
        VariantType::Font => Variant::Font(read_font(raw.text()?)?),
        VariantType::UniqueId => {
            let text = raw.text()?;
            Variant::UniqueId(
                text.parse::<UniqueId>()
                    .ok()
                    .with_context(|| format!("{text:?} is not 32 hex digits"))?,
            )
        }
        VariantType::MaterialColors => Variant::MaterialColors(
            MaterialColors::decode(&from_base64(raw.text()?)?)
                .ok()
                .context("is not the 69 bytes of a MaterialColors")?,
        ),
        VariantType::SecurityCapabilities => {
            let value = match raw {
                Raw::Text(text) => text
                    .trim()
                    .parse::<u64>()
                    .with_context(|| format!("{text:?} is not a whole number of 64 bits"))?,
                other => u64::try_from(other.int()?).context("is below 0")?,
            };
            Variant::SecurityCapabilities(SecurityCapabilities::from_bits(value))
        }
        VariantType::NetAssetRef => {
            Variant::NetAssetRef(NetAssetRef::new(from_base64(raw.text()?)?))
        }
        other => bail!("a {other:?} value, which rbx-fbx has no encoding for"),
    })
}
