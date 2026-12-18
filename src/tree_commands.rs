//! The command line's `export` and `import`: a model file to an FBX of its
//! tree with the meshes it uses, and back, the files written beside it with
//! a `files.json` for a tool to fill the ids from (`docs/mapping.md`, API).

use crate::delivery::{API_KEY_VARIABLE, Fetch};
use anyhow::{Context, bail};
use rbx_dom_weak::types::Ref;
use rbx_fbx::{AssetKey, AssetKind, AssetRequest, Assets, ExportOptions, Tree};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    path::{Component, Path, PathBuf},
};

/// The asset id a URI names, as Roblox writes one: `rbxassetid://12`, or a
/// roblox.com asset URL with `id=12`.
pub fn asset_id(uri: &str) -> Option<u64> {
    let uri = uri.trim();
    if let Some(id) = uri.strip_prefix("rbxassetid://") {
        return id.parse().ok();
    }
    let (address, query) = uri.split_once('?')?;
    if !address.to_ascii_lowercase().contains("roblox.com/") {
        return None;
    }
    query
        .split('&')
        .find_map(|pair| {
            pair.strip_prefix("id=")
                .or_else(|| pair.strip_prefix("ID="))
        })
        .and_then(|id| id.parse().ok())
}

/// What `export` did with each asset the tree asks for.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Exported {
    /// The asset ids read from the cache folder.
    pub cached: Vec<u64>,
    /// The asset ids downloaded.
    pub downloaded: Vec<u64>,
    /// Each URI left a placeholder, and why.
    pub missing: Vec<(String, String)>,
}

pub struct Export<'a> {
    pub input: &'a Path,
    pub output: Option<&'a Path>,
    /// The folder of assets by id, `<id>.mesh` and `<id>.png` (or `.jpg`,
    /// `.tga`, `.bmp`), which an asset downloaded is saved into.
    pub assets: Option<&'a Path>,
    /// The Open Cloud API key, from `--api-key` or the environment.
    pub key: Option<&'a str>,
    /// Whether each union is written as a `MeshPart` of its solved shape.
    pub unions_as_mesh_parts: bool,
}

/// The key from `--api-key`, or else from the environment; never printed.
pub fn api_key(given: Option<String>) -> Option<String> {
    given
        .or_else(|| std::env::var(API_KEY_VARIABLE).ok())
        .filter(|key| !key.trim().is_empty())
}

/// The URIs of the assets the model file's tree asks for, one a line.
pub fn list_assets(input: &Path) -> anyhow::Result<Vec<String>> {
    let dom = read_model(input)?;
    let roots = dom.root().children().to_vec();
    Ok(rbx_fbx::assets_needed(&dom, &roots)
        .into_iter()
        .filter_map(|request| match request.key {
            AssetKey::Uri(uri) => Some(uri),
            AssetKey::Instance(_) => None,
        })
        .collect())
}

fn read_model(input: &Path) -> anyhow::Result<rbx_dom_weak::WeakDom> {
    let data = fs::read(input).with_context(|| format!("Failed to read {}", input.display()))?;
    rbx_fbx::read_model_file(&data).with_context(|| format!("Failed to read {}", input.display()))
}

