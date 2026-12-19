//! The generic layer of `docs/mapping.md`: every instance of a tree as an
//! FBX empty at its place, carrying its class, its name and every property
//! as custom properties, and back. Slice 1 of the mapping, which has no
//! native layer yet.

use super::{
    cages,
    cards::{self, Card},
    encoding::{self, Custom, Raw, Type},
    export::{self, model, model_template, object_name, p, properties, vector},
    face_rig, geometry, lights, looks,
    math::{self, Affine, Frame, Mat3, Vec3},
    mesh, mesh_file, model as model_file, names, native,
    scene::{Kind, Object, Objects},
    schema::{self, Known, Schema},
    shapes, skins, takes,
    to_model::{self, BLENDER_TO_ROBLOX, CENTIMETRES_PER_STUD, HALF_TURN_Y},
    tree::{AssetKey, Assets},
    unions,
    writer::{self, Node, Value},
};
use anyhow::{Context, bail, ensure};
use log::warn;
use rbx_dom_weak::{
    Instance, InstanceBuilder, Ustr, WeakDom,
    types::{Attributes, CFrame, Content, Ref, Tags, Variant},
};
use rbx_reflection::{PropertyMigration, ReflectionDatabase};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const CLASS: &str = "roblox_class";
pub const ID: &str = "roblox_id";
pub const NAME: &str = "roblox_name";
pub const PARENT: &str = "roblox_parent";
const ORDER: &str = "roblox_order";
const DATABASE: &str = "roblox_database";
const SCHEMA: &str = "roblox_schema";
const TAGS: &str = "roblox_tags";
const TYPES: &str = "roblox_types";
const ATTRIBUTES: &str = "roblox_attributes";
const PROPERTIES: &str = "roblox_properties";
pub const MESH_HASH: &str = "roblox_mesh_hash";
pub const PLACEHOLDER: &str = "roblox_placeholder";
pub const IDS: &str = "roblox_ids";
/// Custom properties named so are settings, never properties or attributes.
const SETTING_PREFIX: &str = "roblox_";
/// The longest custom property name Blender keeps.
const CUSTOM_NAME_LIMIT: usize = 63;
/// The ids an instance loses where it gives up its `roblox_id` to another.
const OWN_IDS: [&str; 2] = ["UniqueId", "HistoryId"];

/// The kinds of instance that have a place (`docs/mapping.md`, Places).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A part's or a `Camera`'s `CFrame`, in the world.
    Part,
    /// A `Model`'s `WorldPivotData`, in the world; none is the origin.
    Model,
    /// An `Attachment`'s or `Bone`'s `CFrame`, on its parent.
    Attachment,
}

pub fn place_of(database: &ReflectionDatabase, class: &str) -> Option<Place> {
    if schema::is_a(database, class, "BasePart") || schema::is_a(database, class, "Camera") {
        Some(Place::Part)
    } else if schema::is_a(database, class, "Model") {
        Some(Place::Model)
    } else if schema::is_a(database, class, "Attachment") {
        Some(Place::Attachment)
    } else {
        None
    }
}

fn is_part(database: &ReflectionDatabase, class: &str) -> bool {
    schema::is_a(database, class, "BasePart")
}

/// The frame a CFrame stands for: a position that isn't finite is the
/// origin, and a matrix that isn't a turn no turn.
pub fn sanitised(cframe: &CFrame) -> Frame {
    let frame = model_file::frame_of(cframe);
    let is_finite = |values: &[f64]| values.iter().all(|value| value.is_finite());
    let rotation =
        if is_finite(frame.rotation.as_flattened()) && math::determinant(&frame.rotation) > 0.0 {
            math::rotation_of(&frame.rotation).unwrap_or(math::IDENTITY)
        } else {
            math::IDENTITY
        };
    Frame {
        rotation,
        position: if is_finite(&frame.position) {
            frame.position
        } else {
            [0.0; 3]
        },
    }
}

/// An instance's place, in the world for a part or a model and on its
/// parent for an attachment, from its generic value.
pub fn generic_place(place: Place, value: Option<&Variant>) -> Frame {
    match (place, value) {
        (Place::Part | Place::Attachment, Some(Variant::CFrame(cframe))) => sanitised(cframe),
        (Place::Model, Some(Variant::OptionalCFrame(Some(cframe)))) => sanitised(cframe),
        _ => Frame::IDENTITY,
    }
}

/// A place in the world, an attachment's on its parent's world given.
/// Places are compared in the world, so that an attachment's is as noisy as
/// its part's.
fn in_world(place: Place, frame: &Frame, parent_world: &Frame) -> Frame {
    match place {
        Place::Attachment => parent_world.mul(frame),
        Place::Part | Place::Model => *frame,
    }
}

fn place_property(place: Place) -> &'static str {
    match place {
        Place::Part | Place::Attachment => "CFrame",
        Place::Model => "WorldPivotData",
    }
}

/// A frame in Roblox's world as the file's, which is Y up as Roblox's is but
/// turned half a turn about Y, and whose objects' own axes are `axes` of
/// the frame's: Blender's for a mesh or an empty, the frame's own for a bone
/// or a light, a camera's own for a camera (see `to_model`'s `frame`). A
/// stud is a unit of the file.
fn to_file(frame: &Frame, axes: &Mat3) -> Frame {
    Frame {
        rotation: math::mul(&HALF_TURN_Y, &math::mul(&frame.rotation, axes)),
        position: math::mul_vec(&HALF_TURN_Y, &frame.position),
    }
}

/// The turn from an object's frame in Roblox's world to its own axes in the
/// file, by what it is.
fn own_axes(kind: &native::Kind) -> Mat3 {
    match kind {
        native::Kind::Bone | native::Kind::Light(_) => math::IDENTITY,
        native::Kind::Camera => lights::CAMERA_AXES,
        _ => BLENDER_TO_ROBLOX,
    }
}

/// How noisy a place read from a file is: the largest coordinate of the
/// places of the FBX ancestors it was worked out through, as a place under
/// one far from the origin is as noisy as that one's, even near the origin
/// itself, and whether a bone is among them, as Blender rebuilds a bone from
/// its head, tail and roll in float32; and how far its turn may be off, in
/// radians, past `TURN_TOLERANCE`, from the turns of those ancestors and its
/// own near Blender's gimbal lock (see [`euler_noise`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct Noise {
    pub scale: f64,
    pub is_through_bone: bool,
    pub turn: f64,
}

impl Noise {
    /// The noise of a place worked out from both.
    pub fn and(self, other: Noise) -> Noise {
        Noise {
            scale: self.scale.max(other.scale),
            is_through_bone: self.is_through_bone || other.is_through_bone,
            turn: self.turn.max(other.turn),
        }
    }
}

/// Within how many radians two turns are one, away from gimbal lock.
const TURN_TOLERANCE: f64 = 0.000_005;

/// The most [`euler_noise`] allows: a turn edited by less than this near
/// gimbal lock is taken as noise.
const EULER_NOISE_LIMIT: f64 = 0.001;

/// How far, in radians, a node's turn may come back off through Blender,
/// which holds an object's turn as XYZ Euler angles in float32: near gimbal
/// lock, where its Y angle nears ±90 degrees and the cosine of it, `cy`, nears
/// 0, the X and Z angles it works out lose precision as float32's step over
/// `cy` (measured up to 1.6 steps over `cy`; four are allowed), up to
/// `EULER_NOISE_LIMIT`. Blender takes a `cy` under 16 steps as the lock
/// itself, whose angles keep their precision (`docs/mapping.md`, Conflicts).
pub fn euler_noise(local: &Mat3) -> f64 {
    let step = f64::from(f32::EPSILON);
    let length = math::length(&[local[0][0], local[1][0], local[2][0]]);
    if length <= 0.0 {
        return 0.0;
    }
    let cy = (local[0][0] * local[0][0] + local[1][0] * local[1][0]).sqrt() / length;
    if cy < 16.0 * step {
        return 0.0;
    }
    (4.0 * step / cy).min(EULER_NOISE_LIMIT)
}

/// The most [`bone_noise`] allows: a bone's rest turned by less than this
/// far from the origin is taken as noise.
const BONE_NOISE_LIMIT: f64 = 0.01;

/// How far, in radians, a bone's rest may come back turned through Blender,
/// which rebuilds the bone from its head and tail in float32, each rounded by
/// half a step: a float32 step at `scale`, the size of its place, over its
/// length, up to `BONE_NOISE_LIMIT`. A bone that isn't along its armature's
/// axes comes back turned so far from the origin (`docs/mapping.md`,
/// Conflicts).
fn bone_noise(scale: f64, length: f64) -> f64 {
    let scale = scale.abs() as f32;
    (f64::from(scale.next_up() - scale) / length).min(BONE_NOISE_LIMIT)
}

/// Each bone's length as Blender's importer makes it, by node: the mean
/// distance to the bones under it, or else its parent bone's length, or
/// else 1, and at least 0.01 (`import_fbx.py`'s `build_skeleton`). Other
/// nodes' are 1.
fn bone_lengths(objects: &[Object], worlds: &[Frame]) -> Vec<f64> {
    const LEAST: f64 = 0.01;
    let mut child_bones: Vec<Vec<usize>> = vec![Vec::new(); objects.len()];
    for (index, object) in objects.iter().enumerate() {
        if object.kind == Kind::Bone
            && let Some(parent) = object.parent
        {
            child_bones[parent].push(index);
        }
    }
    let mut lengths = vec![1.0; objects.len()];
    for index in parents_first(objects) {
        if objects[index].kind != Kind::Bone {
            continue;
        }
        let children = &child_bones[index];
        lengths[index] = if children.is_empty() {
            objects[index]
                .parent
                .filter(|&parent| objects[parent].kind == Kind::Bone)
                .map_or(1.0, |parent| lengths[parent])
        } else {
            children
                .iter()
                .map(|&child| {
                    math::length(&math::sub(&worlds[child].position, &worlds[index].position))
                })
                .sum::<f64>()
                / children.len() as f64
        }
        .max(LEAST);
    }
    lengths
}

/// The least distance in studs within which two coordinates are one, however
/// near zero they are: float32 steps shrink with the value, so at the origin
/// four of them are nothing, and Blender's noise isn't (`docs/mapping.md`,
/// Conflicts).
pub const NOISE_FLOOR: f64 = 0.000_01;

/// How far apart two places' coordinates may be and still be one: four
/// float32 steps at the size of the largest coordinate of the two, the
/// noise's scale counted among them, or sixteen where a bone is among their
/// ancestors, and at least `NOISE_FLOOR` (`docs/mapping.md`, Conflicts).
fn coordinate_tolerance(a: &Frame, b: &Frame, noise: Noise) -> f64 {
    let steps = if noise.is_through_bone { 16.0 } else { 4.0 };
    let largest =
        a.position
            .iter()
            .chain(&b.position)
            .fold(noise.scale.abs(), |largest, value| largest.max(value.abs())) as f32;
    (steps * f64::from(largest.next_up() - largest)).max(NOISE_FLOOR)
}

/// Whether two numbers read from a place are one within float32 noise: four
/// steps (sixteen through a bone) at the size of the largest of them and of
/// the noise's scale, so a number worked out far from the origin is allowed
/// the noise of the distance, and at least `NOISE_FLOOR`.
pub fn agree_near(a: f64, b: f64, noise: Noise) -> bool {
    let steps = if noise.is_through_bone { 16.0 } else { 4.0 };
    let largest = a.abs().max(b.abs()).max(noise.scale.abs()) as f32;
    (a - b).abs() <= (steps * f64::from(largest.next_up() - largest)).max(NOISE_FLOOR)
}

/// Whether two places' turns are one, within `TURN_TOLERANCE`, or the turn
/// noise where that is more.
fn is_same_turn(a: &Frame, b: &Frame, noise: Noise) -> bool {
    let turn = math::mul(&math::transpose(&a.rotation), &b.rotation);
    let sine = math::length(&[
        turn[2][1] - turn[1][2],
        turn[0][2] - turn[2][0],
        turn[1][0] - turn[0][1],
    ]) / 2.0;
    let cosine = (turn[0][0] + turn[1][1] + turn[2][2] - 1.0) / 2.0;
    sine.atan2(cosine).abs() <= TURN_TOLERANCE.max(noise.turn)
}

/// Whether two places are one within float32 noise: each coordinate within
/// `coordinate_tolerance` and their turns within `TURN_TOLERANCE`, or the
/// noise's turn near gimbal lock (`docs/mapping.md`, Conflicts).
pub fn agree_at(a: &Frame, b: &Frame, noise: Noise) -> bool {
    let tolerance = coordinate_tolerance(a, b, noise);
    a.position
        .iter()
        .zip(&b.position)
        .all(|(a, b)| (a - b).abs() <= tolerance)
        && is_same_turn(a, b, noise)
}

/// A place read from the FBX as a `CFrame`, where it disagrees with the
/// generic one, part by part: each coordinate of its position that agrees
/// with the generic value's, and its turn where that agrees, keep the
/// generic value exactly, and only what disagrees is `native`'s. A place
/// moved along one axis in Blender keeps the others as they were.
/// With no generic value, the place is `native`'s.
pub fn merged_cframe(generic: Option<&CFrame>, native: &Frame, noise: Noise) -> CFrame {
    let read = to_model::cframe(native);
    let Some(&stored) = generic else {
        return read;
    };
    let generic = sanitised(&stored);
    let tolerance = coordinate_tolerance(&generic, native, noise);
    let agrees: [bool; 3] = std::array::from_fn(|axis| {
        (generic.position[axis] - native.position[axis]).abs() <= tolerance
    });
    let pick = |axis: usize, stored: f32, read: f32| if agrees[axis] { stored } else { read };
    CFrame::new(
        rbx_dom_weak::types::Vector3::new(
            pick(0, stored.position.x, read.position.x),
            pick(1, stored.position.y, read.position.y),
            pick(2, stored.position.z, read.position.z),
        ),
        if is_same_turn(&generic, native, noise) {
            stored.orientation
        } else {
            read.orientation
        },
    )
}

/// An instance's path from the top of its DOM, as a Ref to an instance
/// outside the tree is written: from the `DataModel` (`docs/mapping.md`,
/// Refs).
pub fn path(dom: &WeakDom, referent: Ref) -> Option<String> {
    let escape = |name: &str| {
        let mut escaped = String::with_capacity(name.len());
        for char in name.chars() {
            if matches!(char, '\\' | '/' | '#') {
                escaped.push('\\');
            }
            escaped.push(char);
        }
        escaped
    };
    let mut segments = Vec::new();
    let mut at = referent;
    while at != dom.root_ref() {
        let instance = dom.get_by_ref(at)?;
        let parent = dom.get_by_ref(instance.parent())?;
        let namesakes: Vec<Ref> = parent
            .children()
            .iter()
            .copied()
            .filter(|&child| {
                dom.get_by_ref(child)
                    .is_some_and(|c| c.name == instance.name)
            })
            .collect();
        let mut segment = escape(&instance.name);
        if namesakes.len() > 1 {
            let place = namesakes.iter().position(|&child| child == at).unwrap_or(0);
            segment.push_str(&format!("#{}", place + 1));
        }
        segments.push(segment);
        at = instance.parent();
    }
    segments.reverse();
    Some(format!("/{}", segments.join("/")))
}

