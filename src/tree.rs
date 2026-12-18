//! Any Roblox instance tree as an FBX scene and back (`docs/mapping.md`).
//! Slice 1 builds the generic layer, every instance an empty; slice 2 its
//! parts as meshes and its joints as bones and welded meshes.

use super::{
    Error, cages, cards, fbx_to_keyframe_sequence, generic, looks, mesh_file, model,
    reader::{self, Property},
    scene::{self, Kind},
    schema::{self, Known},
    shapes, takes, to_model, unions,
};
use anyhow::Context;
use rbx_dom_weak::{
    WeakDom,
    types::{Content, ContentId, Ref, Variant},
};
use rbx_reflection::ReflectionDatabase;
use std::collections::{BTreeMap, HashMap};

/// What the caller hands the bytes of: an asset by its URI, or a mesh by
/// its instance, for a `MeshPart` whose `MeshContent` names none.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum AssetKey {
    Uri(String),
    Instance(Ref),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Mesh,
    Image,
}

/// An asset the native form of an instance needs.
#[derive(Clone, Debug)]
pub struct AssetRequest {
    pub key: AssetKey,
    pub kind: AssetKind,
    /// Each instance and property that uses it.
    pub users: Vec<(Ref, String)>,
}

/// The assets the native forms of the tree under `roots` need, in the order
/// the tree first uses each: the mesh file of each `MeshPart`'s and file
/// mesh's `MeshContent` and of each cage of a wrap on a part, and the
/// images of the materials (`docs/mapping.md`,
/// Assets of every class). A `Content` paired with an older id asks for the
/// older id's URI where it holds none of its own.
pub fn assets_needed(dom: &WeakDom, roots: &[Ref]) -> Vec<AssetRequest> {
    let database = rbx_reflection_database::get_bundled();
    let Ok(walked) = generic::walk(dom, roots) else {
        return Vec::new();
    };
    let referents: Vec<Ref> = walked.iter().map(|walk| walk.referent).collect();
    let parents: Vec<Option<usize>> = walked.iter().map(|walk| walk.parent).collect();
    let plan = looks::plan(dom, &referents, &parents, database);
    let mut requests: Vec<AssetRequest> = Vec::new();
    let mut ask = |uri: &str, kind: AssetKind, user: (Ref, String)| {
        let key = AssetKey::Uri(uri.to_owned());
        match requests.iter_mut().find(|request| request.key == key) {
            Some(request) => request.users.push(user),
            None => requests.push(AssetRequest {
                key,
                kind,
                users: vec![user],
            }),
        }
    };
    for (index, &referent) in referents.iter().enumerate() {
        let instance = dom.get_by_ref(referent).unwrap();
        let is_file_mesh = matches!(
            plan.forms[index],
            Some(looks::Form::Card(
                cards::Card::FileMesh | cards::Card::CharacterMesh
            ))
        );
        if is_file_mesh || schema::is_a(database, &instance.class, "MeshPart") {
            let uri = generic::mesh_uri(instance);
            if !uri.is_empty() {
                ask(uri, AssetKind::Mesh, (referent, "MeshContent".to_owned()));
            }
        }
        // A wrap's cages, where it is on a part.
        let is_on_part = parents[index].is_some_and(|part| {
            shapes::of(database, dom.get_by_ref(referents[part]).unwrap()).is_some()
        });
        if is_on_part {
            for cage in cages::cages_of(database, &instance.class) {
                if let Some(uri) = cages::uri(|name| instance.properties.get(&name.into()), cage) {
                    ask(&uri, AssetKind::Mesh, (referent, cage.property.to_owned()));
                }
            }
        }
        for &(property, _) in plan.images(database, index, instance) {
            if let Some(uri) = looks::uri(database, instance, property) {
                ask(&uri, AssetKind::Image, (referent, property.to_owned()));
            }
        }
    }
    requests
}

/// A model file, `.rbxm` or `.rbxmx`, read with the reflection database
/// rbx-fbx bundles, as [`tree_to_fbx`] writes with it. Its roots are the
/// children of the DOM's root.
pub fn read_model_file(data: &[u8]) -> Result<WeakDom, Error> {
    model::read(data).map_err(Error)
}

