//! Materials and images, slice 4 of `docs/mapping.md`: each part's look,
//! a `SurfaceAppearance` as its `MeshPart`'s material, clothing as a
//! material in a slot of each body part it covers, and cards (`cards`).
//! What instance has which form, the images each holds, the FBX nodes of a
//! material and its images, and, coming back, the colours and image files
//! the materials hold.

use super::{
    cards::{self, Card},
    encoding::Raw,
    export::{object_name, p, properties, vector},
    generic::{self, CLASS, ID},
    math::{self, Affine, Frame, Vec3},
    model,
    native::{self, MeshFile},
    scene::{self, Kind, Object, Objects},
    schema,
    shapes::{self, Shape},
    writer::{Node, Value},
};
use rbx_dom_weak::{
    Instance, WeakDom,
    types::{Color3, Color3uint8, Content, ContentId, Ref, Variant, Vector3},
};
use rbx_reflection::ReflectionDatabase;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The channels of a material an image is on, as Blender's exporter and
/// importer connect them to a Principled BSDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Channel {
    /// Base Color.
    Diffuse,
    /// Alpha, a colour map's alpha.
    Alpha,
    /// A Normal Map node into Normal.
    Normal,
    Roughness,
    Metalness,
    /// Emission Strength.
    Emissive,
}

impl Channel {
    /// The `Material` property a `Texture` is connected to.
    pub fn property(self) -> &'static str {
        match self {
            Channel::Diffuse => "DiffuseColor",
            Channel::Alpha => "TransparencyFactor",
            Channel::Normal => "NormalMap",
            Channel::Roughness => "ShininessExponent",
            Channel::Metalness => "ReflectionFactor",
            Channel::Emissive => "EmissiveFactor",
        }
    }

    /// The channel of a connection's property, as Blender's importer reads
    /// it: its exporter writes roughness on `Shininess` too.
    pub fn of_property(name: &str) -> Option<Channel> {
        Some(match name {
            "DiffuseColor" => Channel::Diffuse,
            "TransparencyFactor" => Channel::Alpha,
            "NormalMap" => Channel::Normal,
            "ShininessExponent" | "Shininess" => Channel::Roughness,
            "ReflectionFactor" => Channel::Metalness,
            "EmissiveFactor" => Channel::Emissive,
            _ => return None,
        })
    }
}

/// The five maps of a `SurfaceAppearance`, a `MaterialVariant` and a
/// `TerrainDetail`.
const MAPS: [(&str, Channel); 5] = [
    ("ColorMapContent", Channel::Diffuse),
    ("NormalMapContent", Channel::Normal),
    ("RoughnessMapContent", Channel::Roughness),
    ("MetalnessMapContent", Channel::Metalness),
    ("EmissiveMaskContent", Channel::Emissive),
];

/// A `Decal`'s and a `Texture`'s images.
const DECAL: [(&str, Channel); 4] = [
    ("TextureContent", Channel::Diffuse),
    ("NormalMapContent", Channel::Normal),
    ("RoughnessMapContent", Channel::Roughness),
    ("MetalnessMapContent", Channel::Metalness),
];

const TEXTURE: [(&str, Channel); 1] = [("TextureContent", Channel::Diffuse)];
/// A `CharacterMesh`'s base texture and its overlay, which a material has no
/// channel for but Emission (inferred: the overlay is drawn over the base).
const CHARACTER_MESH: [(&str, Channel); 2] = [
    ("BaseTextureContent", Channel::Diffuse),
    ("OverlayTextureContent", Channel::Emissive),
];
const SHIRT: [(&str, Channel); 1] = [("ShirtTemplateContent", Channel::Diffuse)];
const PANTS: [(&str, Channel); 1] = [("PantsTemplateContent", Channel::Diffuse)];

/// Each `Content` serialised beside an older id of the same image, by class,
/// as the bundled database has them (`docs/mapping.md`, Paired ids).
pub const PAIRS: [(&str, &str, &str); 4] = [
    ("Shirt", "ShirtTemplateContent", "ShirtTemplate"),
    ("Pants", "PantsTemplateContent", "PantsTemplate"),
    ("ShirtGraphic", "TextureContent", "Graphic"),
    ("CharacterMesh", "OverlayTextureContent", "OverlayTextureId"),
];

/// The older id paired with a class's `Content`, where it has one.
pub fn paired(database: &ReflectionDatabase, class: &str, property: &str) -> Option<&'static str> {
    PAIRS
        .iter()
        .find(|(owner, content, _)| *content == property && schema::is_a(database, class, owner))
        .map(|(_, _, older)| *older)
}

/// The body parts each clothing class covers, R15's and R6's, by name
/// (`docs/mapping.md`, Clothing).
fn covered(database: &ReflectionDatabase, class: &str) -> &'static [&'static str] {
    if schema::is_a(database, class, "Shirt") {
        &[
            "UpperTorso",
            "LowerTorso",
            "LeftUpperArm",
            "LeftLowerArm",
            "LeftHand",
            "RightUpperArm",
            "RightLowerArm",
            "RightHand",
            "Torso",
            "Left Arm",
            "Right Arm",
        ]
    } else if schema::is_a(database, class, "Pants") {
        &[
            "UpperTorso",
            "LowerTorso",
            "LeftUpperLeg",
            "LeftLowerLeg",
            "LeftFoot",
            "RightUpperLeg",
            "RightLowerLeg",
            "RightFoot",
            "Torso",
            "Left Leg",
            "Right Leg",
        ]
    } else if schema::is_a(database, class, "ShirtGraphic") {
        &["UpperTorso", "Torso"]
    } else {
        &[]
    }
}