/// The type the rules for a custom property with no `roblox_types` entry
/// read an attribute as, from its value and its name.
fn inferred_type(name: &str, raw: &Raw) -> anyhow::Result<Type> {
    Ok(match raw {
        Raw::Int(value) if to_model::is_bool_name(name) => match value {
            0 | 1 => Type::BOOL,
            other => bail!("is named as a bool but holds {other}, not 0 or 1"),
        },
        Raw::Int(_) | Raw::Double(_) => Type::FLOAT64,
        Raw::Vector(_) if to_model::is_colour_name(name) => Type::COLOR3,
        Raw::Vector(_) => Type::VECTOR3,
        Raw::Text(_) => Type::BINARY_STRING,
    })
}

/// A type in `roblox_types` or `roblox_attributes`: a variant's name, or one
/// of the names `to-model` takes.
fn attribute_type(name: &str) -> Option<Type> {
    match name {
        "bool" => Some(Type::BOOL),
        "number" => Some(Type::FLOAT64),
        "string" => Some(Type::STRING),
        _ => Type::parse(name),
    }
}

/// An attribute's custom property, and its type where the rules for an
/// untyped one would read it as another (`docs/mapping.md`, Attributes).
fn attribute_custom(
    name: &str,
    value: &Variant,
    database: &ReflectionDatabase,
) -> anyhow::Result<(Custom, Option<Type>)> {
    let ty = Type::of_value(value)?;
    if let Variant::BinaryString(bytes) = value {
        // Untyped text reads as the BinaryString of its bytes, as a file
        // stores an attribute's string; other bytes are base64, typed.
        return Ok(match std::str::from_utf8(bytes.as_ref()) {
            Ok(text) => (Custom::Text(text.to_owned()), None),
            Err(_) => (
                encoding::encode(value, None, database, &|_| String::new())?,
                Some(ty),
            ),
        });
    }
    let custom = encoding::encode(value, None, database, &|_| String::new())?;
    let raw = match &custom {
        Custom::Text(text) => Raw::Text(text.clone()),
        Custom::Int(value) => Raw::Int(i64::from(*value)),
        Custom::Double(value) => Raw::Double(*value),
        Custom::Vector(values) => Raw::Vector(*values),
    };
    let inferred = inferred_type(name, &raw).ok();
    let entry = (inferred.as_ref() != Some(&ty)).then_some(ty);
    Ok((custom, entry))
}

fn custom_property(name: &str, custom: Custom) -> Node {
    match custom {
        Custom::Text(text) => p(name, "KString", "", "A+U", vec![text.as_str().into()]),
        Custom::Int(value) => p(name, "int", "Integer", "A+U", vec![value.into()]),
        Custom::Double(value) => p(name, "double", "Number", "A+U", vec![value.into()]),
        Custom::Vector(values) => p(name, "Vector", "", "A+U", vector(&values)),
    }
}

/// An instance's properties as `rbx_binary` writes them: each one that
/// migrates to another taken there, where the instance has no value of that
/// one itself.
fn migrated(
    instance: &Instance,
    path: &str,
    database: &ReflectionDatabase,
) -> HashMap<Ustr, Variant> {
    let mut properties: HashMap<Ustr, Variant> = instance
        .properties
        .iter()
        .map(|(key, value)| (*key, value.clone()))
        .collect();
    let mut keys: Vec<Ustr> = properties.keys().copied().collect();
    keys.sort();
    for key in keys {
        let Known::Migrates(migration) = schema::lookup(database, &instance.class, &key) else {
            continue;
        };
        let value = properties.remove(&key).expect("the key is the instance's");
        match migration.perform(&value) {
            Ok(value) => {
                for &target in migration.new_property_names() {
                    properties
                        .entry(Ustr::from(target))
                        .or_insert_with(|| value.clone());
                }
            }
            Err(error) => warn!("{path}'s {key} is left out, as it couldn't be migrated: {error}"),
        }
    }
    properties
}

/// An instance of the tree, in the order of the writer's walk.
pub struct Walked {
    pub referent: Ref,
    pub parent: Option<usize>,
    /// Its place among its siblings, or among the roots for a root.
    pub order: usize,
    pub root: usize,
}

/// The FBX of the tree under `roots`, every instance an empty, written with
/// the reflection database `database`.
#[cfg(test)]
pub fn write(
    dom: &WeakDom,
    roots: &[Ref],
    database: &ReflectionDatabase,
) -> anyhow::Result<Vec<u8>> {
    write_with_assets(dom, roots, &Assets::new(), database)
}

/// The FBX of the tree, its native forms holding the assets the caller gave.
pub fn write_with_assets(
    dom: &WeakDom,
    roots: &[Ref],
    assets: &Assets,
    database: &ReflectionDatabase,
) -> anyhow::Result<Vec<u8>> {
    Ok(writer::write(&nodes_with_assets(
        dom, roots, assets, database,
    )?))
}

#[cfg(test)]
pub fn nodes(
    dom: &WeakDom,
    roots: &[Ref],
    database: &ReflectionDatabase,
) -> anyhow::Result<Vec<Node>> {
    nodes_with_assets(dom, roots, &Assets::new(), database)
}

/// A `MeshPart`'s mesh URI, empty for none.
pub fn mesh_uri(instance: &Instance) -> &str {
    match instance.properties.get(&Ustr::from("MeshContent")) {
        Some(Variant::Content(content)) => content.as_uri().unwrap_or_default(),
        _ => "",
    }
}

/// The instances of the tree under `roots`, in the writer's walk: roots by
/// order, each instance before its children, children in order.
pub fn walk(dom: &WeakDom, roots: &[Ref]) -> anyhow::Result<Vec<Walked>> {
    walk_leaving_out(dom, roots, &HashSet::new())
}

/// The walk, without what is under the instances `closed`: a take's
/// sequence, which its empty stores whole.
fn walk_leaving_out(
    dom: &WeakDom,
    roots: &[Ref],
    closed: &HashSet<Ref>,
) -> anyhow::Result<Vec<Walked>> {
    let mut walked: Vec<Walked> = Vec::new();
    let mut seen: HashSet<Ref> = HashSet::new();
    for (root_index, &root) in roots.iter().enumerate() {
        let mut stack = vec![(root, None, root_index)];
        while let Some((referent, parent, order)) = stack.pop() {
            let instance = dom
                .get_by_ref(referent)
                .context("A root to export isn't in the tree")?;
            if !seen.insert(referent) {
                bail!(
                    "{} is under another root to export, so it would be exported twice",
                    instance.name
                );
            }
            let index = walked.len();
            walked.push(Walked {
                referent,
                parent,
                order,
                root: root_index,
            });
            if closed.contains(&referent) {
                continue;
            }
            for (order, &child) in instance.children().iter().enumerate().rev() {
                stack.push((child, Some(index), order));
            }
        }
    }
    Ok(walked)
}

/// A mesh file the caller gave, read once, by its URI: `None` where it
/// can't be read, which is warned of once.
fn read_mesh_file(
    mesh_files: &mut HashMap<String, Option<mesh_file::Mesh>>,
    uri: &str,
    bytes: &[u8],
) -> Option<mesh_file::Mesh> {
    mesh_files
        .entry(uri.to_owned())
        .or_insert_with(|| match mesh_file::read(bytes) {
            Ok(file) => Some(file),
            Err(error) => {
                warn!(
                    "The mesh file given for {uri} can't be read, so a part or card that uses it \
                     is a placeholder box and a cage that uses it keeps its URI: {error:#}"
                );
                None
            }
        })
        .clone()
}

