//! Compares two Roblox models and lists what differs, as the proof that a
//! model rbx-fbx builds is the one it replaces.
//!
//! The models' instances are paired by path, each instance's name under its
//! parent's, and for each pair every property the instance's class
//! serializes in Roblox's reflection database is compared (as the file or the
//! class default has it), apart from the ones in [`SKIPPED`], and so are its
//! attributes and tags. See `docs/conversion.md`, Comparing models.

use super::{Error, model};
use anyhow::{Context, bail};
use rbx_dom_weak::{
    Instance, Ustr, WeakDom,
    types::{CFrame, Color3, Ref, Variant},
};
use rbx_reflection::{PropertyKind, PropertySerialization};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
};

/// Two positions, or two vectors, are the same within this many studs.
pub const POSITION_TOLERANCE: f64 = 0.001;
/// Two orientations are the same within this many degrees of turn.
pub const ANGLE_TOLERANCE: f64 = 0.1;
/// Two other numbers, and two colours' channels, are the same within this.
pub const VALUE_TOLERANCE: f64 = 0.000_001;

/// The properties left out of the comparison, each with why.
///
/// A property that Roblox's import writes, or makes from the mesh it uploads,
/// and that rbx-fbx doesn't write, or that is never the same in two files: the
/// caller gives each part its `MeshId`, and everything that depends on the
/// mesh it names follows from that.
pub const SKIPPED: &[(&str, &str)] = &[
    (
        "MeshId",
        "names where the mesh lives, an upload's rbxassetid or a local rbxasset path, so it never matches between two models",
    ),
    ("MeshContent", "MeshId's content"),
    (
        "InitialSize",
        "the size of the mesh MeshId names, which Roblox's upload set",
    ),
    (
        "PhysicalConfigData",
        "physics data Roblox makes from the mesh",
    ),
    ("PhysicsData", "physics data Roblox makes from the mesh"),
    ("InertiaMigrated", "Roblox's own migration flag"),
    (
        "UniqueId",
        "each instance's own id, never the same in two files",
    ),
    (
        "HistoryId",
        "each instance's own id, never the same in two files",
    ),
    (
        "SerializedOverrides",
        "Studio's record of an instance's overrides, an empty one on every instance it saves, which a built model has none of",
    ),
];

/// Property name prefixes left out, each with why.
pub const SKIPPED_PREFIXES: &[(&str, &str)] = &[(
    "Unscaled",
    "the mesh's unscaled physics, which Roblox makes from it",
)];

/// The path of the model's own instance.
const ROOT: &str = "model";

/// One difference between the two models.
///
/// A value is `None` where the model has none: an instance that isn't there,
/// or a property with no value and no default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// The instance, its name under its parent's name, as `WristDevice.WristDial`;
    /// `model` is the model itself. Instances that share a path after the
    /// first are `name#2`, `name#3` in the order they are children.
    pub path: String,
    /// The property or attribute (`Attributes.name`), or `None` for the
    /// instance itself, which is missing, extra or of another class.
    pub property: Option<String>,
    pub expected: Option<String>,
    pub built: Option<String>,
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let none = "nothing";
        write!(f, "{}: ", self.path)?;
        match (&self.property, &self.expected, &self.built) {
            (None, Some(expected), None) => write!(f, "is missing, expected {expected}"),
            (None, None, Some(built)) => write!(f, "is extra, {built}"),
            (None, expected, built) => write!(
                f,
                "is {}, not {}",
                built.as_deref().unwrap_or(none),
                expected.as_deref().unwrap_or(none)
            ),
            (Some(property), expected, built) => write!(
                f,
                "{property} is {}, not {}",
                built.as_deref().unwrap_or(none),
                expected.as_deref().unwrap_or(none)
            ),
        }
    }
}

/// How far the compared values were from each other, the most of each kind.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Furthest {
    /// Studs, of a position or a vector.
    pub position: f64,
    /// Degrees, of an orientation.
    pub angle: f64,
    /// Of a number, or of a colour's channel.
    pub value: f64,
}

/// What comparing two models found.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// What differs, in order of path and then property. Empty when the
    /// models match.
    pub differences: Vec<Difference>,
    /// The instances the expected model has.
    pub instances: usize,
    /// The properties, attributes and tags compared.
    pub values: usize,
    /// How far off the values that matched were, the most of each kind, which
    /// says how much of its tolerance a passing build used. A value that
    /// differs is in `differences`, not here.
    pub furthest: Furthest,
}

impl Comparison {
    /// Whether the built model is the expected one, within the tolerances.
    pub fn is_match(&self) -> bool {
        self.differences.is_empty()
    }
}