/// Whether rbx-fbx reads a Roblox mesh file: versions 1.00 to 7.00, the
/// faces of its first level of detail. The error says why not.
pub fn check_mesh(bytes: &[u8]) -> Result<(), Error> {
    mesh_file::read(bytes).map(|_| ()).map_err(Error)
}

/// The extension of an image rbx-fbx embeds, `png`, `jpg`, `tga` or `bmp`,
/// by its header; an error for anything else.
pub fn check_image(bytes: &[u8]) -> Result<&'static str, Error> {
    looks::image_extension(bytes)
        .ok_or_else(|| Error(anyhow::anyhow!("It is no PNG, JPEG, TGA or BMP image")))
}

/// The bytes the caller has of each asset, by key. A `HashMap`, as a Ref has
/// no order; the FBX doesn't depend on the map's order.
#[derive(Clone, Debug, Default)]
pub struct Assets(pub HashMap<AssetKey, Vec<u8>>);

impl Assets {
    pub fn new() -> Self {
        Self::default()
    }
}

/// A binary FBX of the tree under `roots`, which Blender's importer reads:
/// every instance a node with its class, name and every property as custom
/// properties (`docs/mapping.md`, The generic layer). The same tree always
/// gives the same bytes.
pub fn tree_to_fbx(dom: &WeakDom, roots: &[Ref], assets: &Assets) -> Result<Vec<u8>, Error> {
    tree_to_fbx_with(dom, roots, assets, &ExportOptions::default())
}

/// How [`tree_to_fbx_with`] writes a tree.
#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Writes each union that has a solved shape as a `MeshPart` of it,
    /// in its place and with its referent, its mesh a new file coming back
    /// (`docs/mapping.md`, Unions); a union is shown as a mesh of its shape
    /// and comes back a union without it.
    pub unions_as_mesh_parts: bool,
}

/// [`tree_to_fbx`], written as `options` says.
pub fn tree_to_fbx_with(
    dom: &WeakDom,
    roots: &[Ref],
    assets: &Assets,
    options: &ExportOptions,
) -> Result<Vec<u8>, Error> {
    let database = rbx_reflection_database::get_bundled();
    if options.unions_as_mesh_parts {
        let (dom, assets) = unions::as_mesh_parts(dom, roots, assets, database).map_err(Error)?;
        return generic::write_with_assets(&dom, roots, &assets, database).map_err(Error);
    }
    generic::write_with_assets(dom, roots, assets, database).map_err(Error)
}

/// The files an FBX names beside it, a `Video`'s `RelativeFilename` with no
/// `Content` that no other `Video` embeds, each by its file name alone (Blender
/// can write the path absolute), for the caller to read, beside the FBX or in
/// the `<name>.fbm` folder Blender copies images into, and hand to
/// [`fbx_to_tree`] by that name.
pub fn fbx_files_needed(fbx: &[u8]) -> Result<Vec<String>, Error> {
    let nodes = reader::read(fbx)
        .context("Failed to read the FBX")
        .map_err(Error)?;
    let videos: Vec<(String, bool)> = nodes
        .iter()
        .filter(|node| node.name == "Objects")
        .flat_map(|objects| objects.children_named("Video"))
        .filter_map(|video| {
            let has_content = video
                .child("Content")
                .and_then(|content| content.props.first())
                .and_then(Property::as_bytes)
                .is_some_and(|bytes| !bytes.is_empty());
            let name = video
                .child("RelativeFilename")
                .and_then(|name| name.props.first())
                .and_then(Property::as_bytes)?;
            Some((String::from_utf8_lossy(name).into_owned(), has_content))
        })
        .collect();
    // Blender embeds an image once, however many Videos name it. Only the
    // file name is listed: Blender can write the path absolute.
    let mut files = Vec::new();
    for (path, has_content) in &videos {
        let is_embedded = videos
            .iter()
            .any(|(other, has_content)| other == path && *has_content);
        let name = scene::file_name(path);
        if !has_content && !is_embedded && !name.is_empty() && !files.contains(&name) {
            files.push(name);
        }
    }
    Ok(files)
}

