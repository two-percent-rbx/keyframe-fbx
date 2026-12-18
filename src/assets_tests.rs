//! Assets, slice 3 of `docs/mapping.md`: the assets a tree asks for, its
//! `MeshPart`s' meshes from `.mesh` files, their ids and hashes, and the
//! files that come back, unchanged and edited, through Blender too.

use super::{
    AssetKey, AssetKind, Assets, Tree, assets_needed, compare_models, fbx_to_model, fbx_to_tree,
    generic, mesh_file,
    mesh_file_tests::quad_7_00,
    parts_tests::{as_read, through_blender_with},
    reader, scene,
    tree::read_tree,
    tree_tests::{
        bundled, differences, fixture, instance_named, model_named, name_of, property, section,
        through_blender,
    },
    tree_to_fbx,
    writer::{self, Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Content, Matrix3, Ref, Variant, Vector3},
};
use std::collections::BTreeMap;

/// The meshes the watch's parts have, as `to-model` writes them: version
/// 2.00 files with UVs, of meshes made in Blender.
fn watch_meshes() -> Vec<(String, Vec<u8>)> {
    let watch = std::fs::read(fixture("rigged_watch.fbx")).unwrap();
    fbx_to_model(&watch, "watch")
        .unwrap()
        .parts()
        .iter()
        .map(|part| (part.name.clone(), part.mesh.clone()))
        .collect()
}

/// A mesh file's first level's bounds, as Roblox takes a `MeshPart`'s
/// `InitialSize`.
fn extent(bytes: &[u8]) -> Vector3 {
    let mesh = mesh_file::read(bytes).unwrap();
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for &vertex in mesh.faces.iter().flatten() {
        for axis in 0..3 {
            low[axis] = low[axis].min(mesh.positions[vertex as usize][axis]);
            high[axis] = high[axis].max(mesh.positions[vertex as usize][axis]);
        }
    }
    Vector3::new(high[0] - low[0], high[1] - low[1], high[2] - low[2])
}

fn turned(position: [f32; 3], degrees: f32) -> CFrame {
    let (sin, cos) = degrees.to_radians().sin_cos();
    CFrame::new(
        Vector3::new(position[0], position[1], position[2]),
        Matrix3::new(
            Vector3::new(cos, 0.0, sin),
            Vector3::new(0.0, 1.0, 0.0),
            Vector3::new(-sin, 0.0, cos),
        ),
    )
}

/// A part of the model: its name, its mesh's URI, and the file the caller
/// has for it, if any.
struct Given {
    name: String,
    uri: String,
    file: Option<Vec<u8>>,
}

/// A `Model` of a `MeshPart` for each given part, each at its own place,
/// scaled from its mesh's bounds by a different amount on each axis, with
/// physics data of its own; and the files the caller has, by URI. It is the
/// tree as a file gives it.
fn mesh_model(given: &[Given]) -> (WeakDom, Ref, Assets) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Meshes"),
    );
    let mut assets = Assets::new();
    for (at, part) in given.iter().enumerate() {
        let initial = part
            .file
            .as_deref()
            .and_then(|bytes| mesh_file::read(bytes).ok().map(|_| extent(bytes)))
            .unwrap_or(Vector3::new(1.0, 2.0, 3.0));
        let scale = [1.5, 0.5, 2.0];
        dom.insert(
            model,
            InstanceBuilder::new("MeshPart")
                .with_name(part.name.as_str())
                .with_property(
                    "CFrame",
                    turned([at as f32 * 4.0, 2.0, -1.0], 15.0 * at as f32),
                )
                .with_property("InitialSize", initial)
                .with_property(
                    "Size",
                    Vector3::new(
                        initial.x * scale[0],
                        initial.y * scale[1],
                        initial.z * scale[2],
                    ),
                )
                .with_property("MeshContent", Content::from_uri(part.uri.as_str()))
                .with_property(
                    "PhysicsData",
                    Variant::BinaryString(vec![at as u8, 1, 2, 3].into()),
                ),
        );
        if let Some(file) = &part.file {
            assets
                .0
                .insert(AssetKey::Uri(part.uri.clone()), file.clone());
        }
    }
    let (dom, model) = as_read(&dom, model);
    (dom, model, assets)
}