pub fn export(export: &Export, fetch: &dyn Fetch) -> anyhow::Result<Exported> {
    let input = export.input;
    let output = match export.output {
        Some(output) if is_extension(output, "fbx") => output.to_path_buf(),
        Some(output) => bail!("{}: an output file ends in .fbx", output.display()),
        None => input.with_extension("fbx"),
    };
    let dom = read_model(input)?;
    let roots = dom.root().children().to_vec();
    if roots.is_empty() {
        bail!("{} holds no instance", input.display());
    }

    let mut exported = Exported::default();
    let mut assets = Assets::new();
    let mut unkeyed: Vec<(String, AssetKind)> = Vec::new();
    let mut unkeyed_fates: Vec<Fate> = Vec::new();
    let mut missing_fates: Vec<Fate> = Vec::new();
    for request in rbx_fbx::assets_needed(&dom, &roots) {
        let AssetKey::Uri(uri) = &request.key else {
            continue;
        };
        let kind = request.kind;
        let fate = Fate::of(&request);
        let mut miss = |why: String| {
            exported.missing.push((uri.clone(), why));
            missing_fates.push(fate);
        };
        let Some(id) = asset_id(uri) else {
            miss("it names no asset id to download".to_owned());
            continue;
        };
        if let Some(folder) = export.assets
            && let Some(path) = cached(folder, id, kind)
        {
            let bytes =
                fs::read(&path).with_context(|| format!("Failed to read {}", path.display()))?;
            if let Err(error) = check(kind, &bytes) {
                miss(format!("{}: {error}", path.display()));
                continue;
            }
            exported.cached.push(id);
            assets.0.insert(request.key.clone(), bytes);
            continue;
        }
        let Some(key) = export.key else {
            unkeyed.push((uri.clone(), kind));
            unkeyed_fates.push(fate);
            continue;
        };
        let bytes = match fetch.fetch(id, key) {
            Ok(bytes) => bytes,
            Err(error) => {
                miss(format!("it couldn't be downloaded: {error}"));
                continue;
            }
        };
        let checked = check(kind, &bytes);
        if let Some(folder) = export.assets {
            // A file downloaded that the library can't read is kept in the
            // cache too, so that it isn't downloaded again.
            let extension = match (kind, &checked) {
                (AssetKind::Mesh, _) => "mesh",
                (AssetKind::Image, Ok(extension)) => extension,
                (AssetKind::Image, Err(_)) => UNREADABLE,
            };
            let path = folder.join(format!("{id}.{extension}"));
            fs::create_dir_all(folder)
                .with_context(|| format!("Failed to create {}", folder.display()))?;
            fs::write(&path, &bytes)
                .with_context(|| format!("Failed to write {}", path.display()))?;
        }
        exported.downloaded.push(id);
        if let Err(error) = checked {
            miss(error.to_string());
            continue;
        }
        assets.0.insert(request.key.clone(), bytes);
    }
    let unkeyed_meshes = unkeyed
        .iter()
        .filter(|(_, kind)| *kind == AssetKind::Mesh)
        .count();
    let unkeyed_images = unkeyed.len() - unkeyed_meshes;
    for ((uri, _), fate) in unkeyed.into_iter().zip(unkeyed_fates) {
        exported.missing.push((
            uri,
            "it isn't in the assets folder and no API key was given".to_owned(),
        ));
        missing_fates.push(fate);
    }
    if unkeyed_meshes > 0 {
        log::warn!(
            "{unkeyed_meshes} meshes aren't in the assets folder, and without an Open Cloud API \
             key (--api-key or {API_KEY_VARIABLE}) they aren't downloaded"
        );
    }
    if unkeyed_images > 0 {
        log::warn!(
            "{unkeyed_images} images aren't in the assets folder, and without an Open Cloud API \
             key (--api-key or {API_KEY_VARIABLE}) they aren't downloaded"
        );
    }
    for ((uri, why), fate) in exported.missing.iter().zip(&missing_fates) {
        match fate {
            Fate::Box => log::warn!("The mesh {uri} is a placeholder box: {why}"),
            Fate::Cage => log::warn!("The mesh {uri} keeps its URI, as only cages use it: {why}"),
            Fate::BoxAndCage => log::warn!(
                "The mesh {uri} is a placeholder box where a part or card uses it, and keeps its \
                 URI where a cage does: {why}"
            ),
            Fate::Image => log::warn!("The image {uri} keeps its URI: {why}"),
        }
    }

    let options = ExportOptions {
        unions_as_mesh_parts: export.unions_as_mesh_parts,
    };
    let bytes = rbx_fbx::tree_to_fbx_with(&dom, &roots, &assets, &options)
        .with_context(|| format!("Failed to export {}", input.display()))?;
    write(&output, &bytes)?;
    println!(
        "{} -> {}: {} assets from the assets folder, {} downloaded, {} missing",
        input.display(),
        output.display(),
        exported.cached.len(),
        exported.downloaded.len(),
        exported.missing.len()
    );
    Ok(exported)
}