pub fn nodes_with_assets(
    dom: &WeakDom,
    roots: &[Ref],
    assets: &Assets,
    database: &ReflectionDatabase,
) -> anyhow::Result<Vec<Node>> {
    ensure!(!roots.is_empty(), "No instance to export");
    // Each mesh file the caller gave, read once, by its URI.
    let mut mesh_files: HashMap<String, Option<mesh_file::Mesh>> = HashMap::new();
    let mut used_assets: HashSet<&AssetKey> = HashSet::new();
    let walked = walk(dom, roots)?;
    // A take's sequence is stored on its empty, so what is under it has no
    // node.
    let (chosen, take_rate) = takes::choose(dom, &walked, database);
    let walked = if chosen.is_empty() {
        walked
    } else {
        let closed: HashSet<Ref> = chosen.iter().map(|chosen| chosen.referent).collect();
        walk_leaving_out(dom, roots, &closed)?
    };
    let index_of: HashMap<Ref, usize> = walked
        .iter()
        .enumerate()
        .map(|(index, walk)| (walk.referent, index))
        .collect();
    let instance = |index: usize| dom.get_by_ref(walked[index].referent).unwrap();
    let count = walked.len();
    let referents: Vec<Ref> = walked.iter().map(|walk| walk.referent).collect();
    let parents: Vec<Option<usize>> = walked.iter().map(|walk| walk.parent).collect();
    let plan = looks::plan(dom, &referents, &parents, database);
    // Each instance's properties as rbx_binary writes them.
    let migrated_properties: Vec<HashMap<Ustr, Variant>> = (0..count)
        .map(|index| migrated(instance(index), &instance(index).name, database))
        .collect();
    let colour_of = |index: usize, name: &str| {
        looks::colour_of(
            database,
            &instance(index).class,
            migrated_properties[index].get(&Ustr::from(name)),
            name,
        )
    };
    let number_of = |index: usize, name: &str| {
        looks::number_of(
            database,
            &instance(index).class,
            migrated_properties[index].get(&Ustr::from(name)),
            name,
        )
    };
    for &(index, why) in &plan.unworn {
        warn!(
            "{} is an empty with its images' URIs: {why}",
            instance(index).name
        );
    }
    for index in 0..count {
        let union = instance(index);
        if unions::is_union(database, &union.class)
            && let Some(why) = unions::why_none(union)
        {
            warn!("{} is an empty with every property, as {why}", union.name);
        }
    }
    // Each MeshPart's skinned mesh file, its skin read.
    let mut skinned: HashMap<usize, mesh_file::Mesh> = HashMap::new();
    for index in 0..count {
        let Some(made) = shapes::of(database, instance(index)) else {
            continue;
        };
        let uri = mesh_uri(instance(index));
        if !made.is_placeholder || uri.is_empty() {
            continue;
        }
        let Some(bytes) = assets.0.get(&AssetKey::Uri(uri.to_owned())) else {
            continue;
        };
        if let Some(file) = read_mesh_file(&mut mesh_files, uri, bytes)
            && file.skin.is_some()
        {
            skinned.insert(index, file);
        }
    }
    let mut layout = native::layout(dom, &referents, &parents, &plan, &skinned, database);
    // Each wrap's cages on its part, from the mesh files given: a mesh
    // under the wrap's node, at its origin on the part, the wrap's node
    // scaled with the part.
    let mut cage_meshes: HashMap<usize, cages::Written> = HashMap::new();
    let mut cages_held: HashMap<usize, Vec<(&str, String)>> = HashMap::new();
    let mut wrap_scalings: HashMap<usize, Vec3> = HashMap::new();
    for index in 0..count {
        let wrap_cages = cages::cages_of(database, &instance(index).class);
        if wrap_cages.is_empty() {
            continue;
        }
        let Some(part) =
            parents[index].filter(|&part| matches!(layout.nodes[part].kind, native::Kind::Mesh(_)))
        else {
            continue;
        };
        let path = &instance(index).name;
        let properties = &migrated_properties[index];
        let scale = cages::scale_of(Some(instance(part)));
        let has_children = layout.nodes.iter().any(|node| node.parent == Some(index));
        for cage in wrap_cages {
            let Some(uri) = cages::uri(|name| properties.get(&Ustr::from(name)), cage) else {
                continue;
            };
            let key = AssetKey::Uri(uri.clone());
            let Some((key, bytes)) = assets.0.get_key_value(&key) else {
                warn!(
                    "{path}'s {} keeps its URI ({uri}), as no mesh file was given for it",
                    cage.property
                );
                continue;
            };
            used_assets.insert(key);
            let Some(file) = read_mesh_file(&mut mesh_files, &uri, bytes) else {
                continue;
            };
            let Some(written) = cages::written(&file) else {
                warn!(
                    "{path}'s {} keeps its URI ({uri}), as its mesh file has no faces",
                    cage.property
                );
                continue;
            };
            let origin = cages::origin(properties.get(&Ustr::from(cage.origin)));
            layout.nodes.push(native::Node {
                kind: native::Kind::Cage(*cage),
                parent: Some(index),
                world: layout.nodes[part].world.mul(&origin),
                carries: None,
                name: Some(format!("{}{}", instance(part).name, cage.suffix)),
            });
            cage_meshes.insert(layout.nodes.len() - 1, written);
            cages_held
                .entry(index)
                .or_default()
                .push((cage.property, uri));
        }
        if !cages_held.contains_key(&index) || scale == [1.0; 3] {
            continue;
        }
        // A scale on the wrap's node would scale its children's places too.
        if has_children {
            warn!(
                "{path} has children of its own, so its cages are written at their files' size, \
                 not scaled with {}",
                instance(part).name
            );
        } else {
            wrap_scalings.insert(index, cages::scaling(scale));
        }
    }
    let face_bones = takes::add_face_bones(&mut layout, &chosen, &index_of);
    let layout = layout;
    let skin_of: HashMap<usize, &native::SkinLayout> =
        layout.skins.iter().map(|skin| (skin.part, skin)).collect();
    let take_list = takes::place(dom, &chosen, &walked, &layout, &face_bones);
    let take_of: HashMap<usize, &takes::Take> =
        take_list.iter().map(|take| (take.node, take)).collect();
    let all = layout.nodes.len();
    let is_bone = |node: usize| matches!(layout.nodes[node].kind, native::Kind::Bone);
    let is_material = |node: usize| matches!(layout.nodes[node].kind, native::Kind::Material);

    // A joint's bone is named after the part it carries, a container after
    // what it holds, and any other node after its instance.
    let node_names: Vec<String> = (0..all)
        .map(|node| {
            let named = match (&layout.nodes[node].name, layout.nodes[node].carries) {
                (Some(name), _) => name.as_str(),
                (None, Some(part)) => instance(part).name.as_str(),
                (None, None) => instance(node).name.as_str(),
            };
            names::node_name(named)
        })
        .collect();
    // Each head's face rig, from its mesh file's FACS data.
    let take_names: Vec<String> = take_list.iter().map(|take| take.name.clone()).collect();
    let rigs = face_rig::plan(
        &layout,
        &skinned,
        &|part| native::size(database, instance(part)),
        &node_names,
        &take_names,
    );
    let rig_of: HashMap<usize, &face_rig::RigOut> =
        rigs.iter().map(|rig| (rig.part, rig)).collect();

    // The materials: each SurfaceAppearance's and clothing's, at its node,
    // then each part's look and each card's.
    let mut materials: Vec<looks::MaterialOut> = Vec::new();
    let mut material_of: Vec<Option<usize>> = vec![None; all];
    let mut material_instance: Vec<Option<usize>> = Vec::new();
    let white = [1.0; 3];
    for node in (0..count).filter(|&node| is_material(node)) {
        let colour = match (
            &plan.forms[node],
            plan.surface_of.values().any(|&s| s == node),
        ) {
            (Some(looks::Form::Material { parts }), true) => colour_of(parts[0], "Color"),
            _ => white,
        };
        material_of[node] = Some(materials.len());
        material_instance.push(Some(node));
        materials.push(looks::MaterialOut {
            name: node_names[node].clone(),
            colour,
            transparency: 0.0,
            images: Vec::new(),
            customs: Vec::new(),
        });
    }
    let mut slots: Vec<Vec<usize>> = vec![Vec::new(); all];
    for node in 0..count {
        let made = match layout.nodes[node].kind {
            native::Kind::Mesh(_) => {
                if let Some(&surface) = plan.surface_of.get(&node)
                    && let Some(material) = material_of[surface]
                {
                    slots[node].push(material);
                    continue;
                }
                looks::MaterialOut {
                    name: node_names[node].clone(),
                    colour: colour_of(node, "Color"),
                    transparency: number_of(node, "Transparency"),
                    images: Vec::new(),
                    customs: Vec::new(),
                }
            }
            native::Kind::Card(card) => {
                let is_decal = card == Card::Face;
                looks::MaterialOut {
                    name: node_names[node].clone(),
                    colour: if is_decal {
                        colour_of(node, "Color3")
                    } else {
                        white
                    },
                    transparency: if is_decal {
                        number_of(node, "Transparency")
                    } else {
                        0.0
                    },
                    images: Vec::new(),
                    customs: Vec::new(),
                }
            }
            _ => continue,
        };
        material_of[node] = Some(materials.len());
        material_instance.push(None);
        slots[node].push(materials.len());
        materials.push(made);
    }
    // Clothing, in a slot of each body part it covers, the top layer's on
    // the faces.
    for node in (0..count).filter(|&node| is_material(node)) {
        if let Some(looks::Form::Material { parts }) = &plan.forms[node]
            && !plan.surface_of.values().any(|&s| s == node)
        {
            for &part in parts {
                slots[part].push(material_of[node].unwrap());
            }
        }
    }
    let face_slot: Vec<usize> = (0..all)
        .map(|node| {
            let classes: Vec<&str> = slots[node]
                .iter()
                .map(|&material| {
                    material_instance[material].map_or("", |owner| instance(owner).class.as_str())
                })
                .collect();
            looks::top_layer(database, &classes).unwrap_or(0)
        })
        .collect();

    // Blender's objects share one namespace, its materials another; bones
    // have their own.
    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for node in (0..all).filter(|&node| !is_bone(node) && !is_material(node)) {
        *name_counts.entry(node_names[node].as_str()).or_default() += 1;
    }
    let mut bone_name_counts: HashMap<&str, usize> = HashMap::new();
    for node in (0..all).filter(|&node| is_bone(node)) {
        *bone_name_counts
            .entry(node_names[node].as_str())
            .or_default() += 1;
    }
    let mut material_name_counts: HashMap<String, usize> = HashMap::new();
    for material in &materials {
        *material_name_counts
            .entry(material.name.clone())
            .or_default() += 1;
    }

    let refs = |referent: Ref| -> String {
        if let Some(&index) = index_of.get(&referent) {
            return format!("#{}", index + 1);
        }
        match path(dom, referent) {
            Some(path) => {
                warn!("A Ref names {path}, which is outside the tree");
                path
            }
            None => {
                warn!(
                    "A Ref names an instance that isn't in the tree's DOM, so it's written as none"
                );
                String::new()
            }
        }
    };

    // Each node's transform in the file on its parent's.
    let file_worlds: Vec<Frame> = layout
        .nodes
        .iter()
        .map(|layout_node| to_file(&layout_node.world, &own_axes(&layout_node.kind)))
        .collect();
    let locals: Vec<Frame> = layout
        .nodes
        .iter()
        .enumerate()
        .map(|(node, layout_node)| {
            let parent = layout_node
                .parent
                .map_or(Frame::IDENTITY, |parent| file_worlds[parent]);
            parent.inverse().mul(&file_worlds[node])
        })
        .collect();
    let is_part_index = |index: usize| index < count && is_part(database, &instance(index).class);
    let is_under_skin = |node: usize| {
        let mut at = Some(node);
        while let Some(found) = at {
            if skin_of.contains_key(&found) {
                return true;
            }
            at = layout.nodes[found].parent;
        }
        false
    };

    let mut schemas: Vec<Schema> = vec![Schema::new(); roots.len()];
    let mut next_id = 1000i64;
    let mut new_id = || {
        next_id += 1;
        next_id
    };
    let mut objects = Vec::new();
    let mut connections = Vec::new();
    let mut fbx_ids = vec![0i64; all];
    let mut geometry_ids = vec![0i64; all];
    let mut root_models = Vec::new();
    let mut attribute_count = 0;
    let mut geometry_count = 0;
    let mut images: Vec<looks::ImageOut> = Vec::new();
    let mut image_of: HashMap<String, usize> = HashMap::new();
    // Parents before children, so that each connects to an id given.
    let mut order: Vec<usize> = Vec::with_capacity(all);
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); all];
    let mut tops = Vec::new();
    for (node, layout_node) in layout.nodes.iter().enumerate() {
        match layout_node.parent {
            Some(parent) => children[parent].push(node),
            None => tops.push(node),
        }
    }
    let mut stack: Vec<usize> = tops.into_iter().rev().collect();
    while let Some(node) = stack.pop() {
        order.push(node);
        stack.extend(children[node].iter().rev());
    }
    for node in order {
        let layout_node = &layout.nodes[node];
        let mut customs: Vec<(String, Custom)> = Vec::new();
        let mut geometry = None;
        let mut scaling = [1.0; 3];
        if node < count {
            let walk = &walked[node];
            let instance = instance(node);
            let class = instance.class.as_str();
            let path = &instance.name;
            schemas[walk.root]
                .entry(class.to_owned())
                .or_insert_with(|| schema::serialised(database, class));
            customs.extend([
                (CLASS.to_owned(), Custom::Text(class.to_owned())),
                (ID.to_owned(), Custom::Int(i32::try_from(node + 1)?)),
                (ORDER.to_owned(), Custom::Int(i32::try_from(walk.order)?)),
            ]);
            // A joint's bone is named after its part, so its own name is
            // always roblox_name.
            let is_renamed = if is_material(node) {
                names::is_changed_by_blender(
                    &instance.name,
                    material_name_counts[&node_names[node]] > 1,
                )
            } else if is_bone(node) {
                names::is_changed_by_blender(
                    &instance.name,
                    bone_name_counts[node_names[node].as_str()] > 1,
                )
            } else {
                names::is_changed_by_blender(
                    &instance.name,
                    name_counts[node_names[node].as_str()] > 1,
                )
            };
            if layout_node.is_joint() || is_renamed {
                customs.push((NAME.to_owned(), Custom::Text(instance.name.clone())));
            }
            // A material has no FBX parent, and Blender writes a skinned
            // mesh at the top of the file, so their parents, and those of
            // the nodes under a skinned mesh, are always named.
            if is_material(node)
                || is_under_skin(node)
                || layout.fallback(node, &is_part_index) != walk.parent
            {
                let parent = walk
                    .parent
                    .map_or(Ok(0), |parent| i32::try_from(parent + 1))?;
                customs.push((PARENT.to_owned(), Custom::Int(parent)));
            }
            // The properties whose assets the native form holds, by name,
            // their URIs and an image's hash.
            let mut held: Vec<(&str, String, Option<String>)> = Vec::new();
            let mesh_file_of = |uri: &str| {
                let key = AssetKey::Uri(uri.to_owned());
                (!uri.is_empty())
                    .then(|| assets.0.get_key_value(&key))
                    .flatten()
            };
            match layout_node.kind {
                native::Kind::Mesh(made) => {
                    let size = native::size(database, instance);
                    let mut mesh = None;
                    if made.is_union
                        && let Some(solved) = unions::of(database, instance)
                    {
                        let initial = unions::initial_size(instance, &solved);
                        mesh = Some(unions::geometry(&solved, size, initial));
                        let centre = unions::centre(&solved);
                        if centre != [0.0; 3] {
                            customs.push((
                                unions::CENTRE.to_owned(),
                                Custom::Text(unions::write_centre(centre)),
                            ));
                        }
                    }
                    if made.is_placeholder {
                        let uri = mesh_uri(instance);
                        // A mesh with no URI may be given by its instance,
                        // as a union made a MeshPart's is.
                        let label = format!("#{}", node + 1);
                        let given = match mesh_file_of(uri) {
                            Some(found) => Some((found, uri)),
                            None if uri.is_empty() => assets
                                .0
                                .get_key_value(&AssetKey::Instance(walk.referent))
                                .map(|found| (found, label.as_str())),
                            None => None,
                        };
                        if let Some(((key, bytes), uri)) = given {
                            used_assets.insert(key);
                            if let Some(file) = read_mesh_file(&mut mesh_files, uri, bytes) {
                                if let Some(skin) = skin_of.get(&node) {
                                    let (_, points) =
                                        native::file_geometry_with_points(&file, size);
                                    customs.extend(skin_customs(&file, skin, &points));
                                    if file.facs.is_some() {
                                        customs.push((
                                            face_rig::SCALE.to_owned(),
                                            face_rig::scale_text(
                                                &native::file_space(&file, size).scale,
                                            ),
                                        ));
                                    }
                                    if let Some(rig) = rig_of.get(&node) {
                                        customs.extend(rig.customs(&node_names));
                                    }
                                } else if file.is_skinned {
                                    let why = if file.skin.is_some() {
                                        "a weld holds it, and a skin hangs from an armature"
                                    } else {
                                        "its skin can't be read"
                                    };
                                    warn!(
                                        "{path}'s mesh ({uri}) is skinned, and the FBX doesn't \
                                         hold its skin as {why}: its geometry is at rest, and a \
                                         new mesh made of it in Blender has no skin"
                                    );
                                }
                                if file.faces_left_out > 0 {
                                    warn!(
                                        "{path}'s mesh ({uri}) has {} faces whose vertices aren't \
                                         numbers, which are left out",
                                        file.faces_left_out
                                    );
                                }
                                // A mesh given by its instance has no URI to hold.
                                held.push(("MeshContent", mesh_uri(instance).to_owned(), None));
                                mesh = Some(native::file_geometry(&file, size));
                            }
                        }
                        if mesh.is_none() {
                            customs.push((PLACEHOLDER.to_owned(), Custom::Int(1)));
                            let content = if uri.is_empty() { "none" } else { uri };
                            warn!(
                                "{path} is a placeholder box, as no mesh file was given for its \
                                 MeshContent ({content}), which is kept"
                            );
                        }
                    }
                    let mesh = mesh.unwrap_or_else(|| native::geometry(made, size));
                    customs.push((MESH_HASH.to_owned(), Custom::Text(native::hash(&mesh))));
                    geometry = Some((format!("#{}", node + 1), mesh));
                }
                native::Kind::Card(card) => {
                    let mut file = None;
                    if matches!(card, Card::FileMesh | Card::CharacterMesh) {
                        let uri = mesh_uri(instance);
                        if let Some((key, bytes)) = mesh_file_of(uri) {
                            used_assets.insert(key);
                            file = read_mesh_file(&mut mesh_files, uri, bytes);
                            if file.is_some() {
                                held.push(("MeshContent", uri.to_owned(), None));
                            }
                        }
                    }
                    let parent = walk.parent.map(|parent| instance_at(dom, &walked, parent));
                    let attachment = |name: &str| match instance.properties.get(&name.into()) {
                        Some(Variant::Ref(referent)) => index_of
                            .get(referent)
                            .map(|&index| layout.nodes[index].world),
                        _ => None,
                    };
                    let surroundings = cards::Surroundings {
                        node: layout_node.world,
                        ends: attachment("Attachment0")
                            .zip(attachment("Attachment1"))
                            .map(|(start, finish)| [start, finish]),
                    };
                    let (mesh, is_placeholder) = cards::geometry(
                        card,
                        database,
                        instance,
                        parent,
                        file.as_ref(),
                        &surroundings,
                    );
                    if is_placeholder {
                        customs.push((PLACEHOLDER.to_owned(), Custom::Int(1)));
                        let uri = mesh_uri(instance);
                        let content = if uri.is_empty() { "none" } else { uri };
                        warn!(
                            "{path} is a placeholder box, as no mesh file was given for its \
                             MeshContent ({content}), which is kept"
                        );
                    }
                    let hash = if card == Card::Beam {
                        cards::ribbon_hash(&mesh.positions)
                    } else {
                        native::hash(&mesh)
                    };
                    customs.push((MESH_HASH.to_owned(), Custom::Text(hash)));
                    geometry = Some((format!("#{}", node + 1), mesh));
                }
                _ => {}
            }
            for (property, uri) in cages_held.get(&node).into_iter().flatten() {
                held.push((property, uri.clone(), None));
            }
            // The images, on the material that holds them.
            for &(property, channel) in plan.images(database, node, instance) {
                let Some(uri) = looks::uri(database, instance, property) else {
                    continue;
                };
                let Some(material) = material_of[node] else {
                    continue;
                };
                let key = AssetKey::Uri(uri.clone());
                let Some((key, bytes)) = assets.0.get_key_value(&key) else {
                    warn!(
                        "{path}'s {property} keeps its URI ({uri}), as no image was given for it"
                    );
                    continue;
                };
                used_assets.insert(key);
                let Some(extension) = looks::image_extension(bytes) else {
                    warn!(
                        "{path}'s {property} keeps its URI ({uri}), as the file given for it is no \
                         PNG, JPEG, TGA or BMP"
                    );
                    continue;
                };
                let image = *image_of.entry(uri.clone()).or_insert_with(|| {
                    images.push(looks::ImageOut {
                        file: format!("{}.{property}.{extension}", node + 1),
                        bytes: bytes.clone(),
                    });
                    images.len() - 1
                });
                held.push((property, uri.clone(), Some(looks::image_hash(bytes))));
                if let Some(older) = looks::paired(database, class, property)
                    && let Some(Variant::ContentId(id)) = instance.properties.get(&older.into())
                    && !id.as_str().is_empty()
                {
                    held.push((older, id.as_str().to_owned(), None));
                } else if let Some(older) = looks::paired(database, class, property) {
                    held.push((older, String::new(), None));
                }
                let materials_images = &mut materials[material].images;
                materials_images.push((channel, image));
                let is_alpha = property == "ColorMapContent"
                    && schema::is_a(database, class, "SurfaceAppearance")
                    && matches!(
                        instance.properties.get(&"AlphaMode".into()),
                        Some(Variant::Enum(mode)) if mode.to_u32() == ALPHA_MODE_TRANSPARENCY
                    );
                if is_alpha {
                    materials_images.push((looks::Channel::Alpha, image));
                }
            }
            let listed: Vec<[&str; 3]> = held
                .iter()
                .filter(|(_, uri, _)| !uri.is_empty())
                .map(|(property, uri, hash)| {
                    [*property, uri.as_str(), hash.as_deref().unwrap_or("")]
                })
                .collect();
            if !listed.is_empty() {
                customs.push((
                    IDS.to_owned(),
                    Custom::Text(encoding::write_items(listed.iter().map(
                        |[property, uri, hash]| {
                            if hash.is_empty() {
                                vec![*property, *uri]
                            } else {
                                vec![*property, *uri, *hash]
                            }
                        },
                    ))),
                ));
            }

            let mut unknown: Vec<[String; 3]> = Vec::new();
            let properties = &migrated_properties[node];
            let mut keys: Vec<&Ustr> = properties.keys().collect();
            keys.sort();
            for key in keys {
                // A property whose asset the native form holds is empty.
                let emptied;
                let value = if held.iter().any(|(property, _, _)| key == property) {
                    emptied = match &properties[key] {
                        Variant::ContentId(_) => Variant::ContentId(Default::default()),
                        Variant::Int64(_) => Variant::Int64(0),
                        _ => Variant::Content(Content::none()),
                    };
                    &emptied
                } else {
                    &properties[key]
                };
                match key.as_str() {
                    "Name" => continue,
                    "Tags" => {
                        if let Variant::Tags(tags) = value
                            && !tags.is_empty()
                        {
                            customs.push((
                                TAGS.to_owned(),
                                Custom::Text(encoding::write_list(tags.iter())),
                            ));
                        }
                        continue;
                    }
                    "Attributes" => {
                        if let Variant::Attributes(attributes) = value {
                            write_attributes(
                                class,
                                attributes,
                                database,
                                rig_of.contains_key(&node),
                                &mut customs,
                            )
                            .with_context(|| format!("Failed to write {path}'s attributes"))?;
                        }
                        continue;
                    }
                    _ => {}
                }
                let failed = || format!("Failed to write {path}'s {key}");
                match schema::lookup(database, class, key) {
                    Known::Serialised { name, ty } if ty.holds(value) => {
                        let enum_name = match &ty {
                            Type::Enum(name) => name.as_deref(),
                            Type::Value(_) => None,
                        };
                        let custom = encoding::encode(value, enum_name, database, &refs)
                            .with_context(failed)?;
                        customs.push((name.to_owned(), custom));
                    }
                    // Migrated by `migrated`, which leaves none.
                    Known::Migrates(_) => {}
                    Known::NotSerialised => warn!(
                        "{path}'s {key} is left out: it's a property of {class} that isn't in a \
                         file, as rbx_binary doesn't write it"
                    ),
                    // A property the database doesn't know, or of another type
                    // than the database's, is a property of its own type.
                    Known::Serialised { .. } | Known::Unknown => {
                        let ty = Type::of_value(value).with_context(failed)?;
                        let text = encoding::encode(value, None, database, &refs)
                            .with_context(failed)?
                            .into_text();
                        unknown.push([key.to_string(), ty.name(), text]);
                    }
                }
            }
            if !unknown.is_empty() {
                customs.push((
                    PROPERTIES.to_owned(),
                    Custom::Text(encoding::write_items(unknown)),
                ));
            }
            if let Some(take) = take_of.get(&node) {
                customs.extend(
                    takes::settings(dom, take)
                        .with_context(|| format!("Failed to store {path} on its empty"))?,
                );
            }
            // The root's settings are filled in once every instance under
            // it has its class in the schema.
            if walk.parent.is_none() {
                customs.push((DATABASE.to_owned(), Custom::Text(schema::version(database))));
                customs.push((SCHEMA.to_owned(), Custom::Text(String::new())));
            }
        } else {
            customs.push((CLASS.to_owned(), Custom::Text(String::new())));
            if let Some(control) = face_bones.control_of.get(&node) {
                customs.push((
                    takes::FACE_CONTROL.to_owned(),
                    Custom::Text(control.clone()),
                ));
            }
            if let (native::Kind::Cage(cage), Some(written)) =
                (&layout_node.kind, cage_meshes.remove(&node))
            {
                customs.extend([
                    (
                        cages::CAGE.to_owned(),
                        Custom::Text(cage.property.to_owned()),
                    ),
                    (MESH_HASH.to_owned(), Custom::Text(written.hash)),
                    (cages::CAGE_UVS.to_owned(), Custom::Text(written.uvs)),
                ]);
                if !written.loses.is_empty() {
                    customs.push((
                        cages::CAGE_LOSES.to_owned(),
                        Custom::Text(written.loses.join(",")),
                    ));
                }
                geometry = Some((node_names[node].clone(), written.mesh));
            }
        }

        if let Some(&wrap_scaling) = wrap_scalings.get(&node) {
            scaling = wrap_scaling;
        }
        customs.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        let custom_nodes: Vec<Node> = customs
            .into_iter()
            .map(|(name, custom)| custom_property(&name, custom))
            .collect();
        if is_material(node) {
            let material = material_of[node].expect("a material node has its material");
            materials[material].customs = custom_nodes;
            continue;
        }

        let model_id = new_id();
        fbx_ids[node] = model_id;
        let local = &locals[node];
        let mut props = vec![
            p(
                "Lcl Translation",
                "Lcl Translation",
                "",
                "A",
                vector(&local.position),
            ),
            p(
                "Lcl Rotation",
                "Lcl Rotation",
                "",
                "A",
                vector(&math::euler_xyz(&local.rotation, None)),
            ),
            p("Lcl Scaling", "Lcl Scaling", "", "A", vector(&scaling)),
            p(
                "DefaultAttributeIndex",
                "int",
                "Integer",
                "",
                vec![0i32.into()],
            ),
            p("InheritType", "enum", "", "", vec![1i32.into()]),
        ];
        props.extend(custom_nodes);
        let name = &node_names[node];
        let parent_id = layout_node.parent.map_or(0, |parent| fbx_ids[parent]);
        match layout_node.kind {
            native::Kind::Mesh(_) | native::Kind::Card(_) | native::Kind::Cage(_) => {
                // A cage isn't hidden: Blender works out no place for an
                // object disabled in viewports that nothing depends on, and
                // its exporter writes such a mesh's stale place.
                if plan.hidden.contains(&node) {
                    props.push(p(
                        "Visibility",
                        "Visibility",
                        "",
                        "A",
                        vec![Value::F64(0.0)],
                    ));
                }
                let (geometry_name, mesh) = geometry.expect("a mesh has its geometry");
                let geometry_id = new_id();
                geometry_ids[node] = geometry_id;
                objects.push(geometry_node(
                    geometry_id,
                    &geometry_name,
                    &mesh,
                    face_slot[node],
                ));
                if node < count && walked[node].parent.is_none() {
                    root_models.push((objects.len(), walked[node].root));
                }
                objects.push(model(model_id, name, "Mesh", props));
                connections.push(connection(model_id, parent_id));
                connections.push(connection(geometry_id, model_id));
                geometry_count += 1;
            }
            native::Kind::Light(kind) => {
                let attribute_id = new_id();
                let light = lights::light(database, instance(node), kind);
                objects.push(lights::light_attribute(attribute_id, name, &light));
                if node < count && walked[node].parent.is_none() {
                    root_models.push((objects.len(), walked[node].root));
                }
                objects.push(model(model_id, name, "Light", props));
                connections.push(connection(model_id, parent_id));
                connections.push(connection(attribute_id, model_id));
                attribute_count += 1;
            }
            native::Kind::Camera => {
                let attribute_id = new_id();
                let (view, is_other_mode) = lights::camera_view(database, instance(node));
                if is_other_mode {
                    warn!(
                        "{}'s FieldOfViewMode isn't Vertical, so its lens is worked out as if it \
                         were and its FieldOfView stays as it was",
                        instance(node).name
                    );
                }
                objects.push(lights::camera_attribute(attribute_id, name, view));
                if node < count && walked[node].parent.is_none() {
                    root_models.push((objects.len(), walked[node].root));
                }
                objects.push(model(model_id, name, "Camera", props));
                connections.push(connection(model_id, parent_id));
                connections.push(connection(attribute_id, model_id));
                attribute_count += 1;
            }
            native::Kind::Null | native::Kind::Bone => {
                let attribute_id = new_id();
                let bone = is_bone(node);
                let mut attribute = Node::new(
                    "NodeAttribute",
                    vec![
                        attribute_id.into(),
                        object_name(name, "NodeAttribute"),
                        if bone { "LimbNode" } else { "Null" }.into(),
                    ],
                )
                .with(Node::new(
                    "TypeFlags",
                    vec![if bone { "Skeleton" } else { "Null" }.into()],
                ));
                if bone {
                    attribute = attribute.with(properties(vec![p(
                        "Size",
                        "double",
                        "Number",
                        "",
                        vec![1.0.into()],
                    )]));
                }
                objects.push(attribute);
                if node < count && walked[node].parent.is_none() {
                    root_models.push((objects.len(), walked[node].root));
                }
                objects.push(model(
                    model_id,
                    name,
                    if bone { "LimbNode" } else { "Null" },
                    props,
                ));
                connections.push(connection(model_id, parent_id));
                connections.push(connection(attribute_id, model_id));
                attribute_count += 1;
            }
            native::Kind::Material => unreachable!("a material is written above"),
        }
    }

    // The skins, each on its part's geometry.
    let mut skins_written = skins::Written::default();
    for skin in &layout.skins {
        let part = skin.part;
        let file = &skinned[&part];
        let (_, points) =
            native::file_geometry_with_points(file, native::size(database, instance(part)));
        let file_skin = file
            .skin
            .as_ref()
            .expect("a skinned part's file has its skin");
        let part_world = layout.nodes[part].world;
        // A cluster for each bone, in the order the skin first names it.
        let mut cluster_of: HashMap<usize, usize> = HashMap::new();
        let mut clusters: Vec<skins::ClusterOut> = Vec::new();
        for (at, &bone) in skin.bones.iter().enumerate() {
            cluster_of.entry(bone).or_insert_with(|| {
                let link = if skin.is_linked[at] {
                    part_world.mul(&skin.records[at])
                } else {
                    layout.nodes[bone].world
                };
                clusters.push(skins::ClusterOut {
                    bone: fbx_ids[bone],
                    link: to_file(&link, &math::IDENTITY),
                    points: Vec::new(),
                });
                clusters.len() - 1
            });
        }
        for (point, &vertex) in points.iter().enumerate() {
            let mut weights: Vec<(usize, u32)> = Vec::new();
            for &(bone, weight) in &file_skin.weights[vertex as usize] {
                if weight == 0 {
                    continue;
                }
                let cluster = cluster_of[&skin.bones[usize::from(bone)]];
                match weights.iter_mut().find(|(found, _)| *found == cluster) {
                    Some((_, sum)) => *sum += u32::from(weight),
                    None => weights.push((cluster, u32::from(weight))),
                }
            }
            for (cluster, weight) in weights {
                clusters[cluster]
                    .points
                    .push((i32::try_from(point)?, f64::from(weight) / 255.0));
            }
        }
        let mesh_world = to_file(&part_world, &BLENDER_TO_ROBLOX);
        let armature_world = to_file(&layout.nodes[skin.armature].world, &BLENDER_TO_ROBLOX);
        let mut pose = vec![
            (fbx_ids[part], mesh_world),
            (fbx_ids[skin.armature], armature_world),
        ];
        pose.extend(clusters.iter().map(|cluster| (cluster.bone, cluster.link)));
        skins::write(
            &skins::SkinOut {
                name: node_names[part].clone(),
                geometry: geometry_ids[part],
                mesh_world,
                armature_world,
                clusters,
                pose,
            },
            &mut new_id,
            &mut skins_written,
        );
    }
    objects.append(&mut skins_written.objects);
    connections.append(&mut skins_written.connections);

    // The images, the materials and the textures that join them, and each
    // mesh's materials in the order of its slots.
    let image_ids: Vec<i64> = images
        .iter()
        .map(|image| {
            let id = new_id();
            objects.push(looks::video_node(id, image));
            id
        })
        .collect();
    let mut texture_count = 0;
    let mut material_ids = Vec::with_capacity(materials.len());
    for material in &materials {
        let id = new_id();
        objects.push(looks::material_node(id, material));
        material_ids.push(id);
        for &(channel, image) in &material.images {
            let texture_id = new_id();
            objects.push(looks::texture_node(texture_id, channel, &images[image]));
            connections.push(connection(image_ids[image], texture_id));
            connections.push(Node::new(
                "C",
                vec![
                    "OP".into(),
                    texture_id.into(),
                    id.into(),
                    channel.property().into(),
                ],
            ));
            texture_count += 1;
        }
    }
    for node in 0..all {
        for &material in &slots[node] {
            connections.push(connection(material_ids[material], fbx_ids[node]));
        }
    }

    // The takes, each on its armature's bones.
    let mut take_counts = TakeCounts::default();
    for take in &take_list {
        let rate = take_rate.expect("a file with takes has their frame rate");
        let stack = new_id();
        let layer = new_id();
        let (framed, last) = export::on_frames(&take.chosen.sequence, rate);
        let stop = export::tick(last, rate);
        let mut curve_nodes = Vec::new();
        let mut curves = Vec::new();
        for &(pose, bone) in &take.keyed {
            let rest = &locals[bone];
            let rest_values = [rest.position, math::euler_xyz(&rest.rotation, None)];
            let channels = export::take_channels(&framed, pose, rest, rate, last);
            export::write_curves(
                &mut export::Curves {
                    rate,
                    layer,
                    curve_nodes: &mut curve_nodes,
                    curves: &mut curves,
                    connections: &mut connections,
                },
                fbx_ids[bone],
                &rest_values,
                &channels,
                &mut new_id,
            );
        }
        // A face control bone moves along its X by the control's value,
        // from its rest, which frame 0 holds.
        for &(face, bone) in &take.faces {
            let rest = &locals[bone];
            let rest_values = [rest.position, math::euler_xyz(&rest.rotation, None)];
            let translations = (0..=last)
                .map(|frame| {
                    let value = if frame == 0 {
                        0.0
                    } else {
                        framed
                            .face_sample(face, (frame - 1) as f64 / f64::from(rate))
                            .unwrap_or(0.0)
                    };
                    math::add(
                        &rest.position,
                        &math::mul_vec(&rest.rotation, &[value, 0.0, 0.0]),
                    )
                })
                .collect();
            let channels = [translations, vec![rest_values[1]; last + 1]];
            export::write_curves(
                &mut export::Curves {
                    rate,
                    layer,
                    curve_nodes: &mut curve_nodes,
                    curves: &mut curves,
                    connections: &mut connections,
                },
                fbx_ids[bone],
                &rest_values,
                &channels,
                &mut new_id,
            );
        }
        export::connect(&mut connections, layer, stack, None);
        objects.extend(export::stack_and_layer(
            stack, layer, &take.name, &take.name, stop,
        ));
        take_counts.curve_nodes += curve_nodes.len();
        take_counts.curves += curves.len();
        objects.extend(curve_nodes);
        objects.extend(curves);
        take_counts.takes.push((take.name.clone(), stop));
        take_counts.rate = rate;
    }
    // Each face rig's take on its face bones: frame 0 neutral, then a pose a
    // frame.
    for rig in &rigs {
        let rate = take_rate.unwrap_or(face_rig::RATE);
        let stack = new_id();
        let layer = new_id();
        let stop = export::tick(rig.facs.pose_count(), rate);
        let mut curve_nodes = Vec::new();
        let mut curves = Vec::new();
        for (at, &(bone, _)) in rig.bones.iter().enumerate() {
            let rest = &locals[bone];
            let rest_values = [rest.position, math::euler_xyz(&rest.rotation, None)];
            export::write_curves(
                &mut export::Curves {
                    rate,
                    layer,
                    curve_nodes: &mut curve_nodes,
                    curves: &mut curves,
                    connections: &mut connections,
                },
                fbx_ids[bone],
                &rest_values,
                &rig.channels(at, rest),
                &mut new_id,
            );
        }
        export::connect(&mut connections, layer, stack, None);
        objects.extend(export::stack_and_layer(
            stack, layer, &rig.take, &rig.take, stop,
        ));
        take_counts.curve_nodes += curve_nodes.len();
        take_counts.curves += curves.len();
        objects.extend(curve_nodes);
        objects.extend(curves);
        take_counts.takes.push((rig.take.clone(), stop));
        take_counts.rate = rate;
    }

    let mut unused: Vec<String> = assets
        .0
        .keys()
        .filter(|key| !used_assets.contains(key))
        .map(|key| match key {
            AssetKey::Uri(uri) => uri.clone(),
            AssetKey::Instance(_) => "a mesh given by its instance".to_owned(),
        })
        .collect();
    unused.sort();
    if !unused.is_empty() {
        warn!(
            "The assets {} were given and no native form holds them, so they're left out",
            unused.join(", ")
        );
    }

    // Each root's schema, in place of the empty one.
    for (at, root) in root_models {
        let text = schema::write(&schemas[root]);
        let model = &mut objects[at];
        let list = model
            .children
            .iter_mut()
            .find(|child| child.name == "Properties70")
            .expect("a model has its properties");
        let entry = list
            .children
            .iter_mut()
            .find(|child| matches!(child.props.first(), Some(Value::String(name)) if name == SCHEMA.as_bytes()))
            .expect("a root has its schema");
        entry.props[4] = text.as_str().into();
    }

    Ok(file_nodes(
        Counts {
            models: all - (0..all).filter(|&node| is_material(node)).count(),
            attributes: attribute_count,
            geometries: geometry_count,
            materials: materials.len(),
            textures: texture_count,
            videos: images.len(),
            deformers: skins_written.deformers,
            poses: skins_written.poses,
            takes: take_counts,
        },
        objects,
        connections,
    ))
}

