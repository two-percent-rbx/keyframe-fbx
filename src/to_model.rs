//! Builds a Roblox model out of an FBX's meshes, armature and empties
//! (`docs/conversion.md`, Models): a MeshPart for each mesh, a Motor6D for
//! each bone that carries one, a Weld for each mesh that hangs from another
//! and an Attachment for each empty. The objects' custom properties set the
//! Roblox properties they're named after, and are attributes otherwise.

use super::{
    geometry,
    math::{self, Affine, Frame, Mat3, Vec3},
    mesh,
    reader::{self, Property},
    scene::{self, Kind, Object, UserProperty},
};
use anyhow::{Context, bail};
use log::warn;
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{Attributes, CFrame, Color3, Enum, Matrix3, Ref, Variant, VariantType, Vector3},
};
use rbx_reflection::{DataType, PropertyKind, PropertySerialization, PropertyTag, Scriptability};
use std::collections::BTreeMap;

/// A FBX unit is a centimetre times `UnitScaleFactor`, and a stud is a
/// Blender unit, a metre.
pub(super) const CENTIMETRES_PER_STUD: f64 = 100.0;
/// The smallest a part may be on each axis, as Roblox clamps it.
const MIN_SIZE: f64 = 0.001;
/// The properties the converter sets, which no custom property may.
const SET_BY_CONVERTER: &[&str] = &[
    "Name",
    "Parent",
    "Attributes",
    "Tags",
    "CFrame",
    "Size",
    "InitialSize",
    "MeshId",
    "MeshContent",
    "Part0",
    "Part1",
    "C0",
    "C1",
    "PrimaryPart",
    "WorldPivotData",
];
/// The string custom property that names the Roblox type of others.
const TYPES_PROPERTY: &str = "roblox_types";
/// The prefixes that name a custom property holding a bool, which Blender
/// writes as an integer.
pub(super) const BOOL_PREFIXES: [&str; 5] = ["is_", "has_", "can_", "should_", "was_"];
/// The suffixes that name a custom property holding a colour.
const COLOUR_SUFFIXES: [&str; 2] = ["_color", "_colour"];
/// Custom properties named so are the converter's settings, not attributes.
const RESERVED_PREFIX: &str = "roblox_";
pub(super) const HALF_TURN_Y: Mat3 = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
/// Blender's world in Roblox's: Blender's exporter turns it -90 degrees
/// about X into the file's, and `HALF_TURN_Y` turns that into Roblox's, so
/// Blender's `(x, y, z)` is Roblox's `(-x, z, y)`.
pub(super) const BLENDER_TO_ROBLOX: Mat3 = [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]];

pub struct Part {
    pub name: String,
    pub referent: Ref,
    pub mesh: Vec<u8>,
    pub size: [f32; 3],
}

pub struct Built {
    pub dom: WeakDom,
    pub root: Ref,
    pub parts: Vec<Part>,
}

/// What a part is joined to, and how.
enum Joint {
    /// A root part, joined to nothing.
    None,
    /// A Motor6D at the bone's rest frame, carrying the bone's attributes.
    Motor {
        part0: usize,
        bone: usize,
    },
    Weld {
        part0: usize,
    },
}

/// A mesh's triangles moved into its part's space, and where the part is.
pub(super) struct Shape {
    pub triangles: Vec<[mesh::Corner; 3]>,
    /// Each triangle's corners' points, by their place in the geometry's
    /// `Vertices`.
    pub points: Vec<[usize; 3]>,
    pub frame: Frame,
    pub size: Vec3,
    colour: Option<Vec3>,
}

/// The file's world in Roblox's: a half turn about Y, so that what faces
/// Blender's front view (-Y in Blender, +Z in the file) faces Roblox's front
/// (-Z), as Roblox's own FBX import has it; and its units in studs.
pub(super) fn to_roblox(world: &Affine, studs: f64) -> Affine {
    Affine {
        linear: math::mul(&HALF_TURN_Y, &world.linear).map(|row| row.map(|value| value * studs)),
        translation: math::scale(&math::mul_vec(&HALF_TURN_Y, &world.translation), studs),
    }
}

