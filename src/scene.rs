//! Reads a skeleton, its animation curves and the clip's settings out of an
//! FBX node tree, and for a model every object with its transform, mesh,
//! material colour and custom properties.

use super::{
    Priority,
    math::{self, Mat3, Vec3},
    reader::{Node, Property},
};
use anyhow::{Context, bail};
use std::collections::BTreeMap;

pub const TICKS_PER_SECOND: f64 = 46_186_158_000.0;
/// The highest frame rate read. A clip's keys at a thousandth of a second
/// land on its frames.
const MAX_FPS: f64 = 1000.0;
/// The deepest a bone is read, a root being 1 deep. A keyframe's poses nest
/// as the bones do, and are built and written by going down them.
pub const MAX_DEPTH: usize = 256;

#[derive(Clone)]
pub struct Scene {
    pub fps: f64,
    /// Depth first, roots and each bone's children sorted by name.
    pub bones: Vec<Bone>,
    pub is_looped: Option<bool>,
    pub priority: Option<Priority>,
    /// The bones `roblox_held` names, by index, sorted.
    pub held: Vec<usize>,
    /// `roblox_nlerp`: whether the sequence the file was exported from plays
    /// on Roblox's fast path.
    pub is_nlerp: Option<bool>,
}

#[derive(Clone)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub translation: Channel,
    pub rotation: Channel,
    pub rotation_order: [usize; 3],
    /// `Rpre` and `Rpost^-1`, when `RotationActive` is on.
    pub pre_post: Option<(Mat3, Mat3)>,
}

/// One `Lcl` property: its static value, which is the rest, and on each axis
/// either a curve or the value the axis holds without one.
#[derive(Clone)]
pub struct Channel {
    pub value: Vec3,
    pub axes: [Axis; 3],
}

#[derive(Clone)]
pub enum Axis {
    Curve(Curve),
    Held(f64),
}

#[derive(Clone)]
pub struct Curve {
    pub times: Vec<i64>,
    pub values: Vec<f32>,
    pub interpolations: Vec<Interpolation>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Interpolation {
    Constant,
    Linear,
    Cubic,
}

impl Bone {
    pub fn is_animated(&self) -> bool {
        self.translation
            .curves()
            .chain(self.rotation.curves())
            .next()
            .is_some()
    }
}

impl Channel {
    pub fn curves(&self) -> impl Iterator<Item = &Curve> {
        self.axes.iter().filter_map(|axis| match axis {
            Axis::Curve(curve) => Some(curve),
            Axis::Held(_) => None,
        })
    }

    pub fn sample(&self, tick: f64) -> Vec3 {
        [0, 1, 2].map(|axis| match &self.axes[axis] {
            Axis::Curve(curve) => curve.sample(tick),
            Axis::Held(value) => *value,
        })
    }
}

impl Curve {
    pub fn sample(&self, tick: f64) -> f64 {
        let last = self.times.len() - 1;
        if tick <= self.times[0] as f64 {
            return self.values[0].into();
        }
        if tick >= self.times[last] as f64 {
            return self.values[last].into();
        }

        let next = self.times.partition_point(|&time| (time as f64) <= tick);
        let index = next - 1;
        let from = f64::from(self.values[index]);
        if self.interpolations[index] == Interpolation::Constant {
            return from;
        }

        let to = f64::from(self.values[next]);
        let start = self.times[index] as f64;
        let alpha = (tick - start) / (self.times[next] as f64 - start);
        from + (to - from) * alpha
    }
}

struct Model<'a> {
    name: String,
    is_bone: bool,
    props: BTreeMap<&'a [u8], &'a [Property]>,
}

impl Model<'_> {
    fn vector(&self, name: &str, default: Vec3) -> anyhow::Result<Vec3> {
        let Some(values) = self.props.get(name.as_bytes()) else {
            return Ok(default);
        };
        let mut out = [0.0; 3];
        for (axis, value) in out.iter_mut().enumerate() {
            *value = values
                .get(axis)
                .and_then(Property::as_f64)
                .with_context(|| format!("{}'s {name} is not a vector", self.name))?;
        }
        if !out.iter().all(|value| value.is_finite()) {
            bail!("{}'s {name} is not finite", self.name);
        }
        Ok(out)
    }

    fn integer(&self, name: &str) -> Option<i64> {
        self.props.get(name.as_bytes())?.first()?.as_i64()
    }

    fn first(&self, name: &str) -> Option<&Property> {
        self.props.get(name.as_bytes())?.first()
    }
}

/// A `Properties70` node's `P` children by name, each with its values.
fn properties70(node: &Node) -> BTreeMap<&[u8], &[Property]> {
    let mut props = BTreeMap::new();
    let Some(list) = node.child("Properties70") else {
        return props;
    };
    for p in list.children_named("P") {
        if let Some(name) = p.props.first().and_then(Property::as_bytes) {
            props.insert(name, p.props.get(4..).unwrap_or_default());
        }
    }
    props
}

fn object_id(node: &Node) -> anyhow::Result<i64> {
    node.props
        .first()
        .and_then(Property::as_i64)
        .with_context(|| format!("An FBX {} has no id", node.name))
}