/// A skinned part's mesh's `roblox_skin` and `roblox_skin_hash`: its file's
/// bones, each record in the part's space, and the hash of the weights of
/// the geometry's points, each the file's vertex of `points`.
fn skin_customs(
    file: &mesh_file::Mesh,
    skin: &native::SkinLayout,
    points: &[u32],
) -> Vec<(String, Custom)> {
    let file_skin = file
        .skin
        .as_ref()
        .expect("a skinned part's file has its skin");
    let stored: Vec<skins::Stored> = file_skin
        .bones
        .iter()
        .enumerate()
        .map(|(at, bone)| {
            // The rotation as the file has it, the position the record's.
            let mut record = bone.cframe;
            for axis in 0..3 {
                record[9 + axis] = skin.records[at].position[axis] as f32;
            }
            skins::Stored {
                name: bone.name.clone(),
                parent: bone
                    .parent
                    .map(|parent| file_skin.bones[usize::from(parent)].name.clone())
                    .unwrap_or_default(),
                cull_distance: bone.cull_distance,
                is_linked: skin.is_linked[at],
                record,
            }
        })
        .collect();
    let weights: Vec<Vec<(String, u8)>> = points
        .iter()
        .map(|&vertex| {
            file_skin.weights[vertex as usize]
                .iter()
                .filter(|(_, weight)| *weight > 0)
                .map(|&(bone, weight)| (file_skin.bones[usize::from(bone)].name.clone(), weight))
                .collect()
        })
        .collect();
    let mut customs = vec![
        (
            skins::SKIN.to_owned(),
            Custom::Text(skins::write_stored(&stored)),
        ),
        (
            skins::SKIN_HASH.to_owned(),
            Custom::Text(skins::weights_hash(&weights)),
        ),
    ];
    if file.has_facs {
        customs.push((skins::FACS.to_owned(), Custom::Int(1)));
    }
    if let Some(facs) = &file.facs {
        customs.push((face_rig::DATA.to_owned(), face_rig::data(facs)));
    }
    customs
}