fn is_clothing(database: &ReflectionDatabase, class: &str) -> bool {
    !covered(database, class).is_empty()
}

/// The images an instance of `class` holds in its native form, by property
/// and channel: a `MeshPart`'s `TextureContent` is its look's, where it has
/// no `SurfaceAppearance`.
pub fn images_of(database: &ReflectionDatabase, class: &str) -> &'static [(&'static str, Channel)] {
    let is_a = |ancestor: &str| schema::is_a(database, class, ancestor);
    if is_a("SurfaceAppearance") || is_a("MaterialVariant") || is_a("TerrainDetail") {
        &MAPS
    } else if is_a("Decal") {
        &DECAL
    } else if is_a("CharacterMesh") {
        &CHARACTER_MESH
    } else if is_a("Shirt") {
        &SHIRT
    } else if is_a("Pants") {
        &PANTS
    } else if is_a("ShirtGraphic")
        || is_a("ParticleEmitter")
        || is_a("Beam")
        || is_a("Trail")
        || is_a("FileMesh")
        || is_a("MeshPart")
    {
        &TEXTURE
    } else {
        &[]
    }
}

/// The URI a content property holds, or else the older id paired with it;
/// `None` for none.
pub fn uri(database: &ReflectionDatabase, instance: &Instance, property: &str) -> Option<String> {
    let text = |name: &str| match instance.properties.get(&name.into()) {
        Some(Variant::Content(content)) => content.as_uri().map(str::to_owned),
        Some(Variant::ContentId(id)) => Some(id.as_str().to_owned()),
        _ => None,
    };
    text(property).filter(|uri| !uri.is_empty()).or_else(|| {
        paired(database, &instance.class, property)
            .and_then(text)
            .filter(|uri| !uri.is_empty())
    })
}

/// The form an instance has besides a part's mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    /// An FBX material in the slots of the meshes of these parts, by
    /// index: a `SurfaceAppearance` on its `MeshPart`, or clothing on the
    /// body parts it covers.
    Material {
        parts: Vec<usize>,
    },
    Card(Card),
}

/// What instance of a tree has which form.
pub struct Plan {
    /// Each instance's form, by its index in the writer's walk.
    pub forms: Vec<Option<Form>>,
    /// The `SurfaceAppearance` each `MeshPart` has as its material.
    pub surface_of: HashMap<usize, usize>,
    /// The `SurfaceAppearance`s and clothing with no form, which stay
    /// empties with their URIs, and why.
    pub unworn: Vec<(usize, &'static str)>,
    /// The parts whose own shape is hidden, because a card of a generated
    /// mesh or a `CharacterMesh` stands for it.
    pub hidden: HashSet<usize>,
    /// The R6 part each `CharacterMesh`'s card hangs from.
    pub body_of: HashMap<usize, usize>,
}

impl Plan {
    /// The images an instance's native form holds: its class's, but a
    /// part's only where it is a `MeshPart` with no `SurfaceAppearance`,
    /// and none of an instance with no form.
    pub fn images(
        &self,
        database: &ReflectionDatabase,
        index: usize,
        instance: &Instance,
    ) -> &'static [(&'static str, Channel)] {
        let has_form = match self.forms[index] {
            Some(_) => true,
            None => {
                schema::is_a(database, &instance.class, "MeshPart")
                    && !self.surface_of.contains_key(&index)
            }
        };
        if has_form {
            images_of(database, &instance.class)
        } else {
            &[]
        }
    }
}

/// The forms of the instances `referents`, each under `parents`' instance.
pub fn plan(
    dom: &WeakDom,
    referents: &[Ref],
    parents: &[Option<usize>],
    database: &ReflectionDatabase,
) -> Plan {
    let count = referents.len();
    let instance = |index: usize| dom.get_by_ref(referents[index]).unwrap();
    let is_a = |index: usize, class: &str| schema::is_a(database, &instance(index).class, class);
    let has_mesh: Vec<bool> = (0..count)
        .map(|index| shapes::of(database, instance(index)).is_some())
        .collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (index, parent) in parents.iter().enumerate() {
        if let Some(parent) = parent {
            children[*parent].push(index);
        }
    }
    let mut forms: Vec<Option<Form>> = vec![None; count];
    let mut surface_of = HashMap::new();
    let mut unworn = Vec::new();
    let mut hidden = HashSet::new();
    let mut body_of = HashMap::new();
    for index in 0..count {
        let parent = parents[index];
        let is_on_part = parent.is_some_and(|parent| has_mesh[parent]);
        if is_a(index, "SurfaceAppearance") {
            if let Some(part) = parent
                && is_a(part, "MeshPart")
                && !surface_of.contains_key(&part)
            {
                surface_of.insert(part, index);
                forms[index] = Some(Form::Material { parts: vec![part] });
            } else {
                unworn.push((index, "it is on no MeshPart, or isn't its first"));
            }
            continue;
        }
        if is_clothing(database, &instance(index).class) {
            let names = covered(database, &instance(index).class);
            // The character: the Model with a Humanoid the clothing is
            // directly under.
            let character = parent.filter(|&above| {
                is_a(above, "Model") && children[above].iter().any(|&child| is_a(child, "Humanoid"))
            });
            let parts: Vec<usize> = character
                .map(|character| {
                    children[character]
                        .iter()
                        .copied()
                        .filter(|&child| {
                            has_mesh[child] && names.contains(&instance(child).name.as_str())
                        })
                        .collect()
                })
                .unwrap_or_default();
            if parts.is_empty() {
                unworn.push((
                    index,
                    "it has no body to wear it: it isn't directly under a Model with a Humanoid \
                     and the body parts it covers",
                ));
            } else {
                forms[index] = Some(Form::Material { parts });
            }
            continue;
        }
        if let Some(card) = cards::of(database, instance(index), is_on_part) {
            match card {
                Card::Primitive { .. } => {
                    hidden.extend(parent);
                }
                Card::CharacterMesh => {
                    let name = BODY_PARTS
                        .get(enum_of(database, instance(index), "BodyPart") as usize)
                        .copied();
                    let body = parent.and_then(|model| {
                        children[model].iter().copied().find(|&child| {
                            has_mesh[child] && Some(instance(child).name.as_str()) == name
                        })
                    });
                    if let Some(body) = body {
                        hidden.insert(body);
                        body_of.insert(index, body);
                    }
                }
                _ => {}
            }
            forms[index] = Some(Form::Card(card));
        }
    }
    Plan {
        forms,
        surface_of,
        unworn,
        hidden,
        body_of,
    }
}