fn frame_rate(nodes: &[Node]) -> anyhow::Result<f64> {
    let settings = nodes
        .iter()
        .find(|node| node.name == "GlobalSettings")
        .context("FBX has no GlobalSettings")?;
    let props = properties70(settings);
    let time_mode = props
        .get(b"TimeMode".as_slice())
        .and_then(|values| values.first()?.as_i64())
        .unwrap_or(0);

    // Blender's table. Any other mode, 14 among them, is a custom rate.
    let fps = match time_mode {
        1 => 120.0,
        2 => 100.0,
        3 => 60.0,
        4 => 50.0,
        5 => 48.0,
        6 | 7 => 30.0,
        8 | 9 => 30.0 / 1.001,
        10 => 25.0,
        11 => 24.0,
        13 => 24.0 / 1.001,
        15 => 96.0,
        16 => 72.0,
        17 => 60.0 / 1.001,
        18 => 120.0 / 1.001,
        _ => props
            .get(b"CustomFrameRate".as_slice())
            .and_then(|values| values.first()?.as_f64())
            .with_context(|| {
                format!("FBX's TimeMode {time_mode} needs a CustomFrameRate, and it has none")
            })?,
    };
    if !(fps > 0.0 && fps <= MAX_FPS) {
        bail!("FBX's frame rate {fps} is not above 0 and at most {MAX_FPS}");
    }
    Ok(fps)
}

fn read_curve(node: &Node) -> anyhow::Result<Curve> {
    let times = match node.child("KeyTime").and_then(|n| n.props.first()) {
        Some(Property::I64Array(times)) => times.clone(),
        _ => bail!("An FBX AnimationCurve has no KeyTime"),
    };
    let values = match node.child("KeyValueFloat").and_then(|n| n.props.first()) {
        Some(Property::F32Array(values)) => values.clone(),
        Some(Property::F64Array(values)) => values.iter().map(|&v| v as f32).collect(),
        _ => bail!("An FBX AnimationCurve has no KeyValueFloat"),
    };
    if times.is_empty() || times.len() != values.len() {
        bail!("An FBX AnimationCurve has no keys, or not one value to each key");
    }
    if times.windows(2).any(|pair| pair[0] >= pair[1]) {
        bail!("An FBX AnimationCurve's keys are out of order");
    }
    // A float64 value past float32's range is infinite by now.
    if !values.iter().all(|value| value.is_finite()) {
        bail!("An FBX AnimationCurve has a value that is not finite");
    }

    let flags = match node.child("KeyAttrFlags").and_then(|n| n.props.first()) {
        Some(Property::I32Array(flags)) if !flags.is_empty() => flags.clone(),
        _ => vec![0x04],
    };
    let ref_counts = match node.child("KeyAttrRefCount").and_then(|n| n.props.first()) {
        Some(Property::I32Array(counts)) => counts.clone(),
        _ => Vec::new(),
    };

    // Each attribute in KeyAttrFlags covers the number of keys its
    // KeyAttrRefCount gives, in order.
    let mut interpolations = Vec::with_capacity(times.len());
    for (attr, flag) in flags.iter().enumerate() {
        let count = match ref_counts.get(attr) {
            Some(&count) => usize::try_from(count).unwrap_or(0),
            None => times.len(),
        };
        let interpolation = if flag & 0x02 != 0 {
            Interpolation::Constant
        } else if flag & 0x08 != 0 {
            Interpolation::Cubic
        } else {
            Interpolation::Linear
        };
        let remaining = times.len() - interpolations.len();
        interpolations.extend(std::iter::repeat_n(interpolation, count.min(remaining)));
    }
    let last = *interpolations.last().unwrap_or(&Interpolation::Linear);
    interpolations.resize(times.len(), last);

    Ok(Curve {
        times,
        values,
        interpolations,
    })
}

fn rotation_order(value: Option<i64>) -> anyhow::Result<[usize; 3]> {
    Ok(match value.unwrap_or(0) {
        // 6 is spherical, read as XYZ
        0 | 6 => [0, 1, 2],
        1 => [0, 2, 1],
        2 => [1, 2, 0],
        3 => [1, 0, 2],
        4 => [2, 0, 1],
        5 => [2, 1, 0],
        other => bail!("Unknown FBX RotationOrder {other}"),
    })
}

/// The bool custom property `name` holds: an int, 0 or 1, as Blender writes
/// a bool, or the string `"false"` or `"true"`. Any other value is an error.
fn read_bool(property: &Property, name: &str) -> anyhow::Result<bool> {
    match (property.as_i64(), property.as_bytes()) {
        (Some(0), _) | (_, Some(b"false")) => Ok(false),
        (Some(1), _) | (_, Some(b"true")) => Ok(true),
        _ => bail!("{name} must be a bool: 0 or 1, or \"false\" or \"true\""),
    }
}

fn read_priority(property: &Property) -> anyhow::Result<Priority> {
    if let Some(value) = property.as_i64() {
        return Priority::from_value(value)
            .with_context(|| format!("roblox_priority {value} is not an AnimationPriority"));
    }
    let name = property
        .as_bytes()
        .context("roblox_priority must be a string")?;
    let name = String::from_utf8_lossy(name);
    Priority::from_name(&name)
        .with_context(|| format!("roblox_priority {name:?} is not an AnimationPriority"))
}

/// The bones named in `roblox_held`, a comma-separated list.
fn read_held(property: &Property, bones: &[Bone]) -> anyhow::Result<Vec<usize>> {
    let names = property
        .as_bytes()
        .context("roblox_held must be a string")?;
    let names = String::from_utf8_lossy(names);
    let mut held = Vec::new();
    for name in names
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let index = bones
            .iter()
            .position(|bone| bone.name == name)
            .with_context(|| format!("roblox_held names {name:?}, which is not in the skeleton"))?;
        held.push(index);
    }
    held.sort_unstable();
    held.dedup();
    Ok(held)
}

pub fn read(nodes: &[Node]) -> anyhow::Result<Scene> {
    read_filtered(nodes, None)
}