/// The instance at an index of the writer's walk.
fn instance_at<'a>(dom: &'a WeakDom, walked: &[Walked], index: usize) -> &'a Instance {
    dom.get_by_ref(walked[index].referent).unwrap()
}

/// `Enum.AlphaMode.Transparency`.
const ALPHA_MODE_TRANSPARENCY: u32 = 1;

/// A mesh's `Geometry`, as Blender writes one: its points, its polygons,
/// each one's last corner written as its bitwise not, and a normal at each
/// corner.
fn geometry_node(id: i64, name: &str, mesh: &shapes::Mesh, material: usize) -> Node {
    let indices: Vec<i32> = mesh
        .polygons
        .iter()
        .flat_map(|polygon| {
            let last = polygon.len() - 1;
            polygon.iter().enumerate().map(move |(at, &corner)| {
                let corner = corner as i32;
                if at == last { !corner } else { corner }
            })
        })
        .collect();
    let normals: Vec<f64> = mesh.normals.iter().flatten().flatten().copied().collect();
    let element = |kind: &'static str, name: &str, values: &'static str, data: Vec<f64>| {
        Node::new(kind, vec![0i32.into()])
            .with(Node::new("Version", vec![101i32.into()]))
            .with(Node::new("Name", vec![name.into()]))
            .with(Node::new(
                "MappingInformationType",
                vec!["ByPolygonVertex".into()],
            ))
            .with(Node::new("ReferenceInformationType", vec!["Direct".into()]))
            .with(Node::new(values, vec![Value::F64Array(data)]))
    };
    let layer_entry = |kind: &'static str| {
        Node::new("LayerElement", vec![])
            .with(Node::new("Type", vec![kind.into()]))
            .with(Node::new("TypedIndex", vec![0i32.into()]))
    };
    let mut layer = Node::new("Layer", vec![0i32.into()])
        .with(Node::new("Version", vec![100i32.into()]))
        .with(layer_entry("LayerElementNormal"));
    let mut elements = Vec::new();
    if !mesh.uvs.is_empty() {
        elements.push(element(
            "LayerElementUV",
            "UVMap",
            "UV",
            mesh.uvs.iter().flatten().flatten().copied().collect(),
        ));
        layer = layer.with(layer_entry("LayerElementUV"));
    }
    if !mesh.colours.is_empty() {
        elements.push(element(
            "LayerElementColor",
            "Col",
            "Colors",
            mesh.colours.iter().flatten().flatten().copied().collect(),
        ));
        layer = layer.with(layer_entry("LayerElementColor"));
    }
    // Every face in one slot, as the material holds the look.
    elements.push(
        Node::new("LayerElementMaterial", vec![0i32.into()])
            .with(Node::new("Version", vec![101i32.into()]))
            .with(Node::new("Name", vec!["".into()]))
            .with(Node::new("MappingInformationType", vec!["AllSame".into()]))
            .with(Node::new(
                "ReferenceInformationType",
                vec!["IndexToDirect".into()],
            ))
            .with(Node::new(
                "Materials",
                vec![Value::I32Array(vec![material as i32])],
            )),
    );
    layer = layer.with(layer_entry("LayerElementMaterial"));
    Node::new(
        "Geometry",
        vec![id.into(), object_name(name, "Geometry"), "Mesh".into()],
    )
    .with(properties(vec![]))
    .with(Node::new("GeometryVersion", vec![124i32.into()]))
    .with(Node::new(
        "Vertices",
        vec![Value::F64Array(
            mesh.positions.iter().flatten().copied().collect(),
        )],
    ))
    .with(Node::new(
        "PolygonVertexIndex",
        vec![Value::I32Array(indices)],
    ))
    .with(
        Node::new("LayerElementNormal", vec![0i32.into()])
            .with(Node::new("Version", vec![101i32.into()]))
            .with(Node::new("Name", vec!["".into()]))
            .with(Node::new(
                "MappingInformationType",
                vec!["ByPolygonVertex".into()],
            ))
            .with(Node::new("ReferenceInformationType", vec!["Direct".into()]))
            .with(Node::new("Normals", vec![Value::F64Array(normals)])),
    )
    .with_children(elements)
    .with(layer)
}

fn connection(child: i64, parent: i64) -> Node {
    Node::new("C", vec!["OO".into(), child.into(), parent.into()])
}

fn write_attributes(
    class: &str,
    attributes: &Attributes,
    database: &ReflectionDatabase,
    is_face_rig: bool,
    customs: &mut Vec<(String, Custom)>,
) -> anyhow::Result<()> {
    let mut types = Vec::new();
    let mut listed: Vec<[String; 3]> = Vec::new();
    let mut entries: Vec<(&String, &Variant)> = attributes.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    for (name, value) in entries {
        let failed = || format!("Failed to write the attribute {name}");
        let is_own = to_model::is_attribute_name(name)
            && !name.starts_with(SETTING_PREFIX)
            && name.len() <= CUSTOM_NAME_LIMIT
            && !(is_face_rig && face_rig::is_face_map(name))
            && matches!(schema::lookup(database, class, name), Known::Unknown);
        if !is_own {
            let ty = Type::of_value(value).with_context(failed)?;
            let text = encoding::encode(value, None, database, &|_| String::new())
                .with_context(failed)?
                .into_text();
            listed.push([name.clone(), ty.name(), text]);
            continue;
        }
        let (custom, entry) = attribute_custom(name, value, database).with_context(failed)?;
        if let Some(ty) = entry {
            types.push(format!("{name}: {}", ty.name()));
        }
        customs.push((name.clone(), custom));
    }
    if !types.is_empty() {
        customs.push((TYPES.to_owned(), Custom::Text(types.join(", "))));
    }
    if !listed.is_empty() {
        customs.push((
            ATTRIBUTES.to_owned(),
            Custom::Text(encoding::write_items(listed)),
        ));
    }
    Ok(())
}

/// The objects' indices, each after its FBX parent.
fn parents_first(objects: &[Object]) -> Vec<usize> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); objects.len()];
    let mut order = Vec::with_capacity(objects.len());
    let mut stack = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        match object.parent {
            Some(parent) => children[parent].push(index),
            None => stack.push(index),
        }
    }
    while let Some(index) = stack.pop() {
        order.push(index);
        stack.extend(&children[index]);
    }
    order
}

/// How many of each kind of object a file holds.
struct Counts {
    models: usize,
    attributes: usize,
    geometries: usize,
    materials: usize,
    textures: usize,
    videos: usize,
    deformers: usize,
    poses: usize,
    takes: TakeCounts,
}

/// The takes of a file: each by name and its stop, at one frame rate.
#[derive(Default)]
struct TakeCounts {
    takes: Vec<(String, i64)>,
    rate: u32,
    curve_nodes: usize,
    curves: usize,
}

/// The file's top-level nodes around its objects, as Blender writes them.
fn file_nodes(counts: Counts, objects: Vec<Node>, connections: Vec<Node>) -> Vec<Node> {
    let takes = &counts.takes;
    let stacks = takes.takes.len();
    let int = |name: &str, value: i32| p(name, "int", "Integer", "", vec![value.into()]);
    let object_type = |name: &str, count: usize| {
        Node::new("ObjectType", vec![name.into()])
            .with(Node::new("Count", vec![(count as i32).into()]))
    };
    let definitions = Node::new("Definitions", vec![])
        .with(Node::new("Version", vec![100i32.into()]))
        .with(Node::new(
            "Count",
            vec![
                ((1 + counts.models
                    + counts.attributes
                    + counts.geometries
                    + counts.materials
                    + counts.textures
                    + counts.videos
                    + counts.deformers
                    + counts.poses
                    + 2 * stacks
                    + takes.curve_nodes
                    + takes.curves) as i32)
                    .into(),
            ],
        ))
        .with(object_type("GlobalSettings", 1))
        .with(object_type("NodeAttribute", counts.attributes))
        .with(
            object_type("Model", counts.models)
                .with(Node::new("PropertyTemplate", vec!["FbxNode".into()]).with(model_template())),
        )
        .with(object_type("Geometry", counts.geometries))
        .with(object_type("Material", counts.materials))
        .with(object_type("Texture", counts.textures))
        .with(object_type("Video", counts.videos));
    let definitions = if counts.deformers == 0 {
        definitions
    } else {
        definitions
            .with(object_type("Deformer", counts.deformers))
            .with(object_type("Pose", counts.poses))
    };
    let definitions = if stacks == 0 {
        definitions
    } else {
        definitions
            .with(object_type("AnimationStack", stacks))
            .with(object_type("AnimationLayer", stacks))
            .with(
                object_type("AnimationCurveNode", takes.curve_nodes).with(
                    Node::new("PropertyTemplate", vec!["FbxAnimCurveNode".into()])
                        .with(properties(vec![p("d", "Compound", "", "", vec![])])),
                ),
            )
            .with(object_type("AnimationCurve", takes.curves))
    };
    let stop = takes.takes.iter().map(|&(_, stop)| stop).max();
    // No version, so that a release doesn't change the bytes of every FBX.
    let creator = "rbx-fbx";
    let studs = CENTIMETRES_PER_STUD;
    vec![
        Node::new("FBXHeaderExtension", vec![])
            .with(Node::new("FBXHeaderVersion", vec![1003i32.into()]))
            .with(Node::new(
                "FBXVersion",
                vec![(writer::VERSION as i32).into()],
            ))
            .with(Node::new("EncryptionType", vec![0i32.into()]))
            .with(
                Node::new("CreationTimeStamp", vec![]).with_children(
                    [
                        ("Version", 1000),
                        ("Year", 1970),
                        ("Month", 1),
                        ("Day", 1),
                        ("Hour", 10),
                        ("Minute", 0),
                        ("Second", 0),
                        ("Millisecond", 0),
                    ]
                    .map(|(name, value)| Node::new(name, vec![Value::I32(value)])),
                ),
            )
            .with(Node::new("Creator", vec![creator.into()])),
        Node::new("FileId", vec![Value::Raw(writer::FILE_ID.to_vec())]),
        Node::new("CreationTime", vec![writer::CREATION_TIME.into()]),
        Node::new("Creator", vec![creator.into()]),
        Node::new("GlobalSettings", vec![])
            .with(Node::new("Version", vec![1000i32.into()]))
            .with(properties(
                vec![
                    int("UpAxis", 1),
                    int("UpAxisSign", 1),
                    int("FrontAxis", 2),
                    int("FrontAxisSign", 1),
                    int("CoordAxis", 0),
                    int("CoordAxisSign", 1),
                    int("OriginalUpAxis", -1),
                    int("OriginalUpAxisSign", 1),
                    // A unit of the file is a stud, as a Blender unit is.
                    p(
                        "UnitScaleFactor",
                        "double",
                        "Number",
                        "",
                        vec![studs.into()],
                    ),
                    p(
                        "OriginalUnitScaleFactor",
                        "double",
                        "Number",
                        "",
                        vec![studs.into()],
                    ),
                ]
                .into_iter()
                .chain(
                    stop.map(|stop| export::time_settings(takes.rate, stop))
                        .unwrap_or_default(),
                )
                .collect(),
            )),
        Node::new("Documents", vec![])
            .with(Node::new("Count", vec![1i32.into()]))
            .with(
                Node::new(
                    "Document",
                    vec![1000i64.into(), "Scene".into(), "Scene".into()],
                )
                .with(properties(vec![p(
                    "SourceObject",
                    "object",
                    "",
                    "",
                    vec![],
                )]))
                .with(Node::new("RootNode", vec![0i64.into()])),
            ),
        Node::new("References", vec![]),
        definitions,
        Node::new("Objects", vec![]).with_children(objects),
        Node::new("Connections", vec![]).with_children(connections),
        export::takes_node(
            takes.takes.first().map_or("", |(name, _)| name.as_str()),
            &takes
                .takes
                .iter()
                .map(|(name, stop)| (name.as_str(), *stop))
                .collect::<Vec<_>>(),
        ),
    ]
}

/// A Ref that coming back named no node, for the caller to resolve.
pub struct Unresolved {
    pub instance: Ref,
    pub property: String,
    pub reference: String,
}

pub struct Read {
    pub dom: WeakDom,
    pub roots: Vec<Ref>,
    pub unresolved: Vec<Unresolved>,
    /// The mesh files of parts whose meshes are new, each by a node of
    /// the file's own.
    pub files: Vec<native::MeshFile>,
    /// The instance of each node of the file that stands for one, by its
    /// index among the file's objects.
    pub instances: HashMap<usize, Ref>,
}