/// Compares the model of the `.rbxm` or `.rbxmx` in `built` with the one in
/// `expected`. Each holds one instance at its top, the model.
pub fn compare_model_files(expected: &[u8], built: &[u8]) -> Result<Comparison, Error> {
    let read = |data: &[u8], which: &str| -> anyhow::Result<(WeakDom, Ref)> {
        let dom = model::read(data).with_context(|| format!("Failed to read the {which} model"))?;
        match dom.root().children() {
            [root] => {
                let root = *root;
                Ok((dom, root))
            }
            children => bail!(
                "The {which} model's file holds {} instances, not one model",
                children.len()
            ),
        }
    };
    let compare = || {
        let (expected, expected_root) = read(expected, "expected")?;
        let (built, built_root) = read(built, "built")?;
        Ok(compare_models(&expected, expected_root, &built, built_root))
    };
    compare().map_err(Error)
}

/// Compares the model at `built_root` in `built` with the one at
/// `expected_root` in `expected`, each with all it holds.
///
/// # Panics
///
/// When a root isn't in its tree.
pub fn compare_models(
    expected: &WeakDom,
    expected_root: Ref,
    built: &WeakDom,
    built_root: Ref,
) -> Comparison {
    let expected_model = Tree::new(expected, expected_root);
    let built_model = Tree::new(built, built_root);
    let mut comparer = Comparer {
        expected: &expected_model,
        built: &built_model,
        differences: Vec::new(),
        values: 0,
        furthest: Furthest::default(),
        properties: HashMap::new(),
    };

    for (path, &expected_ref) in &expected_model.by_path {
        let expected_instance = expected.get_by_ref(expected_ref).unwrap();
        let Some(&built_ref) = built_model.by_path.get(path) else {
            comparer.differ(path, None, Some(describe(expected_instance)), None);
            continue;
        };
        let built_instance = built.get_by_ref(built_ref).unwrap();
        if expected_instance.class != built_instance.class {
            comparer.differ(
                path,
                None,
                Some(with_article(&expected_instance.class)),
                Some(with_article(&built_instance.class)),
            );
            continue;
        }
        comparer.compare_properties(path, expected_instance, built_instance);
        comparer.compare_attributes(path, expected_instance, built_instance);
        comparer.compare_tags(path, expected_instance, built_instance);
    }
    for (path, &built_ref) in &built_model.by_path {
        if !expected_model.by_path.contains_key(path) {
            let built_instance = built.get_by_ref(built_ref).unwrap();
            comparer.differ(path, None, None, Some(describe(built_instance)));
        }
    }

    comparer
        .differences
        .sort_by(|a, b| (&a.path, &a.property).cmp(&(&b.path, &b.property)));
    Comparison {
        differences: comparer.differences,
        instances: expected_model.by_path.len(),
        values: comparer.values,
        furthest: comparer.furthest,
    }
}

fn with_article(class: &str) -> String {
    let article = if class.starts_with(['A', 'E', 'I', 'O', 'U']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {class}")
}

fn describe(instance: &Instance) -> String {
    format!("the {} {}", instance.class, instance.name)
}

/// A model's instances by path, and the path of each.
struct Tree<'a> {
    dom: &'a WeakDom,
    by_path: BTreeMap<String, Ref>,
    path_of: HashMap<Ref, String>,
}

impl<'a> Tree<'a> {
    fn new(dom: &'a WeakDom, root: Ref) -> Self {
        let mut tree = Self {
            dom,
            by_path: BTreeMap::new(),
            path_of: HashMap::new(),
        };
        tree.add(root, ROOT.to_owned(), true);
        tree
    }

    fn add(&mut self, referent: Ref, path: String, is_root: bool) {
        let instance = self
            .dom
            .get_by_ref(referent)
            .expect("the root is in its tree");
        self.by_path.insert(path.clone(), referent);
        self.path_of.insert(referent, path.clone());
        for &child in instance.children() {
            let name = &self.dom.get_by_ref(child).unwrap().name;
            let base = if is_root {
                name.clone()
            } else {
                format!("{path}.{name}")
            };
            let mut child_path = base.clone();
            let mut number = 1;
            while self.by_path.contains_key(&child_path) {
                number += 1;
                child_path = format!("{base}#{number}");
            }
            self.add(child, child_path, false);
        }
    }
}

struct Comparer<'a> {
    expected: &'a Tree<'a>,
    built: &'a Tree<'a>,
    differences: Vec<Difference>,
    values: usize,
    furthest: Furthest,
    /// The properties of each class the database has, which are looked up
    /// once.
    properties: HashMap<Ustr, Vec<Ustr>>,
}