/// One take of a file of several: the curves of its layers, on the bones
/// under its armature.
pub struct Take<'a> {
    pub layers: &'a [i64],
    pub armature: i64,
}

/// The file as [`read`] reads it, or only the take `take`.
pub fn read_filtered(nodes: &[Node], take: Option<&Take>) -> anyhow::Result<Scene> {
    let fps = frame_rate(nodes)?;

    let objects = nodes
        .iter()
        .find(|node| node.name == "Objects")
        .context("FBX has no Objects")?;

    let mut models = BTreeMap::new();
    // Each curve node's `d|X`, `d|Y` and `d|Z`: what an axis without a curve
    // holds.
    let mut curve_nodes = BTreeMap::new();
    let mut curves = BTreeMap::new();
    for node in &objects.children {
        match node.name.as_str() {
            "Model" => {
                let id = object_id(node)?;
                let name = node
                    .props
                    .get(1)
                    .and_then(Property::as_bytes)
                    .context("An FBX Model has no name")?;
                let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
                let is_bone = node
                    .props
                    .get(2)
                    .and_then(Property::as_bytes)
                    .is_some_and(|ty| ty == b"LimbNode");
                models.insert(
                    id,
                    Model {
                        name: String::from_utf8_lossy(name).into_owned(),
                        is_bone,
                        props: properties70(node),
                    },
                );
            }
            "AnimationCurveNode" => {
                let props = properties70(node);
                let defaults = [b"d|X", b"d|Y", b"d|Z"]
                    .map(|name| props.get(name.as_slice())?.first()?.as_f64());
                if !defaults.iter().flatten().all(|value| value.is_finite()) {
                    bail!("An FBX AnimationCurveNode has a value that is not finite");
                }
                curve_nodes.insert(object_id(node)?, defaults);
            }
            "AnimationCurve" => {
                curves.insert(object_id(node)?, node);
            }
            _ => {}
        }
    }

    let mut model_parents = BTreeMap::new();
    // (model, property) to curve node
    let mut channel_nodes = BTreeMap::new();
    // (curve node, axis) to curve
    let mut axis_curves = BTreeMap::new();

    let connections = nodes.iter().find(|node| node.name == "Connections");
    // The curve nodes of the take's layers.
    let in_take: Option<std::collections::BTreeSet<i64>> = take.map(|take| {
        connections
            .iter()
            .flat_map(|node| node.children_named("C"))
            .filter_map(|connection| {
                let kind = connection.props.first().and_then(Property::as_bytes)?;
                let child = connection.props.get(1).and_then(Property::as_i64)?;
                let parent = connection.props.get(2).and_then(Property::as_i64)?;
                (kind == b"OO" && curve_nodes.contains_key(&child) && take.layers.contains(&parent))
                    .then_some(child)
            })
            .collect()
    });
    for connection in connections.iter().flat_map(|node| node.children_named("C")) {
        let kind = connection.props.first().and_then(Property::as_bytes);
        let child = connection.props.get(1).and_then(Property::as_i64);
        let parent = connection.props.get(2).and_then(Property::as_i64);
        let property = connection.props.get(3).and_then(Property::as_bytes);
        let (Some(kind), Some(child), Some(parent)) = (kind, child, parent) else {
            continue;
        };
        if let Some(in_take) = &in_take
            && curve_nodes.contains_key(&child)
            && !in_take.contains(&child)
        {
            continue;
        }

        match (kind, property) {
            (b"OO", _)
                if models.contains_key(&child) && (parent == 0 || models.contains_key(&parent)) =>
            {
                model_parents.insert(child, parent);
            }
            (b"OP", Some(property)) if curve_nodes.contains_key(&child) => {
                let channel = match property {
                    b"Lcl Translation" => 0,
                    b"Lcl Rotation" => 1,
                    _ => continue,
                };
                if channel_nodes.insert((parent, channel), child).is_some() {
                    let name = models.get(&parent).map_or("?", |model| &model.name);
                    bail!(
                        "{name} has more than one animation on a property; export a single action"
                    );
                }
            }
            (b"OP", Some(property)) if curves.contains_key(&child) => {
                let axis = match property {
                    b"d|X" => 0,
                    b"d|Y" => 1,
                    b"d|Z" => 2,
                    _ => continue,
                };
                axis_curves.insert((parent, axis), child);
            }
            _ => {}
        }
    }

    // Of a take, only the bones under its armature.
    if let Some(take) = take {
        let ids: Vec<i64> = models.keys().copied().collect();
        for id in ids {
            let mut at = model_parents.get(&id).copied();
            let mut is_under = false;
            let mut depth = 0;
            while let Some(parent) = at
                && depth <= models.len()
            {
                if parent == take.armature {
                    is_under = true;
                    break;
                }
                at = model_parents.get(&parent).copied();
                depth += 1;
            }
            if !is_under {
                models.get_mut(&id).unwrap().is_bone = false;
            }
        }
    }

    let bone_parent = |id: i64| {
        model_parents
            .get(&id)
            .copied()
            .filter(|parent| models.get(parent).is_some_and(|model| model.is_bone))
    };

    let mut bone_children: BTreeMap<Option<i64>, Vec<i64>> = BTreeMap::new();
    for (&id, model) in &models {
        if model.is_bone {
            bone_children.entry(bone_parent(id)).or_default().push(id);
        }
    }

    for children in bone_children.values_mut() {
        children.sort_by(|a, b| models[a].name.as_bytes().cmp(models[b].name.as_bytes()));
    }

    let roots = bone_children.get(&None).cloned().unwrap_or_default();
    if roots.is_empty() {
        bail!("FBX has no skeleton (no LimbNode models)");
    }

    let read_channel = |id: i64, channel: usize, default: Vec3| -> anyhow::Result<Channel> {
        let model = &models[&id];
        let name = if channel == 0 {
            "Lcl Translation"
        } else {
            "Lcl Rotation"
        };
        let value = model.vector(name, default)?;
        let mut axes = value.map(Axis::Held);
        if let Some(curve_node) = channel_nodes.get(&(id, channel)) {
            for (axis, slot) in axes.iter_mut().enumerate() {
                match axis_curves.get(&(*curve_node, axis)) {
                    Some(curve) => {
                        *slot =
                            Axis::Curve(read_curve(curves[curve]).with_context(|| {
                                format!("Failed to read {}'s {name}", model.name)
                            })?);
                    }
                    None => {
                        if let Some(held) = curve_nodes[curve_node][axis] {
                            *slot = Axis::Held(held);
                        }
                    }
                }
            }
        }
        Ok(Channel { value, axes })
    };

    let mut bones: Vec<Bone> = Vec::new();
    let mut to_visit: Vec<(i64, Option<usize>, usize)> =
        roots.iter().rev().map(|&id| (id, None, 1)).collect();
    while let Some((id, parent, depth)) = to_visit.pop() {
        let model = &models[&id];
        if depth > MAX_DEPTH {
            bail!(
                "FBX's skeleton is more than {MAX_DEPTH} bones deep at {}",
                model.name
            );
        }
        let index = bones.len();
        if let Some(parent) = parent {
            bones[parent].children.push(index);
        }

        // RotationOrder, PreRotation and PostRotation only apply when
        // RotationActive is on.
        let is_rotation_active = model.integer("RotationActive").unwrap_or(0) != 0;
        let (rotation_order, pre_post) = if is_rotation_active {
            let pre = model.vector("PreRotation", [0.0; 3])?;
            let post = model.vector("PostRotation", [0.0; 3])?;
            (
                rotation_order(model.integer("RotationOrder"))
                    .with_context(|| format!("Failed to read {}'s RotationOrder", model.name))?,
                Some((
                    math::euler([0, 1, 2], &pre),
                    math::transpose(&math::euler([0, 1, 2], &post)),
                )),
            )
        } else {
            ([0, 1, 2], None)
        };

        bones.push(Bone {
            name: model.name.clone(),
            parent,
            children: Vec::new(),
            translation: read_channel(id, 0, [0.0; 3])?,
            rotation: read_channel(id, 1, [0.0; 3])?,
            rotation_order,
            pre_post,
        });

        if let Some(children) = bone_children.get(&Some(id)) {
            to_visit.extend(
                children
                    .iter()
                    .rev()
                    .map(|&child| (child, Some(index), depth + 1)),
            );
        }
    }

    // Clip settings live on a root bone or the model above it (Blender's
    // armature object), as custom properties.
    let mut holders = roots.clone();
    holders.extend(roots.iter().filter_map(|id| model_parents.get(id)));
    let mut is_looped = None;
    let mut priority = None;
    let mut held = None;
    let mut is_nlerp = None;
    for model in holders.iter().filter_map(|id| models.get(id)) {
        if is_looped.is_none()
            && let Some(property) = model.first("roblox_looped")
        {
            is_looped = Some(read_bool(property, "roblox_looped")?);
        }
        if is_nlerp.is_none()
            && let Some(property) = model.first("roblox_nlerp")
        {
            is_nlerp = Some(read_bool(property, "roblox_nlerp")?);
        }
        if priority.is_none()
            && let Some(property) = model.first("roblox_priority")
        {
            priority = Some(read_priority(property)?);
        }
        if held.is_none()
            && let Some(property) = model.first("roblox_held")
        {
            held = Some(read_held(property, &bones)?);
        }
    }

    Ok(Scene {
        fps,
        bones,
        is_looped,
        priority,
        held: held.unwrap_or_default(),
        is_nlerp,
    })
}