/// The R6 part each `Enum.BodyPart` names: Head, Torso, LeftArm, RightArm,
/// LeftLeg, RightLeg (inferred from the enum).
const BODY_PARTS: [&str; 6] = [
    "Head",
    "Torso",
    "Left Arm",
    "Right Arm",
    "Left Leg",
    "Right Leg",
];

/// The face slot of a body part: the top layer of the clothing on it, a
/// `Shirt` over `Pants`, and never a `ShirtGraphic`; `None` where no
/// clothing's faces show.
pub fn top_layer(database: &ReflectionDatabase, classes: &[&str]) -> Option<usize> {
    classes
        .iter()
        .position(|class| schema::is_a(database, class, "Shirt"))
        .or_else(|| {
            classes
                .iter()
                .position(|class| schema::is_a(database, class, "Pants"))
        })
}

/// A linear value of an sRGB one, as FBX holds a material's colour.
pub fn linear(srgb: f64) -> f64 {
    if srgb <= 0.040_45 {
        srgb / 12.92
    } else {
        ((srgb + 0.055) / 1.055).powf(2.4)
    }
}

/// The sRGB value of a linear one, past 1 where the linear one is, as a
/// `Color3` tint can be.
pub fn srgb(linear: f64) -> f64 {
    let linear = linear.max(0.0);
    if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

/// The default of a class's property.
pub fn default_of(database: &ReflectionDatabase, class: &str, name: &str) -> Option<Variant> {
    let descriptor = schema::class(database, class)?;
    database.find_default_property(descriptor, name).cloned()
}

/// A colour property's value as sRGB, its class's default where it has
/// none, and white for none at all.
pub fn colour_of(
    database: &ReflectionDatabase,
    class: &str,
    value: Option<&Variant>,
    name: &str,
) -> Vec3 {
    match value.cloned().or_else(|| default_of(database, class, name)) {
        Some(Variant::Color3uint8(colour)) => {
            [colour.r, colour.g, colour.b].map(|channel| f64::from(channel) / 255.0)
        }
        Some(Variant::Color3(colour)) => [colour.r, colour.g, colour.b].map(f64::from),
        _ => [1.0; 3],
    }
}

/// An enum property's value, its class's default where it has none, and 0
/// for neither.
pub fn enum_of(database: &ReflectionDatabase, instance: &Instance, name: &str) -> u32 {
    match instance
        .properties
        .get(&name.into())
        .cloned()
        .or_else(|| default_of(database, &instance.class, name))
    {
        Some(Variant::Enum(value)) => value.to_u32(),
        _ => 0,
    }
}

/// A number property's value, its class's default where it has none.
pub fn number_of(
    database: &ReflectionDatabase,
    class: &str,
    value: Option<&Variant>,
    name: &str,
) -> f64 {
    match value.cloned().or_else(|| default_of(database, class, name)) {
        Some(Variant::Float32(value)) if value.is_finite() => f64::from(value),
        Some(Variant::Float64(value)) if value.is_finite() => value,
        _ => 0.0,
    }
}

/// The SHA-256 of an image's bytes, in hex, as `roblox_ids` holds it.
pub fn image_hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The extension of an image the library embeds: a PNG, JPEG, TGA or BMP,
/// told by `imagesize` from its header. `None` for anything else.
pub fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    use imagesize::ImageType;
    let extension = match imagesize::image_type(bytes).ok()? {
        ImageType::Png => "png",
        ImageType::Jpeg => "jpg",
        ImageType::Tga => "tga",
        ImageType::Bmp => "bmp",
        #[allow(unreachable_patterns)]
        _ => return None,
    };
    imagesize::blob_size(bytes).ok()?;
    Some(extension)
}

/// A material the writer makes: a look's, a card's, or an instance's, whose
/// custom properties are its generic layer.
pub struct MaterialOut {
    pub name: String,
    /// sRGB, written linear.
    pub colour: Vec3,
    pub transparency: f64,
    /// Each channel and the image on it, by index into the writer's images.
    pub images: Vec<(Channel, usize)>,
    pub customs: Vec<Node>,
}