impl Comparer<'_> {
    fn differ(
        &mut self,
        path: &str,
        property: Option<&str>,
        expected: Option<String>,
        built: Option<String>,
    ) {
        self.differences.push(Difference {
            path: path.to_owned(),
            property: property.map(str::to_owned),
            expected,
            built,
        });
    }

    fn compare_properties(&mut self, path: &str, expected: &Instance, built: &Instance) {
        let names = if is_known_class(expected) {
            self.properties
                .entry(expected.class)
                .or_insert_with(|| properties_of(expected, built))
                .clone()
        } else {
            properties_of(expected, built)
        };
        for name in names {
            let expected_value = value_of(expected, &name);
            let built_value = value_of(built, &name);
            self.values += 1;
            match (&expected_value, &built_value) {
                (None, None) => {}
                (Some(a), Some(b)) if self.is_same(a, b) => {}
                _ => {
                    let show = |value: &Option<Variant>, tree: &Tree| {
                        value.as_ref().map(|value| show(value, tree))
                    };
                    self.differ(
                        path,
                        Some(&name),
                        show(&expected_value, self.expected),
                        show(&built_value, self.built),
                    );
                }
            }
        }
    }

    fn compare_attributes(&mut self, path: &str, expected: &Instance, built: &Instance) {
        let expected_attributes = attributes_of(expected);
        let built_attributes = attributes_of(built);
        let names: BTreeSet<&String> = expected_attributes
            .keys()
            .chain(built_attributes.keys())
            .collect();
        for name in names {
            self.values += 1;
            let (a, b) = (expected_attributes.get(name), built_attributes.get(name));
            if let (Some(a), Some(b)) = (a, b)
                && self.is_same(a, b)
            {
                continue;
            }
            let property = format!("Attributes.{name}");
            self.differ(
                path,
                Some(&property),
                a.map(|value| show(value, self.expected)),
                b.map(|value| show(value, self.built)),
            );
        }
    }

    fn compare_tags(&mut self, path: &str, expected: &Instance, built: &Instance) {
        let expected_tags = tags_of(expected);
        let built_tags = tags_of(built);
        self.values += 1;
        if expected_tags != built_tags {
            self.differ(
                path,
                Some("Tags"),
                Some(expected_tags.join(", ")),
                Some(built_tags.join(", ")),
            );
        }
    }

    /// Whether two values are the same, within the tolerances. How far off
    /// they were is kept only where they are.
    fn is_same(&mut self, expected: &Variant, built: &Variant) -> bool {
        let mut measured = Furthest::default();
        let is_same = self.measure(expected, built, &mut measured);
        if is_same {
            self.furthest.position = self.furthest.position.max(measured.position);
            self.furthest.angle = self.furthest.angle.max(measured.angle);
            self.furthest.value = self.furthest.value.max(measured.value);
        }
        is_same
    }

    fn measure(&self, expected: &Variant, built: &Variant, measured: &mut Furthest) -> bool {
        match (expected, built) {
            (Variant::CFrame(a), Variant::CFrame(b)) => is_same_frame(a, b, measured),
            (Variant::OptionalCFrame(a), Variant::OptionalCFrame(b)) => match (a, b) {
                (Some(a), Some(b)) => is_same_frame(a, b, measured),
                (None, None) => true,
                _ => false,
            },
            (Variant::Vector3(a), Variant::Vector3(b)) => {
                measured.position = length_of(&[
                    f64::from(a.x) - f64::from(b.x),
                    f64::from(a.y) - f64::from(b.y),
                    f64::from(a.z) - f64::from(b.z),
                ]);
                measured.position <= POSITION_TOLERANCE
            }
            (Variant::Ref(a), Variant::Ref(b)) => {
                let path_of = |referent: &Ref, tree: &Tree| tree.path_of.get(referent).cloned();
                match (a.is_some(), b.is_some()) {
                    (false, false) => true,
                    (true, true) => path_of(a, self.expected)
                        .is_some_and(|path| path_of(b, self.built).as_ref() == Some(&path)),
                    _ => false,
                }
            }
            (a, b) => {
                if let (Some(a), Some(b)) = (number_of(a), number_of(b)) {
                    // Infinities and NaNs are the same as themselves, which
                    // their difference doesn't say.
                    if a == b || (a.is_nan() && b.is_nan()) {
                        return true;
                    }
                    measured.value = (a - b).abs();
                    return measured.value <= VALUE_TOLERANCE;
                }
                if let (Some(a), Some(b)) = (colour_of(a), colour_of(b)) {
                    measured.value = a
                        .iter()
                        .zip(&b)
                        .map(|(a, b)| (a - b).abs())
                        .fold(0.0, f64::max);
                    return measured.value <= VALUE_TOLERANCE;
                }
                a == b
            }
        }
    }
}