/// The properties that hold a layered clothing cage's mesh, which keeps its
/// URI where its file is missing (`docs/mapping.md`, As built (slice 8)).
const CAGE_PROPERTIES: [&str; 2] = ["CageMeshContent", "ReferenceMeshContent"];

/// What becomes of an asset whose file is missing, by the properties that
/// ask for it: a mesh of a part or card is a placeholder box, and a cage's
/// mesh and an image keep their URIs.
#[derive(Clone, Copy)]
enum Fate {
    Box,
    Cage,
    BoxAndCage,
    Image,
}

impl Fate {
    fn of(request: &AssetRequest) -> Fate {
        if request.kind == AssetKind::Image {
            return Fate::Image;
        }
        let is_cage = |(_, property): &(Ref, String)| CAGE_PROPERTIES.contains(&property.as_str());
        let has_cage = request.users.iter().any(is_cage);
        let is_all_cage = request.users.iter().all(is_cage);
        match (has_cage, is_all_cage) {
            (true, true) => Fate::Cage,
            (true, false) => Fate::BoxAndCage,
            _ => Fate::Box,
        }
    }
}

/// The extension a download that is no image the library embeds is kept
/// under in the assets folder.
const UNREADABLE: &str = "bin";

/// The extensions an image is cached under, by what it is.
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "tga", "bmp", UNREADABLE];

/// The file of an asset in the assets folder: `<id>.mesh` for a mesh, and
/// `<id>.png`, `.jpg`, `.tga` or `.bmp` for an image, or `<id>.bin` for a
/// download that is none of them.
fn cached(folder: &Path, id: u64, kind: AssetKind) -> Option<PathBuf> {
    let extensions: &[&str] = match kind {
        AssetKind::Mesh => &["mesh"],
        AssetKind::Image => &IMAGE_EXTENSIONS,
    };
    extensions
        .iter()
        .map(|extension| folder.join(format!("{id}.{extension}")))
        .find(|path| path.is_file())
}

/// Whether the library reads an asset's bytes, and an image's extension.
fn check(kind: AssetKind, bytes: &[u8]) -> Result<&'static str, rbx_fbx::Error> {
    match kind {
        AssetKind::Mesh => rbx_fbx::check_mesh(bytes).map(|()| "mesh"),
        AssetKind::Image => rbx_fbx::check_image(bytes),
    }
}

fn is_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|found| found.eq_ignore_ascii_case(extension))
}

fn write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    fs::write(path, bytes).with_context(|| format!("Failed to write {}", path.display()))
}

pub struct Import<'a> {
    pub input: &'a Path,
    pub output: Option<&'a Path>,
    /// The folder the files and `files.json` go into.
    pub files: Option<&'a Path>,
}

/// A file named beside the FBX, kept to a plain path under its folder.
fn beside_path(folder: &Path, name: &str) -> Option<PathBuf> {
    let relative = Path::new(name);
    relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
        .then(|| folder.join(relative))
}

/// The `files.json` of a tree: each file's instance path, property, the FBX
/// node that holds it, previous URI and whether it is unchanged, and each
/// Ref left empty.
pub fn files_json(tree: &Tree) -> String {
    let files: Vec<serde_json::Value> = tree
        .files()
        .iter()
        .map(|file| {
            serde_json::json!({
                "file": file.name,
                "instance": tree.path(file.instance),
                "property": file.property,
                "node": file.node,
                "previous": file.previous,
                "is_unchanged": file.is_unchanged,
            })
        })
        .collect();
    let unresolved: Vec<serde_json::Value> = tree
        .unresolved()
        .iter()
        .map(|unresolved| {
            serde_json::json!({
                "instance": tree.path(unresolved.instance),
                "property": unresolved.property,
                "reference": unresolved.reference,
            })
        })
        .collect();
    let mut text = serde_json::to_string_pretty(&serde_json::json!({
        "files": files,
        "unresolved": unresolved,
    }))
    .expect("JSON of strings and booleans is written");
    text.push('\n');
    text
}