/// An image the writer embeds, once however many channels it is on.
pub struct ImageOut {
    /// Its file's name, the `RelativeFilename` Blender's importer keys an
    /// image by: `<id>.<property>.<extension>` of its first user.
    pub file: String,
    pub bytes: Vec<u8>,
}

/// A material's FBX node, as Blender writes one: its colour linear in
/// `DiffuseColor`, its transparency in `TransparencyFactor` and `Opacity`,
/// which Blender's importer reads where `TransparencyFactor` is 0 or 1.
pub fn material_node(id: i64, material: &MaterialOut) -> Node {
    let colour = material
        .colour
        .map(|channel| shapes::exact(linear(channel)));
    let transparency = shapes::exact(material.transparency);
    let mut props = vec![
        p("ShadingModel", "KString", "", "", vec!["Phong".into()]),
        p("DiffuseColor", "Color", "", "A", vector(&colour)),
        p(
            "TransparencyFactor",
            "Number",
            "",
            "A",
            vec![transparency.into()],
        ),
        p(
            "Opacity",
            "Number",
            "",
            "A",
            vec![(1.0 - transparency).into()],
        ),
    ];
    props.extend(material.customs.iter().cloned());
    Node::new(
        "Material",
        vec![
            id.into(),
            object_name(&material.name, "Material"),
            "".into(),
        ],
    )
    .with(Node::new("Version", vec![102i32.into()]))
    .with(Node::new("ShadingModel", vec!["Phong".into()]))
    .with(Node::new("MultiLayer", vec![0i32.into()]))
    .with(properties(props))
}

/// A `Texture` of an image on a channel, as Blender writes one, with no
/// absolute path: only the image's file name.
pub fn texture_node(id: i64, channel: Channel, image: &ImageOut) -> Node {
    let name = channel.property();
    Node::new(
        "Texture",
        vec![id.into(), object_name(name, "Texture"), "".into()],
    )
    .with(Node::new("Type", vec!["TextureVideoClip".into()]))
    .with(Node::new("Version", vec![202i32.into()]))
    .with(Node::new("TextureName", vec![object_name(name, "Texture")]))
    .with(properties(vec![p(
        "UseMaterial",
        "bool",
        "",
        "",
        vec![1i32.into()],
    )]))
    .with(Node::new("Media", vec![object_name(&image.file, "Video")]))
    .with(Node::new(
        "RelativeFilename",
        vec![image.file.as_str().into()],
    ))
}

/// An image's `Video`, its bytes embedded in `Content`, with no absolute
/// path: only its file name.
pub fn video_node(id: i64, image: &ImageOut) -> Node {
    Node::new(
        "Video",
        vec![id.into(), object_name(&image.file, "Video"), "Clip".into()],
    )
    .with(Node::new("Type", vec!["Clip".into()]))
    .with(properties(vec![]))
    .with(Node::new("UseMipMap", vec![0i32.into()]))
    .with(Node::new(
        "RelativeFilename",
        vec![image.file.as_str().into()],
    ))
    .with(Node::new("Content", vec![Value::Raw(image.bytes.clone())]))
}

/// What `roblox_ids` held for a property: its URI, and an image's hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub uri: String,
    pub hash: Option<String>,
}

/// What the reader knows of a material in a mesh's slots.
pub struct MaterialIn<'a> {
    /// Each channel's image: its file's name and its bytes, where the FBX or
    /// the files beside it hold them.
    pub images: Vec<(Channel, String, Option<&'a [u8]>)>,
}

impl MaterialIn<'_> {
    fn image(&self, channel: Channel) -> Option<(&str, Option<&[u8]>)> {
        self.images
            .iter()
            .rev()
            .find(|(found, _, _)| *found == channel)
            .map(|(_, file, bytes)| (file.as_str(), *bytes))
    }
}