/// The watch's meshes, a 7.00 file, and two parts that share the 7.00 file.
fn given() -> Vec<Given> {
    let mut given: Vec<Given> = watch_meshes()
        .into_iter()
        .enumerate()
        .map(|(at, (name, file))| Given {
            name,
            uri: format!("rbxassetid://{}", 100 + at),
            file: Some(file),
        })
        .collect();
    for name in ["Quad", "QuadAgain"] {
        given.push(Given {
            name: name.to_owned(),
            uri: "rbxassetid://7".to_owned(),
            file: Some(quad_7_00()),
        });
    }
    given
}

/// The FBX's nodes, edited, read as a tree, as `tree_tests::edited` does
/// with the assets given.
fn edited_with(
    dom: &WeakDom,
    roots: &[Ref],
    assets: &Assets,
    edit: impl FnOnce(&mut Vec<Node>),
) -> Tree {
    let mut nodes = generic::nodes_with_assets(dom, roots, assets, bundled()).unwrap();
    edit(&mut nodes);
    read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap()
}

/// That each file of the tree is its part's mesh, unchanged or not as
/// `changed` says, the part's `MeshContent` left empty and the file's
/// previous URI the one the part had; and, each URI put back where the
/// file is unchanged, that the tree is `expected`, but for `changed`.
fn assert_files(expected: &WeakDom, root: Ref, mut tree: Tree, changed: &[&str]) {
    let tree_root = tree.roots()[0];
    let parts: Vec<Ref> = tree
        .dom()
        .get_by_ref(tree_root)
        .unwrap()
        .children()
        .to_vec();
    assert_eq!(tree.files().len(), parts.len());
    let mut fills = Vec::new();
    for file in tree.files() {
        let part = tree.dom().get_by_ref(file.instance).unwrap();
        let was = instance_named(expected, root, &part.name);
        assert_eq!(file.property, "MeshContent");
        // A skinned mesh's file is a skinned 4.00 one (slice 6).
        assert!(
            file.bytes.starts_with(b"version 2.00\n")
                || (file.bytes.starts_with(b"version 4.00\n")
                    && mesh_file::read(&file.bytes).unwrap().skin.is_some()),
            "{}",
            part.name
        );
        assert_eq!(
            part.properties.get(&"MeshContent".into()),
            Some(&Variant::Content(Content::none())),
            "{}",
            part.name
        );
        assert_eq!(
            file.previous.as_deref(),
            Some(generic::mesh_uri(was)),
            "{}",
            part.name
        );
        assert_eq!(
            file.is_unchanged,
            !changed.contains(&part.name.as_str()),
            "{}",
            part.name
        );
        if file.is_unchanged {
            fills.push((file.instance, file.previous.clone().unwrap()));
        }
    }
    for (instance, uri) in fills {
        tree.set_content(instance, "MeshContent", &uri);
    }
    let found: Vec<String> = differences(expected, root, tree.dom(), tree_root)
        .into_iter()
        .filter(|difference| {
            !changed
                .iter()
                .any(|name| difference.starts_with(&format!("/Meshes/{name}")))
        })
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn the_assets_needed_are_each_mesh_part_s_mesh_once() {
    let mut given = given();
    given.push(Given {
        name: "NoMesh".to_owned(),
        uri: String::new(),
        file: None,
    });
    let (mut dom, model, _) = mesh_model(&given);
    // A Part has no mesh to ask for.
    dom.insert(model, InstanceBuilder::new("Part").with_name("Block"));
    let requests = assets_needed(&dom, &[model]);
    let watch = watch_meshes().len();
    assert_eq!(requests.len(), watch + 1);
    for (at, request) in requests.iter().take(watch).enumerate() {
        assert_eq!(
            request.key,
            AssetKey::Uri(format!("rbxassetid://{}", 100 + at))
        );
        assert_eq!(request.kind, AssetKind::Mesh);
        assert_eq!(request.users.len(), 1);
    }
    let quad = &requests[watch];
    assert_eq!(quad.key, AssetKey::Uri("rbxassetid://7".to_owned()));
    let users: Vec<(&str, &str)> = quad
        .users
        .iter()
        .map(|(user, property)| {
            (
                dom.get_by_ref(*user).unwrap().name.as_str(),
                property.as_str(),
            )
        })
        .collect();
    assert_eq!(
        users,
        [("Quad", "MeshContent"), ("QuadAgain", "MeshContent")]
    );
}

/// Each node's custom property `name`, by the node's name.
fn settings(fbx: &[u8], name: &str) -> BTreeMap<String, String> {
    let nodes = reader::read(fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    objects
        .objects
        .iter()
        .filter_map(|object| {
            let property = object.properties.iter().find(|p| p.name == name)?;
            let value = match property.values.first()? {
                reader::Property::String(bytes) => String::from_utf8_lossy(bytes).into_owned(),
                other => format!("{other:?}"),
            };
            Some((object.name.clone(), value))
        })
        .collect()
}

#[test]
fn a_mesh_part_holds_its_mesh_file_and_comes_back_unchanged() {
    let given = given();
    let (dom, model, assets) = mesh_model(&given);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();

    // Each part's URI is in roblox_ids, its MeshContent empty, and none is a
    // placeholder.
    let ids = settings(&fbx, generic::IDS);
    let contents = settings(&fbx, "MeshContent");
    for part in &given {
        assert_eq!(ids[&part.name], format!("MeshContent;{}", part.uri));
        assert_eq!(contents[&part.name], "");
    }
    assert!(settings(&fbx, generic::PLACEHOLDER).is_empty());

    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_files(&dom, model, tree, &[]);
}

#[test]
fn a_mesh_part_s_geometry_is_its_mesh_filling_its_size() {
    let (dom, model, assets) = mesh_model(&[Given {
        name: "QuadAgain".to_owned(),
        uri: "rbxassetid://7".to_owned(),
        file: Some(quad_7_00()),
    }]);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let nodes = reader::read(&fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    let quad = objects
        .objects
        .iter()
        .find(|object| object.name == "QuadAgain")
        .unwrap();
    let geometry = super::geometry::read(quad.geometry.unwrap()).unwrap();
    // The first level's two faces, the second level's left out.
    assert_eq!(geometry.triangles.len(), 2);
    let size = match instance_named(&dom, model, "QuadAgain")
        .properties
        .get(&"Size".into())
    {
        Some(Variant::Vector3(size)) => *size,
        _ => panic!("a Size"),
    };
    // Blender's (x, y, z) is Roblox's (-x, z, y).
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for corner in geometry.triangles.iter().flatten() {
        for axis in 0..3 {
            low[axis] = low[axis].min(corner.position[axis]);
            high[axis] = high[axis].max(corner.position[axis]);
        }
        let uv = corner.uv.expect("a UV at each corner");
        assert!(uv.iter().all(|value| (0.0..=1.0).contains(value)));
        assert!(corner.colour.is_some());
    }
    let extent = [0, 1, 2].map(|axis| high[axis] - low[axis]);
    for (got, want) in extent.iter().zip([size.x, size.z, size.y]) {
        assert!((got - f64::from(want)).abs() < 1e-5, "{extent:?} {size:?}");
    }
    for axis in 0..3 {
        assert!((low[axis] + high[axis]).abs() < 1e-6);
    }
}

/// The geometry of the node named `name`, its first vertex moved.
fn move_a_vertex(nodes: &mut [Node], name: &str) {
    let Value::I32(id) = property(model_named(nodes, name), generic::ID).props[4] else {
        panic!("roblox_id is an int")
    };
    let geometry = section(nodes, "Objects")
        .iter_mut()
        .find(|node| node.name == "Geometry" && name_of(node) == format!("#{id}"))
        .unwrap();
    let vertices = geometry
        .children
        .iter_mut()
        .find(|child| child.name == "Vertices")
        .unwrap();
    let Value::F64Array(points) = &mut vertices.props[0] else {
        panic!("a mesh's vertices are doubles")
    };
    points[0] += 0.25 * points[0].signum();
}

#[test]
fn an_edited_mesh_is_a_new_file() {
    let given = given();
    let (dom, model, assets) = mesh_model(&given);
    let edited = &given[0].name;
    let tree = edited_with(&dom, &[model], &assets, |nodes| {
        move_a_vertex(nodes, edited);
        move_a_vertex(nodes, "QuadAgain");
    });
    let root = tree.roots()[0];
    for name in [edited.as_str(), "QuadAgain"] {
        let part = instance_named(tree.dom(), root, name);
        // Its InitialSize the new bounds, and its physics data Roblox's to
        // work out again.
        assert_eq!(
            part.properties.get(&"InitialSize".into()),
            part.properties.get(&"Size".into()),
            "{name}"
        );
        let database = bundled();
        assert_eq!(
            part.properties.get(&"PhysicsData".into()),
            database.find_default_property(&database.classes["MeshPart"], "PhysicsData"),
            "{name}"
        );
    }
    assert_files(&dom, model, tree, &[edited.as_str(), "QuadAgain"]);
}

#[test]
fn a_mesh_not_given_or_unreadable_is_a_placeholder_kept_as_it_was() {
    let given = vec![
        Given {
            name: "Missing".to_owned(),
            uri: "rbxassetid://404".to_owned(),
            file: None,
        },
        Given {
            name: "Unreadable".to_owned(),
            uri: "rbxassetid://8".to_owned(),
            file: Some(b"version 9.00\nwhatever".to_vec()),
        },
    ];
    let (dom, model, assets) = mesh_model(&given);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let placeholders = settings(&fbx, generic::PLACEHOLDER);
    assert_eq!(placeholders.len(), 2);
    assert!(settings(&fbx, generic::IDS).is_empty());
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert!(tree.files().is_empty());
    let found = differences(&dom, model, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_mesh_removed_comes_back_empty_with_no_file() {
    let given = given();
    let (dom, model, assets) = mesh_model(&given[..1]);
    let name = &given[0].name;
    // The geometry's node gone, as a mesh whose data was cleared in
    // Blender, which exports it as an empty.
    let tree = edited_with(&dom, &[model], &assets, |nodes| {
        let Value::I32(id) = property(model_named(nodes, name), generic::ID).props[4] else {
            panic!("roblox_id is an int")
        };
        let objects = section(nodes, "Objects");
        objects.retain(|node| !(node.name == "Geometry" && name_of(node) == format!("#{id}")));
        let model = model_named(nodes, name);
        model.props[2] = Value::String(b"Null".to_vec());
    });
    assert!(tree.files().is_empty());
    let part = instance_named(tree.dom(), tree.roots()[0], name);
    assert_eq!(
        part.properties.get(&"MeshContent".into()),
        Some(&Variant::Content(Content::none()))
    );
}

/// Meshes Roblox serves, one of each version, from `RBX_FBX_MESHES`, a
/// folder of real `.mesh` files with a folder for each version, as
/// `mesh_file_tests::real_mesh_files_read` reads them.
fn real_given() -> Vec<Given> {
    let Ok(folder) = std::env::var("RBX_FBX_MESHES") else {
        return Vec::new();
    };
    let mut given = Vec::new();
    for version in mesh_file::VERSIONS {
        let folder = std::path::Path::new(&folder).join(version);
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut paths: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
        paths.sort();
        for path in paths {
            let bytes = std::fs::read(&path).unwrap();
            if mesh_file::read(&bytes).is_ok() {
                given.push(Given {
                    name: format!("Real{}", version.replace('.', "_")),
                    uri: format!("rbxassetid://{}", 1000 + given.len()),
                    file: Some(bytes),
                });
                break;
            }
        }
    }
    given
}

#[test]
#[ignore = "needs RBX_FBX_MESHES, a folder of real .mesh files by version"]
fn real_meshes_come_back_unchanged() {
    let given = real_given();
    assert!(!given.is_empty(), "no real meshes");
    let (dom, model, assets) = mesh_model(&given);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert!(settings(&fbx, generic::PLACEHOLDER).is_empty());
    assert_files(
        &dom,
        model,
        fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
        &[],
    );
}

/// Moves the first vertex of the mesh named `Quad` a quarter stud.
const EDIT_A_MESH: &str = r#"
quad = bpy.data.objects["Quad"]
assert quad.type == "MESH", quad.type
quad.data.vertices[0].co.x += 0.25
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn meshes_come_back_unchanged_through_blender_and_an_edited_one_new() {
    let mut given = given();
    given.extend(real_given());
    let (dom, model, assets) = mesh_model(&given);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let once = through_blender(&fbx);
    assert_files(
        &dom,
        model,
        fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap(),
        &[],
    );
    let twice = through_blender(&once);
    assert_files(
        &dom,
        model,
        fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap(),
        &[],
    );

    // Quad shares its mesh with QuadAgain: an edit to one is a new mesh for
    // it alone.
    let edited = through_blender_with(&fbx, EDIT_A_MESH);
    let tree = fbx_to_tree(&edited, &BTreeMap::new(), "unused").unwrap();
    let comparison = compare_models(&dom, model, tree.dom(), tree.roots()[0]);
    assert!(
        comparison
            .differences
            .iter()
            .all(|difference| difference.path.starts_with("Quad")),
        "{:#?}",
        comparison.differences
    );
    assert_files(&dom, model, tree, &["Quad"]);
}

/// Four parts of one name, and one whose name is longer than Blender keeps,
/// each with the 7.00 quad as its mesh.
fn same_named() -> Vec<Given> {
    let long = "A part whose name runs on past the sixty-three bytes Blender keeps";
    ["Panel", "Panel", "Panel", "Panel", long]
        .into_iter()
        .map(|name| Given {
            name: name.to_owned(),
            uri: "rbxassetid://7".to_owned(),
            file: Some(quad_7_00()),
        })
        .collect()
}

/// The names of an FBX's mesh nodes, none of them a cage.
fn mesh_node_names(fbx: &[u8]) -> Vec<String> {
    let nodes = super::fbx_mesh_nodes(fbx).unwrap();
    assert!(nodes.iter().all(|node| !node.is_cage), "{nodes:?}");
    nodes.into_iter().map(|node| node.name).collect()
}

/// The names, sorted.
fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}

#[test]
fn each_file_names_the_node_that_holds_it_and_each_mesh_node_is_listed() {
    let mut given = given();
    given.extend(same_named());
    let (dom, model, assets) = mesh_model(&given);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    // The writer names a part's node after it, so Roblox's importer would
    // give four MeshParts one name, which the list shows.
    let names: Vec<String> = given.iter().map(|given| given.name.clone()).collect();
    assert_eq!(sorted(mesh_node_names(&fbx)), sorted(names.clone()));
    assert_eq!(tree.files().len(), given.len());
    for file in tree.files() {
        let instance = tree.dom().get_by_ref(file.instance).unwrap();
        assert_eq!(file.node, instance.name, "{}", file.name);
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn each_file_names_the_node_blender_numbered_or_cut() {
    let given = same_named();
    let (dom, model, assets) = mesh_model(&given);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let again = through_blender(&fbx);
    // Blender numbers the four, and cuts the long name to 63 bytes, which
    // Blender 5.3 ends with a hash of the name in place of its last bytes.
    let expected = sorted(mesh_node_names(&again));
    let numbered = ["Panel", "Panel.001", "Panel.002", "Panel.003"];
    assert_eq!(&expected[1..], numbered.map(str::to_owned).as_slice());
    let cut = &expected[0];
    assert!(
        cut.len() <= 63
            && cut.starts_with("A part whose name runs on past")
            && *cut != given[4].name,
        "{cut}"
    );
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let nodes = tree.files().iter().map(|file| file.node.clone()).collect();
    assert_eq!(sorted(nodes), expected);
    // Each instance keeps its own name; only the nodes were renamed.
    for file in tree.files() {
        let instance = tree.dom().get_by_ref(file.instance).unwrap();
        assert!(
            instance.name == "Panel" || instance.name == given[4].name,
            "{}",
            instance.name
        );
    }
}