/// Whether the file holds a node of the generic layer.
pub fn is_tree(objects: &Objects) -> bool {
    objects.objects.iter().any(|object| {
        object
            .properties
            .iter()
            .any(|property| property.name == CLASS)
    })
}

/// A root's `roblox_database` and `roblox_schema`.
struct Root {
    version: String,
    numbers: Option<Vec<u32>>,
    schema: Schema,
}

/// A node of the file, as the reader sees it.
struct Info {
    /// The class of the instance it stands for; `None` for a node that
    /// stands for none.
    class: Option<String>,
    /// Whether the node has no `roblox_class` and the reader gave it its
    /// class: a mesh is a `MeshPart`, and a bone that carries one a
    /// `Motor6D`.
    is_inferred: bool,
    settings: BTreeMap<String, Raw>,
    values: Vec<(String, Raw)>,
}

/// The name of the instance a node stands for, where the node is no joint's
/// bone: its `roblox_name` where the node's name is one Blender made of it,
/// else the node's name. A `.001` the instance's name hasn't is Blender's,
/// which adds one where the scene imported into already has the name.
pub fn instance_name(name: &str, roblox_name: Option<&str>) -> String {
    match roblox_name {
        Some(roblox_name) if names::is_made_by_blender(name, roblox_name) => roblox_name.to_owned(),
        _ => names::without_number(name).to_owned(),
    }
}