/// Reads the images of an instance's native form back into it, each one
/// held as a file: the property left empty and the file reported, with the
/// URI `roblox_ids` held for it and whether its bytes are the ones written.
/// An image `roblox_ids` held and the material no longer has was removed in
/// Blender: the property is left empty with no file. A property with no
/// image and nothing held keeps its URI, never supplied.
fn read_images(
    database: &ReflectionDatabase,
    dom: &mut WeakDom,
    scene: &ReadLooks,
    node: usize,
    material: Option<&MaterialIn>,
    images: &[(&str, Channel)],
) -> Vec<MeshFile> {
    let mut files = Vec::new();
    let held = scene.held.get(&node);
    let id = scene.ids.get(&node).copied().unwrap_or_default();
    let Some(instance) = scene
        .referents
        .get(&node)
        .and_then(|&referent| dom.get_by_ref_mut(referent))
    else {
        return files;
    };
    let referent = instance.referent();
    let class = instance.class.to_string();
    let name = instance.name.clone();
    let held_all = held;
    for &(property, channel) in images {
        let held = held_all.and_then(|held| held.get(property));
        let image = material.and_then(|material| material.image(channel));
        let older = paired(database, &class, property);
        let empty = |instance: &mut Instance| {
            instance
                .properties
                .insert(property.into(), Variant::Content(Content::none()));
            if let Some(older) = older {
                let value = match instance.properties.get(&older.into()) {
                    Some(Variant::Int64(_)) => Variant::Int64(0),
                    _ => Variant::ContentId(ContentId::new()),
                };
                instance.properties.insert(older.into(), value);
            }
        };
        match image {
            Some((file, Some(bytes))) => {
                let generic = match instance.properties.get(&property.into()) {
                    Some(Variant::Content(content)) => content
                        .as_uri()
                        .filter(|uri| !uri.is_empty())
                        .map(str::to_owned),
                    _ => None,
                };
                let previous = held.map(|held| held.uri.clone()).or(generic);
                let is_unchanged = held
                    .and_then(|held| held.hash.as_deref())
                    .is_some_and(|hash| hash == image_hash(bytes));
                if held.is_none() {
                    log::warn!(
                        "{name}'s {property} has an image added in Blender, a new file in place \
                         of {}",
                        previous.as_deref().unwrap_or("none")
                    );
                }
                let extension = image_extension(bytes)
                    .or_else(|| {
                        std::path::Path::new(file)
                            .extension()
                            .and_then(|extension| extension.to_str())
                            .filter(|extension| {
                                !extension.is_empty()
                                    && extension.chars().all(|c| c.is_ascii_alphanumeric())
                            })
                    })
                    .unwrap_or("png")
                    .to_ascii_lowercase();
                empty(instance);
                files.push(MeshFile {
                    name: format!("{id}.{property}.{extension}"),
                    node,
                    bytes: bytes.to_vec(),
                    instance: referent,
                    property: property.to_owned(),
                    previous,
                    is_unchanged,
                });
            }
            Some((file, None)) => match held {
                // Blender's exports without Embed Textures hold no bytes.
                Some(held) => {
                    log::warn!(
                        "{name}'s {property} is the image {file}, which neither the FBX nor the \
                         files beside it hold, so it keeps the URI it had ({}), unchecked; export \
                         from Blender with Embed Textures (Path Mode Copy) to keep the image",
                        held.uri
                    );
                    instance.properties.insert(
                        property.into(),
                        Variant::Content(Content::from_uri(held.uri.as_str())),
                    );
                    if let Some(older) = older {
                        let uri = held_all
                            .and_then(|held| held.get(older))
                            .map_or("", |held| held.uri.as_str());
                        let value = match instance.properties.get(&older.into()) {
                            Some(Variant::Int64(_)) => Variant::Int64(
                                uri.strip_prefix("rbxassetid://")
                                    .and_then(|id| id.parse().ok())
                                    .unwrap_or(0),
                            ),
                            _ => Variant::ContentId(ContentId::from(uri.to_owned())),
                        };
                        instance.properties.insert(older.into(), value);
                    }
                }
                None => {
                    log::warn!(
                        "{name}'s {property} is the image {file}, which neither the FBX nor the \
                         files beside it hold, so it's left empty"
                    );
                    empty(instance);
                }
            },
            None if held.is_some() => empty(instance),
            None => {}
        }
    }
    files
}

/// Reads a material's colour into an instance's colour property, where it
/// disagrees with the generic value, channel by channel: a channel that
/// agrees keeps its generic value and one that doesn't takes the
/// material's. A `Color3uint8`'s channel agrees by its byte; a `Color3`'s
/// within float32 noise of the linear value the writer wrote, or of 1 where
/// that is past 1, as Blender clamps it, so a tint past 1 survives an edit
/// to another channel. A `Color3` is read unclamped.
pub fn read_colour(
    database: &ReflectionDatabase,
    instance: &mut Instance,
    property: &str,
    linear_colour: Vec3,
) {
    let value = instance
        .properties
        .get(&property.into())
        .cloned()
        .or_else(|| default_of(database, &instance.class, property));
    let generic = colour_of(database, &instance.class, value.as_ref(), property);
    let is_color3 = matches!(value, Some(Variant::Color3(_)));
    let native = if is_color3 {
        linear_colour.map(srgb)
    } else {
        linear_colour.map(|channel| srgb(channel).min(1.0))
    };
    let agrees: [bool; 3] = std::array::from_fn(|axis| {
        if is_color3 {
            let written = linear(generic[axis]);
            native::agree_number(linear_colour[axis], written)
                || (written > 1.0 && native::agree_number(linear_colour[axis], 1.0))
        } else {
            (native[axis] * 255.0).round() == (generic[axis] * 255.0).round()
        }
    });
    if agrees.iter().all(|&agrees| agrees) {
        return;
    }
    let colour: Vec3 = std::array::from_fn(|axis| {
        if agrees[axis] {
            generic[axis]
        } else {
            native[axis]
        }
    });
    let value = if is_color3 {
        let [r, g, b] = colour.map(|channel| channel as f32);
        Variant::Color3(Color3::new(r, g, b))
    } else {
        let [r, g, b] = colour.map(|channel| (channel * 255.0).round() as u8);
        Variant::Color3uint8(Color3uint8::new(r, g, b))
    };
    instance.properties.insert(property.into(), value);
}

/// Reads a material's transparency into an instance's `Transparency`, where
/// it disagrees with the generic value.
pub fn read_transparency(database: &ReflectionDatabase, instance: &mut Instance, native: f64) {
    let generic = number_of(
        database,
        &instance.class,
        instance.properties.get(&"Transparency".into()),
        "Transparency",
    );
    if native::agree_number(native, generic) {
        return;
    }
    instance
        .properties
        .insert("Transparency".into(), Variant::Float32(native as f32));
}

/// `roblox_ids` as the reader holds it: each property's URI, and an image's
/// hash, from its items `property;URI;hash`.
pub fn read_held(raw: &Raw) -> anyhow::Result<BTreeMap<String, Held>> {
    let mut held = BTreeMap::new();
    for fields in super::encoding::read_items(raw.text()?) {
        if let [property, uri, rest @ ..] = fields.as_slice() {
            held.insert(
                property.clone(),
                Held {
                    uri: uri.clone(),
                    hash: rest.first().cloned().filter(|hash| !hash.is_empty()),
                },
            );
        }
    }
    Ok(held)
}