/// A mesh node of an FBX, as [`fbx_mesh_nodes`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshNode {
    /// Its name as the file has it, after Blender's `.001` numbering and
    /// its cut at 63 bytes.
    pub name: String,
    /// Whether Roblox's 3D importer takes it as a cage, not a `MeshPart`:
    /// its name ends `_InnerCage` or `_OuterCage`.
    pub is_cage: bool,
}

/// The suffixes by which Roblox's 3D importer takes a mesh as a cage of the
/// mesh its name starts with.
const CAGE_SUFFIXES: [&str; 2] = ["_InnerCage", "_OuterCage"];

/// Every mesh node of an FBX, in the file's order: each one Roblox's 3D
/// importer makes a `MeshPart` of, named after the node, but a cage.
pub fn fbx_mesh_nodes(fbx: &[u8]) -> Result<Vec<MeshNode>, Error> {
    let nodes = reader::read(fbx)
        .context("Failed to read the FBX")
        .map_err(Error)?;
    let objects = scene::read_objects(&nodes).map_err(Error)?;
    Ok(objects
        .objects
        .iter()
        .filter(|object| object.kind == Kind::Mesh)
        .map(|object| MeshNode {
            name: object.name.clone(),
            is_cage: CAGE_SUFFIXES
                .iter()
                .any(|suffix| object.name.ends_with(suffix)),
        })
        .collect())
}

/// The tree an FBX holds. `beside` holds the files [`fbx_files_needed`]
/// named. `name` names the root of a file of today, a clip or a model, which
/// has no node with `roblox_class`: it converts as [`fbx_to_model`]
/// (where it has a mesh) or [`fbx_to_keyframe_sequence`] would.
///
/// [`fbx_to_model`]: super::fbx_to_model
pub fn fbx_to_tree(
    fbx: &[u8],
    beside: &BTreeMap<String, Vec<u8>>,
    name: &str,
) -> Result<Tree, Error> {
    read_tree(fbx, beside, name, rbx_reflection_database::get_bundled()).map_err(Error)
}

/// [`fbx_to_tree`] with the reflection database `database`.
pub(crate) fn read_tree(
    fbx: &[u8],
    beside: &BTreeMap<String, Vec<u8>>,
    name: &str,
    database: &ReflectionDatabase,
) -> anyhow::Result<Tree> {
    let nodes = reader::read(fbx).context("Failed to read the FBX")?;
    let mut objects = scene::read_objects(&nodes)?;
    if generic::is_tree(&objects) {
        let matched = takes::matched(&nodes, &objects)?;
        takes::put_at_rest(&mut objects, &matched);
        let faces = takes::face_rigs(&matched, &objects);
        let mut read = generic::read(&objects, beside, database, &faces)?;
        takes::read(&matched, &objects, &mut read)?;
        return Ok(Tree {
            dom: read.dom,
            roots: read.roots,
            files: read
                .files
                .into_iter()
                .map(|file| TreeFile {
                    name: file.name,
                    node: objects.objects[file.node].name.clone(),
                    bytes: file.bytes,
                    instance: file.instance,
                    property: file.property,
                    previous: file.previous,
                    is_unchanged: file.is_unchanged,
                })
                .collect(),
            unresolved: read
                .unresolved
                .into_iter()
                .map(|unresolved| UnresolvedRef {
                    instance: unresolved.instance,
                    property: unresolved.property,
                    reference: unresolved.reference,
                })
                .collect(),
        });
    }

    if objects
        .objects
        .iter()
        .any(|object| object.kind == Kind::Mesh)
    {
        let built = to_model::build(fbx, name)?;
        // Each file is named after its part's place in the model, the id the
        // generic layer would give it.
        let mut ids = HashMap::new();
        let mut stack = vec![built.root];
        while let Some(referent) = stack.pop() {
            ids.insert(referent, ids.len() + 1);
            let instance = built.dom.get_by_ref(referent).unwrap();
            stack.extend(instance.children().iter().rev());
        }
        let files = built
            .parts
            .into_iter()
            .map(|part| TreeFile {
                name: format!("{}.MeshContent.mesh", ids[&part.referent]),
                node: part.name,
                bytes: part.mesh,
                instance: part.referent,
                property: "MeshContent".to_owned(),
                previous: None,
                is_unchanged: false,
            })
            .collect();
        return Ok(Tree {
            dom: built.dom,
            roots: vec![built.root],
            files,
            unresolved: Vec::new(),
        });
    }

    let rbxm = fbx_to_keyframe_sequence(fbx, name).map_err(|error| error.0)?;
    let dom = model::read(&rbxm)?;
    let roots = dom.root().children().to_vec();
    Ok(Tree {
        dom,
        roots,
        files: Vec::new(),
        unresolved: Vec::new(),
    })
}