/// An object's frame in Roblox's space, scale left out, from its transform
/// there. A bone's axes are its own, as the animation conversion has them
/// (see Pose). Any other object's are Blender's object axes, Z up, taken to
/// Roblox's as its world is, so that an object Blender doesn't turn is a
/// part or attachment Roblox doesn't turn.
fn frame(object: &Object, world: &Affine) -> anyhow::Result<Frame> {
    let rotation = math::rotation_of(&world.linear)
        .with_context(|| format!("{} is scaled flat", object.name))?;
    Ok(Frame {
        rotation: if object.kind == Kind::Bone {
            rotation
        } else {
            math::mul(&rotation, &math::transpose(&BLENDER_TO_ROBLOX))
        },
        position: world.translation,
    })
}

pub(super) fn shape(object: &Object, world: &Affine) -> anyhow::Result<Option<Shape>> {
    let node = object.geometry.context("A mesh has no geometry")?;
    let geometry = geometry::read(node)?;
    if geometry.triangles.is_empty() {
        return Ok(None);
    }

    let frame = frame(object, world)?;
    let to_part = math::transpose(&frame.rotation);
    let linear = world.linear;
    let normal_matrix = math::mul(&to_part, &math::transpose(&math::inverse(&linear)));
    let is_mirrored = math::determinant(&linear) < 0.0;

    let mut triangles: Vec<[mesh::Corner; 3]> = geometry
        .triangles
        .iter()
        .map(|triangle| {
            let mut corners = triangle.map(|corner| {
                let world = math::add(&math::mul_vec(&linear, &corner.position), &frame.position);
                mesh::Corner {
                    position: math::mul_vec(&to_part, &math::sub(&world, &frame.position)),
                    normal: corner.normal.and_then(|normal| {
                        math::normalize3(&math::mul_vec(&normal_matrix, &normal))
                    }),
                    uv: corner.uv.unwrap_or([0.0, 0.0]),
                    colour: corner.colour.unwrap_or([1.0; 4]),
                }
            });
            if is_mirrored {
                corners.swap(1, 2);
            }
            corners
        })
        .collect();
    let points = geometry
        .triangles
        .iter()
        .map(|triangle| {
            let mut points = triangle.map(|corner| corner.vertex);
            if is_mirrored {
                points.swap(1, 2);
            }
            points
        })
        .collect();

    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for corner in triangles.iter().flatten() {
        for axis in 0..3 {
            low[axis] = low[axis].min(corner.position[axis]);
            high[axis] = high[axis].max(corner.position[axis]);
        }
    }
    let centre = math::scale(&math::add(&low, &high), 0.5);
    for corner in triangles.iter_mut().flatten() {
        corner.position = math::sub(&corner.position, &centre);
    }
    Ok(Some(Shape {
        triangles,
        points,
        frame: Frame {
            rotation: frame.rotation,
            position: math::add(&frame.position, &math::mul_vec(&frame.rotation, &centre)),
        },
        size: [0, 1, 2].map(|axis| (high[axis] - low[axis]).max(MIN_SIZE)),
        colour: object.colour,
    }))
}

pub(super) fn cframe(frame: &Frame) -> CFrame {
    let vector = |v: [f64; 3]| Vector3::new(v[0] as f32, v[1] as f32, v[2] as f32);
    CFrame::new(
        vector(frame.position),
        Matrix3 {
            x: vector(frame.rotation[0]),
            y: vector(frame.rotation[1]),
            z: vector(frame.rotation[2]),
        },
    )
}

/// The sRGB value Roblox's colours are of a linear one, as FBX holds a
/// material's.
fn srgb(linear: f64) -> f32 {
    let linear = linear.clamp(0.0, 1.0);
    let value = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    value as f32
}

/// Roblox's rule for an attribute's name.
pub(super) fn is_attribute_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with("RBX")
        && name
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || char == '_')
}

/// A `roblox_types` list, `name: Type` pairs split by commas.
fn read_types(properties: &[UserProperty]) -> anyhow::Result<BTreeMap<String, String>> {
    let Some(property) = properties
        .iter()
        .find(|property| property.name == TYPES_PROPERTY)
    else {
        return Ok(BTreeMap::new());
    };
    let text = property
        .values
        .first()
        .and_then(Property::as_bytes)
        .with_context(|| format!("{TYPES_PROPERTY} must be a string"))?;
    let mut types = BTreeMap::new();
    for entry in String::from_utf8_lossy(text)
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
    {
        let Some((name, kind)) = entry.split_once(':') else {
            bail!("{TYPES_PROPERTY}'s {entry:?} is not \"name: Type\"");
        };
        let (name, kind) = (name.trim(), kind.trim());
        if !["bool", "number", "string", "Vector3", "Color3"].contains(&kind) {
            bail!(
                "{TYPES_PROPERTY} gives {name} the type {kind:?}; the types are bool, number, \
                 string, Vector3 and Color3"
            );
        }
        if !properties.iter().any(|property| property.name == name) {
            bail!("{TYPES_PROPERTY} names {name}, which is no custom property here");
        }
        types.insert(name.to_owned(), kind.to_owned());
    }
    Ok(types)
}

