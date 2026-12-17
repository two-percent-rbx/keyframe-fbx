//! Lights and the camera, slice 7 of `docs/mapping.md`: a `PointLight`,
//! `SpotLight` or `SurfaceLight` as an FBX light and a `Camera` as an FBX
//! camera, each a `Model` of type `Light` or `Camera` with a `NodeAttribute`
//! of its class, and back. Where the node stands and which way its own axes
//! face is here; the generic layer carries every property on the node.

use super::{
    export::{object_name, p, properties},
    looks,
    math::{self, Frame, Mat3, Vec3},
    native,
    scene::{Attribute, Kind, Object},
    schema,
    writer::{Node, Value},
};
use log::warn;
use rbx_dom_weak::{
    Instance, WeakDom,
    types::{Ref, Variant},
};
use rbx_reflection::ReflectionDatabase;
use std::collections::HashMap;

/// What a light is, by its class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightKind {
    Point,
    Spot,
    /// An area of a part's face: written as a spot at the face's centre.
    Surface,
}

/// The kind of light an instance is, `None` for any other class.
pub fn light_kind(database: &ReflectionDatabase, class: &str) -> Option<LightKind> {
    if schema::is_a(database, class, "PointLight") {
        Some(LightKind::Point)
    } else if schema::is_a(database, class, "SpotLight") {
        Some(LightKind::Spot)
    } else if schema::is_a(database, class, "SurfaceLight") {
        Some(LightKind::Surface)
    } else {
        None
    }
}

pub fn is_camera(database: &ReflectionDatabase, class: &str) -> bool {
    schema::is_a(database, class, "Camera")
}

/// `Enum.NormalId`: Right, Top, Back, Left, Bottom, Front.
const FRONT: u32 = 5;

/// A face's outward normal, in its part's space.
pub fn face_normal(face: u32) -> Vec3 {
    match face {
        0 => [1.0, 0.0, 0.0],
        1 => [0.0, 1.0, 0.0],
        2 => [0.0, 0.0, 1.0],
        3 => [-1.0, 0.0, 0.0],
        4 => [0.0, -1.0, 0.0],
        _ => [0.0, 0.0, -1.0],
    }
}