fn is_same_frame(a: &CFrame, b: &CFrame, measured: &mut Furthest) -> bool {
    let (a, b) = (model::frame_of(a), model::frame_of(b));
    measured.position = length_of(&[
        a.position[0] - b.position[0],
        a.position[1] - b.position[1],
        a.position[2] - b.position[2],
    ]);
    measured.angle = angle_between(&a.rotation, &b.rotation);
    measured.position <= POSITION_TOLERANCE && measured.angle <= ANGLE_TOLERANCE
}

fn length_of(vector: &[f64; 3]) -> f64 {
    vector.iter().map(|part| part * part).sum::<f64>().sqrt()
}

/// The turn between two orientations in degrees, by the turn's sine as well as
/// its cosine: a stored rotation is a little off square, which the cosine
/// alone, near 1 for a small turn, reads as a turn of its own.
fn angle_between(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> f64 {
    let turn = super::math::mul(&super::math::transpose(a), b);
    let sine = length_of(&[
        turn[2][1] - turn[1][2],
        turn[0][2] - turn[2][0],
        turn[1][0] - turn[0][1],
    ]) / 2.0;
    let cosine = (turn[0][0] + turn[1][1] + turn[2][2] - 1.0) / 2.0;
    sine.atan2(cosine).to_degrees()
}

fn number_of(value: &Variant) -> Option<f64> {
    match value {
        Variant::Float32(value) => Some(f64::from(*value)),
        Variant::Float64(value) => Some(*value),
        _ => None,
    }
}

/// A colour's channels from 0 to 1, whether it is stored as floats or bytes.
fn colour_of(value: &Variant) -> Option<[f64; 3]> {
    match value {
        Variant::Color3(Color3 { r, g, b }) => Some([r, g, b].map(|channel| f64::from(*channel))),
        Variant::Color3uint8(colour) => {
            Some([colour.r, colour.g, colour.b].map(|channel| f64::from(channel) / 255.0))
        }
        _ => None,
    }
}

fn is_known_class(instance: &Instance) -> bool {
    rbx_reflection_database::get_bundled()
        .classes
        .contains_key(instance.class.as_str())
}

fn is_skipped(name: &str) -> bool {
    SKIPPED.iter().any(|(skipped, _)| *skipped == name)
        || SKIPPED_PREFIXES
            .iter()
            .any(|(prefix, _)| name.starts_with(prefix))
}

/// The properties a class stores in a file, by the names the tree has them
/// under, and for a class the database doesn't have, those either instance
/// holds. Attributes and tags are compared on their own.
fn properties_of(expected: &Instance, built: &Instance) -> Vec<Ustr> {
    let database = rbx_reflection_database::get_bundled();
    let mut names = BTreeSet::new();
    if let Some(class) = database.classes.get(expected.class.as_str()) {
        for class in database.superclasses_iter(class) {
            for (name, property) in &class.properties {
                if let PropertyKind::Canonical {
                    serialization:
                        PropertySerialization::Serializes | PropertySerialization::SerializesAs(_),
                } = &property.kind
                {
                    names.insert(*name);
                }
            }
        }
    } else {
        names.extend(
            expected
                .properties
                .keys()
                .chain(built.properties.keys())
                .map(Ustr::as_str),
        );
    }
    names
        .into_iter()
        .filter(|name| !is_skipped(name) && !matches!(*name, "Attributes" | "Tags"))
        .map(Ustr::from)
        .collect()
}

/// The property as the file has it, else its class's default.
fn value_of(instance: &Instance, name: &str) -> Option<Variant> {
    if name == "Name" {
        return Some(Variant::String(instance.name.clone()));
    }
    model::property(instance, name).cloned()
}

fn attributes_of(instance: &Instance) -> BTreeMap<String, Variant> {
    match instance.properties.get(&Ustr::from("Attributes")) {
        Some(Variant::Attributes(attributes)) => attributes
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
        _ => BTreeMap::new(),
    }
}

fn tags_of(instance: &Instance) -> Vec<String> {
    let mut tags: Vec<String> = match instance.properties.get(&Ustr::from("Tags")) {
        Some(Variant::Tags(tags)) => tags.iter().map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    tags.sort();
    tags
}

/// A value in a sentence: a reference as the path of what it points at.
fn show(value: &Variant, tree: &Tree) -> String {
    let number = |value: f32| format!("{value}");
    match value {
        Variant::CFrame(frame) => show_frame(frame),
        Variant::OptionalCFrame(Some(frame)) => show_frame(frame),
        Variant::OptionalCFrame(None) => "no CFrame".to_owned(),
        Variant::Vector3(vector) => format!(
            "({}, {}, {})",
            number(vector.x),
            number(vector.y),
            number(vector.z)
        ),
        Variant::Color3(Color3 { r, g, b }) => {
            format!("Color3({}, {}, {})", number(*r), number(*g), number(*b))
        }
        Variant::Color3uint8(colour) => {
            format!("Color3({}, {}, {})", colour.r, colour.g, colour.b)
        }
        Variant::Ref(referent) if referent.is_none() => "no instance".to_owned(),
        Variant::Ref(referent) => match tree.path_of.get(referent) {
            Some(path) => format!("the instance {path}"),
            None => "an instance outside the model".to_owned(),
        },
        Variant::String(string) => format!("{string:?}"),
        Variant::Float32(value) => number(*value),
        Variant::Float64(value) => format!("{value}"),
        Variant::Bool(value) => format!("{value}"),
        Variant::Int32(value) => format!("{value}"),
        Variant::Int64(value) => format!("{value}"),
        Variant::Enum(value) => format!("enum {}", value.to_u32()),
        Variant::EnumItem(item) => format!("{} {}", item.ty, item.value),
        other => format!("{other:?}"),
    }
}

fn show_frame(frame: &CFrame) -> String {
    let rows = [
        &frame.orientation.x,
        &frame.orientation.y,
        &frame.orientation.z,
    ];
    format!(
        "CFrame at ({}, {}, {}) turned ({} {} {} / {} {} {} / {} {} {})",
        frame.position.x,
        frame.position.y,
        frame.position.z,
        rows[0].x,
        rows[0].y,
        rows[0].z,
        rows[1].x,
        rows[1].y,
        rows[1].z,
        rows[2].x,
        rows[2].y,
        rows[2].z,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbx_dom_weak::{
        InstanceBuilder,
        types::{Attributes, Color3uint8, Matrix3, Tags, Vector3},
        ustr,
    };

    /// A tree as a file holds it: the model under an instance of its own.
    fn tree(model: InstanceBuilder) -> (WeakDom, Ref) {
        let dom = WeakDom::new(InstanceBuilder::new("DataModel").with_child(model));
        let root = dom.root().children()[0];
        (dom, root)
    }

    fn model(part: InstanceBuilder) -> (WeakDom, Ref) {
        tree(
            InstanceBuilder::new("Model")
                .with_name("watch")
                .with_child(part),
        )
    }

    fn part() -> InstanceBuilder {
        InstanceBuilder::new("MeshPart")
            .with_name("Dial")
            .with_property("Transparency", 0.5_f32)
            .with_property("Size", Vector3::new(1.0, 2.0, 3.0))
            .with_property(
                "CFrame",
                CFrame::new(Vector3::new(1.0, 2.0, 3.0), Matrix3::identity()),
            )
            .with_child(InstanceBuilder::new("Attachment").with_name("Face"))
    }

    fn differences(expected: InstanceBuilder, built: InstanceBuilder) -> Vec<String> {
        let (expected, expected_root) = model(expected);
        let (built, built_root) = model(built);
        compare_models(&expected, expected_root, &built, built_root)
            .differences
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn turned(degrees: f64) -> Matrix3 {
        let (sine, cosine) = degrees.to_radians().sin_cos();
        let row = |x: f64, y: f64, z: f64| Vector3::new(x as f32, y as f32, z as f32);
        Matrix3::new(
            row(cosine, -sine, 0.0),
            row(sine, cosine, 0.0),
            row(0.0, 0.0, 1.0),
        )
    }

    #[test]
    fn the_same_model_matches() {
        assert_eq!(differences(part(), part()), Vec::<String>::new());
    }

    #[test]
    fn a_position_is_the_same_within_its_tolerance() {
        let at = |x: f32| {
            part().with_property(
                "CFrame",
                CFrame::new(Vector3::new(x, 2.0, 3.0), Matrix3::identity()),
            )
        };
        assert_eq!(differences(at(0.0), at(0.0009)), Vec::<String>::new());
        assert_eq!(differences(at(0.0), at(-0.0009)), Vec::<String>::new());
        let outside = differences(at(0.0), at(0.0011));
        assert_eq!(outside.len(), 1);
        assert!(outside[0].starts_with("Dial: CFrame is CFrame at (0.0011, 2, 3)"));
        assert_eq!(differences(at(0.0), at(-0.0011)).len(), 1);
    }

    #[test]
    fn a_size_is_a_vector_with_the_position_tolerance() {
        let sized = |x: f32| part().with_property("Size", Vector3::new(x, 2.0, 3.0));
        assert_eq!(differences(sized(0.0), sized(0.0009)), Vec::<String>::new());
        assert_eq!(differences(sized(0.0), sized(0.0011)).len(), 1);
    }

    #[test]
    fn an_orientation_is_the_same_within_its_tolerance() {
        let turned_by = |degrees: f64| {
            part().with_property(
                "CFrame",
                CFrame::new(Vector3::new(1.0, 2.0, 3.0), turned(degrees)),
            )
        };
        assert_eq!(differences(part(), turned_by(0.09)), Vec::<String>::new());
        assert_eq!(differences(part(), turned_by(-0.09)), Vec::<String>::new());
        assert_eq!(differences(part(), turned_by(0.11)).len(), 1);
        assert_eq!(differences(part(), turned_by(-0.11)).len(), 1);
        // A turn of 180 degrees, whose cosine alone is -1.
        assert_eq!(differences(part(), turned_by(180.0)).len(), 1);
    }

    #[test]
    fn a_number_is_the_same_within_its_tolerance() {
        let transparent = |value: f32| part().with_property("Transparency", value);
        assert_eq!(
            differences(transparent(0.0), transparent(0.000_000_9)),
            Vec::<String>::new()
        );
        assert_eq!(
            differences(transparent(0.0), transparent(0.000_001_1)),
            ["Dial: Transparency is 0.0000011, not 0"]
        );
    }

    #[test]
    fn an_infinity_or_nan_is_the_same_as_itself() {
        let transparent = |value: f32| part().with_property("Transparency", value);
        for value in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert_eq!(
                differences(transparent(value), transparent(value)),
                Vec::<String>::new()
            );
        }
        assert_eq!(
            differences(transparent(f32::INFINITY), transparent(f32::NEG_INFINITY)).len(),
            1
        );
        assert_eq!(
            differences(transparent(f32::NAN), transparent(0.0)).len(),
            1
        );
    }

    #[test]
    fn a_colour_is_the_same_within_its_tolerance_whatever_it_is_stored_as() {
        let coloured = |value: f32| part().with_property("Color", Color3::new(0.25, value, 0.75));
        assert_eq!(
            differences(coloured(0.0), coloured(0.000_000_9)),
            Vec::<String>::new()
        );
        assert_eq!(differences(coloured(0.0), coloured(0.000_001_1)).len(), 1);
        // 51 / 255 is a fifth.
        let stored = part().with_property("Color", Color3uint8::new(51, 102, 153));
        let floats = part().with_property("Color", Color3::new(0.2, 0.4, 0.6));
        assert_eq!(differences(stored, floats), Vec::<String>::new());
    }

    #[test]
    fn anything_else_is_exact() {
        let anchored = |value: bool| part().with_property("Anchored", value);
        assert_eq!(differences(anchored(true), anchored(true)).len(), 0);
        assert_eq!(
            differences(anchored(true), anchored(false)),
            ["Dial: Anchored is false, not true"]
        );
        // A property the file leaves out is its class's default.
        assert_eq!(
            differences(part().with_property("CanCollide", true), part()),
            Vec::<String>::new()
        );
        assert_eq!(
            differences(part().with_property("CanCollide", false), part()),
            ["Dial: CanCollide is true, not false"]
        );
    }

    #[test]
    fn a_missing_and_an_extra_instance_are_found() {
        let extra = part().with_child(InstanceBuilder::new("Attachment").with_name("Rim"));
        assert_eq!(
            differences(part(), extra),
            ["Dial.Rim: is extra, the Attachment Rim"]
        );
        let expected = part().with_child(InstanceBuilder::new("Attachment").with_name("Rim"));
        assert_eq!(
            differences(expected, part()),
            ["Dial.Rim: is missing, expected the Attachment Rim"]
        );
        let other = InstanceBuilder::new("Part").with_name("Dial");
        assert_eq!(
            differences(part(), other),
            [
                "Dial: is a Part, not a MeshPart",
                "Dial.Face: is missing, expected the Attachment Face"
            ]
        );
        assert_eq!(
            differences(
                part(),
                part()
                    .with_child(InstanceBuilder::new("Weld").with_name("Face"))
                    .with_child(InstanceBuilder::new("Weld").with_name("Face"))
            ),
            [
                "Dial.Face#2: is extra, the Weld Face",
                "Dial.Face#3: is extra, the Weld Face"
            ]
        );
    }

    #[test]
    fn a_class_that_differs_is_one_difference() {
        let weld = InstanceBuilder::new("Weld").with_name("Face");
        let built = InstanceBuilder::new("MeshPart")
            .with_name("Dial")
            .with_child(weld);
        let expected = InstanceBuilder::new("MeshPart")
            .with_name("Dial")
            .with_child(InstanceBuilder::new("Attachment").with_name("Face"));
        assert_eq!(
            differences(expected, built),
            ["Dial.Face: is a Weld, not an Attachment"]
        );
    }

    #[test]
    fn what_a_mesh_upload_makes_is_left_out() {
        let uploaded = part()
            .with_property(
                "MeshContent",
                rbx_dom_weak::types::Content::from_uri("rbxassetid://1"),
            )
            .with_property("InitialSize", Vector3::new(100.0, 200.0, 300.0))
            .with_property(
                "PhysicsData",
                rbx_dom_weak::types::BinaryString::from(vec![1]),
            )
            .with_property("InertiaMigrated", true)
            .with_property("UnscaledVolume", 12.0_f32)
            .with_property("UnscaledCofm", Vector3::new(1.0, 1.0, 1.0));
        assert_eq!(differences(uploaded, part()), Vec::<String>::new());
        assert_eq!(SKIPPED.len(), 9);
    }

    #[test]
    fn studios_overrides_are_left_out_whatever_the_database_declares() {
        let overrides = || rbx_dom_weak::types::BinaryString::from(Vec::<u8>::new());
        let expected = part().with_property("SerializedOverrides", overrides());
        assert_eq!(differences(expected, part()), Vec::<String>::new());
        let model_with = |has_overrides: bool| {
            let mut model = InstanceBuilder::new("Model").with_name("watch");
            if has_overrides {
                model = model.with_property("SerializedOverrides", overrides());
            }
            tree(model)
        };
        let (expected, expected_root) = model_with(true);
        let (built, built_root) = model_with(false);
        assert!(compare_models(&expected, expected_root, &built, built_root).is_match());
        // A class the database doesn't have is compared by what its
        // instances hold, which the skip list still applies to.
        let unknown = |has_overrides: bool| {
            let mut mystery = InstanceBuilder::new("Mystery").with_name("A");
            if has_overrides {
                mystery = mystery.with_property("SerializedOverrides", overrides());
            }
            model(mystery)
        };
        let (expected, expected_root) = unknown(true);
        let (built, built_root) = unknown(false);
        assert!(compare_models(&expected, expected_root, &built, built_root).is_match());
        assert!(
            SKIPPED
                .iter()
                .any(|(name, _)| *name == "SerializedOverrides")
        );
    }

    #[test]
    fn a_class_the_database_doesnt_have_is_compared_by_each_instances_properties() {
        let mystery = |name: &str| InstanceBuilder::new("Mystery").with_name(name);
        let expected = mystery("A").with_child(mystery("B").with_property("Glow", 1.0_f32));
        let built = mystery("A").with_child(mystery("B"));
        assert_eq!(
            differences(expected, built),
            ["A.B: Glow is nothing, not 1"]
        );
    }

    #[test]
    fn a_models_pivot_is_compared() {
        let (expected, expected_root) = model(part());
        let (mut built, built_root) = model(part());
        let pivot = Variant::OptionalCFrame(Some(CFrame::new(
            Vector3::new(0.0, 0.0, 0.0),
            Matrix3::identity(),
        )));
        built
            .get_by_ref_mut(built_root)
            .unwrap()
            .properties
            .insert(ustr("WorldPivotData"), pivot);
        let comparison = compare_models(&expected, expected_root, &built, built_root);
        assert_eq!(comparison.differences.len(), 1);
        assert_eq!(comparison.differences[0].path, "model");
        assert_eq!(
            comparison.differences[0].property.as_deref(),
            Some("WorldPivotData")
        );
        let message = comparison.differences[0].to_string();
        assert!(message.starts_with("model: WorldPivotData is CFrame at (0, 0, 0)"));
        assert!(message.ends_with("not no CFrame"), "{message}");
    }

    #[test]
    fn a_reference_is_compared_by_the_path_of_what_it_points_at() {
        let model_with = |primary: &str| {
            let (mut dom, root) = tree(
                InstanceBuilder::new("Model")
                    .with_name("watch")
                    .with_child(InstanceBuilder::new("MeshPart").with_name("A"))
                    .with_child(InstanceBuilder::new("MeshPart").with_name("B")),
            );
            let target = *dom
                .get_by_ref(root)
                .unwrap()
                .children()
                .iter()
                .find(|child| dom.get_by_ref(**child).unwrap().name == primary)
                .unwrap();
            dom.get_by_ref_mut(root)
                .unwrap()
                .properties
                .insert(ustr("PrimaryPart"), Variant::Ref(target));
            (dom, root)
        };
        let (a, a_root) = model_with("A");
        let (also_a, also_a_root) = model_with("A");
        let (b, b_root) = model_with("B");
        assert!(compare_models(&a, a_root, &also_a, also_a_root).is_match());
        let comparison = compare_models(&a, a_root, &b, b_root);
        assert_eq!(
            comparison
                .differences
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["model: PrimaryPart is the instance B, not the instance A"]
        );
    }

    #[test]
    fn attributes_and_tags_are_compared() {
        let with = |attributes: Attributes, tags: &[&str]| {
            let mut all = Tags::new();
            for tag in tags {
                all.push(tag);
            }
            part()
                .with_property("Attributes", attributes)
                .with_property("Tags", all)
        };
        let attributes = Attributes::new()
            .with("is_glow", true)
            .with("offset", Vector3::new(1.0, 2.0, 3.0))
            .with("level", 2.0_f64);
        let same = with(attributes.clone(), &["b", "a"]);
        assert_eq!(
            differences(with(attributes.clone(), &["a", "b"]), same),
            Vec::<String>::new()
        );
        let built = with(
            Attributes::new()
                .with("is_glow", 1.0_f64)
                .with("offset", Vector3::new(1.0, 2.0, 3.002))
                .with("level", 2.000_000_5_f64)
                .with("extra", true),
            &["a", "c"],
        );
        assert_eq!(
            differences(with(attributes, &["a", "b"]), built),
            [
                "Dial: Attributes.extra is true, not nothing",
                "Dial: Attributes.is_glow is 1, not true",
                "Dial: Attributes.offset is (1, 2, 3.002), not (1, 2, 3)",
                "Dial: Tags is a, c, not a, b",
            ]
        );
    }

    #[test]
    fn the_comparison_counts_and_measures_what_it_compared() {
        let (expected, expected_root) = model(part());
        let nudged = part().with_property(
            "CFrame",
            CFrame::new(Vector3::new(1.0005, 2.0, 3.0), turned(0.05)),
        );
        let (built, built_root) = model(nudged);
        let comparison = compare_models(&expected, expected_root, &built, built_root);
        assert!(comparison.is_match());
        assert_eq!(comparison.instances, 3);
        assert!(comparison.values > 3);
        assert!((comparison.furthest.position - 0.0005).abs() < 0.0001);
        assert!((comparison.furthest.angle - 0.05).abs() < 0.001);
        assert_eq!(comparison.furthest.value, 0.0);
    }

    #[test]
    fn a_value_that_differs_is_not_in_the_furthest() {
        let (expected, expected_root) = model(part());
        let off = part()
            .with_property(
                "CFrame",
                CFrame::new(Vector3::new(1.0, 2.0, 3.0), turned(30.0)),
            )
            .with_property("Transparency", 0.75_f32)
            .with_property("Size", Vector3::new(1.0005, 2.0, 3.0));
        let (built, built_root) = model(off);
        let comparison = compare_models(&expected, expected_root, &built, built_root);
        assert_eq!(comparison.differences.len(), 2);
        assert_eq!(comparison.furthest.angle, 0.0);
        assert_eq!(comparison.furthest.value, 0.0);
        assert!((comparison.furthest.position - 0.0005).abs() < 0.0001);
    }

    #[test]
    fn files_are_read_as_binary_or_xml() {
        let (dom, root) = model(part());
        let mut binary = Vec::new();
        rbx_binary::to_writer(&mut binary, &dom, &[root]).unwrap();
        let mut xml = Vec::new();
        rbx_xml::to_writer_default(&mut xml, &dom, &[root]).unwrap();
        assert!(compare_model_files(&binary, &xml).unwrap().is_match());
        assert!(compare_model_files(&xml, &binary).unwrap().is_match());
    }

    #[test]
    fn a_file_must_hold_one_model() {
        let (dom, root) = model(part());
        let mut one = Vec::new();
        rbx_binary::to_writer(&mut one, &dom, &[root]).unwrap();
        let empty = {
            let mut bytes = Vec::new();
            rbx_binary::to_writer(&mut bytes, &dom, &[]).unwrap();
            bytes
        };
        let error = compare_model_files(&one, &empty).unwrap_err();
        assert_eq!(
            error.to_string(),
            "The built model's file holds 0 instances, not one model"
        );
        assert!(compare_model_files(b"not a model", &one).is_err());
    }
}