/// The instances an FBX holds, as [`fbx_to_tree`] reads them.
#[derive(Debug)]
pub struct Tree {
    dom: WeakDom,
    roots: Vec<Ref>,
    files: Vec<TreeFile>,
    unresolved: Vec<UnresolvedRef>,
}

/// A file the tree's native forms hold, written back for the caller to
/// upload or keep, the property it fills left empty.
#[derive(Debug, Clone)]
pub struct TreeFile {
    pub name: String,
    /// The name of the FBX node that holds it, as the file has it, after
    /// Blender's `.001` numbering and its cut at 63 bytes: a mesh's part or
    /// card, a cage's mesh, or the node whose material holds an image.
    /// Roblox's FBX importer names the `MeshPart` of a mesh node so.
    pub node: String,
    pub bytes: Vec<u8>,
    pub instance: Ref,
    pub property: String,
    /// The URI `roblox_ids` held for it.
    pub previous: Option<String>,
    /// A mesh whose hash is the one written out, or an image whose SHA-256 is
    /// the one in `roblox_ids`. Always false in a file of today.
    pub is_unchanged: bool,
}

/// A Ref the library left empty: to an instance outside the tree, or to a
/// node deleted in Blender.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedRef {
    pub instance: Ref,
    pub property: String,
    /// The Ref as the FBX holds it: `#` and an id no node has, or the path
    /// of an instance outside the tree from the `DataModel`
    /// (`/Workspace/Map/Door`).
    pub reference: String,
}

impl Tree {
    pub fn dom(&self) -> &WeakDom {
        &self.dom
    }

    pub fn dom_mut(&mut self) -> &mut WeakDom {
        &mut self.dom
    }

    pub fn roots(&self) -> &[Ref] {
        &self.roots
    }

    pub fn files(&self) -> &[TreeFile] {
        &self.files
    }

    pub fn unresolved(&self) -> &[UnresolvedRef] {
        &self.unresolved
    }

    /// An instance's path from the top of the tree, as a Ref to an instance
    /// outside it is written (`/Model/Handle`; `docs/mapping.md`, Refs).
    ///
    /// # Panics
    ///
    /// When `instance` isn't in the tree.
    pub fn path(&self, instance: Ref) -> String {
        generic::path(&self.dom, instance).expect("the instance is in the tree")
    }

    /// Sets a content property the library left empty, and the older id
    /// paired with it, to the same asset: an `Int64` to the number of an
    /// `rbxassetid://`, 0 for any other URI.
    ///
    /// # Panics
    ///
    /// When `instance` isn't in the tree.
    pub fn set_content(&mut self, instance: Ref, property: &str, uri: &str) {
        let database = rbx_reflection_database::get_bundled();
        let instance = self
            .dom
            .get_by_ref_mut(instance)
            .expect("the instance is in the tree");
        instance
            .properties
            .insert(property.into(), Variant::Content(Content::from_uri(uri)));
        if let Some(older) = looks::paired(database, &instance.class, property)
            && let Known::Serialised { ty, .. } = schema::lookup(database, &instance.class, older)
        {
            let value = if ty.name() == "Int64" {
                Variant::Int64(
                    uri.strip_prefix("rbxassetid://")
                        .and_then(|id| id.parse().ok())
                        .unwrap_or(0),
                )
            } else {
                Variant::ContentId(ContentId::from(uri.to_owned()))
            };
            instance.properties.insert(older.into(), value);
        }
    }

    /// The tree as a binary `.rbxm`, its roots at the top. The same tree
    /// always gives the same bytes.
    pub fn to_rbxm(&self) -> Result<Vec<u8>, Error> {
        model::write_binary(&self.dom, &self.roots)
            .context("Failed to write the tree")
            .map_err(Error)
    }
}