/// The tree an FBX of the generic layer holds, read with the reflection
/// database `database`.
pub fn read(
    scene: &Objects,
    beside: &BTreeMap<String, Vec<u8>>,
    database: &ReflectionDatabase,
    faces: &HashMap<usize, takes::FaceOut>,
) -> anyhow::Result<Read> {
    // Each material of an instance is a node of its own here, under the
    // first mesh with it in a slot.
    let file_materials = &scene.materials;
    let (scene, material_nodes) = looks::with_material_nodes(scene);
    let scene = &scene;
    let objects = &scene.objects;
    let count = objects.len();
    let studs = scene.unit_scale / CENTIMETRES_PER_STUD;
    // Each node where its `Lcl` values put it, a bone posed off its bind
    // pose's as it was exported (`docs/mapping.md`, Skinned meshes).
    let affines: Vec<Affine> = scene
        .placed()?
        .iter()
        .map(|affine| to_model::to_roblox(affine, studs))
        .collect();
    // Each bone's world at bind, from the first cluster on it.
    let frame_of = |affine: &Affine| Frame {
        rotation: math::rotation_of(&affine.linear).unwrap_or(math::IDENTITY),
        position: affine.translation,
    };
    let mut binds: HashMap<usize, Frame> = HashMap::new();
    for object in objects {
        for cluster in &object.clusters {
            if let Some(link) = &cluster.link {
                binds
                    .entry(cluster.bone)
                    .or_insert_with(|| frame_of(&to_model::to_roblox(link, studs)));
            }
        }
    }

    // Each mesh with faces as a part's: its place and size from its frame
    // and bounds, its mesh file and its hash.
    let mut meshes: HashMap<usize, native::PartMesh> = HashMap::new();
    for (index, object) in objects.iter().enumerate() {
        if object.kind != Kind::Mesh {
            continue;
        }
        if let Some(mesh) = part_mesh(object, &affines[index], [1.0; 3])? {
            meshes.insert(index, mesh);
        }
    }
    let mut carries_mesh = vec![false; count];
    for object in objects {
        if object.kind == Kind::Mesh
            && let Some(parent) = object.parent
        {
            carries_mesh[parent] = true;
        }
    }

    let mut infos = Vec::with_capacity(count);
    for (index, object) in objects.iter().enumerate() {
        let mut settings = BTreeMap::new();
        let mut values = Vec::new();
        // A head's face map is its face rig's, not attributes.
        let is_head = object
            .properties
            .iter()
            .any(|property| property.name == face_rig::DATA);
        for property in &object.properties {
            let Some(raw) = Raw::of(property) else {
                warn!(
                    "{}'s custom property {} is a {}, which rbx-fbx doesn't read, so it's left out",
                    object.name, property.name, property.kind
                );
                continue;
            };
            if property.name.starts_with(SETTING_PREFIX)
                || (is_head && face_rig::is_face_map(&property.name))
            {
                settings.insert(property.name.clone(), raw);
            } else {
                values.push((property.name.clone(), raw));
            }
        }
        let mut is_inferred = false;
        let class = match settings.get(CLASS) {
            Some(raw) => {
                let class = raw
                    .text()
                    .with_context(|| format!("{}'s {CLASS} is not text", object.name))?;
                (!class.is_empty()).then(|| class.to_owned())
            }
            // A mesh with no class is a MeshPart of its geometry, as one
            // made in Blender is, and a bone that carries a mesh a Motor6D.
            None if meshes.contains_key(&index) => {
                is_inferred = true;
                Some("MeshPart".to_owned())
            }
            None if object.kind == Kind::Bone && carries_mesh[index] => {
                is_inferred = true;
                Some("Motor6D".to_owned())
            }
            None => {
                if object.kind != Kind::Bone || !object.name.ends_with("_end") {
                    warn!(
                        "{} has no {CLASS}, so it stands for no instance; what is under it is \
                         under the instance above it",
                        object.name
                    );
                }
                None
            }
        };
        infos.push(Info {
            class,
            is_inferred,
            settings,
            values,
        });
    }

    // The cages' meshes: containers of a wrap's cage (`cages`).
    let mut cage_nodes: BTreeMap<usize, cages::CageNode> = BTreeMap::new();
    for (index, info) in infos.iter().enumerate() {
        if objects[index].kind != Kind::Mesh || info.class.is_some() {
            continue;
        }
        let text = |name: &str| match info.settings.get(name).map(Raw::text) {
            Some(Ok(text)) => Some(text.to_owned()),
            _ => None,
        };
        if let Some(property) = text(cages::CAGE) {
            cage_nodes.insert(
                index,
                cages::CageNode {
                    property,
                    hash: text(MESH_HASH),
                    uvs: text(cages::CAGE_UVS),
                    loses: text(cages::CAGE_LOSES),
                },
            );
        }
    }

    // Each node's root of the tree: the nearest node at or above it with a
    // schema.
    let mut roots: Vec<Root> = Vec::new();
    let mut root_of_object: Vec<Option<usize>> = vec![None; count];
    let mut root_index: HashMap<usize, usize> = HashMap::new();
    for (index, info) in infos.iter().enumerate() {
        let Some(raw) = info.settings.get(SCHEMA) else {
            continue;
        };
        let text = raw
            .text()
            .with_context(|| format!("{}'s {SCHEMA} is not text", objects[index].name))?;
        let version = info
            .settings
            .get(DATABASE)
            .and_then(|raw| raw.text().ok())
            .unwrap_or_default()
            .to_owned();
        root_index.insert(index, roots.len());
        roots.push(Root {
            numbers: schema::parse_version(&version),
            version,
            schema: schema::read(text)
                .with_context(|| format!("Failed to read {}'s {SCHEMA}", objects[index].name))?,
        });
    }
    for (index, root) in root_of_object.iter_mut().enumerate() {
        let mut at = Some(index);
        let mut depth = 0;
        while let Some(object) = at {
            if let Some(&found) = root_index.get(&object) {
                *root = Some(found);
                break;
            }
            depth += 1;
            if depth > count {
                break;
            }
            at = objects[object].parent;
        }
    }
    let reader_version = schema::version(database);
    let reader_numbers = schema::parse_version(&reader_version);
    let versions: BTreeSet<&str> = roots
        .iter()
        .map(|root| root.version.as_str())
        .filter(|version| *version != reader_version)
        .collect();
    for version in versions {
        warn!(
            "The FBX was written with the reflection database of Roblox {version} and is read \
             with {reader_version}'s"
        );
    }

    // Places, in Roblox's world: a bone's axes its own, any other node's
    // Blender's, and a part's mesh's its frame centred on its bounds.
    let mut worlds: Vec<Frame> = affines
        .iter()
        .enumerate()
        .map(|(index, affine)| {
            // A cage's mesh is at its node's place, which is its origin.
            if let Some(mesh) = meshes.get(&index)
                && !cage_nodes.contains_key(&index)
            {
                // A union is off its mesh's bounds by its shape's centre.
                let centre = match infos[index].settings.get(unions::CENTRE).map(Raw::text) {
                    Some(Ok(text)) => unions::read_centre(text),
                    _ => None,
                };
                return match centre {
                    Some(centre) => mesh.frame.mul(&Frame {
                        rotation: math::IDENTITY,
                        position: [0, 1, 2].map(|axis| -centre[axis] * mesh.size[axis]),
                    }),
                    None => mesh.frame,
                };
            }
            let rotation = math::rotation_of(&affine.linear).unwrap_or(BLENDER_TO_ROBLOX);
            let attribute = objects[index]
                .attribute
                .as_ref()
                .map(|attribute| attribute.class.as_str());
            Frame {
                rotation: match attribute {
                    _ if objects[index].kind == Kind::Bone => rotation,
                    Some("Light") => rotation,
                    Some("Camera") => math::mul(&rotation, &math::transpose(&lights::CAMERA_AXES)),
                    _ => math::mul(&rotation, &math::transpose(&BLENDER_TO_ROBLOX)),
                },
                position: affine.translation,
            }
        })
        .collect();
    let bone_lengths = bone_lengths(objects, &worlds);
    // The largest coordinate of each node's FBX ancestors' places, and of
    // its own and theirs.
    let mut above = vec![Noise::default(); count];
    let mut scales = vec![Noise::default(); count];
    for index in parents_first(objects) {
        above[index] = objects[index]
            .parent
            .map_or(Noise::default(), |parent| scales[parent]);
        let scale = worlds[index]
            .position
            .iter()
            .fold(above[index].scale, |largest, value| {
                largest.max(value.abs())
            });
        let is_bone = objects[index].kind == Kind::Bone;
        scales[index] = Noise {
            scale,
            is_through_bone: above[index].is_through_bone || is_bone,
            turn: above[index]
                .turn
                .max(euler_noise(&objects[index].local.linear))
                .max(if is_bone {
                    bone_noise(scale, bone_lengths[index])
                } else {
                    0.0
                }),
        };
    }
    // How far a bone's own bind may come back turned through Blender, in
    // radians, past the unedited level: Blender rebuilds each bone from its
    // own head and tail in float32, whatever its ancestors' noise.
    let own_turn = |index: usize| {
        if objects[index].kind == Kind::Bone {
            bone_noise(scales[index].scale, bone_lengths[index])
                + euler_noise(&objects[index].local.linear)
        } else {
            0.0
        }
    };
    let is_instance = |index: usize| infos[index].class.is_some();
    let class_of = |index: usize| infos[index].class.as_deref().unwrap_or_default();
    // A mesh is a part's only where its class is a part's.
    meshes.retain(|&index, _| is_part(database, class_of(index)));
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (index, object) in objects.iter().enumerate() {
        if let Some(parent) = object.parent {
            children[parent].push(index);
        }
    }
    for siblings in &mut children {
        siblings.sort_by(|a, b| {
            objects[*a]
                .name
                .as_bytes()
                .cmp(objects[*b].name.as_bytes())
                .then(a.cmp(b))
        });
    }
    // The skinned part each joint's bone carries: the one its Part1 names,
    // or an AnimationConstraint's Attachment1 is in, whose mesh hangs from
    // the armature.
    let mut skinned: HashMap<usize, usize> = HashMap::new();
    {
        let mut part_of_id: HashMap<String, usize> = HashMap::new();
        for &index in meshes.keys() {
            if !objects[index].clusters.is_empty()
                && let Some(Ok(id)) = infos[index].settings.get(ID).map(Raw::int)
            {
                part_of_id.insert(format!("#{id}"), index);
            }
        }
        let object_of_id: HashMap<String, usize> = (0..count)
            .filter_map(|index| match infos[index].settings.get(ID).map(Raw::int) {
                Some(Ok(id)) => Some((format!("#{id}"), index)),
                _ => None,
            })
            .collect();
        // The id of the part an attachment is in: its roblox_parent, which
        // a node under a skinned mesh always has, or its FBX parent's.
        let part_id_of = |attachment: usize| match infos[attachment].settings.get(PARENT) {
            Some(raw) => raw.int().ok().map(|id| format!("#{id}")),
            None => objects[attachment]
                .parent
                .and_then(|parent| infos[parent].settings.get(ID))
                .and_then(|raw| raw.int().ok())
                .map(|id| format!("#{id}")),
        };
        for (index, object) in objects.iter().enumerate() {
            let is_joint_bone =
                object.kind == Kind::Bone && native::is_joint_class(database, class_of(index));
            let carries_mesh = children[index]
                .iter()
                .any(|&child| meshes.contains_key(&child));
            if !is_joint_bone || carries_mesh {
                continue;
            }
            let named = |property: &str| {
                infos[index]
                    .values
                    .iter()
                    .find(|(name, _)| name == property)
                    .and_then(|(_, raw)| raw.text().ok())
            };
            let part1 = if schema::is_a(database, class_of(index), "AnimationConstraint") {
                named("Attachment1")
                    .and_then(|attachment| object_of_id.get(attachment))
                    .and_then(|&attachment| part_id_of(attachment))
            } else {
                named("Part1").map(str::to_owned)
            };
            if let Some(&part) = part1.and_then(|part1| part_of_id.get(&part1)) {
                skinned.entry(index).or_insert(part);
            }
        }
    }
    let skin_bone: HashMap<usize, usize> =
        skinned.iter().map(|(&bone, &part)| (part, bone)).collect();
    let hierarchy = native::Hierarchy {
        skinned,
        skin_bone,
        kinds: objects.iter().map(|object| object.kind).collect(),
        names: objects.iter().map(|object| object.name.clone()).collect(),
        parents: objects.iter().map(|object| object.parent).collect(),
        children,
        is_part_mesh: (0..count)
            .map(|index| meshes.contains_key(&index))
            .collect(),
        is_joint_bone: (0..count)
            .map(|index| {
                objects[index].kind == Kind::Bone
                    && native::is_joint_class(database, class_of(index))
            })
            .collect(),
    };
    // A skinned part rides its joint's bone, as its skin does: where the
    // bone is off its bind, as an export made posed has it, the part and
    // what hangs from its mesh move with the bone.
    for (&part, &bone) in &hierarchy.skin_bone {
        let Some(bind) = binds.get(&bone) else {
            continue;
        };
        if agree_at(bind, &worlds[bone], above[bone]) {
            continue;
        }
        let carry = worlds[bone].mul(&bind.inverse());
        let mut stack = vec![part];
        while let Some(node) = stack.pop() {
            worlds[node] = carry.mul(&worlds[node]);
            stack.extend(hierarchy.children[node].iter().copied());
        }
    }
    let value_of = |index: usize, name: &str| {
        infos[index]
            .values
            .iter()
            .find(|(value_name, _)| value_name == name)
            .map(|(_, raw)| raw)
    };
    let generic_value = |index: usize, place: Place| -> Option<Variant> {
        let ty = match place {
            Place::Part | Place::Attachment => Type::parse("CFrame"),
            Place::Model => Type::parse("OptionalCFrame"),
        }?;
        let raw = value_of(index, place_property(place))?;
        encoding::decode(raw, &ty, database, &mut |_| Ref::none()).ok()
    };
    // Whether a node is still where its instance's generic value puts it,
    // its parent's world given.
    let is_in_place = |index: usize, parent_world: &Frame| -> bool {
        match place_of(database, class_of(index)) {
            Some(place) => {
                let generic = generic_place(place, generic_value(index, place).as_ref());
                agree_at(
                    &in_world(place, &generic, parent_world),
                    &worlds[index],
                    above[index],
                )
            }
            None => agree_at(parent_world, &worlds[index], above[index]),
        }
    };
    let fbx_parent_world = |index: usize| {
        objects[index]
            .parent
            .map_or(Frame::IDENTITY, |parent| worlds[parent])
    };

    // Ids, each kept by one node.
    let instances: Vec<usize> = (0..count).filter(|&index| is_instance(index)).collect();
    let mut by_id: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    let mut given = Vec::new();
    for &index in &instances {
        match infos[index].settings.get(ID).map(Raw::int) {
            Some(Ok(id)) if id > 0 => by_id.entry(id).or_default().push(index),
            _ => given.push(index),
        }
    }
    let name_order = |a: &usize, b: &usize| {
        objects[*a]
            .name
            .as_bytes()
            .cmp(objects[*b].name.as_bytes())
            .then(a.cmp(b))
    };
    let mut lost_ids = BTreeSet::new();
    let mut node_of_id: BTreeMap<i64, usize> = BTreeMap::new();
    let highest = by_id.keys().last().copied().unwrap_or(0);
    for (&id, nodes) in &by_id {
        if let [only] = nodes[..] {
            node_of_id.insert(id, only);
            continue;
        }
        let in_place: Vec<usize> = nodes
            .iter()
            .copied()
            .filter(|&index| is_in_place(index, &fbx_parent_world(index)))
            .collect();
        let pool = if in_place.is_empty() {
            nodes.clone()
        } else {
            in_place
        };
        // Of meshes, the one whose geometry still has the name the writer
        // gave it: Blender names a copy's `.001`.
        let named = format!("#{id}");
        let has_its_geometry: Vec<usize> = pool
            .iter()
            .copied()
            .filter(|&index| {
                objects[index]
                    .geometry
                    .and_then(|geometry| geometry.props.get(1))
                    .and_then(|name| name.as_bytes())
                    .and_then(|name| name.split(|&byte| byte == 0).next())
                    .is_some_and(|name| name == named.as_bytes())
            })
            .collect();
        let pool = if has_its_geometry.is_empty() {
            pool
        } else {
            has_its_geometry
        };
        let keeper = *pool.iter().min_by(|a, b| name_order(a, b)).unwrap();
        node_of_id.insert(id, keeper);
        let others: Vec<usize> = nodes
            .iter()
            .copied()
            .filter(|&index| index != keeper)
            .collect();
        warn!(
            "The nodes {} have the id {id}, as a copy made in Blender has; {} keeps it, and the \
             others are new instances",
            nodes
                .iter()
                .map(|&index| objects[index].name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            objects[keeper].name
        );
        lost_ids.extend(others.iter().copied());
        given.extend(others);
    }
    given.sort_by(name_order);
    for (offset, &index) in given.iter().enumerate() {
        node_of_id.insert(highest + 1 + offset as i64, index);
    }

    // Parents.
    let fallback = |index: usize| -> Option<usize> {
        // A joint's bone carries its Part1, which is not its child.
        if hierarchy.is_joint_bone[index]
            && let Some(part) = hierarchy.carried(index)
        {
            return Some(part);
        }
        let is_part_node = is_part(database, class_of(index));
        let mut at = objects[index].parent;
        let mut depth = 0;
        while let Some(object) = at {
            if is_instance(object)
                && !hierarchy.is_joint_bone[object]
                && !(is_part_node && is_part(database, class_of(object)))
            {
                return Some(object);
            }
            depth += 1;
            if depth > count {
                return None;
            }
            at = objects[object].parent;
        }
        None
    };
    // Each node's parent by its roblox_parent: `Some(None)` for a root.
    let mut declared: HashMap<usize, Option<usize>> = HashMap::new();
    for &index in &instances {
        let Some(raw) = infos[index].settings.get(PARENT) else {
            continue;
        };
        match raw.int() {
            Ok(0) => {
                declared.insert(index, None);
            }
            Ok(id) => match node_of_id.get(&id) {
                Some(&parent) => {
                    declared.insert(index, Some(parent));
                }
                None => warn!(
                    "{}'s {PARENT} is {id}, which no node has, so it's under the instance above it",
                    objects[index].name
                ),
            },
            Err(error) => warn!("{}'s {PARENT} {error}", objects[index].name),
        }
    }
    let mut parents: HashMap<usize, Option<usize>> = HashMap::new();
    loop {
        for &index in &instances {
            parents.insert(
                index,
                match declared.get(&index) {
                    Some(parent) => *parent,
                    None => fallback(index),
                },
            );
        }
        let mut in_circle = BTreeSet::new();
        for &start in &instances {
            let mut path = vec![start];
            let mut at = parents[&start];
            while let Some(parent) = at {
                if let Some(position) = path.iter().position(|&seen| seen == parent) {
                    in_circle.extend(path[position..].iter().copied());
                    break;
                }
                if path.len() > count {
                    break;
                }
                path.push(parent);
                at = parents[&parent];
            }
        }
        if in_circle.is_empty() {
            break;
        }
        let mut is_changed = false;
        for &index in &in_circle {
            if declared.remove(&index).is_some() {
                is_changed = true;
                warn!(
                    "{}'s {PARENT} makes a circle of parents, so it's under the instance above it",
                    objects[index].name
                );
            }
        }
        if !is_changed {
            bail!(
                "The nodes {} are each other's parents",
                in_circle
                    .iter()
                    .map(|&index| objects[index].name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }

    // Names and order.
    let name_of = |index: usize| -> String {
        let name = &objects[index].name;
        // A joint's bone is named after its part, its joint by roblox_name.
        if hierarchy.is_joint_bone[index] {
            return match infos[index].settings.get(NAME).map(Raw::text) {
                Some(Ok(roblox_name)) => roblox_name.to_owned(),
                _ => names::without_number(name).to_owned(),
            };
        }
        instance_name(
            name,
            infos[index]
                .settings
                .get(NAME)
                .and_then(|raw| raw.text().ok()),
        )
    };
    let order_of = |index: usize| -> i64 {
        infos[index]
            .settings
            .get(ORDER)
            .and_then(|raw| raw.int().ok())
            .unwrap_or(i64::MAX)
    };
    let mut children: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for &index in &instances {
        children.entry(parents[&index]).or_default().push(index);
    }
    let names: HashMap<usize, String> = instances
        .iter()
        .map(|&index| (index, name_of(index)))
        .collect();
    for siblings in children.values_mut() {
        siblings.sort_by(|a, b| {
            order_of(*a)
                .cmp(&order_of(*b))
                .then(names[a].as_bytes().cmp(names[b].as_bytes()))
                .then(a.cmp(b))
        });
    }

    // A cluster's bone by the name a skin gives it: a `Bone`'s name, else
    // its node's, as a skin stored it where one did (a face bone can be
    // named `LeftUpperCenterEyelid.001`), else less the number Blender
    // gives a name it already has.
    let stored_names: HashSet<String> = infos
        .iter()
        .filter_map(|info| info.settings.get(skins::SKIN)?.text().ok())
        .filter_map(skins::read_stored)
        .flatten()
        .map(|stored| stored.name)
        .collect();
    let bone_name = |bone: usize| -> String {
        match names.get(&bone) {
            Some(name) if schema::is_a(database, class_of(bone), "Bone") => name.clone(),
            _ if stored_names.contains(&objects[bone].name) => objects[bone].name.clone(),
            _ => names::without_number(&objects[bone].name).to_owned(),
        }
    };
    // Each skinned mesh's stored skin, and the bones whose bind is still
    // the record stored, which an export with the armature at rest writes
    // as their place.
    let mut stored_skins: HashMap<usize, Vec<skins::Stored>> = HashMap::new();
    let mut is_bind_stored: HashSet<usize> = HashSet::new();
    for (&index, mesh) in &meshes {
        let Some(Ok(text)) = infos[index].settings.get(skins::SKIN).map(Raw::text) else {
            continue;
        };
        let Some(stored) = skins::read_stored(text) else {
            continue;
        };
        for cluster in &objects[index].clusters {
            let Some(bind) = binds.get(&cluster.bone) else {
                continue;
            };
            let name = bone_name(cluster.bone);
            if let Some(record) = stored
                .iter()
                .find(|record| record.is_linked && record.name == name)
                && skins::is_same_record(
                    &skins::stored_frame(&record.record),
                    &mesh.frame.inverse().mul(bind),
                    scales[index].scale,
                    own_turn(cluster.bone),
                )
            {
                is_bind_stored.insert(cluster.bone);
            }
        }
        stored_skins.insert(index, stored);
    }

    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let mut referents: HashMap<usize, Ref> = HashMap::new();
    let mut tree_roots = Vec::new();
    let mut stack: Vec<(usize, Ref)> = children
        .get(&None)
        .map(|roots| {
            roots
                .iter()
                .rev()
                .map(|&index| (index, dom.root_ref()))
                .collect()
        })
        .unwrap_or_default();
    while let Some((index, parent)) = stack.pop() {
        let referent = dom.insert(
            parent,
            InstanceBuilder::new(class_of(index)).with_name(names[&index].as_str()),
        );
        if parent == dom.root_ref() {
            tree_roots.push(referent);
        }
        referents.insert(index, referent);
        if let Some(below) = children.get(&Some(index)) {
            stack.extend(below.iter().rev().map(|&child| (child, referent)));
        }
    }

    // Properties.
    let mut unresolved = Vec::new();
    let mut moved = HashMap::new();
    for &index in &instances {
        let referent = referents[&index];
        let class = class_of(index);
        let name = &names[&index];
        let root = root_of_object[index].map(|root| &roots[root]);
        let writer_numbers = root.and_then(|root| root.numbers.clone());
        let is_writer_newer = match (&writer_numbers, &reader_numbers) {
            (Some(writer), Some(reader)) => writer > reader,
            _ => false,
        };
        let listed = |property: &str| -> Option<&Type> {
            root.and_then(|root| root.schema.get(class)?.get(property))
                .or_else(|| {
                    roots
                        .iter()
                        .find_map(|root| root.schema.get(class)?.get(property))
                })
        };
        let is_class_listed = roots.iter().any(|root| root.schema.contains_key(class));

        let mut found_refs: Vec<(String, String)> = Vec::new();
        let mut resolve = |property: &str, text: &str| -> Ref {
            if let Some(id) = text.strip_prefix('#').and_then(|id| id.parse::<i64>().ok())
                && let Some(node) = node_of_id.get(&id)
                && let Some(&found) = referents.get(node)
            {
                return found;
            }
            found_refs.push((property.to_owned(), text.to_owned()));
            Ref::none()
        };

        let mut values: BTreeMap<Ustr, Variant> = BTreeMap::new();
        let mut migrations: Vec<(&PropertyMigration, Variant)> = Vec::new();
        let mut attributes = Attributes::new();
        let mut attribute_raws: Vec<(&String, &Raw)> = Vec::new();
        for (property, raw) in &infos[index].values {
            let failed = || format!("Failed to read {name}'s {property}");
            if infos[index].is_inferred
                && is_part(database, class)
                && !matches!(
                    schema::lookup(database, class, property),
                    Known::Serialised { .. }
                )
                && shapes::SHAPE_CLASSES.iter().any(|shape| {
                    matches!(
                        schema::lookup(database, shape, property),
                        Known::Serialised { .. } | Known::Migrates(_)
                    )
                })
            {
                warn!(
                    "{name}'s {property} is left out: it's a property of the part it was, which \
                     its {class} hasn't"
                );
                continue;
            }
            if schema::SET_APART.contains(&property.as_str()) {
                warn!(
                    "{name}'s custom property {property} is left out: rbx-fbx sets {property} itself"
                );
                continue;
            }
            if let Some(ty) = listed(property) {
                let value = match encoding::decode(raw, ty, database, &mut |text| {
                    resolve(property, text)
                }) {
                    Ok(value) => value,
                    Err(error) if matches!(ty, Type::Enum(_)) => {
                        warn!("{name}'s {property} is left out: {error:#}");
                        continue;
                    }
                    Err(error) => return Err(error).with_context(failed),
                };
                place_value(
                    database,
                    class,
                    property,
                    value,
                    Some(is_writer_newer),
                    &root.map_or_else(String::new, |root| root.version.clone()),
                    &reader_version,
                    name,
                    &mut values,
                    &mut migrations,
                );
                continue;
            }
            match schema::lookup(database, class, property) {
                Known::Serialised {
                    name: canonical,
                    ty,
                } if !is_class_listed => {
                    let value =
                        encoding::decode(raw, &ty, database, &mut |text| resolve(property, text))
                            .with_context(failed)?;
                    values.insert(Ustr::from(canonical), value);
                }
                Known::Serialised { .. } => {
                    warn!(
                        "{name}'s custom property {property} is an attribute, as the database it \
                         was written with has no such property of {class}, and {reader_version}'s \
                         has"
                    );
                    attribute_raws.push((property, raw));
                }
                Known::Migrates(_) | Known::NotSerialised => bail!(
                    "{name}'s custom property {property} is named after a property of {class} that \
                     isn't in a file, which a custom property can't set"
                ),
                Known::Unknown => attribute_raws.push((property, raw)),
            }
        }

        if let Some(raw) = infos[index].settings.get(PROPERTIES) {
            let text = raw
                .text()
                .with_context(|| format!("{name}'s {PROPERTIES} is not text"))?;
            for fields in encoding::read_items(text) {
                let [property, ty, value] = &fields[..] else {
                    bail!("{name}'s {PROPERTIES} has an item that is not name;Type;value");
                };
                let ty = Type::parse(ty).with_context(|| {
                    format!("{name}'s {PROPERTIES} gives {property} the type {ty:?}")
                })?;
                let value =
                    encoding::decode(&Raw::Text(value.clone()), &ty, database, &mut |text| {
                        resolve(property, text)
                    })
                    .with_context(|| format!("Failed to read {name}'s {property}"))?;
                place_value(
                    database,
                    class,
                    property,
                    value,
                    None,
                    "",
                    &reader_version,
                    name,
                    &mut values,
                    &mut migrations,
                );
            }
        }

        let types = attribute_types(infos[index].settings.get(TYPES))
            .with_context(|| format!("Failed to read {name}'s {TYPES}"))?;
        for (attribute, raw) in attribute_raws {
            if !to_model::is_attribute_name(attribute) {
                warn!(
                    "{name}'s custom property {attribute:?} is no attribute name, so it's left out"
                );
                continue;
            }
            let failed = || format!("Failed to read {name}'s attribute {attribute}");
            let value = match types.get(attribute.as_str()) {
                Some(ty) => encoding::decode(raw, ty, database, &mut |_| Ref::none())
                    .with_context(failed)?,
                None => match (inferred_type(attribute, raw).with_context(failed)?, raw) {
                    (ty, Raw::Text(text)) if ty == Type::BINARY_STRING => {
                        Variant::BinaryString(text.as_bytes().to_vec().into())
                    }
                    (ty, raw) => encoding::decode(raw, &ty, database, &mut |_| Ref::none())
                        .with_context(failed)?,
                },
            };
            attributes.insert(attribute.clone(), value);
        }
        if let Some(raw) = infos[index].settings.get(ATTRIBUTES) {
            let text = raw
                .text()
                .with_context(|| format!("{name}'s {ATTRIBUTES} is not text"))?;
            for fields in encoding::read_items(text) {
                let [attribute, ty, value] = &fields[..] else {
                    bail!("{name}'s {ATTRIBUTES} has an item that is not name;Type;value");
                };
                let ty = attribute_type(ty).with_context(|| {
                    format!("{name}'s {ATTRIBUTES} gives {attribute} the type {ty:?}")
                })?;
                let value = encoding::decode(&Raw::Text(value.clone()), &ty, database, &mut |_| {
                    Ref::none()
                })
                .with_context(|| format!("Failed to read {name}'s attribute {attribute}"))?;
                attributes.insert(attribute.clone(), value);
            }
        }
        if !attributes.is_empty() {
            values.insert(Ustr::from("Attributes"), Variant::Attributes(attributes));
        }
        if let Some(raw) = infos[index].settings.get(TAGS) {
            let text = raw
                .text()
                .with_context(|| format!("{name}'s {TAGS} is not text"))?;
            let tags = encoding::read_list(text);
            if !tags.is_empty() {
                values.insert(Ustr::from("Tags"), Variant::Tags(Tags::from(tags)));
            }
        }

        for (migration, value) in migrations {
            match migration.perform(&value) {
                Ok(migrated) => {
                    for &target in migration.new_property_names() {
                        values
                            .entry(Ustr::from(target))
                            .or_insert_with(|| migrated.clone());
                    }
                }
                Err(error) => warn!("{name}'s property couldn't be migrated: {error}"),
            }
        }

        if lost_ids.contains(&index) {
            for own in OWN_IDS {
                values.remove(&Ustr::from(own));
            }
        }

        // The native form: the node's place. A part's mesh's is read with
        // its joints below.
        if let Some(place) = place_of(database, class)
            && !hierarchy.is_part_mesh[index]
        {
            let property = Ustr::from(place_property(place));
            let generic = generic_place(place, values.get(&property));
            let parent_world = parents[&index].map_or(Frame::IDENTITY, |parent| worlds[parent]);
            // A bone at its bind, where the generic value isn't, was exported
            // with its armature at rest, so the generic value stands.
            let is_at_bind = is_bind_stored.contains(&index)
                && binds
                    .get(&index)
                    .is_some_and(|bind| agree_at(bind, &worlds[index], above[index]));
            if !is_at_bind
                && !agree_at(
                    &in_world(place, &generic, &parent_world),
                    &worlds[index],
                    above[index],
                )
            {
                let native = match place {
                    Place::Attachment => parent_world.inverse().mul(&worlds[index]),
                    Place::Part | Place::Model => worlds[index],
                };
                // No value is the origin, the generic place.
                let stored = match values.get(&property) {
                    Some(Variant::CFrame(cframe) | Variant::OptionalCFrame(Some(cframe))) => {
                        *cframe
                    }
                    _ => to_model::cframe(&Frame::IDENTITY),
                };
                let cframe = merged_cframe(Some(&stored), &native, above[index]);
                moved.insert(index, stored);
                values.insert(
                    property,
                    match place {
                        Place::Model => Variant::OptionalCFrame(Some(cframe)),
                        Place::Part | Place::Attachment => Variant::CFrame(cframe),
                    },
                );
            }
        }

        // Every property the database writes, from its default where the
        // node has none.
        if let Some(descriptor) = schema::class(database, class) {
            for property in schema::serialised(database, class).into_keys() {
                let key = Ustr::from(property.as_str());
                if values.contains_key(&key) {
                    continue;
                }
                if let Some(default) = database.find_default_property(descriptor, &property) {
                    values.insert(key, default.clone());
                }
            }
        }

        let instance = dom.get_by_ref_mut(referent).unwrap();
        instance.properties.extend(values);
        unresolved.extend(found_refs.into_iter().map(|(property, reference)| {
            warn!(
                "{name}'s {property} names {reference}, which isn't in the FBX, so it's left empty"
            );
            Unresolved {
                instance: referent,
                property,
                reference,
            }
        }));
    }

    let ids: HashMap<usize, i64> = node_of_id.iter().map(|(&id, &node)| (node, id)).collect();
    let classes: Vec<Option<String>> = infos.iter().map(|info| info.class.clone()).collect();
    let mut stored_hashes = HashMap::new();
    let mut placeholders = HashSet::new();
    for (index, info) in infos.iter().enumerate() {
        if let Some(Ok(hash)) = info.settings.get(MESH_HASH).map(Raw::text) {
            stored_hashes.insert(index, hash.to_owned());
        }
        if matches!(info.settings.get(PLACEHOLDER).map(Raw::int), Some(Ok(1))) {
            placeholders.insert(index);
        }
    }
    let mut held: HashMap<usize, BTreeMap<String, String>> = HashMap::new();
    let mut held_images: HashMap<usize, BTreeMap<String, looks::Held>> = HashMap::new();
    for (index, info) in infos.iter().enumerate() {
        let Some(raw) = info.settings.get(IDS) else {
            continue;
        };
        let items = looks::read_held(raw)
            .with_context(|| format!("{}'s {IDS} is not text", objects[index].name))?;
        held.insert(
            index,
            items
                .iter()
                .map(|(property, held)| (property.clone(), held.uri.clone()))
                .collect(),
        );
        held_images.insert(index, items);
    }
    // Each skinned part's mesh file, of its clusters.
    let mut skinned_parts: Vec<usize> = meshes
        .keys()
        .copied()
        .filter(|&index| {
            !objects[index].clusters.is_empty()
                && schema::is_a(database, class_of(index), "MeshPart")
        })
        .collect();
    skinned_parts.sort_unstable();
    for index in skinned_parts {
        let object = &objects[index];
        let failed = || format!("Failed to read the mesh {}", object.name);
        let Some(shape) = to_model::shape(object, &affines[index]).with_context(failed)? else {
            continue;
        };
        let clusters: Vec<skins::ClusterIn> = object
            .clusters
            .iter()
            .map(|cluster| {
                let mut ancestors = Vec::new();
                let mut at = objects[cluster.bone].parent;
                while let Some(above) = at
                    && objects[above].kind == Kind::Bone
                    && ancestors.len() <= count
                {
                    ancestors.push(bone_name(above));
                    at = objects[above].parent;
                }
                skins::ClusterIn {
                    name: bone_name(cluster.bone),
                    ancestors,
                    link: binds
                        .get(&cluster.bone)
                        .copied()
                        .unwrap_or(worlds[cluster.bone]),
                    turn: own_turn(cluster.bone),
                    weights: cluster.weights.clone(),
                }
            })
            .collect();
        let stored = stored_skins.get(&index);
        if stored.is_none() && infos[index].settings.contains_key(skins::SKIN) {
            warn!(
                "{}'s {} isn't as rbx-fbx writes it, so its skin's bones are its clusters'",
                object.name,
                skins::SKIN
            );
        }
        let stored_hash = match infos[index].settings.get(skins::SKIN_HASH).map(Raw::text) {
            Some(Ok(text)) => Some(text),
            _ => None,
        };
        let mesh = meshes.get_mut(&index).expect("a skinned part has its mesh");
        let read = skins::read(&skins::ReadSkin {
            name: names.get(&index).map_or("", String::as_str),
            triangles: &shape.triangles,
            points: &shape.points,
            frame: mesh.frame,
            clusters: &clusters,
            stored: stored.map(Vec::as_slice),
            stored_hash,
            scale: scales[index].scale,
        });
        if !read.kept_in_noise.is_empty() {
            let names: Vec<&str> = read
                .kept_in_noise
                .iter()
                .map(|(name, _)| name.as_str())
                .collect();
            let most = read
                .kept_in_noise
                .iter()
                .map(|&(_, turn)| turn)
                .fold(0.0, f64::max);
            warn!(
                "{}'s skin keeps the records stored of {}, as Blender rebuilds a bone from its \
                 head and tail in float32 and so turns a short bone far from the origin: an edit \
                 up to {:.3} degrees here can't be told from Blender's float32 noise",
                object.name,
                names.join(", "),
                (most + 0.0001).to_degrees()
            );
        }
        if read.over_four > 0 {
            warn!(
                "{} of {}'s vertices are moved by more than four bones, so they keep the four \
                 largest, as Roblox takes four",
                read.over_four, object.name
            );
        }
        if read.unweighted > 0 {
            warn!(
                "{} of {}'s vertices have no weight, so its own bone moves them",
                read.unweighted, object.name
            );
        }
        let is_geometry_unchanged = matches!(
            infos[index].settings.get(MESH_HASH).map(Raw::text),
            Some(Ok(hash)) if hash == mesh.hash
        );
        let has_facs = matches!(
            infos[index].settings.get(skins::FACS).map(Raw::int),
            Some(Ok(1))
        );
        let face = faces.get(&index);
        let is_skin_unchanged = read.is_unchanged && face.is_none_or(|face| face.is_unchanged);
        let is_new_file = !(is_geometry_unchanged && is_skin_unchanged);
        mesh.mesh = match face {
            // A new file is a 5.00 one with the FACS data, edited or not.
            Some(face) if is_new_file => {
                let file = mesh_file::read(&read.bytes)?;
                let names: Vec<&str> = file
                    .skin
                    .iter()
                    .flat_map(|skin| skin.bones.iter().map(|bone| bone.name.as_str()))
                    .collect();
                let missing: Vec<&str> = face
                    .facs
                    .bones
                    .iter()
                    .map(String::as_str)
                    .filter(|name| !names.contains(name))
                    .collect();
                if !missing.is_empty() {
                    warn!(
                        "{}'s new mesh has no bone {} of its FACS data, whose poses of it Roblox \
                         won't play",
                        object.name,
                        missing.join(", ")
                    );
                }
                super::facs::with_facs(&read.bytes, &face.bytes(true))
            }
            _ => {
                if has_facs && face.is_none() && is_new_file {
                    warn!(
                        "{}'s mesh is a new one, and the FACS data its mesh file had doesn't \
                         read, so the face's poses are dropped",
                        object.name
                    );
                }
                read.bytes
            }
        };
        mesh.is_skinned = true;
        mesh.is_skin_unchanged = is_skin_unchanged;
    }

    let files = native::read(
        &native::ReadScene {
            hierarchy: &hierarchy,
            classes: &classes,
            referents: &referents,
            worlds: &worlds,
            meshes: &meshes,
            scales: &scales,
            moved: &moved,
            stored_hashes: &stored_hashes,
            placeholders: &placeholders,
            ids: &ids,
            held: &held,
        },
        &mut dom,
        database,
    );

    let mut files = files;
    let new_meshes: HashSet<Ref> = files
        .iter()
        .filter(|file| file.property == "MeshContent" && !file.is_unchanged)
        .map(|file| file.instance)
        .collect();
    files.extend(cages::read(
        &cages::ReadCages {
            new_meshes: &new_meshes,
            objects,
            cages: &cage_nodes,
            classes: &classes,
            referents: &referents,
            parents: &parents,
            affines: &affines,
            worlds: &worlds,
            noise: &scales,
            ids: &ids,
            held: &held,
        },
        &mut dom,
        database,
    )?);

    lights::read(
        &lights::ReadLights {
            objects,
            classes: &classes,
            referents: &referents,
            worlds: &worlds,
            parents: &parents,
            noise: &scales,
        },
        &mut dom,
        database,
    );

    files.extend(looks::read(
        &looks::ReadLooks {
            objects,
            materials: file_materials,
            material_nodes: &material_nodes,
            classes: &classes,
            referents: &referents,
            affines: &affines,
            is_part_mesh: &hierarchy.is_part_mesh,
            stored_hashes: &stored_hashes,
            placeholders: &placeholders,
            ids: &ids,
            held: &held_images,
            beside,
            noise: &scales,
        },
        &mut dom,
        database,
    )?);

    // An image of a material node is held by the mesh it is a material of:
    // the material node is the reader's, not the file's.
    for file in &mut files {
        while objects[file.node].id == 0
            && let Some(parent) = objects[file.node].parent
        {
            file.node = parent;
        }
    }

    Ok(Read {
        dom,
        roots: tree_roots,
        unresolved,
        files,
        instances: referents,
    })
}

/// A mesh's triangles as a part's mesh: its place and size from its frame
/// and bounds, its mesh file, each position divided by `divide`, and the
/// hash of its geometry. `None` for a mesh with no faces.
pub fn part_mesh(
    object: &super::scene::Object,
    affine: &Affine,
    divide: Vec3,
) -> anyhow::Result<Option<native::PartMesh>> {
    let failed = || format!("Failed to read the mesh {}", object.name);
    let Some(mut shape) = to_model::shape(object, affine).with_context(failed)? else {
        return Ok(None);
    };
    let geometry =
        geometry::read(object.geometry.context("A mesh has no geometry")?).with_context(failed)?;
    let triangles: Vec<[(Vec3, [f64; 2]); 3]> = geometry
        .triangles
        .iter()
        .map(|triangle| triangle.map(|corner| (corner.position, corner.uv.unwrap_or([0.0, 0.0]))))
        .collect();
    if divide != [1.0; 3] {
        for corner in shape.triangles.iter_mut().flatten() {
            for (position, divide) in corner.position.iter_mut().zip(divide) {
                *position /= divide;
            }
        }
    }
    Ok(Some(native::PartMesh {
        frame: shape.frame,
        size: shape.size,
        mesh: mesh::write(&shape.triangles),
        triangles: shape.triangles,
        hash: shapes::hash(&triangles),
        is_skinned: false,
        is_skin_unchanged: true,
    }))
}

/// A `roblox_types` list, `name: Type` pairs split by commas.
fn attribute_types(raw: Option<&Raw>) -> anyhow::Result<BTreeMap<String, Type>> {
    let mut types = BTreeMap::new();
    let Some(raw) = raw else {
        return Ok(types);
    };
    for entry in raw
        .text()?
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
    {
        let Some((name, ty)) = entry.split_once(':') else {
            bail!("{entry:?} is not \"name: Type\"");
        };
        let (name, ty) = (name.trim(), ty.trim());
        let ty = attribute_type(ty).with_context(|| format!("{ty:?} is no type"))?;
        types.insert(name.to_owned(), ty);
    }
    Ok(types)
}

/// Puts a property the writer listed, or carried in `roblox_properties`
/// (where `is_writer_newer` is `None`), where the reader's database says it
/// goes (`docs/mapping.md`, Database versions).
#[allow(clippy::too_many_arguments)]
fn place_value<'db>(
    database: &'db ReflectionDatabase<'db>,
    class: &str,
    property: &str,
    value: Variant,
    is_writer_newer: Option<bool>,
    writer_version: &str,
    reader_version: &str,
    name: &str,
    values: &mut BTreeMap<Ustr, Variant>,
    migrations: &mut Vec<(&'db PropertyMigration<'db>, Variant)>,
) {
    match schema::lookup(database, class, property) {
        Known::Serialised {
            name: canonical, ..
        } => {
            values.insert(Ustr::from(canonical), value);
        }
        Known::Migrates(migration) => migrations.push((migration, value)),
        Known::NotSerialised => warn!(
            "{name}'s {property} is left out: {reader_version}'s database doesn't write it in a file"
        ),
        Known::Unknown => match is_writer_newer {
            Some(false) => warn!(
                "{name}'s {property} is left out: Roblox {writer_version}'s database has it and \
                 {reader_version}'s has removed it"
            ),
            Some(true) => {
                warn!(
                    "{name}'s {property} is kept as a property {reader_version}'s database doesn't \
                     know, from Roblox {writer_version}'s"
                );
                values.insert(Ustr::from(property), value);
            }
            None => {
                values.insert(Ustr::from(property), value);
            }
        },
    }
}