/// The turn that takes an FBX light's own axes to the axes of the part it
/// shines out of: FBX lights shine down their -Y, so this takes -Y to the
/// face's normal.
fn face_turn(face: u32) -> Mat3 {
    let columns = match face {
        0 => [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        1 => [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]],
        2 => [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
        3 => [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        4 => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        _ => [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
    };
    math::from_columns(columns)
}

/// Where a light's node stands, and its own axes, in Roblox's world, from
/// the frame of the instance it is in: a light has no place of its own
/// (`docs/mapping.md`, Lights). A `SurfaceLight` in a part is at the middle
/// of its face, whose extent along the face's normal is read off `size`.
pub fn light_frame(parent: &Frame, kind: LightKind, face: u32, size: Option<[f32; 3]>) -> Frame {
    match kind {
        LightKind::Point => *parent,
        LightKind::Spot => Frame {
            rotation: math::mul(&parent.rotation, &face_turn(face)),
            position: parent.position,
        },
        LightKind::Surface => {
            let normal = face_normal(face);
            let extent = size.map_or(0.0, |size| {
                normal
                    .iter()
                    .zip(size)
                    .map(|(component, size)| component.abs() * f64::from(size))
                    .sum::<f64>()
            });
            let centre = math::scale(&normal, extent / 2.0);
            Frame {
                rotation: math::mul(&parent.rotation, &face_turn(face)),
                position: math::add(&parent.position, &math::mul_vec(&parent.rotation, &centre)),
            }
        }
    }
}

/// The face a direction, in a part's space, is nearest, and whether it is
/// along that face's normal to within noise.
pub fn nearest_face(direction: &Vec3) -> (u32, bool) {
    let Some(unit) = math::normalize3(direction) else {
        return (FRONT, true);
    };
    let (axis, value) = unit
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .map(|(axis, value)| (axis, *value))
        .unwrap();
    let face = match (axis, value >= 0.0) {
        (0, true) => 0,
        (1, true) => 1,
        (2, true) => 2,
        (0, false) => 3,
        (1, false) => 4,
        _ => 5,
    };
    (face, value.abs() >= (0.001f64).cos())
}

/// The turn from a camera's own axes in the file, which looks down +X with
/// +Y up, to a Roblox camera's, which looks down -Z with +Y up: the file's
/// own axes are `CFrame` times this.
pub const CAMERA_AXES: Mat3 = [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]];

/// Millimetres to inches, as Blender's exporter and importer convert a
/// sensor.
const INCHES_PER_MILLIMETRE: f64 = 0.039_370_078_7;
/// The sensor's height, so that a `FocalLength` of `FieldOfView` is what
/// Blender's `angle_y` calls the field of view.
const SENSOR_HEIGHT: f64 = 24.0;
/// The sensor's width against its height, so that Blender's default 16 by 9
/// render fits the sensor's width to the render's wider side and its height
/// to the other.
const SENSOR_ASPECT: f64 = 16.0 / 9.0;
const NEAR_PLANE: f64 = 0.1;
const FAR_PLANE: f64 = 1000.0;
/// The widest and narrowest `FieldOfView` Roblox keeps.
const FIELD_OF_VIEW: (f64, f64) = (1.0, 120.0);
/// `Enum.FieldOfViewMode.Vertical`.
pub const VERTICAL: u32 = 0;
/// What Blender's exporter leaves out of a light or a camera because it
/// equals its own defaults, which a file's definitions don't hold (they
/// are the camera's, even for a light): a light's white colour, `Intensity`
/// of 100 and shadows, and a camera's lens and sensor height.
const BLENDER_FOCAL_LENGTH: f64 = 34.893_276_216_726_28;
const BLENDER_FILM_HEIGHT: f64 = 0.612;
/// The narrowest and widest spot cone Blender keeps, in degrees.
const SPOT_ANGLE: (f64, f64) = (1.0, 180.0);

fn default_of(database: &ReflectionDatabase, class: &str, name: &str) -> Option<Variant> {
    looks::default_of(database, class, name)
}

fn value_of(database: &ReflectionDatabase, instance: &Instance, name: &str) -> Option<Variant> {
    instance
        .properties
        .get(&name.into())
        .cloned()
        .or_else(|| default_of(database, &instance.class, name))
}

/// An enum property's value, or its default.
pub fn enum_of(database: &ReflectionDatabase, instance: &Instance, name: &str) -> u32 {
    match value_of(database, instance, name) {
        Some(Variant::Enum(value)) => value.to_u32(),
        _ => 0,
    }
}

fn is_true(database: &ReflectionDatabase, instance: &Instance, name: &str) -> bool {
    matches!(
        value_of(database, instance, name),
        Some(Variant::Bool(true))
    )
}

/// The face a light shines out of: `Front` for a light that has none.
pub fn face_of(database: &ReflectionDatabase, instance: &Instance) -> u32 {
    match value_of(database, instance, "Face") {
        Some(Variant::Enum(value)) => value.to_u32(),
        _ => FRONT,
    }
}

/// A light's values as the FBX holds them.
pub struct Light {
    pub kind: LightKind,
    /// Linear, as Blender holds a light's colour.
    pub colour: Vec3,
    /// An FBX `Intensity`: `Brightness` times 100.
    pub intensity: f64,
    pub is_shadowed: bool,
    /// The whole cone, in degrees.
    pub angle: f64,
}

/// A light's cone as FBX holds it: what Blender keeps of `Angle`.
pub fn cone(angle: f64) -> f64 {
    angle.clamp(SPOT_ANGLE.0, SPOT_ANGLE.1)
}

pub fn light(database: &ReflectionDatabase, instance: &Instance, kind: LightKind) -> Light {
    let class = &instance.class;
    Light {
        kind,
        colour: looks::colour_of(
            database,
            class,
            instance.properties.get(&"Color".into()),
            "Color",
        )
        .map(looks::linear),
        intensity: looks::number_of(
            database,
            class,
            instance.properties.get(&"Brightness".into()),
            "Brightness",
        ) * 100.0,
        is_shadowed: is_true(database, instance, "Shadows"),
        angle: cone(looks::number_of(
            database,
            class,
            instance.properties.get(&"Angle".into()),
            "Angle",
        )),
    }
}

fn number(name: &str, kind: &str, label: &str, flags: &str, value: f64) -> Node {
    p(name, kind, label, flags, vec![Value::F64(value)])
}

fn colour(name: &str, value: &Vec3) -> Node {
    p(
        name,
        "Color",
        "",
        "A",
        value.iter().map(|&channel| Value::F64(channel)).collect(),
    )
}

fn enumeration(name: &str, value: i32) -> Node {
    p(name, "enum", "", "", vec![Value::I32(value)])
}

fn flag(name: &str, value: bool) -> Node {
    p(name, "bool", "", "", vec![Value::I32(i32::from(value))])
}

/// The `NodeAttribute` of a light, as Blender writes one.
pub fn light_attribute(id: i64, name: &str, light: &Light) -> Node {
    let is_cone = light.kind != LightKind::Point;
    let mut list = vec![
        enumeration("LightType", if is_cone { 2 } else { 0 }),
        flag("CastLight", true),
        colour("Color", &light.colour),
        number("Intensity", "Number", "", "A", light.intensity),
        enumeration("DecayType", 2),
        number("DecayStart", "double", "Number", "", 25.0),
        flag("CastShadows", light.is_shadowed),
        colour("ShadowColor", &[0.0; 3]),
    ];
    if is_cone {
        list.push(number("OuterAngle", "double", "Number", "", light.angle));
        list.push(number("InnerAngle", "double", "Number", "", light.angle));
    }
    Node::new(
        "NodeAttribute",
        vec![
            id.into(),
            object_name(name, "NodeAttribute"),
            "Light".into(),
        ],
    )
    .with(Node::new("TypeFlags", vec!["Light".into()]))
    .with(Node::new("GeometryVersion", vec![124i32.into()]))
    .with(properties(list))
}

/// A camera's lens in millimetres for a vertical field of view in degrees.
fn focal_length(field_of_view: f64) -> f64 {
    let field_of_view = field_of_view.clamp(FIELD_OF_VIEW.0, FIELD_OF_VIEW.1);
    SENSOR_HEIGHT / (2.0 * (field_of_view.to_radians() / 2.0).tan())
}

/// The vertical field of view in degrees of a lens in millimetres on a
/// sensor of the height `film_height`, in inches.
fn field_of_view(focal_length: f64, film_height: f64) -> f64 {
    let height = film_height / INCHES_PER_MILLIMETRE;
    2.0 * (height / (2.0 * focal_length)).atan().to_degrees()
}

/// The `NodeAttribute` of a camera of the vertical field of view
/// `field_of_view` in degrees, with the properties Blender reads and, for
/// other readers, the field of view itself.
pub fn camera_attribute(id: i64, name: &str, field_of_view: f64) -> Node {
    let lens = focal_length(field_of_view);
    let height = SENSOR_HEIGHT * INCHES_PER_MILLIMETRE;
    let width = height * SENSOR_ASPECT;
    let across = 2.0
        * (width / INCHES_PER_MILLIMETRE / (2.0 * lens))
            .atan()
            .to_degrees();
    let list = vec![
        p("Position", "Vector", "", "A", vec![Value::F64(0.0); 3]),
        p(
            "UpVector",
            "Vector",
            "",
            "A",
            vec![Value::F64(0.0), Value::F64(1.0), Value::F64(0.0)],
        ),
        p(
            "InterestPosition",
            "Vector",
            "",
            "A",
            vec![Value::F64(1.0), Value::F64(0.0), Value::F64(0.0)],
        ),
        number("FilmWidth", "double", "Number", "", width),
        number("FilmHeight", "double", "Number", "", height),
        number("FilmAspectRatio", "double", "Number", "", SENSOR_ASPECT),
        number("FilmOffsetX", "double", "Number", "", 0.0),
        number("FilmOffsetY", "double", "Number", "", 0.0),
        enumeration("ApertureMode", 3),
        enumeration("GateFit", 2),
        number("FieldOfView", "FieldOfView", "", "A", across),
        number("FieldOfViewX", "FieldOfViewX", "", "A", across),
        number("FieldOfViewY", "FieldOfViewY", "", "A", field_of_view),
        number("FocalLength", "double", "Number", "", lens),
        flag("UseDepthOfField", false),
        enumeration("CameraProjectionType", 0),
        number("NearPlane", "double", "Number", "", NEAR_PLANE),
        number("FarPlane", "double", "Number", "", FAR_PLANE),
    ];
    Node::new(
        "NodeAttribute",
        vec![
            id.into(),
            object_name(name, "NodeAttribute"),
            "Camera".into(),
        ],
    )
    .with(Node::new("TypeFlags", vec!["Camera".into()]))
    .with(Node::new("GeometryVersion", vec![124i32.into()]))
    .with(properties(list))
}

/// A camera's vertical field of view in degrees as the instance holds it,
/// and whether the lens is worked out from something else: a
/// `FieldOfViewMode` of `Diagonal` or `MaxAxis`.
pub fn camera_view(database: &ReflectionDatabase, instance: &Instance) -> (f64, bool) {
    let view = looks::number_of(
        database,
        &instance.class,
        instance.properties.get(&"FieldOfView".into()),
        "FieldOfView",
    );
    (
        view,
        enum_of(database, instance, "FieldOfViewMode") != VERTICAL,
    )
}

/// What the reader knows of the file for the lights' and cameras' pass.
pub struct ReadLights<'a, 'b> {
    pub objects: &'a [Object<'b>],
    pub classes: &'a [Option<String>],
    pub referents: &'a HashMap<usize, Ref>,
    /// Each node's place in Roblox's world, a light's with its own axes.
    pub worlds: &'a [Frame],
    /// Each instance's parent, by node.
    pub parents: &'a HashMap<usize, Option<usize>>,
}

/// The first number of a light's or camera's attribute of the class, as a
/// custom property's raw value for a node it would be.
fn attribute_of<'a>(object: &'a Object, class: &str) -> Option<&'a Attribute> {
    object
        .attribute
        .as_ref()
        .filter(|attribute| attribute.class == class)
}