/// Whether a material of the file stands for an instance: it has a
/// `roblox_class`.
pub fn is_instance_material(material: &scene::Material) -> bool {
    material
        .properties
        .iter()
        .any(|property| property.name == CLASS)
}

/// The `roblox_id` a material's custom properties hold.
fn material_id(material: &scene::Material) -> Option<i64> {
    let property = material
        .properties
        .iter()
        .find(|property| property.name == ID)?;
    match property.values.first()? {
        super::reader::Property::I32(value) => Some(i64::from(*value)),
        super::reader::Property::I64(value) => Some(*value),
        _ => None,
    }
}

/// The file's objects with a node for each material that stands for an
/// instance, under the first mesh that has it in a slot, at its place: one
/// for each `roblox_id`, however many materials Blender made of it. A
/// material in no slot is gone. Each node's material, by index into the
/// objects.
pub fn with_material_nodes<'a>(scene: &Objects<'a>) -> (Objects<'a>, Vec<Option<usize>>) {
    let mut objects = scene.objects.clone();
    let mut material_nodes: Vec<Option<usize>> = vec![None; objects.len()];
    let mut seen_ids = HashSet::new();
    for (index, material) in scene.materials.iter().enumerate() {
        if !is_instance_material(material) {
            continue;
        }
        let Some(user) = scene
            .objects
            .iter()
            .position(|object| object.materials.contains(&index))
        else {
            continue;
        };
        if let Some(id) = material_id(material)
            && !seen_ids.insert(id)
        {
            continue;
        }
        objects.push(Object {
            id: 0,
            name: material.name.clone(),
            kind: Kind::Null,
            parent: Some(user),
            local: Affine::IDENTITY,
            scaling: [1.0; 3],
            properties: material.properties.clone(),
            geometry: None,
            colour: None,
            is_skinned: false,
            clusters: Vec::new(),
            bind: None,
            materials: Vec::new(),
            attribute: None,
        });
        material_nodes.push(Some(index));
    }
    (
        Objects {
            objects,
            materials: Vec::new(),
            unit_scale: scene.unit_scale,
        },
        material_nodes,
    )
}

/// What the reader knows of the file for the looks' pass.
pub struct ReadLooks<'s, 'a> {
    /// The file's objects, with [`with_material_nodes`]' nodes.
    pub objects: &'s [Object<'a>],
    pub materials: &'s [scene::Material<'a>],
    /// The material each node of a material stands for.
    pub material_nodes: &'s [Option<usize>],
    pub classes: &'s [Option<String>],
    pub referents: &'s HashMap<usize, Ref>,
    pub affines: &'s [Affine],
    pub is_part_mesh: &'s [bool],
    pub stored_hashes: &'s HashMap<usize, String>,
    pub placeholders: &'s HashSet<usize>,
    pub ids: &'s HashMap<usize, i64>,
    /// `roblox_ids` of each node with one.
    pub held: &'s HashMap<usize, BTreeMap<String, Held>>,
    /// The files beside the FBX, by the names its images have.
    pub beside: &'s BTreeMap<String, Vec<u8>>,
    /// How noisy each node's place is, by the distance of it and its
    /// ancestors from the origin.
    pub noise: &'s [generic::Noise],
}

impl<'a> ReadLooks<'_, 'a> {
    fn material_in(&self, material: usize) -> MaterialIn<'_> {
        MaterialIn {
            images: self.materials[material]
                .images
                .iter()
                .filter_map(|(property, image)| {
                    let channel = Channel::of_property(property)?;
                    let bytes = image
                        .content
                        .or_else(|| self.beside.get(&image.file).map(Vec::as_slice));
                    Some((channel, image.file.clone(), bytes))
                })
                .collect(),
        }
    }

    /// The first material in a node's slots that stands for no instance:
    /// a part's look or a card's.
    fn look(&self, node: usize) -> Option<usize> {
        self.objects[node]
            .materials
            .iter()
            .copied()
            .find(|&material| !is_instance_material(&self.materials[material]))
    }
}