/// A custom property's value read as each kind of Roblox value it can be.
struct Values<'a> {
    number: Option<f64>,
    text: Option<&'a [u8]>,
    vector: Option<[f32; 3]>,
}

fn values<'a>(property: &UserProperty<'a>) -> Values<'a> {
    let numbers: Option<Vec<f64>> = property.values.iter().map(Property::as_f64).collect();
    let numbers = numbers.filter(|numbers| !numbers.is_empty());
    Values {
        number: numbers
            .as_ref()
            .filter(|numbers| numbers.len() == 1)
            .map(|numbers| numbers[0]),
        text: match property.values {
            [value] => value.as_bytes(),
            _ => None,
        },
        vector: numbers
            .as_ref()
            .filter(|numbers| numbers.len() == 3)
            .map(|numbers| [numbers[0], numbers[1], numbers[2]].map(|value| value as f32)),
    }
}

fn bool_of(values: &Values) -> Option<bool> {
    match (values.number, values.text) {
        (Some(0.0), _) | (_, Some(b"false")) => Some(false),
        (Some(1.0), _) | (_, Some(b"true")) => Some(true),
        _ => None,
    }
}

/// Whether a custom property named `name` holds a bool, by the prefix that
/// names a question.
pub(super) fn is_bool_name(name: &str) -> bool {
    BOOL_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// Whether a custom property named `name` holds a colour.
pub(super) fn is_colour_name(name: &str) -> bool {
    COLOUR_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

/// A custom property's value as an attribute of the type `kind`, or else of
/// the type its name says, or else of the type its FBX type says. `None` for
/// a value no attribute holds.
fn attribute(property: &UserProperty, kind: Option<&str>) -> anyhow::Result<Option<Variant>> {
    let values = values(property);
    let integer = match property.values {
        [value] => value.as_i64(),
        _ => None,
    };
    let kind = match kind {
        Some(kind) => kind,
        None => match property.kind.as_str() {
            "bool" | "Bool" => "bool",
            "ColorRGB" | "Color" => "Color3",
            _ if integer.is_some() && is_bool_name(&property.name) => match integer {
                Some(0 | 1) => "bool",
                _ => bail!(
                    "{} is named as a bool but holds {}, not 0 or 1",
                    property.name,
                    integer.unwrap_or_default()
                ),
            },
            _ if values.vector.is_some() && is_colour_name(&property.name) => "Color3",
            _ if values.vector.is_some() => "Vector3",
            _ if values.number.is_some() => "number",
            _ if values.text.is_some() => "string",
            _ => return Ok(None),
        },
    };
    let value = match kind {
        "bool" => bool_of(&values).map(Variant::Bool),
        "number" => values.number.map(Variant::Float64),
        "string" => values
            .text
            .map(|text| Variant::String(String::from_utf8_lossy(text).into_owned())),
        "Vector3" => values
            .vector
            .map(|[x, y, z]| Variant::Vector3(Vector3::new(x, y, z))),
        "Color3" => values
            .vector
            .map(|[r, g, b]| Variant::Color3(Color3::new(r, g, b))),
        _ => unreachable!(),
    };
    match value {
        Some(value) => Ok(Some(value)),
        None => bail!(
            "{} is a {} and can't be a {kind}",
            property.name,
            property.kind
        ),
    }
}

/// The Roblox property of `class` named `name`, as reflection knows it: the
/// name it's written as and its type. `None` when the class has none.
fn roblox_property(
    class: &str,
    name: &str,
) -> anyhow::Result<Option<(&'static str, DataType<'static>)>> {
    let database = rbx_reflection_database::get_bundled();
    let Some(descriptor) = database.classes.get(class) else {
        return Ok(None);
    };
    let find = |name: &str| {
        database
            .superclasses_iter(descriptor)
            .find_map(|class| class.properties.get(name))
    };
    let Some(mut property) = find(name) else {
        return Ok(None);
    };
    let is_deprecated = property.tags.contains(&PropertyTag::Deprecated);
    if let PropertyKind::Alias { alias_for } = &property.kind
        && let Some(canonical) = find(alias_for)
    {
        property = canonical;
    }
    let is_written = matches!(
        &property.kind,
        PropertyKind::Canonical {
            serialization: PropertySerialization::Serializes
                | PropertySerialization::SerializesAs(_)
        }
    );
    if SET_BY_CONVERTER.contains(&name)
        || SET_BY_CONVERTER.contains(&property.name)
        || !is_written
        || !matches!(property.scriptability, Scriptability::ReadWrite)
    {
        bail!("{name} is a property of {class} that a custom property can't set");
    }
    if is_deprecated || property.tags.contains(&PropertyTag::Deprecated) {
        bail!("{name} is a deprecated property of {class}, which a custom property doesn't set");
    }
    Ok(Some((property.name, property.data_type.clone())))
}

/// A custom property's value as the Roblox property of type `data_type`.
fn property_value(property: &UserProperty, data_type: &DataType) -> anyhow::Result<Variant> {
    let values = values(property);
    let value = match data_type {
        DataType::Enum(name) => {
            let items = &rbx_reflection_database::get_bundled()
                .enums
                .get(name)
                .with_context(|| format!("Enum.{name} is not known"))?
                .items;
            let value = match (values.text, values.number) {
                (Some(text), _) => items.get(String::from_utf8_lossy(text).as_ref()).copied(),
                (None, Some(number)) => items
                    .values()
                    .copied()
                    .find(|&value| f64::from(value) == number),
                _ => None,
            };
            value.map(|value| Variant::Enum(Enum::from_u32(value)))
        }
        DataType::Value(VariantType::Bool) => bool_of(&values).map(Variant::Bool),
        DataType::Value(VariantType::Float32) => values.number.map(|n| Variant::Float32(n as f32)),
        DataType::Value(VariantType::Float64) => values.number.map(Variant::Float64),
        DataType::Value(VariantType::Int32) => values
            .number
            .filter(|n| n.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(n))
            .map(|n| Variant::Int32(n as i32)),
        // An f64 holds every integer up to 2^53 exactly, and i64's bounds
        // as f64 are -2^63 and 2^63, the last one past i64::MAX.
        DataType::Value(VariantType::Int64) => values
            .number
            .filter(|n| n.fract() == 0.0 && *n >= -(2f64.powi(63)) && *n < 2f64.powi(63))
            .map(|n| Variant::Int64(n as i64)),
        DataType::Value(VariantType::String) => values
            .text
            .map(|text| Variant::String(String::from_utf8_lossy(text).into_owned())),
        // A property's vector is a direction or a place, so it's turned into
        // Roblox's axes as the objects are.
        DataType::Value(VariantType::Vector3) => values.vector.map(|vector| {
            let [x, y, z] =
                math::mul_vec(&BLENDER_TO_ROBLOX, &vector.map(f64::from)).map(|value| value as f32);
            Variant::Vector3(Vector3::new(x, y, z))
        }),
        DataType::Value(VariantType::Color3) => values
            .vector
            .map(|[r, g, b]| Variant::Color3(Color3::new(r, g, b))),
        DataType::Value(other) => {
            bail!(
                "{} is a {other:?}, which a custom property can't set",
                property.name
            )
        }
        _ => bail!(
            "{}'s type can't be set from a custom property",
            property.name
        ),
    };
    let expected = match data_type {
        DataType::Enum(name) => format!("an Enum.{name} item's name"),
        DataType::Value(ty) => format!("a {ty:?}"),
        _ => "its type".to_owned(),
    };
    value.with_context(|| {
        format!(
            "{} is a {} and can't be {expected}",
            property.name, property.kind
        )
    })
}

/// A custom property's Roblox properties: the name each is written as and
/// its value.
type Properties = Vec<(&'static str, Variant)>;

/// An object's custom properties, read for an instance of `classes[0]`: a
/// property named after a Roblox property of one of `classes`, the first
/// that has it, sets it, and any other is an attribute.
fn settings(object: &Object, classes: &[&str]) -> anyhow::Result<(Vec<Properties>, Attributes)> {
    let failed = || format!("Failed to read {}'s custom properties", object.name);
    let mut properties = vec![Vec::new(); classes.len()];
    let mut attribute_properties = Vec::new();
    for property in &object.properties {
        if property.name.starts_with(RESERVED_PREFIX) {
            continue;
        }
        let mut found = None;
        for (index, class) in classes.iter().enumerate() {
            if let Some(roblox) = roblox_property(class, &property.name).with_context(failed)? {
                found = Some((index, roblox));
                break;
            }
        }
        match found {
            Some((index, (name, data_type))) => {
                let value = property_value(property, &data_type).with_context(failed)?;
                properties[index].push((name, value));
            }
            None => attribute_properties.push(property),
        }
    }
    let attributes = attributes(object, &attribute_properties).with_context(failed)?;
    Ok((properties, attributes))
}

/// Custom properties of an object as attributes, typed by its
/// `roblox_types`, else by their names (`is_` bools, `_color` colours), else
/// by their FBX types.
fn attributes(object: &Object, properties: &[&UserProperty]) -> anyhow::Result<Attributes> {
    let types = read_types(&object.properties)?;
    let mut attributes = Attributes::new();
    for property in properties {
        if !is_attribute_name(&property.name) {
            warn!(
                "{}'s custom property {:?} is no attribute name, so it's left out",
                object.name, property.name
            );
            continue;
        }
        match attribute(property, types.get(&property.name).map(String::as_str))? {
            Some(value) => {
                attributes.insert(property.name.clone(), value);
            }
            None => warn!(
                "{}'s custom property {} is a {}, which no attribute holds, so it's left out",
                object.name, property.name, property.kind
            ),
        }
    }
    Ok(attributes)
}

fn has_attributes(object: &Object) -> bool {
    object
        .properties
        .iter()
        .any(|property| !property.name.starts_with(RESERVED_PREFIX))
}

/// The objects as parts, joints and attachments.
struct Layout {
    /// The objects that are parts, by name.
    parts: Vec<usize>,
    /// The part of each object that is one, by its index in `parts`.
    part_index: BTreeMap<usize, usize>,
    /// Each object's children, by name.
    children: Vec<Vec<usize>>,
}

impl Layout {
    /// The part a bone carries: of the parts hanging straight from it, the
    /// one named after it, or else the first by name.
    fn bound(&self, objects: &[Object], bone: usize) -> Option<usize> {
        let parts = self.children[bone]
            .iter()
            .filter(|child| self.part_index.contains_key(child));
        parts
            .clone()
            .find(|&&child| objects[child].name == objects[bone].name)
            .or_else(|| parts.clone().next())
            .copied()
    }

    /// The part an object moves with: its own, its bone's, or the one of
    /// the nearest object above it that has one.
    fn part_of(&self, objects: &[Object], object: usize) -> Option<usize> {
        let mut at = Some(object);
        let mut depth = 0;
        while let Some(index) = at {
            if self.part_index.contains_key(&index) {
                return Some(index);
            }
            if objects[index].kind == Kind::Bone
                && let Some(part) = self.bound(objects, index)
            {
                return Some(part);
            }
            depth += 1;
            if depth > scene::MAX_DEPTH {
                return None;
            }
            at = objects[index].parent;
        }
        None
    }

    fn joint(&self, objects: &[Object], part: usize) -> Joint {
        let Some(parent) = objects[part].parent else {
            return Joint::None;
        };
        if objects[parent].kind == Kind::Bone && self.bound(objects, parent) == Some(part) {
            return match objects[parent]
                .parent
                .and_then(|above| self.part_of(objects, above))
            {
                Some(part0) => Joint::Motor {
                    part0,
                    bone: parent,
                },
                None => Joint::None,
            };
        }
        match self.part_of(objects, parent) {
            Some(part0) => Joint::Weld { part0 },
            None => Joint::None,
        }
    }
}

fn with_properties(builder: InstanceBuilder, properties: Properties) -> InstanceBuilder {
    properties
        .into_iter()
        .fold(builder, |builder, (name, value)| {
            builder.with_property(name, value)
        })
}

pub fn build(data: &[u8], name: &str) -> anyhow::Result<Built> {
    let nodes = reader::read(data).context("Failed to read the FBX")?;
    let scene = scene::read_objects(&nodes)?;
    let objects = &scene.objects;
    let studs = scene.unit_scale / CENTIMETRES_PER_STUD;
    let world = scene.world()?;
    for &index in &world.posed {
        warn!(
            "{} is posed in the FBX away from its BindPose; the model is built at the BindPose",
            objects[index].name
        );
    }
    let world: Vec<Affine> = world
        .rest
        .iter()
        .map(|world| to_roblox(world, studs))
        .collect();

    let mut by_name: Vec<usize> = (0..objects.len()).collect();
    by_name.sort_by(|a, b| objects[*a].name.cmp(&objects[*b].name));

    let mut shapes = BTreeMap::new();
    for &index in &by_name {
        let object = &objects[index];
        if object.kind != Kind::Mesh {
            continue;
        }
        if object.is_skinned {
            bail!(
                "The mesh {} is skinned to the armature by weights, which a model of rigid \
                 parts can't be; parent each mesh to its bone instead (Blender's Parent: Bone)",
                object.name
            );
        }
        match shape(object, &world[index])
            .with_context(|| format!("Failed to read the mesh {}", object.name))?
        {
            Some(shape) => {
                shapes.insert(index, shape);
            }
            None => warn!("{} has no faces, so it's no part", object.name),
        }
    }
    if shapes.is_empty() {
        bail!("FBX has no mesh with faces");
    }

    let parts: Vec<usize> = by_name
        .iter()
        .copied()
        .filter(|index| shapes.contains_key(index))
        .collect();
    // Case aside, as the mesh files are named after the parts in folders
    // that may not tell case apart.
    let mut names = BTreeMap::new();
    for &part in &parts {
        let name = &objects[part].name;
        if let Some(other) = names.insert(name.to_lowercase(), name) {
            bail!(
                "FBX has the meshes {other} and {name}, and a part is known by its name, case \
                 aside"
            );
        }
    }
    let mut children = vec![Vec::new(); objects.len()];
    for &index in &by_name {
        if let Some(parent) = objects[index].parent {
            children[parent].push(index);
        }
    }
    let layout = Layout {
        part_index: parts
            .iter()
            .enumerate()
            .map(|(position, &part)| (part, position))
            .collect(),
        parts,
        children,
    };

    for (index, object) in objects.iter().enumerate() {
        if object.kind == Kind::Bone
            && let Some(part) = layout.bound(objects, index)
            && objects[part].name != object.name
            && matches!(layout.joint(objects, part), Joint::Motor { .. })
        {
            warn!(
                "The bone {} carries the mesh {}, so its Motor6D moves {}, which an animation \
                 poses by the name {}",
                object.name, objects[part].name, objects[part].name, objects[part].name
            );
        }
    }

    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let mut model_attributes = Attributes::new();
    let mut model_properties = Properties::new();
    // A property of an empty at the top, such as the armature object, that a
    // Model has, such as Instance's Archivable, is the model's; one only a
    // MeshPart has is every part's unless the part sets its own.
    let mut part_defaults = Properties::new();
    for object in objects
        .iter()
        .filter(|object| object.parent.is_none() && object.kind == Kind::Null)
    {
        let (mut properties, attributes) = settings(object, &["Model", "MeshPart"])?;
        for (key, value) in attributes.iter() {
            model_attributes.insert(key.clone(), value.clone());
        }
        model_properties.append(&mut properties[0]);
        part_defaults.append(&mut properties[1]);
    }
    let root = dom.insert(
        dom.root_ref(),
        with_properties(
            InstanceBuilder::new("Model").with_name(name),
            model_properties,
        )
        .with_property("Attributes", model_attributes),
    );

    let mut built_parts = Vec::with_capacity(layout.parts.len());
    let mut referents = BTreeMap::new();
    for &index in &layout.parts {
        let object = &objects[index];
        let shape = &shapes[&index];
        let size = shape.size.map(|value| value as f32);
        let size_vector = Vector3::new(size[0], size[1], size[2]);
        let (mut properties, attributes) = settings(object, &["MeshPart"])?;
        let mut part = with_properties(InstanceBuilder::new("MeshPart"), part_defaults.clone());
        if let Some(colour) = shape.colour {
            let [r, g, b] = colour.map(srgb);
            part = part.with_property("Color", Color3::new(r, g, b));
        }
        let part = with_properties(part, properties.remove(0))
            .with_name(object.name.as_str())
            .with_property("CFrame", cframe(&shape.frame))
            .with_property("Size", size_vector)
            .with_property("InitialSize", size_vector)
            .with_property("Attributes", attributes);
        let referent = dom.insert(root, part);
        referents.insert(index, referent);
        built_parts.push(Part {
            name: object.name.clone(),
            referent,
            mesh: mesh::write(&shape.triangles),
            size,
        });
    }

    let mut primary = Vec::new();
    for &index in &layout.parts {
        let part1 = &shapes[&index];
        let (class, part0, joint_frame, (mut properties, attributes)) =
            match layout.joint(objects, index) {
                Joint::None => {
                    primary.push(index);
                    continue;
                }
                Joint::Motor { part0, bone } => {
                    let joint_frame = frame(&objects[bone], &world[bone])?;
                    let settings = settings(&objects[bone], &["Motor6D"])?;
                    ("Motor6D", part0, joint_frame, settings)
                }
                Joint::Weld { part0 } => (
                    "Weld",
                    part0,
                    part1.frame,
                    (vec![Properties::new()], Attributes::new()),
                ),
            };
        let frame0 = shapes[&part0].frame;
        dom.insert(
            referents[&index],
            with_properties(InstanceBuilder::new(class), properties.remove(0))
                .with_name(objects[index].name.as_str())
                .with_property("Part0", referents[&part0])
                .with_property("Part1", referents[&index])
                .with_property("C0", cframe(&frame0.inverse().mul(&joint_frame)))
                .with_property("C1", cframe(&part1.frame.inverse().mul(&joint_frame)))
                .with_property("Attributes", attributes),
        );
    }

    for (index, object) in objects.iter().enumerate() {
        let is_motor_bone = object.kind == Kind::Bone
            && layout.bound(objects, index).is_some_and(|part| {
                matches!(layout.joint(objects, part), Joint::Motor { bone, .. } if bone == index)
            });
        match object.kind {
            Kind::Null if object.parent.is_some() => {
                let part = object
                    .parent
                    .and_then(|parent| layout.part_of(objects, parent));
                let Some(part) = part else {
                    if has_attributes(object) {
                        warn!(
                            "{} hangs from no part, so it's no attachment and its custom \
                             properties are left out",
                            object.name
                        );
                    }
                    continue;
                };
                let attachment = frame(object, &world[index])?;
                let (mut properties, attributes) = settings(object, &["Attachment"])?;
                dom.insert(
                    referents[&part],
                    with_properties(InstanceBuilder::new("Attachment"), properties.remove(0))
                        .with_name(object.name.as_str())
                        .with_property(
                            "CFrame",
                            cframe(&shapes[&part].frame.inverse().mul(&attachment)),
                        )
                        .with_property("Attributes", attributes),
                );
            }
            Kind::Bone if !is_motor_bone && has_attributes(object) => warn!(
                "The bone {} carries no Motor6D, so its custom properties are left out",
                object.name
            ),
            _ => {}
        }
    }

    // Roblox's own import writes an identity pivot even when the PrimaryPart sits
    // elsewhere; a model with no pivot gets its bounding box centre instead.
    let model = dom.get_by_ref_mut(root).unwrap();
    model.properties.insert(
        "WorldPivotData".into(),
        Variant::OptionalCFrame(Some(CFrame::new(
            Vector3::new(0.0, 0.0, 0.0),
            Matrix3::identity(),
        ))),
    );
    if let [part] = primary[..] {
        model
            .properties
            .insert("PrimaryPart".into(), Variant::Ref(referents[&part]));
    }

    Ok(Built {
        dom,
        root,
        parts: built_parts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_written_as_srgb() {
        assert_eq!(srgb(0.0), 0.0);
        assert_eq!(srgb(1.0), 1.0);
        assert!((srgb(0.027_211_78) - 0.18).abs() < 1e-5);
        assert!((srgb(0.380_056_3) - 0.65).abs() < 1e-5);
    }

    #[test]
    fn a_vector_property_is_turned_into_roblox_axes() {
        let values = [Property::F64(1.0), Property::F64(2.0), Property::F64(3.0)];
        let property = UserProperty {
            name: "Axis".to_owned(),
            kind: "Vector".to_owned(),
            values: &values,
        };
        let value = property_value(&property, &DataType::Value(VariantType::Vector3)).unwrap();
        // Blender's (x, y, z) is Roblox's (-x, z, y).
        assert_eq!(value, Variant::Vector3(Vector3::new(-1.0, 3.0, 2.0)));
    }

    #[test]
    fn attribute_names_follow_roblox() {
        assert!(is_attribute_name("is_rigid"));
        assert!(!is_attribute_name("RBXThing"));
        assert!(!is_attribute_name("has space"));
        assert!(!is_attribute_name(""));
    }
}