/// Reads each light's and camera's attribute into its instance where it
/// disagrees with the generic value (`docs/mapping.md`, Conflicts): a
/// light's `Color`, `Brightness`, `Shadows`, `Angle` and `Face`, a camera's
/// `FieldOfView`. A camera's `CFrame` is its node's, read with the places.
pub fn read(scene: &ReadLights, dom: &mut WeakDom, database: &ReflectionDatabase) {
    for (node, object) in scene.objects.iter().enumerate() {
        let (Some(&referent), Some(class)) =
            (scene.referents.get(&node), scene.classes[node].as_deref())
        else {
            continue;
        };
        if object.kind != Kind::Other {
            continue;
        }
        if let Some(kind) = light_kind(database, class)
            && let Some(attribute) = attribute_of(object, "Light")
        {
            read_light(scene, node, attribute, kind, referent, dom, database);
        } else if is_camera(database, class)
            && let Some(attribute) = attribute_of(object, "Camera")
        {
            read_camera(attribute, referent, dom, database);
        }
    }
}

fn read_light(
    scene: &ReadLights,
    node: usize,
    attribute: &Attribute,
    kind: LightKind,
    referent: Ref,
    dom: &mut WeakDom,
    database: &ReflectionDatabase,
) {
    let Some(instance) = dom.get_by_ref(referent) else {
        return;
    };
    let name = instance.name.clone();
    let parent = scene.parents.get(&node).copied().flatten();
    let parent_instance = parent
        .and_then(|parent| scene.referents.get(&parent))
        .and_then(|&referent| dom.get_by_ref(referent));
    let size = parent_instance
        .filter(|parent| super::shapes::of(database, parent).is_some())
        .map(|parent| native::size(database, parent));
    let parent_frame = parent.map_or(Frame::IDENTITY, |parent| scene.worlds[parent]);
    let own = scene.worlds[node];
    let generic_face = face_of(database, instance);
    let mut face = generic_face;
    if kind != LightKind::Point {
        let direction = math::mul_vec(
            &math::transpose(&parent_frame.rotation),
            &math::mul_vec(&own.rotation, &[0.0, -1.0, 0.0]),
        );
        let (nearest, is_on_axis) = nearest_face(&direction);
        if !is_on_axis {
            warn!(
                "{name} points off the axes of the instance it is in, and Roblox aims a light only \
                 out of a face (aim one in an attachment by turning the attachment), so it shines \
                 out of the nearest face"
            );
        }
        if is_on_axis || nearest != generic_face {
            face = nearest;
        }
    }
    let expected = light_frame(&parent_frame, kind, face, size);
    let is_moved = expected
        .position
        .iter()
        .zip(&own.position)
        .any(|(a, b)| (a - b).abs() > 0.001);
    if is_moved {
        warn!(
            "{name} was moved in Blender, and a light has no place of its own, so it stays where \
             the instance it is in puts it"
        );
    }

    let Some(instance) = dom.get_by_ref_mut(referent) else {
        return;
    };
    let colour = attribute.numbers.get("Color");
    if let Some([r, g, b]) = colour.map_or(Some([1.0; 3]), |colour| colour[..].try_into().ok()) {
        looks::read_colour(database, instance, "Color", [r, g, b]);
    }
    {
        let native = attribute.number("Intensity").unwrap_or(100.0) / 100.0;
        let generic = looks::number_of(
            database,
            &instance.class,
            instance.properties.get(&"Brightness".into()),
            "Brightness",
        );
        if !native::agree_number(native, generic) {
            instance
                .properties
                .insert("Brightness".into(), Variant::Float32(native as f32));
        }
    }
    {
        let native = attribute.number("CastShadows").unwrap_or(1.0) != 0.0;
        if native != is_true(database, instance, "Shadows") {
            instance
                .properties
                .insert("Shadows".into(), Variant::Bool(native));
        }
    }
    if kind != LightKind::Point && attribute.number("LightType") == Some(2.0) {
        let outer = attribute.number("OuterAngle").unwrap_or(45.0);
        let generic = looks::number_of(
            database,
            &instance.class,
            instance.properties.get(&"Angle".into()),
            "Angle",
        );
        if !native::agree_number(outer, cone(generic)) {
            instance
                .properties
                .insert("Angle".into(), Variant::Float32(outer as f32));
        }
    }
    if kind != LightKind::Point && face != generic_face {
        instance.properties.insert(
            "Face".into(),
            Variant::Enum(rbx_dom_weak::types::Enum::from_u32(face)),
        );
    }
}

fn read_camera(
    attribute: &Attribute,
    referent: Ref,
    dom: &mut WeakDom,
    database: &ReflectionDatabase,
) {
    let Some(instance) = dom.get_by_ref_mut(referent) else {
        return;
    };
    let lens = attribute
        .number("FocalLength")
        .unwrap_or(BLENDER_FOCAL_LENGTH);
    let film = attribute
        .number("FilmHeight")
        .unwrap_or(BLENDER_FILM_HEIGHT);
    if lens <= 0.0 || film <= 0.0 {
        return;
    }
    let (generic, is_other_mode) = camera_view(database, instance);
    if is_other_mode {
        return;
    }
    let native = field_of_view(lens, film);
    let clamped = generic.clamp(FIELD_OF_VIEW.0, FIELD_OF_VIEW.1);
    if !native::agree_number(native, clamped) {
        instance
            .properties
            .insert("FieldOfView".into(), Variant::Float32(native as f32));
    }
}