/// Reads the looks back into the tree: each part's and card's colour and
/// transparency where they disagree with the generic values, and the
/// images of each instance's native form, and a file mesh's mesh, as
/// files.
pub fn read(
    scene: &ReadLooks,
    dom: &mut WeakDom,
    database: &ReflectionDatabase,
) -> anyhow::Result<Vec<MeshFile>> {
    let mut files = Vec::new();
    for node in 0..scene.objects.len() {
        let Some(&referent) = scene.referents.get(&node) else {
            continue;
        };
        let Some(class) = scene.classes[node].as_deref() else {
            continue;
        };
        let id = scene.ids.get(&node).copied().unwrap_or_default();
        if let Some(Some(material)) = scene.material_nodes.get(node) {
            let material = scene.material_in(*material);
            files.extend(read_images(
                database,
                dom,
                scene,
                node,
                Some(&material),
                images_of(database, class),
            ));
            continue;
        }
        if scene.objects[node].kind != Kind::Mesh {
            continue;
        }
        let is_part = scene.is_part_mesh[node];
        let is_card = !is_part && cards::is_card_class(database, class);
        if !is_part && !is_card {
            continue;
        }
        let has_surface = scene.objects[node].materials.iter().any(|&material| {
            scene.materials[material].properties.iter().any(|property| {
                property.name == CLASS
                    && property
                        .values
                        .first()
                        .and_then(super::reader::Property::as_bytes)
                        .is_some_and(|class| {
                            schema::is_a(
                                database,
                                &String::from_utf8_lossy(class),
                                "SurfaceAppearance",
                            )
                        })
            })
        });
        let look = scene.look(node);
        if let Some(look) = look {
            let material = &scene.materials[look];
            let instance = dom.get_by_ref_mut(referent).unwrap();
            let colour = if is_part { "Color" } else { "Color3" };
            let has_colour = is_part || schema::is_a(database, class, "Decal");
            if has_colour {
                if let Some(linear_colour) = material.colour {
                    read_colour(database, instance, colour, linear_colour);
                }
                if let Some(transparency) = material.transparency {
                    read_transparency(database, instance, transparency);
                }
            }
        }
        let images = if is_part {
            if has_surface || !schema::is_a(database, class, "MeshPart") {
                &[][..]
            } else {
                images_of(database, class)
            }
        } else {
            images_of(database, class)
        };
        let material = look.map(|look| scene.material_in(look));
        files.extend(read_images(
            database,
            dom,
            scene,
            node,
            material.as_ref(),
            images,
        ));
        if is_card {
            files.extend(read_card_mesh(scene, node, referent, id, dom, database)?);
        }
    }
    Ok(files)
}

/// A card's mesh coming back: ignored, but for a file mesh's, which is a
/// mesh as a `MeshPart`'s is, a generated primitive's size and place, which
/// are its `Scale` and `Offset`, and a ribbon's widths.
fn read_card_mesh(
    scene: &ReadLooks,
    node: usize,
    referent: Ref,
    id: i64,
    dom: &mut WeakDom,
    database: &ReflectionDatabase,
) -> anyhow::Result<Option<MeshFile>> {
    let instance = dom.get_by_ref(referent).unwrap();
    let name = instance.name.clone();
    let card = cards::of(database, instance, true);
    if card == Some(Card::Beam) {
        read_ribbon(scene, node, referent, dom, database)?;
        return Ok(None);
    }
    let is_file_mesh = matches!(card, Some(Card::FileMesh | Card::CharacterMesh));
    let scale = cards::vector3(instance, "Scale", Vector3::new(1.0, 1.0, 1.0));
    let divide = [scale.x, scale.y, scale.z].map(|value| {
        let value = f64::from(value);
        if value == 0.0 { 1.0 } else { value }
    });
    let Some(mesh) = generic::part_mesh(
        &scene.objects[node],
        &scene.affines[node],
        if card == Some(Card::FileMesh) {
            divide
        } else {
            [1.0; 3]
        },
    )?
    else {
        return Ok(None);
    };
    let is_unchanged = scene.stored_hashes.get(&node) == Some(&mesh.hash);
    if !is_file_mesh {
        if !is_unchanged {
            log::warn!(
                "{name}'s card was edited in Blender, and a card's geometry is the library's, so \
                 the edit is left out"
            );
        } else if let Some(Card::Primitive { shape, is_along_y }) = card {
            read_primitive(
                scene,
                node,
                referent,
                (shape, is_along_y),
                &mesh,
                dom,
                database,
            );
        }
        return Ok(None);
    }
    let held = scene
        .held
        .get(&node)
        .and_then(|held| held.get("MeshContent"))
        .map(|held| held.uri.clone());
    if scene.placeholders.contains(&node) && is_unchanged && held.is_none() {
        return Ok(None);
    }
    let instance = dom.get_by_ref_mut(referent).unwrap();
    let previous = held
        .clone()
        .or_else(|| match instance.properties.get(&"MeshContent".into()) {
            Some(Variant::Content(content)) => content.as_uri().map(str::to_owned),
            _ => None,
        })
        .filter(|uri| !uri.is_empty());
    if scene.placeholders.contains(&node) && !is_unchanged {
        log::warn!(
            "{name}'s placeholder box was edited in Blender, so its mesh is a new one in place of \
             the one its MeshContent ({}) names, which the FBX never held",
            previous.as_deref().unwrap_or("none")
        );
    }
    instance
        .properties
        .insert("MeshContent".into(), Variant::Content(Content::none()));
    Ok(Some(MeshFile {
        name: format!("{id}.MeshContent.mesh"),
        node,
        bytes: mesh.mesh,
        instance: referent,
        property: "MeshContent".to_owned(),
        previous,
        is_unchanged: held.is_some() && is_unchanged,
    }))
}

/// A parent part's `CFrame` and `Size` in the tree.
fn part_of(
    scene: &ReadLooks,
    node: usize,
    dom: &WeakDom,
    database: &ReflectionDatabase,
) -> Option<(Frame, [f32; 3])> {
    let parent = scene.objects[node].parent?;
    let instance = dom.get_by_ref(*scene.referents.get(&parent)?)?;
    let frame = match instance.properties.get(&"CFrame".into()) {
        Some(Variant::CFrame(cframe)) => model::frame_of(cframe),
        _ => Frame::IDENTITY,
    };
    Some((frame, native::size(database, instance)))
}