/// What an FBX `Model` is, by its third property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `LimbNode`, a bone.
    Bone,
    /// `Mesh`, with a `Geometry` connected to it.
    Mesh,
    /// `Null`: an empty, or the armature object above the bones.
    Null,
    Other,
}

/// A `Model` of the file, for a model's instances.
#[derive(Clone)]
pub struct Object<'a> {
    /// Its id in the file; 0 for a node the reader made.
    pub id: i64,
    pub name: String,
    pub kind: Kind,
    /// The object it hangs from, by index.
    pub parent: Option<usize>,
    /// Its transform in its parent's space: `Lcl Translation`, then its
    /// rotation as under Pose, then `Lcl Scaling`.
    pub local: math::Affine,
    /// `Lcl Scaling`.
    pub scaling: Vec3,
    /// The custom properties, `Properties70` entries flagged `U`, in order.
    pub properties: Vec<UserProperty<'a>>,
    /// A mesh's `Geometry`.
    pub geometry: Option<&'a Node>,
    /// The `DiffuseColor` of the first material connected to it, linear.
    pub colour: Option<Vec3>,
    /// Whether a `Skin` deformer bends its mesh.
    pub is_skinned: bool,
    /// The clusters of the `Skin` deformers on its mesh, in the order the
    /// file connects them.
    pub clusters: Vec<Cluster>,
    /// Its world transform in a `BindPose`, which is its rest where its
    /// `Lcl` values are a pose.
    pub bind: Option<math::Affine>,
    /// The materials in its slots, by index into `Objects::materials`, in
    /// the order the file connects them.
    pub materials: Vec<usize>,
    /// The `Light` or `Camera` its `NodeAttribute` is.
    pub attribute: Option<Attribute>,
}