pub fn import(import: &Import) -> anyhow::Result<Tree> {
    let input = import.input;
    let name = input
        .file_stem()
        .and_then(OsStr::to_str)
        .with_context(|| format!("{} has no file name", input.display()))?;
    let output = match import.output {
        Some(output) if is_extension(output, "rbxm") => output.to_path_buf(),
        Some(output) => bail!("{}: the output file ends in .rbxm", output.display()),
        None => input.with_extension("rbxm"),
    };
    let data = fs::read(input).with_context(|| format!("Failed to read {}", input.display()))?;
    let folder = input.parent().unwrap_or(Path::new(""));
    let mut beside = BTreeMap::new();
    for file in rbx_fbx::fbx_files_needed(&data)
        .with_context(|| format!("Failed to read {}", input.display()))?
    {
        // Blender copies the images of an export without Embed Textures into
        // `<name>.fbm` beside it.
        let found = beside_path(folder, &file).map(|path| {
            let copied = folder.join(format!("{name}.fbm")).join(&file);
            if !path.is_file() && copied.is_file() {
                copied
            } else {
                path
            }
        });
        match found {
            Some(path) if path.is_file() => {
                let bytes = fs::read(&path)
                    .with_context(|| format!("Failed to read {}", path.display()))?;
                beside.insert(file, bytes);
            }
            Some(path) => log::warn!(
                "{} names {}, which isn't there",
                input.display(),
                path.display()
            ),
            None => log::warn!(
                "{} names the file {file:?} beside it, which isn't a path under its folder, so \
                 it isn't read",
                input.display()
            ),
        }
    }
    let tree = rbx_fbx::fbx_to_tree(&data, &beside, name)
        .with_context(|| format!("Failed to convert {}", input.display()))?;

    let files = match import.files {
        Some(files) => files.to_path_buf(),
        None => output.with_extension("files"),
    };
    if import.files.is_some() || !tree.files().is_empty() || !tree.unresolved().is_empty() {
        fs::create_dir_all(&files)
            .with_context(|| format!("Failed to create {}", files.display()))?;
        for file in tree.files() {
            write(&files.join(&file.name), &file.bytes)?;
        }
        write(&files.join("files.json"), files_json(&tree).as_bytes())?;
    }
    let bytes = tree
        .to_rbxm()
        .with_context(|| format!("Failed to convert {}", input.display()))?;
    write(&output, &bytes)?;
    println!(
        "{} -> {} and {} files in {}",
        input.display(),
        output.display(),
        tree.files().len(),
        files.display()
    );
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::delivery::FetchError;
    use rbx_dom_weak::{
        InstanceBuilder, WeakDom,
        types::{Content, Variant, Vector3},
    };
    use std::{cell::RefCell, collections::HashMap};

    /// A version 2.00 mesh of one triangle.
    fn triangle() -> Vec<u8> {
        let mut bytes = b"version 2.00\n".to_vec();
        bytes.extend_from_slice(&12u16.to_le_bytes());
        bytes.extend_from_slice(&[40, 12]);
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        for position in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.5]] {
            for value in position.iter().chain(&[0.0, 0.0, 1.0, 0.5, 0.5]) {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.extend_from_slice(&[127, 0, 0, 127, 255, 255, 255, 255]);
        }
        for index in [0u32, 1, 2] {
            bytes.extend_from_slice(&index.to_le_bytes());
        }
        bytes
    }

    /// Answers by id, and counts what it was asked.
    struct Fake {
        answers: HashMap<u64, Result<Vec<u8>, FetchError>>,
        asked: RefCell<Vec<(u64, String)>>,
    }

    impl Fetch for Fake {
        fn fetch(&self, id: u64, key: &str) -> Result<Vec<u8>, FetchError> {
            self.asked.borrow_mut().push((id, key.to_owned()));
            self.answers
                .get(&id)
                .cloned()
                .unwrap_or(Err(FetchError::NotFound))
        }
    }

    fn fake() -> Fake {
        Fake {
            answers: HashMap::from([
                (2, Ok(triangle())),
                (3, Err(FetchError::Forbidden)),
                (4, Err(FetchError::NotFound)),
                (5, Ok(b"version 8.00\nnot yet".to_vec())),
            ]),
            asked: RefCell::new(Vec::new()),
        }
    }

    /// A model file of a `MeshPart` for each URI, named `Part<n>`.
    fn model_file(folder: &Path, uris: &[&str]) -> PathBuf {
        let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
        let model = dom.insert(
            dom.root_ref(),
            InstanceBuilder::new("Model").with_name("Gear"),
        );
        for (at, uri) in uris.iter().enumerate() {
            dom.insert(
                model,
                InstanceBuilder::new("MeshPart")
                    .with_name(format!("Part{at}"))
                    .with_property("Size", Vector3::new(1.0, 1.0, 0.5))
                    .with_property("InitialSize", Vector3::new(1.0, 1.0, 0.5))
                    .with_property("MeshContent", Content::from_uri(*uri)),
            );
        }
        let mut bytes = Vec::new();
        rbx_binary::to_writer(&mut bytes, &dom, &[model]).unwrap();
        let path = folder.join("gear.rbxm");
        fs::write(&path, bytes).unwrap();
        path
    }

    const URIS: [&str; 6] = [
        "rbxassetid://1",
        "http://www.roblox.com/asset/?id=2",
        "rbxassetid://3",
        "rbxassetid://4",
        "rbxassetid://5",
        "rbxasset://fonts/sword.mesh",
    ];

    #[test]
    fn an_asset_id_is_read_from_each_form_of_uri() {
        assert_eq!(asset_id("rbxassetid://12"), Some(12));
        assert_eq!(asset_id("http://www.roblox.com/asset/?id=12"), Some(12));
        assert_eq!(
            asset_id("https://roblox.com/asset?id=12&version=1"),
            Some(12)
        );
        assert_eq!(asset_id("rbxasset://fonts/sword.mesh"), None);
        assert_eq!(asset_id("https://example.com/asset?id=12"), None);
        assert_eq!(asset_id(""), None);
    }

    #[test]
    fn export_reads_the_cache_downloads_the_rest_and_says_why_any_is_missing() {
        let folder = tempfile::tempdir().unwrap();
        let input = model_file(folder.path(), &URIS);
        let cache = folder.path().join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("1.mesh"), triangle()).unwrap();
        let fetch = fake();
        let exported = export(
            &Export {
                input: &input,
                output: None,
                assets: Some(&cache),
                key: Some("the key"),
                unions_as_mesh_parts: false,
            },
            &fetch,
        )
        .unwrap();
        assert_eq!(exported.cached, [1]);
        assert_eq!(exported.downloaded, [2, 5]);
        let missing: Vec<(&str, &str)> = exported
            .missing
            .iter()
            .map(|(uri, why)| (uri.as_str(), why.as_str()))
            .collect();
        assert_eq!(missing.len(), 4, "{missing:?}");
        assert!(missing[0].0 == URIS[2] && missing[0].1.contains("legacy-asset manage"));
        assert!(missing[1].0 == URIS[3] && missing[1].1.contains("no such asset"));
        assert!(missing[2].0 == URIS[4] && missing[2].1.contains("version 8.00"));
        assert!(missing[3].0 == URIS[5] && missing[3].1.contains("no asset id"));
        // The key went with each download, and each id was asked once.
        let asked = fetch.asked.borrow();
        assert_eq!(
            asked.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [2, 3, 4, 5]
        );
        assert!(asked.iter().all(|(_, key)| key == "the key"));
        // What was downloaded is in the cache, the file that can't be read
        // too, so that it isn't downloaded again.
        assert_eq!(fs::read(cache.join("2.mesh")).unwrap(), triangle());
        assert!(cache.join("5.mesh").is_file());
        assert!(!cache.join("3.mesh").exists());
        assert!(folder.path().join("gear.fbx").is_file());

        // Exported again, nothing is downloaded but what failed.
        let again = fake();
        export(
            &Export {
                input: &input,
                output: None,
                assets: Some(&cache),
                key: Some("the key"),
                unions_as_mesh_parts: false,
            },
            &again,
        )
        .unwrap();
        assert_eq!(
            again
                .asked
                .borrow()
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>(),
            [3, 4]
        );
    }

    #[test]
    fn without_a_key_nothing_is_downloaded() {
        let folder = tempfile::tempdir().unwrap();
        let input = model_file(folder.path(), &URIS);
        let fetch = fake();
        let exported = export(
            &Export {
                input: &input,
                output: Some(&folder.path().join("out.fbx")),
                assets: None,
                key: None,
                unions_as_mesh_parts: false,
            },
            &fetch,
        )
        .unwrap();
        assert!(fetch.asked.borrow().is_empty());
        assert!(exported.cached.is_empty() && exported.downloaded.is_empty());
        assert_eq!(exported.missing.len(), URIS.len());
        for (uri, why) in &exported.missing {
            let is_downloadable = asset_id(uri).is_some();
            assert_eq!(why.contains("no API key"), is_downloadable, "{uri}: {why}");
        }
        assert!(folder.path().join("out.fbx").is_file());
    }

    #[test]
    fn import_writes_the_files_and_files_json() {
        let folder = tempfile::tempdir().unwrap();
        let input = model_file(folder.path(), &URIS[..3]);
        let cache = folder.path().join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("1.mesh"), triangle()).unwrap();
        export(
            &Export {
                input: &input,
                output: None,
                assets: Some(&cache),
                key: Some("key"),
                unions_as_mesh_parts: false,
            },
            &fake(),
        )
        .unwrap();
        let fbx = folder.path().join("gear.fbx");
        let output = folder.path().join("back").join("gear.rbxm");
        let tree = import(&Import {
            input: &fbx,
            output: Some(&output),
            files: None,
        })
        .unwrap();
        assert!(output.is_file());
        let files = folder.path().join("back").join("gear.files");
        let json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(files.join("files.json")).unwrap()).unwrap();
        let listed = json["files"].as_array().unwrap();
        assert_eq!(listed.len(), 2);
        for (at, entry) in listed.iter().enumerate() {
            assert_eq!(entry["instance"], format!("/Gear/Part{at}"));
            assert_eq!(entry["property"], "MeshContent");
            assert_eq!(entry["previous"], URIS[at]);
            assert_eq!(entry["is_unchanged"], true);
            let name = entry["file"].as_str().unwrap();
            assert_eq!(name, format!("{}.MeshContent.mesh", at + 2));
            assert!(
                fs::read(files.join(name))
                    .unwrap()
                    .starts_with(b"version 2.00\n")
            );
        }
        assert_eq!(json["unresolved"], serde_json::json!([]));

        // The placeholder keeps its URI; the parts with files are empty.
        let dom = rbx_binary::from_reader(fs::read(&output).unwrap().as_slice()).unwrap();
        let model = dom.get_by_ref(dom.root().children()[0]).unwrap();
        let content = |at: usize| match dom
            .get_by_ref(model.children()[at])
            .unwrap()
            .properties
            .get(&"MeshContent".into())
        {
            Some(Variant::Content(content)) => content.as_uri().unwrap_or("").to_owned(),
            _ => String::new(),
        };
        assert_eq!(content(0), "");
        assert_eq!(content(1), "");
        assert_eq!(content(2), URIS[2]);
        assert_eq!(tree.files().len(), 2);
    }

    #[test]
    fn a_file_beside_the_fbx_stays_under_its_folder() {
        let folder = Path::new("models");
        assert_eq!(
            beside_path(folder, "tree.fbm/shirt.png"),
            Some(folder.join("tree.fbm/shirt.png"))
        );
        assert_eq!(beside_path(folder, "../secret.png"), None);
        assert_eq!(beside_path(folder, "/etc/passwd"), None);
        assert_eq!(beside_path(folder, "C:\\Users\\x.png"), None);
    }

    /// A PNG of one pixel of `red`.
    fn image(red: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[red, 0, 0, 255]).unwrap();
        writer.finish().unwrap();
        bytes
    }

    /// A model file of a block with a `Decal` on each face, each with its
    /// image's URI.
    fn decals_file(folder: &Path, uris: &[&str]) -> PathBuf {
        let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
        let model = dom.insert(
            dom.root_ref(),
            InstanceBuilder::new("Model").with_name("Signs"),
        );
        let wall = dom.insert(model, InstanceBuilder::new("Part").with_name("Wall"));
        for (at, uri) in uris.iter().enumerate() {
            dom.insert(
                wall,
                InstanceBuilder::new("Decal")
                    .with_name(format!("Sign{at}"))
                    .with_property("Face", rbx_dom_weak::types::Enum::from_u32(at as u32))
                    .with_property("TextureContent", Content::from_uri(*uri)),
            );
        }
        let mut bytes = Vec::new();
        rbx_binary::to_writer(&mut bytes, &dom, &[model]).unwrap();
        let path = folder.join("signs.rbxm");
        fs::write(&path, bytes).unwrap();
        path
    }

    const IMAGE_URIS: [&str; 4] = [
        "rbxassetid://11",
        "rbxassetid://12",
        "rbxassetid://13",
        "rbxassetid://14",
    ];

    fn image_fake() -> Fake {
        Fake {
            answers: HashMap::from([
                (12, Ok(image(12))),
                (
                    13,
                    Ok(b"<roblox>an asset that is no image</roblox>".to_vec()),
                ),
                (14, Err(FetchError::Forbidden)),
            ]),
            asked: RefCell::new(Vec::new()),
        }
    }

    #[test]
    fn export_reads_and_downloads_images_as_it_does_meshes() {
        let folder = tempfile::tempdir().unwrap();
        let input = decals_file(folder.path(), &IMAGE_URIS);
        let cache = folder.path().join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("11.png"), image(11)).unwrap();
        let fetch = image_fake();
        let exported = export(
            &Export {
                input: &input,
                output: None,
                assets: Some(&cache),
                key: Some("the key"),
                unions_as_mesh_parts: false,
            },
            &fetch,
        )
        .unwrap();
        assert_eq!(exported.cached, [11]);
        assert_eq!(exported.downloaded, [12, 13]);
        let missing: Vec<(&str, &str)> = exported
            .missing
            .iter()
            .map(|(uri, why)| (uri.as_str(), why.as_str()))
            .collect();
        assert_eq!(missing.len(), 2, "{missing:?}");
        assert!(missing[0].0 == IMAGE_URIS[2] && missing[0].1.contains("no PNG"));
        assert!(missing[1].0 == IMAGE_URIS[3] && missing[1].1.contains("legacy-asset manage"));
        let asked = fetch.asked.borrow();
        assert_eq!(
            asked.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [12, 13, 14]
        );
        assert!(asked.iter().all(|(_, key)| key == "the key"));
        // An image is saved under what it is, and a download that is none
        // under .bin, so that it isn't downloaded again.
        assert_eq!(fs::read(cache.join("12.png")).unwrap(), image(12));
        assert!(cache.join("13.bin").is_file());
        assert!(!cache.join("13.png").exists());
        assert!(!cache.join("14.png").exists() && !cache.join("14.bin").exists());

        let again = image_fake();
        let exported = export(
            &Export {
                input: &input,
                output: None,
                assets: Some(&cache),
                key: Some("the key"),
                unions_as_mesh_parts: false,
            },
            &again,
        )
        .unwrap();
        assert_eq!(
            again
                .asked
                .borrow()
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>(),
            [14]
        );
        assert_eq!(exported.cached, [11, 12]);

        // Imported, each image held is a file with the URI it had.
        let fbx = folder.path().join("signs.fbx");
        let tree = import(&Import {
            input: &fbx,
            output: None,
            files: None,
        })
        .unwrap();
        let files = folder.path().join("signs.files");
        let json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(files.join("files.json")).unwrap()).unwrap();
        let listed = json["files"].as_array().unwrap();
        assert_eq!(listed.len(), 2);
        for (at, entry) in listed.iter().enumerate() {
            assert_eq!(entry["instance"], format!("/Signs/Wall/Sign{at}"));
            assert_eq!(entry["property"], "TextureContent");
            assert_eq!(entry["previous"], IMAGE_URIS[at]);
            assert_eq!(entry["is_unchanged"], true);
            let name = entry["file"].as_str().unwrap();
            assert_eq!(name, format!("{}.TextureContent.png", at + 3));
            assert_eq!(fs::read(files.join(name)).unwrap(), image(11 + at as u8));
        }
        assert_eq!(tree.files().len(), 2);
    }

    #[test]
    fn import_reads_an_image_from_the_fbm_folder() {
        let folder = tempfile::tempdir().unwrap();
        let input = decals_file(folder.path(), &IMAGE_URIS[..1]);
        let cache = folder.path().join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("11.png"), image(11)).unwrap();
        export(
            &Export {
                input: &input,
                output: None,
                assets: Some(&cache),
                key: None,
                unions_as_mesh_parts: false,
            },
            &image_fake(),
        )
        .unwrap();
        // The image's bytes are taken out of the FBX, as an export without
        // Embed Textures leaves them: its `Video`'s `Content` node, renamed
        // to a name as long, is no longer read.
        let fbx = folder.path().join("signs.fbx");
        let mut bytes = fs::read(&fbx).unwrap();
        let content = b"\x07ContentR";
        let found: Vec<usize> = bytes
            .windows(content.len())
            .enumerate()
            .filter(|(_, window)| window == content)
            .map(|(at, _)| at)
            .collect();
        assert_eq!(found.len(), 1);
        bytes[found[0] + 7] = b'x';
        fs::write(&fbx, &bytes).unwrap();
        let needed = rbx_fbx::fbx_files_needed(&bytes).unwrap();
        assert_eq!(needed, ["3.TextureContent.png"]);
        let copied = folder.path().join("signs.fbm");
        fs::create_dir_all(&copied).unwrap();
        fs::write(copied.join(&needed[0]), image(99)).unwrap();

        let tree = import(&Import {
            input: &fbx,
            output: None,
            files: None,
        })
        .unwrap();
        let files = folder.path().join("signs.files");
        let json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(files.join("files.json")).unwrap()).unwrap();
        let listed = json["files"].as_array().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["instance"], "/Signs/Wall/Sign0");
        assert_eq!(listed[0]["property"], "TextureContent");
        assert_eq!(listed[0]["previous"], IMAGE_URIS[0]);
        assert_eq!(listed[0]["is_unchanged"], false);
        let name = listed[0]["file"].as_str().unwrap();
        assert_eq!(fs::read(files.join(name)).unwrap(), image(99));
        assert_eq!(tree.files().len(), 1);
    }

    #[test]
    fn without_a_key_no_image_is_downloaded() {
        let folder = tempfile::tempdir().unwrap();
        let input = decals_file(folder.path(), &IMAGE_URIS);
        let fetch = image_fake();
        let exported = export(
            &Export {
                input: &input,
                output: None,
                assets: None,
                key: None,
                unions_as_mesh_parts: false,
            },
            &fetch,
        )
        .unwrap();
        assert!(fetch.asked.borrow().is_empty());
        assert_eq!(exported.missing.len(), IMAGE_URIS.len());
        assert!(
            exported
                .missing
                .iter()
                .all(|(_, why)| why.contains("no API key"))
        );
    }

    #[test]
    fn the_assets_listed_name_images_too() {
        let folder = tempfile::tempdir().unwrap();
        let input = decals_file(folder.path(), &IMAGE_URIS[..2]);
        assert_eq!(list_assets(&input).unwrap(), &IMAGE_URIS[..2]);
    }
}