/// Reads a generated primitive's size and place back as its `Scale` and
/// `Offset`, each axis that disagrees with the generic value: the size is
/// the part's `Size` times `Scale`, the middle of its bounds the part's
/// middle moved by `Offset`.
fn read_primitive(
    scene: &ReadLooks,
    node: usize,
    referent: Ref,
    (shape, is_along_y): (Shape, bool),
    mesh: &native::PartMesh,
    dom: &mut WeakDom,
    database: &ReflectionDatabase,
) {
    let Some((frame, size)) = part_of(scene, node, dom, database) else {
        return;
    };
    let Some(instance) = dom.get_by_ref_mut(referent) else {
        return;
    };
    let vector = |instance: &Instance, name: &str, default: f32| {
        let value = cards::vector3(instance, name, Vector3::new(default, default, default));
        [value.x, value.y, value.z].map(f64::from)
    };
    let (scale, offset) = (
        vector(instance, "Scale", 1.0),
        vector(instance, "Offset", 0.0),
    );
    let noise = scene.noise.get(node).copied().unwrap_or_default();
    let expected = math::add(&frame.position, &math::mul_vec(&frame.rotation, &offset));
    let moved = math::mul_vec(
        &math::transpose(&frame.rotation),
        &math::sub(&mesh.frame.position, &expected),
    );
    let mut new_scale = scale;
    let mut new_offset = offset;
    let sized: [f32; 3] =
        std::array::from_fn(|axis| (size[axis] * scale[axis] as f32).abs().max(0.001));
    let filled = cards::primitive_bounds(shape, is_along_y, sized);
    let round = cards::primitive_round_axes(shape, is_along_y);
    let is_off =
        |axis: usize| !generic::agree_near(mesh.size[axis], f64::from(filled[axis]), noise);
    // The axes a shape is round across are one: where any of them was
    // edited, each is the bounds', so the diameter drawn is the smaller
    // side Blender showed.
    let is_round_edited = round.iter().any(|&axis| is_off(axis));
    if is_round_edited {
        let smallest = round
            .iter()
            .map(|&axis| mesh.size[axis])
            .fold(f64::INFINITY, f64::min);
        if round
            .iter()
            .any(|&axis| !generic::agree_near(mesh.size[axis], smallest, noise))
        {
            log::warn!(
                "{}'s sides it is round across were edited to different sizes, and it is drawn \
                 round at the smaller",
                instance.name
            );
        }
    }
    for axis in 0..3 {
        let native_size = mesh.size[axis];
        let is_kept = !is_off(axis)
            && (!is_round_edited || !round.contains(&axis) || filled[axis] == sized[axis]);
        if !is_kept {
            new_scale[axis] = (native_size / f64::from(size[axis])).copysign(scale[axis]);
        }
        if !generic::agree_near(moved[axis], 0.0, noise) {
            new_offset[axis] = offset[axis] + moved[axis];
        }
    }
    for (name, value, old) in [("Scale", new_scale, scale), ("Offset", new_offset, offset)] {
        if value != old {
            let [x, y, z] = value.map(|component| component as f32);
            instance
                .properties
                .insert(name.into(), Variant::Vector3(Vector3::new(x, y, z)));
        }
    }
}

/// Reads a ribbon's widths back as `Width0` and `Width1`, where they
/// disagree with the generic values: its first ring's and its last's.
fn read_ribbon(
    scene: &ReadLooks,
    node: usize,
    referent: Ref,
    dom: &mut WeakDom,
    database: &ReflectionDatabase,
) -> anyhow::Result<()> {
    let Some(geometry) = scene.objects[node].geometry else {
        return Ok(());
    };
    let geometry = super::geometry::read(geometry)?;
    let mut points: BTreeMap<usize, Vec3> = BTreeMap::new();
    for corner in geometry.triangles.iter().flatten() {
        points.insert(corner.vertex, corner.position);
    }
    let name = dom
        .get_by_ref(referent)
        .map(|instance| instance.name.clone())
        .unwrap_or_default();
    let Some(&last) = points.keys().last() else {
        return Ok(());
    };
    if last < 3 || last % 2 == 0 || points.len() != last + 1 {
        log::warn!(
            "{name}'s ribbon has {} vertices where it was written in rings of two, so its edit is \
             left out",
            points.len()
        );
        return Ok(());
    }
    let positions: Vec<Vec3> = points.values().copied().collect();
    if scene.stored_hashes.get(&node) != Some(&cards::ribbon_hash(&positions)) {
        log::warn!(
            "{name}'s ribbon was edited in Blender beyond its widths, and a ribbon's course is the \
             library's, so the edit is left out"
        );
    }
    let linear = scene.affines[node].linear;
    let noise = generic::Noise {
        scale: points
            .values()
            .flatten()
            .fold(0.0f64, |largest, value| largest.max(value.abs())),
        is_through_bone: false,
        turn: 0.0,
    };
    let width = |first: usize, second: usize| -> Option<f64> {
        let across = math::sub(points.get(&second)?, points.get(&first)?);
        Some(math::length(&math::mul_vec(&linear, &across)))
    };
    let Some(instance) = dom.get_by_ref_mut(referent) else {
        return Ok(());
    };
    for (property, native) in [("Width0", width(0, 1)), ("Width1", width(last - 1, last))] {
        let Some(native) = native else {
            continue;
        };
        let generic = number_of(
            database,
            &instance.class,
            instance.properties.get(&property.into()),
            property,
        )
        .abs()
        .max(0.001);
        if !generic::agree_near(native, generic, noise) {
            instance
                .properties
                .insert(property.into(), Variant::Float32(native as f32));
        }
    }
    Ok(())
}