/// A `NodeAttribute` of class `Light` or `Camera`: its properties that hold
/// numbers, by name, each with its values.
#[derive(Debug, Clone)]
pub struct Attribute {
    pub class: String,
    pub numbers: BTreeMap<String, Vec<f64>>,
}

impl Attribute {
    /// A property's first number.
    pub fn number(&self, name: &str) -> Option<f64> {
        self.numbers.get(name)?.first().copied()
    }
}

/// A `Cluster` of a mesh's skin: the bone it is on, the points of the mesh
/// it moves and by how much, and the bone's world transform at bind.
#[derive(Debug, Clone)]
pub struct Cluster {
    /// The bone, by its index among the objects.
    pub bone: usize,
    /// Each point, by its place in the geometry's `Vertices`, and its weight.
    pub weights: Vec<(usize, f64)>,
    /// `TransformLink`.
    pub link: Option<math::Affine>,
}

/// A `Material` of the file, with the images on its channels.
pub struct Material<'a> {
    pub name: String,
    /// The custom properties, as an object's.
    pub properties: Vec<UserProperty<'a>>,
    /// `DiffuseColor`, linear.
    pub colour: Option<Vec3>,
    /// `TransparencyFactor`.
    pub transparency: Option<f64>,
    /// Each channel an image is on (`DiffuseColor`, `NormalMap`) and the
    /// image, in the order the file connects them.
    pub images: Vec<(String, Image<'a>)>,
}

/// An image of the file: the file name of its `Video`'s `RelativeFilename`,
/// and its bytes where the file holds them. Its `FileName` and `Path`, which
/// hold the folder of whoever wrote it, are never read, and of
/// `RelativeFilename`, which Blender can write absolute, only the last part.
#[derive(Debug, Clone)]
pub struct Image<'a> {
    pub file: String,
    pub content: Option<&'a [u8]>,
}

#[derive(Clone)]
pub struct UserProperty<'a> {
    pub name: String,
    /// The FBX type, such as `double`, `int`, `KString` or `Vector`.
    pub kind: String,
    pub values: &'a [Property],
}

/// The last part of a path an FBX names, `/` or `\\` between its parts, so
/// that no folder of whoever wrote it is kept.
pub fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

pub struct Objects<'a> {
    /// In the order the file lists them.
    pub objects: Vec<Object<'a>>,
    /// The materials, in the order the file lists them.
    pub materials: Vec<Material<'a>>,
    /// `UnitScaleFactor`: how many centimetres a unit of the file is.
    pub unit_scale: f64,
}

/// How far apart two transforms may be and still be one, against the
/// larger of 1 and each entry.
const SAME_TRANSFORM: f64 = 1e-4;

fn is_same_transform(a: &math::Affine, b: &math::Affine) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= SAME_TRANSFORM * y.abs().max(1.0);
    a.linear
        .iter()
        .flatten()
        .zip(b.linear.iter().flatten())
        .chain(a.translation.iter().zip(&b.translation))
        .all(|(x, y)| near(*x, *y))
}

/// Each object's world transform at rest, and the objects whose `Lcl`
/// values put them elsewhere.
pub struct World {
    pub rest: Vec<math::Affine>,
    /// Objects with a `BindPose` transform that their `Lcl` values, and their
    /// parents', don't give: the file was exported posed.
    pub posed: Vec<usize>,
}

impl Objects<'_> {
    /// Each object's transform in the file's world space at rest: an object
    /// in a `BindPose` at its transform there, and any other at its parent's
    /// times its own.
    pub fn world(&self) -> anyhow::Result<World> {
        let rest = self.compose(true)?;
        let posed = self.compose(false)?;
        Ok(World {
            posed: (0..self.objects.len())
                .filter(|&index| {
                    self.objects[index]
                        .bind
                        .is_some_and(|bind| !is_same_transform(&posed[index], &bind))
                })
                .collect(),
            rest,
        })
    }

    /// Each object's transform in the file's world space as its `Lcl` values
    /// and its parents' put it, whatever its `BindPose`.
    pub fn placed(&self) -> anyhow::Result<Vec<math::Affine>> {
        self.compose(false)
    }

    fn compose(&self, use_bind: bool) -> anyhow::Result<Vec<math::Affine>> {
        let mut world: Vec<Option<math::Affine>> = vec![None; self.objects.len()];
        for index in 0..self.objects.len() {
            let mut chain = vec![index];
            let mut above = self.objects[index].parent;
            while let Some(parent) = above {
                if world[parent].is_some() {
                    break;
                }
                if chain.len() > MAX_DEPTH {
                    bail!(
                        "FBX's objects are more than {MAX_DEPTH} deep at {}, or hang from each other",
                        self.objects[index].name
                    );
                }
                chain.push(parent);
                above = self.objects[parent].parent;
            }
            for &object in chain.iter().rev() {
                if world[object].is_some() {
                    continue;
                }
                if use_bind && let Some(bind) = self.objects[object].bind {
                    world[object] = Some(bind);
                    continue;
                }
                let parent = self.objects[object]
                    .parent
                    .and_then(|parent| world[parent])
                    .unwrap_or(math::Affine::IDENTITY);
                world[object] = Some(parent.mul(&self.objects[object].local));
            }
        }
        Ok(world.into_iter().map(Option::unwrap).collect())
    }
}

/// The properties a `Properties70` holds that change where an object is and
/// that Blender never writes, which are ignored.
const IGNORED_TRANSFORMS: &[&str] = &[
    "RotationOffset",
    "RotationPivot",
    "ScalingOffset",
    "ScalingPivot",
    "GeometricTranslation",
    "GeometricRotation",
];

/// The properties of a `Properties70` that hold numbers, by name.
fn numbers_of(node: &Node) -> BTreeMap<String, Vec<f64>> {
    let mut numbers = BTreeMap::new();
    let Some(list) = node.child("Properties70") else {
        return numbers;
    };
    for p in list.children_named("P") {
        let Some(name) = p.props.first().and_then(Property::as_bytes) else {
            continue;
        };
        let values: Vec<f64> = p
            .props
            .get(4..)
            .unwrap_or_default()
            .iter()
            .filter_map(Property::as_f64)
            .collect();
        numbers.insert(String::from_utf8_lossy(name).into_owned(), values);
    }
    numbers
}

/// A `Properties70` node's custom properties: the `P` children flagged `U`.
fn user_properties(node: &Node) -> Vec<UserProperty<'_>> {
    let Some(list) = node.child("Properties70") else {
        return Vec::new();
    };
    list.children_named("P")
        .filter_map(|p| {
            let text = |index: usize| p.props.get(index).and_then(Property::as_bytes);
            let flags = text(3)?;
            if !flags.contains(&b'U') {
                return None;
            }
            Some(UserProperty {
                name: String::from_utf8_lossy(text(0)?).into_owned(),
                kind: String::from_utf8_lossy(text(1)?).into_owned(),
                values: p.props.get(4..).unwrap_or_default(),
            })
        })
        .collect()
}

fn local_transform(model: &Model) -> anyhow::Result<math::Affine> {
    for name in IGNORED_TRANSFORMS {
        if model.vector(name, [0.0; 3])? != [0.0; 3] {
            log::warn!("{}'s {name} is ignored", model.name);
        }
    }
    if model.vector("GeometricScaling", [1.0; 3])? != [1.0; 3] {
        log::warn!("{}'s GeometricScaling is ignored", model.name);
    }
    let inherit = model.integer("InheritType").unwrap_or(1);
    if inherit != 1 {
        log::warn!(
            "{}'s InheritType is {inherit}, and it's read as 1, its parent's transform times its own",
            model.name
        );
    }

    let rotation = math::euler(
        if model.integer("RotationActive").unwrap_or(0) != 0 {
            rotation_order(model.integer("RotationOrder"))
                .with_context(|| format!("Failed to read {}'s RotationOrder", model.name))?
        } else {
            [0, 1, 2]
        },
        &model.vector("Lcl Rotation", [0.0; 3])?,
    );
    let rotation = if model.integer("RotationActive").unwrap_or(0) != 0 {
        let pre = math::euler([0, 1, 2], &model.vector("PreRotation", [0.0; 3])?);
        let post = math::euler([0, 1, 2], &model.vector("PostRotation", [0.0; 3])?);
        math::mul(&pre, &math::mul(&rotation, &math::transpose(&post)))
    } else {
        rotation
    };
    Ok(local_affine(
        &rotation,
        &model.vector("Lcl Scaling", [1.0; 3])?,
        model.vector("Lcl Translation", [0.0; 3])?,
    ))
}

/// The transform of an object with the rotation `rotation`, its `Lcl
/// Rotation` with any pre- and post-rotation, the `Lcl Scaling` `scaling`
/// and the `Lcl Translation` `translation`.
pub fn local_affine(rotation: &Mat3, scaling: &Vec3, translation: Vec3) -> math::Affine {
    math::Affine {
        linear: [0, 1, 2].map(|row| [0, 1, 2].map(|col| rotation[row][col] * scaling[col])),
        translation,
    }
}

/// Reads every `Model` in the file, with how they hang from each other, their
/// meshes and their custom properties.
pub fn read_objects(nodes: &[Node]) -> anyhow::Result<Objects<'_>> {
    let objects = nodes
        .iter()
        .find(|node| node.name == "Objects")
        .context("FBX has no Objects")?;

    let unit_scale = nodes
        .iter()
        .find(|node| node.name == "GlobalSettings")
        .and_then(|settings| {
            properties70(settings)
                .get(b"UnitScaleFactor".as_slice())?
                .first()?
                .as_f64()
        })
        .unwrap_or(1.0);
    if !(unit_scale > 0.0 && unit_scale.is_finite()) {
        bail!("FBX's UnitScaleFactor {unit_scale} is not above 0");
    }

    let mut index_of = BTreeMap::new();
    let mut models = Vec::new();
    let mut geometries = BTreeMap::new();
    let mut materials = BTreeMap::new();
    let mut material_nodes = Vec::new();
    let mut material_index = BTreeMap::new();
    let mut textures = BTreeMap::new();
    let mut videos = BTreeMap::new();
    let mut skins = std::collections::BTreeSet::new();
    let mut cluster_nodes: BTreeMap<i64, &Node> = BTreeMap::new();
    let mut binds = BTreeMap::new();
    let mut attributes: BTreeMap<i64, Attribute> = BTreeMap::new();
    for node in &objects.children {
        match node.name.as_str() {
            "NodeAttribute" => {
                let class = node.props.get(2).and_then(Property::as_bytes);
                if let Some(class @ (b"Light" | b"Camera")) = class {
                    let class = String::from_utf8_lossy(class).into_owned();
                    let numbers = numbers_of(node);
                    attributes.insert(object_id(node)?, Attribute { class, numbers });
                }
            }
            "Model" => {
                let id = object_id(node)?;
                let name = node
                    .props
                    .get(1)
                    .and_then(Property::as_bytes)
                    .context("An FBX Model has no name")?;
                let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
                let kind = match node.props.get(2).and_then(Property::as_bytes) {
                    Some(b"LimbNode") => Kind::Bone,
                    Some(b"Mesh") => Kind::Mesh,
                    Some(b"Null") => Kind::Null,
                    _ => Kind::Other,
                };
                index_of.insert(id, models.len());
                models.push((
                    Model {
                        name: String::from_utf8_lossy(name).into_owned(),
                        is_bone: kind == Kind::Bone,
                        props: properties70(node),
                    },
                    kind,
                    node,
                ));
            }
            "Geometry" => {
                geometries.insert(object_id(node)?, node);
            }
            "Deformer" if node.props.get(2).and_then(Property::as_bytes) == Some(b"Skin") => {
                skins.insert(object_id(node)?);
            }
            "Deformer" if node.props.get(2).and_then(Property::as_bytes) == Some(b"Cluster") => {
                cluster_nodes.insert(object_id(node)?, node);
            }
            "Pose" if node.props.get(2).and_then(Property::as_bytes) == Some(b"BindPose") => {
                for pose_node in node.children_named("PoseNode") {
                    let id = pose_node
                        .child("Node")
                        .and_then(|id| id.props.first()?.as_i64());
                    let matrix = match pose_node.child("Matrix").and_then(|m| m.props.first()) {
                        Some(Property::F64Array(values)) if values.len() == 16 => values,
                        _ => bail!("A BindPose's PoseNode has no 4x4 Matrix"),
                    };
                    if !matrix.iter().all(|value| value.is_finite()) {
                        bail!("A BindPose's Matrix is not finite");
                    }
                    // By columns, the move in the last.
                    let bind = math::Affine {
                        linear: [0, 1, 2].map(|row| [0, 1, 2].map(|col| matrix[col * 4 + row])),
                        translation: [0, 1, 2].map(|row| matrix[12 + row]),
                    };
                    if let Some(id) = id {
                        binds.entry(id).or_insert(bind);
                    }
                }
            }
            "Material" => {
                let props = properties70(node);
                let colour = props
                    .get(b"DiffuseColor".as_slice())
                    .and_then(|values| {
                        let [r, g, b] = [0, 1, 2].map(|axis| values.get(axis)?.as_f64());
                        Some([r?, g?, b?])
                    })
                    .filter(|colour| colour.iter().all(|value| value.is_finite()));
                let transparency = props
                    .get(b"TransparencyFactor".as_slice())
                    .and_then(|values| values.first()?.as_f64())
                    .filter(|value| value.is_finite());
                let name = node
                    .props
                    .get(1)
                    .and_then(Property::as_bytes)
                    .unwrap_or_default();
                let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
                materials.insert(object_id(node)?, colour);
                material_index.insert(object_id(node)?, material_nodes.len());
                material_nodes.push(Material {
                    name: String::from_utf8_lossy(name).into_owned(),
                    properties: user_properties(node),
                    colour,
                    transparency,
                    images: Vec::new(),
                });
            }
            "Texture" => {
                textures.insert(object_id(node)?, node);
            }
            "Video" => {
                videos.insert(object_id(node)?, node);
            }
            _ => {}
        }
    }

    let mut parents = vec![None; models.len()];
    let mut model_geometry = vec![None; models.len()];
    let mut model_colour = vec![None; models.len()];
    let mut skinned = std::collections::BTreeSet::new();
    let mut skin_geometry: BTreeMap<i64, i64> = BTreeMap::new();
    let mut cluster_skin: BTreeMap<i64, i64> = BTreeMap::new();
    let mut cluster_bone: BTreeMap<i64, usize> = BTreeMap::new();
    let mut cluster_order: Vec<i64> = Vec::new();
    let mut model_materials = vec![Vec::new(); models.len()];
    let mut model_attribute: Vec<Option<Attribute>> = vec![None; models.len()];
    let mut texture_video: BTreeMap<i64, i64> = BTreeMap::new();
    let mut material_textures: Vec<(usize, String, i64)> = Vec::new();
    let connections = nodes.iter().find(|node| node.name == "Connections");
    for connection in connections.iter().flat_map(|node| node.children_named("C")) {
        let kind = connection.props.first().and_then(Property::as_bytes);
        let child = connection.props.get(1).and_then(Property::as_i64);
        let parent = connection.props.get(2).and_then(Property::as_i64);
        let (Some(child), Some(parent)) = (child, parent) else {
            continue;
        };
        if kind == Some(b"OP") {
            if textures.contains_key(&child)
                && let Some(&material) = material_index.get(&parent)
                && let Some(channel) = connection.props.get(3).and_then(Property::as_bytes)
            {
                material_textures.push((
                    material,
                    String::from_utf8_lossy(channel).into_owned(),
                    child,
                ));
            }
            continue;
        }
        if kind != Some(b"OO") {
            continue;
        }
        if videos.contains_key(&child) && textures.contains_key(&parent) {
            texture_video.entry(parent).or_insert(child);
            continue;
        }
        if skins.contains(&child) && geometries.contains_key(&parent) {
            skinned.insert(parent);
            skin_geometry.entry(child).or_insert(parent);
            continue;
        }
        if cluster_nodes.contains_key(&child) && skins.contains(&parent) {
            cluster_skin.entry(child).or_insert(parent);
            cluster_order.push(child);
            continue;
        }
        if let Some(&bone) = index_of.get(&child)
            && cluster_nodes.contains_key(&parent)
        {
            cluster_bone.entry(parent).or_insert(bone);
            continue;
        }
        let Some(&model) = index_of.get(&parent) else {
            continue;
        };
        if let Some(&index) = index_of.get(&child) {
            parents[index] = Some(model);
        } else if let Some(attribute) = attributes.get(&child) {
            model_attribute[model].get_or_insert_with(|| attribute.clone());
        } else if let Some(geometry) = geometries.get(&child) {
            model_geometry[model].get_or_insert((child, *geometry));
        } else if let Some(colour) = materials.get(&child) {
            model_colour[model].get_or_insert(*colour);
            if !model_materials[model].contains(&material_index[&child]) {
                model_materials[model].push(material_index[&child]);
            }
        }
    }

    // Each image's bytes: its Video's, or another Video's of the same file,
    // as Blender writes one image on two channels as two Videos and embeds
    // the file once.
    let text = |node: &Node, name: &str| {
        node.child(name)
            .and_then(|child| child.props.first())
            .and_then(Property::as_bytes)
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_default()
    };
    fn content(node: &Node) -> Option<&[u8]> {
        node.child("Content")
            .and_then(|child| child.props.first())
            .and_then(Property::as_bytes)
            .filter(|bytes| !bytes.is_empty())
    }
    let mut embedded: BTreeMap<String, &[u8]> = BTreeMap::new();
    for video in videos.values() {
        if let Some(bytes) = content(video) {
            embedded
                .entry(text(video, "RelativeFilename"))
                .or_insert(bytes);
        }
    }
    for (material, channel, texture) in material_textures {
        let image = match texture_video
            .get(&texture)
            .and_then(|video| videos.get(video))
        {
            Some(video) => {
                let relative = text(video, "RelativeFilename");
                Image {
                    content: content(video).or_else(|| embedded.get(&relative).copied()),
                    file: file_name(&relative),
                }
            }
            None => {
                let relative = text(textures[&texture], "RelativeFilename");
                Image {
                    content: embedded.get(&relative).copied(),
                    file: file_name(&relative),
                }
            }
        };
        material_nodes[material].images.push((channel, image));
    }

    // Each geometry's clusters, through its skins.
    let mut geometry_clusters: BTreeMap<i64, Vec<Cluster>> = BTreeMap::new();
    for &cluster in &cluster_order {
        let (Some(&skin), Some(&bone)) = (cluster_skin.get(&cluster), cluster_bone.get(&cluster))
        else {
            continue;
        };
        let Some(&geometry) = skin_geometry.get(&skin) else {
            continue;
        };
        geometry_clusters
            .entry(geometry)
            .or_default()
            .push(read_cluster(cluster_nodes[&cluster], bone)?);
    }

    let objects = models
        .into_iter()
        .enumerate()
        .map(|(index, (model, kind, node))| {
            let local = local_transform(&model)?;
            if !local.linear.iter().flatten().all(|value| value.is_finite()) {
                bail!("{}'s transform is not finite", model.name);
            }
            let scaling = model.vector("Lcl Scaling", [1.0; 3])?;
            Ok(Object {
                id: object_id(node)?,
                kind: if kind == Kind::Mesh && model_geometry[index].is_none() {
                    Kind::Other
                } else {
                    kind
                },
                name: model.name,
                parent: parents[index],
                local,
                scaling,
                properties: user_properties(node),
                geometry: model_geometry[index].map(|(_, geometry)| geometry),
                colour: model_colour[index].flatten(),
                is_skinned: model_geometry[index].is_some_and(|(id, _)| skinned.contains(&id)),
                clusters: model_geometry[index]
                    .and_then(|(id, _)| geometry_clusters.get(&id))
                    .cloned()
                    .unwrap_or_default(),
                bind: binds.get(&object_id(node)?).copied(),
                materials: std::mem::take(&mut model_materials[index]),
                attribute: model_attribute[index].take(),
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;

    Ok(Objects {
        objects,
        materials: material_nodes,
        unit_scale,
    })
}

/// A 4x4 matrix of an FBX array, by columns with the move in the last.
fn affine_of(values: &[f64]) -> Option<math::Affine> {
    if values.len() != 16 || !values.iter().all(|value| value.is_finite()) {
        return None;
    }
    Some(math::Affine {
        linear: [0, 1, 2].map(|row| [0, 1, 2].map(|col| values[col * 4 + row])),
        translation: [0, 1, 2].map(|row| values[12 + row]),
    })
}

/// A `Cluster`'s points, weights and `TransformLink`, on the bone `bone`.
fn read_cluster(node: &Node, bone: usize) -> anyhow::Result<Cluster> {
    let indexes: Vec<i64> = match node.child("Indexes").and_then(|child| child.props.first()) {
        Some(Property::I32Array(values)) => values.iter().map(|&value| i64::from(value)).collect(),
        Some(Property::I64Array(values)) => values.clone(),
        None => Vec::new(),
        Some(_) => bail!("A Cluster's Indexes aren't integers"),
    };
    let weights: Vec<f64> = match node.child("Weights").and_then(|child| child.props.first()) {
        Some(Property::F64Array(values)) => values.clone(),
        Some(Property::F32Array(values)) => values.iter().map(|&value| f64::from(value)).collect(),
        None => Vec::new(),
        Some(_) => bail!("A Cluster's Weights aren't numbers"),
    };
    if indexes.len() != weights.len() {
        bail!(
            "A Cluster has {} Indexes and {} Weights",
            indexes.len(),
            weights.len()
        );
    }
    let link = match node
        .child("TransformLink")
        .and_then(|child| child.props.first())
    {
        Some(Property::F64Array(values)) => affine_of(values),
        _ => None,
    };
    Ok(Cluster {
        bone,
        weights: indexes
            .into_iter()
            .zip(weights)
            .filter(|(_, weight)| weight.is_finite())
            .filter_map(|(index, weight)| Some((usize::try_from(index).ok()?, weight)))
            .collect(),
        link,
    })
}
