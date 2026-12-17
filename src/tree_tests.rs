//! The generic layer's round trips (`docs/mapping.md`, Slices, 1): the
//! mixed tree to an FBX and back, through Blender too, and read with
//! another Roblox version's database.

use super::{
    Assets, UnresolvedRef, compare_model_files, compare_models,
    encoding::Raw,
    export, fbx_to_keyframe_sequence, fbx_to_model, fbx_to_tree, generic, model, reader, scene,
    schema::{self, Known},
    tree::read_tree,
    tree_to_fbx,
    writer::{self, Node, Value},
};
use rbx_dom_weak::{
    Instance, InstanceBuilder, WeakDom,
    types::{BrickColor, CFrame, Content, ContentId, Matrix3, Ref, Variant, Vector3},
};
use rbx_reflection::ReflectionDatabase;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    process::Command,
};

const MIXED: &[u8] = include_bytes!("../tests/fixtures/mixed.rbxm");

/// The fixture's tree, and its `Mixed` model.
fn mixed() -> (WeakDom, Ref) {
    let dom = model::read(MIXED).unwrap();
    let workspace = dom.root().children()[0];
    let model = child(&dom, workspace, &["Mixed"]);
    (dom, model)
}

pub(super) fn child(dom: &WeakDom, parent: Ref, path: &[&str]) -> Ref {
    path.iter().fold(parent, |at, name| {
        dom.get_by_ref(at)
            .unwrap()
            .children()
            .iter()
            .copied()
            .find(|&child| dom.get_by_ref(child).unwrap().name == *name)
            .unwrap_or_else(|| panic!("no {name}"))
    })
}

pub(super) fn instance_named<'a>(dom: &'a WeakDom, root: Ref, name: &str) -> &'a Instance {
    dom.get_by_ref(child(dom, root, &[name])).unwrap()
}

pub(super) fn names_under(dom: &WeakDom, parent: Ref) -> Vec<String> {
    dom.get_by_ref(parent)
        .unwrap()
        .children()
        .iter()
        .map(|&child| dom.get_by_ref(child).unwrap().name.clone())
        .collect()
}

pub(super) fn bundled() -> &'static ReflectionDatabase<'static> {
    rbx_reflection_database::get_bundled()
}

pub(super) fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Roblox 741's database, which `rbx_reflection_database` 3.0.1 bundles and
/// can't be linked beside 3.0.0's.
fn database_741() -> &'static ReflectionDatabase<'static> {
    static DATABASE: std::sync::OnceLock<ReflectionDatabase<'static>> = std::sync::OnceLock::new();
    DATABASE.get_or_init(|| {
        let bytes: &'static [u8] = Box::leak(
            std::fs::read(fixture("database-741.msgpack"))
                .unwrap()
                .into_boxed_slice(),
        );
        rmp_serde::from_slice(bytes).unwrap()
    })
}

/// Every difference between two trees: the same instances in the same order,
/// with the same classes, names and values, exactly, NaN the same as NaN.
/// Empty attributes and tags are the same as none.
pub(super) fn differences(expected: &WeakDom, a: Ref, built: &WeakDom, b: Ref) -> Vec<String> {
    fn values(dom: &WeakDom, instance: &Instance) -> BTreeMap<String, String> {
        instance
            .properties
            .iter()
            .filter(|(_, value)| match value {
                Variant::Attributes(attributes) => !attributes.is_empty(),
                Variant::Tags(tags) => !tags.is_empty(),
                _ => true,
            })
            .map(|(name, value)| {
                let shown = match value {
                    Variant::Ref(referent) if referent.is_some() => format!(
                        "Ref to {:?}",
                        dom.get_by_ref(*referent).map(|target| &target.name)
                    ),
                    other => format!("{other:?}"),
                };
                (name.to_string(), shown)
            })
            .collect()
    }
    let mut found = Vec::new();
    let mut pairs = vec![(a, b, String::new())];
    while let Some((a, b, path)) = pairs.pop() {
        let (a, b) = (
            expected.get_by_ref(a).unwrap(),
            built.get_by_ref(b).unwrap(),
        );
        let path = format!("{path}/{}", a.name);
        if a.class != b.class || a.name != b.name {
            found.push(format!(
                "{path}: {} {:?} is {} {:?}",
                a.class, a.name, b.class, b.name
            ));
            continue;
        }
        let (a_values, b_values) = (values(expected, a), values(built, b));
        let names: BTreeSet<&String> = a_values.keys().chain(b_values.keys()).collect();
        for name in names {
            if a_values.get(name) != b_values.get(name) {
                found.push(format!(
                    "{path}.{name}: {:?} is {:?}",
                    a_values.get(name),
                    b_values.get(name)
                ));
            }
        }
        if a.children().len() != b.children().len() {
            found.push(format!(
                "{path}: {} children are {}",
                a.children().len(),
                b.children().len()
            ));
            continue;
        }
        for (a, b) in a.children().iter().zip(b.children()) {
            pairs.push((*a, *b, path.clone()));
        }
    }
    found
}

/// The tree under `root` as `rbx_binary` reads it with `database`, made what
/// the generic layer's reader gives where they differ by design
/// (`docs/mapping.md`, The generic layer and Database versions): every
/// property the database serialises that the file lacks at its default, and
/// a property the database doesn't know, removed since, left out. `Name`,
/// `Tags` and `Attributes` are kept, as the reader sets them itself.
pub(super) fn as_the_reader_fills(dom: &mut WeakDom, root: Ref, database: &ReflectionDatabase) {
    let mut stack = vec![root];
    while let Some(referent) = stack.pop() {
        let instance = dom.get_by_ref_mut(referent).unwrap();
        stack.extend_from_slice(instance.children());
        let serialised = schema::serialised(database, &instance.class);
        instance.properties.retain(|name, _| {
            serialised.contains_key(name.as_str()) || schema::SET_APART.contains(&name.as_str())
        });
        let descriptor = &database.classes[instance.class.as_str()];
        for name in serialised.keys() {
            if !instance.properties.contains_key(&name.as_str().into())
                && let Some(default) = database.find_default_property(descriptor, name)
            {
                instance
                    .properties
                    .insert(name.as_str().into(), default.clone());
            }
        }
    }
}

/// The fixture as it comes back: its Ref to the `Door` outside it empty.
fn expected() -> (WeakDom, Ref) {
    let (mut dom, model) = mixed();
    let outside = child(&dom, model, &["Values", "Outside"]);
    dom.get_by_ref_mut(outside)
        .unwrap()
        .properties
        .insert("Value".into(), Variant::Ref(Ref::none()));
    (dom, model)
}

fn assert_mixed(tree: &super::Tree) {
    let (expected, model) = expected();
    assert_eq!(tree.roots().len(), 1);
    let root = tree.roots()[0];
    let found = differences(&expected, model, tree.dom(), root);
    assert!(found.is_empty(), "{}", found.join("\n"));
    let comparison = compare_models(&expected, model, tree.dom(), root);
    assert!(comparison.is_match(), "{:#?}", comparison.differences);

    let outside = child(tree.dom(), root, &["Values", "Outside"]);
    assert_eq!(
        tree.unresolved(),
        [UnresolvedRef {
            instance: outside,
            property: "Value".to_owned(),
            reference: "/Workspace/Map/Door".to_owned(),
        }]
    );

    // And as files.
    let expected_file = model::write_binary(&expected, &[model]).unwrap();
    let comparison = compare_model_files(&expected_file, &tree.to_rbxm().unwrap()).unwrap();
    assert!(comparison.is_match(), "{:#?}", comparison.differences);
}

#[test]
fn the_mixed_tree_comes_back_the_same() {
    let (dom, model) = mixed();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_mixed(&tree);
}

#[test]
fn the_same_tree_gives_the_same_bytes() {
    let (dom, model) = mixed();
    let first = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let second = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    assert_eq!(first, second);
}

/// The Blender at `BLENDER`, or else on the PATH.
pub(super) fn blender() -> String {
    std::env::var("BLENDER").unwrap_or_else(|_| "blender".to_owned())
}

/// Imports the FBX into an empty scene, or one holding an empty of each name
/// after the paths, and exports what it imported.
pub(super) const ROUND_TRIP: &str = r#"
import bpy, sys
source, destination, *names = sys.argv[sys.argv.index("--") + 1:]
bpy.ops.wm.read_factory_settings(use_empty=True)
for name in names:
    bpy.context.scene.collection.objects.link(bpy.data.objects.new(name, None))
bpy.ops.import_scene.fbx(filepath=source, use_custom_props=True)
assert all(not bpy.data.objects[name].select_get() for name in names)
bpy.ops.export_scene.fbx(filepath=destination, use_custom_props=True, use_selection=bool(names))
"#;

/// The FBX after Blender imports it and exports it again, as a user who
/// opens it and exports it with custom properties does.
pub(super) fn through_blender(fbx: &[u8]) -> Vec<u8> {
    through_blender_beside(fbx, &[])
}

/// The FBX after Blender imports it into a scene that already holds objects
/// named `names`, and exports what it imported.
fn through_blender_beside(fbx: &[u8], names: &[&str]) -> Vec<u8> {
    let folder = tempfile::tempdir().unwrap();
    let script = folder.path().join("round_trip.py");
    let source = folder.path().join("tree.fbx");
    let destination = folder.path().join("tree_again.fbx");
    std::fs::write(&script, ROUND_TRIP).unwrap();
    std::fs::write(&source, fbx).unwrap();
    let output = Command::new(blender())
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "--python-exit-code",
            "1",
            "--python",
        ])
        .arg(&script)
        .arg("--")
        .arg(&source)
        .arg(&destination)
        .args(names)
        .output()
        .expect("Blender runs; set BLENDER to its path");
    assert!(
        output.status.success(),
        "Blender failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read(destination).unwrap()
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn the_mixed_tree_comes_back_the_same_from_a_scene_that_has_its_names() {
    let (dom, model) = mixed();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    // Each gets `.001` or more on import, with no `roblox_name` to say so
    // where the tree has one of the name.
    let names = [
        "Mixed", "Block", "Ball", "Values", "Inside", "Brain", "Scripts", "Twin", "Object",
        "Copy.001", "Grip", "Root", "Tip",
    ];
    let again = through_blender_beside(&fbx, &names);
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    assert_mixed(&tree);
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn the_mixed_tree_comes_back_the_same_through_blender() {
    let (dom, model) = mixed();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let once = through_blender(&fbx);
    assert_mixed(&fbx_to_tree(&once, &BTreeMap::new(), "unused").unwrap());
    let twice = through_blender(&once);
    assert_mixed(&fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap());
}

/// A folder of one instance of each class, each with every property
/// `database` serialises for it at its default.
fn one_of_each(classes: &[&str], database: &ReflectionDatabase) -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let folder = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Folder").with_name("Classes"),
    );
    for class in classes {
        let descriptor = &database.classes[class];
        let mut builder = InstanceBuilder::new(*class).with_name(*class);
        for name in schema::serialised(database, class).into_keys() {
            if let Some(default) = database.find_default_property(descriptor, &name) {
                builder = builder.with_property(name.as_str(), default.clone());
            }
        }
        dom.insert(folder, builder);
    }
    (dom, folder)
}

#[test]
fn an_older_database_s_tree_is_read_as_rbx_binary_reads_it() {
    let (mut dom, folder) = one_of_each(&["Shirt", "StarterPlayer", "Part"], bundled());
    let shirt = child(&dom, folder, &["Shirt"]);
    let properties = &mut dom.get_by_ref_mut(shirt).unwrap().properties;
    properties.insert(
        "ShirtTemplate".into(),
        Variant::ContentId(ContentId::from("rbxassetid://1".to_owned())),
    );
    properties.insert(
        "ShirtTemplateContent".into(),
        Variant::Content(Content::from_uri("rbxassetid://2")),
    );
    let fbx = generic::write(&dom, &[folder], bundled()).unwrap();
    let tree = read_tree(&fbx, &BTreeMap::new(), "unused", database_741()).unwrap();
    let root = tree.roots()[0];

    // 741 migrates ShirtTemplate into ShirtTemplateContent, and the node's
    // own ShirtTemplateContent wins, as rbx_binary has it.
    let shirt = instance_named(tree.dom(), root, "Shirt");
    assert!(!shirt.properties.contains_key(&"ShirtTemplate".into()));
    assert_eq!(
        shirt.properties.get(&"ShirtTemplateContent".into()),
        Some(&Variant::Content(Content::from_uri("rbxassetid://2")))
    );
    let file = model::write_binary(&dom, &[folder]).unwrap();
    let read = rbx_binary::Deserializer::new()
        .reflection_database(database_741())
        .deserialize(file.as_slice())
        .unwrap();
    let mut read = read;
    let read_root = read.root().children()[0];
    as_the_reader_fills(&mut read, read_root, database_741());
    let found = differences(&read, read_root, tree.dom(), root);
    assert!(found.is_empty(), "{}", found.join("\n"));

    // 741 removes GameSettingsAssetIDFace, which is left out, not an
    // attribute.
    let player = instance_named(tree.dom(), root, "StarterPlayer");
    assert!(
        !player
            .properties
            .contains_key(&"GameSettingsAssetIDFace".into())
    );

    // Every property is one 741 serialises, and none is an attribute.
    for name in ["Shirt", "StarterPlayer", "Part"] {
        let instance = instance_named(tree.dom(), root, name);
        let serialised = schema::serialised(database_741(), name);
        for property in instance.properties.keys() {
            assert!(
                serialised.contains_key(property.as_str()),
                "{name}.{property} isn't one 741 serialises"
            );
        }
    }
}

#[test]
fn a_property_that_migrates_is_written_as_rbx_binary_writes_it() {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let folder = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Folder").with_name("Built"),
    );
    let part = dom.insert(
        folder,
        InstanceBuilder::new("Part")
            .with_name("Part")
            .with_property("BrickColor", BrickColor::from_number(21).unwrap()),
    );
    dom.insert(
        part,
        InstanceBuilder::new("Decal")
            .with_name("Decal")
            .with_property("Texture", ContentId::from("rbxassetid://42".to_owned())),
    );
    // Its own TextureContent wins over its Texture.
    dom.insert(
        part,
        InstanceBuilder::new("Decal")
            .with_name("Both")
            .with_property("Texture", ContentId::from("rbxassetid://1".to_owned()))
            .with_property("TextureContent", Content::from_uri("rbxassetid://2")),
    );
    let fbx = tree_to_fbx(&dom, &[folder], &Assets::new()).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    let root = tree.roots()[0];

    let mut read = model::read(&model::write_binary(&dom, &[folder]).unwrap()).unwrap();
    let read_root = read.root().children()[0];
    as_the_reader_fills(&mut read, read_root, bundled());
    let found = differences(&read, read_root, tree.dom(), root);
    assert!(found.is_empty(), "{}", found.join("\n"));

    let part = child(tree.dom(), root, &["Part"]);
    let decal = instance_named(tree.dom(), part, "Decal");
    assert_eq!(
        decal.properties.get(&"TextureContent".into()),
        Some(&Variant::Content(Content::from_uri("rbxassetid://42")))
    );
    let both = instance_named(tree.dom(), part, "Both");
    assert_eq!(
        both.properties.get(&"TextureContent".into()),
        Some(&Variant::Content(Content::from_uri("rbxassetid://2")))
    );
    let Some(Variant::Color3uint8(colour)) = tree
        .dom()
        .get_by_ref(part)
        .unwrap()
        .properties
        .get(&"Color".into())
    else {
        panic!("the Part has a Color")
    };
    // Bright red, BrickColor 21.
    assert_eq!((colour.r, colour.g, colour.b), (196, 40, 28));
}

#[test]
fn a_newer_database_s_properties_are_kept() {
    // Each property 741 serialises that 728 doesn't know, of classes both
    // have.
    let classes = [
        "Part",
        "MeshPart",
        "Humanoid",
        "Model",
        "Workspace",
        "Script",
    ];
    let newer: Vec<(&str, String)> = classes
        .iter()
        .flat_map(|&class| {
            schema::serialised(database_741(), class)
                .into_keys()
                .filter(move |name| {
                    matches!(schema::lookup(bundled(), class, name), Known::Unknown)
                })
                .map(move |name| (class, name))
        })
        .collect();
    assert!(!newer.is_empty(), "741 serialises no property 728 lacks");
    let (dom, folder) = one_of_each(&classes, database_741());
    let fbx = generic::write(&dom, &[folder], database_741()).unwrap();
    let tree = read_tree(&fbx, &BTreeMap::new(), "unused", bundled()).unwrap();
    let mut kept = 0;
    for (class, property) in newer {
        let written = instance_named(&dom, folder, class)
            .properties
            .get(&property.as_str().into());
        let read = instance_named(tree.dom(), tree.roots()[0], class);
        if let Some(written) = written {
            let read = read.properties.get(&property.as_str().into());
            match written {
                // An enum is kept where 728 has its item.
                Variant::Enum(_) if read.is_none() => {}
                _ => {
                    assert_eq!(read, Some(written), "{class}.{property}");
                    kept += 1;
                }
            }
        }
        assert!(!read.properties.contains_key(&"Attributes".into()));
    }
    assert!(kept > 0);
}

#[test]
fn a_file_of_today_converts_as_today() {
    let fbx = std::fs::read(fixture("rigged_watch.fbx")).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "watch").unwrap();
    let model = fbx_to_model(&fbx, "watch").unwrap();
    assert_eq!(tree.to_rbxm().unwrap(), model.to_rbxm().unwrap());
    assert_eq!(tree.files().len(), model.parts().len());
    for file in tree.files() {
        let name = &tree.dom().get_by_ref(file.instance).unwrap().name;
        let part = model
            .parts()
            .iter()
            .find(|part| &part.name == name)
            .unwrap();
        assert_eq!(file.bytes, part.mesh);
        assert_eq!(file.property, "MeshContent");
        assert!(file.previous.is_none() && !file.is_unchanged);
    }

    let clip = std::fs::read(fixture("prime.fbx")).unwrap();
    let tree = fbx_to_tree(&clip, &BTreeMap::new(), "prime").unwrap();
    assert_eq!(
        tree.to_rbxm().unwrap(),
        fbx_to_keyframe_sequence(&clip, "prime").unwrap()
    );
}

/// The tree of an FBX of `dom` edited as Blender can edit it.
pub(super) fn edited(
    dom: &WeakDom,
    roots: &[Ref],
    edit: impl FnOnce(&mut Vec<Node>),
) -> super::Tree {
    let mut nodes = generic::nodes(dom, roots, bundled()).unwrap();
    edit(&mut nodes);
    read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap()
}

pub(super) fn section<'a>(nodes: &'a mut [Node], name: &str) -> &'a mut Vec<Node> {
    &mut nodes
        .iter_mut()
        .find(|node| node.name == name)
        .unwrap()
        .children
}

pub(super) fn name_of(node: &Node) -> String {
    let Value::String(bytes) = &node.props[1] else {
        panic!("a node's name is a string")
    };
    String::from_utf8_lossy(bytes.split(|&byte| byte == 0).next().unwrap()).into_owned()
}

fn id_of(node: &Node) -> i64 {
    let Value::I64(id) = node.props[0] else {
        panic!("a node's id is an i64")
    };
    id
}

pub(super) fn model_named<'a>(nodes: &'a mut [Node], name: &str) -> &'a mut Node {
    section(nodes, "Objects")
        .iter_mut()
        .find(|node| node.name == "Model" && name_of(node) == name)
        .unwrap()
}

pub(super) fn properties_of(node: &mut Node) -> &mut Vec<Node> {
    &mut node
        .children
        .iter_mut()
        .find(|child| child.name == "Properties70")
        .unwrap()
        .children
}

pub(super) fn property<'a>(node: &'a mut Node, name: &str) -> &'a mut Node {
    properties_of(node)
        .iter_mut()
        .find(|p| matches!(&p.props[0], Value::String(bytes) if bytes == name.as_bytes()))
        .unwrap()
}

pub(super) fn set_name(node: &mut Node, name: &str) {
    let mut bytes = name.as_bytes().to_vec();
    bytes.extend_from_slice(b"\x00\x01Model");
    node.props[1] = Value::String(bytes);
}

/// A model `Door` at y = 1, its part `Panel` with a folder in it, and an
/// `ObjectValue` naming the part.
fn small_tree() -> (WeakDom, Ref) {
    let at = |x: f32| CFrame::new(Vector3::new(x, 1.0, 2.0), Matrix3::identity());
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model")
            .with_name("Door")
            .with_property("WorldPivotData", Variant::OptionalCFrame(Some(at(1.0)))),
    );
    let part = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Panel")
            .with_property("CFrame", at(5.0)),
    );
    dom.insert(
        model,
        InstanceBuilder::new("ObjectValue")
            .with_name("Link")
            .with_property("Value", Variant::Ref(part)),
    );
    dom.insert(part, InstanceBuilder::new("Folder").with_name("Inside"));
    (dom, model)
}

#[test]
fn a_copy_made_in_blender_is_a_new_instance_and_the_moved_one_gives_up_the_id() {
    let (dom, model) = small_tree();
    let tree = edited(&dom, &[model], |nodes| {
        // Shift+D on Panel, the copy moved and renamed to sort first.
        let mut copy = model_named(nodes, "Panel").clone();
        let original = id_of(&copy);
        set_name(&mut copy, "Alpha");
        copy.props[0] = Value::I64(9999);
        property(&mut copy, "Lcl Translation").props[4] = Value::F64(-50.0);
        section(nodes, "Objects").push(copy);
        let parent = section(nodes, "Connections")
            .iter()
            .find(|c| matches!(c.props[1], Value::I64(id) if id == original))
            .map(|c| c.props[2].clone())
            .unwrap();
        section(nodes, "Connections")
            .push(Node::new("C", vec!["OO".into(), Value::I64(9999), parent]));
    });
    let root = tree.roots()[0];
    // Of the same order, by name.
    assert_eq!(names_under(tree.dom(), root), ["Alpha", "Panel", "Link"]);
    let panel = child(tree.dom(), root, &["Panel"]);
    let link = instance_named(tree.dom(), root, "Link");
    assert_eq!(
        link.properties.get(&"Value".into()),
        Some(&Variant::Ref(panel))
    );
    assert_eq!(names_under(tree.dom(), panel), ["Inside"]);
}

#[test]
fn parents_in_a_circle_fall_back_to_the_fbx_hierarchy() {
    let (dom, model) = small_tree();
    let tree = edited(&dom, &[model], |nodes| {
        // Door under Inside and Inside under Door, by ids edited in Blender.
        let mut ids = BTreeMap::new();
        for name in ["Door", "Inside"] {
            let Value::I32(id) = property(model_named(nodes, name), "roblox_id").props[4] else {
                panic!("an id is an int")
            };
            ids.insert(name, id);
        }
        for (name, parent) in [("Door", "Inside"), ("Inside", "Door")] {
            properties_of(model_named(nodes, name)).push(export::p(
                "roblox_parent",
                "int",
                "Integer",
                "A+U",
                vec![Value::I32(ids[parent])],
            ));
        }
    });
    let root = tree.roots()[0];
    assert_eq!(tree.dom().get_by_ref(root).unwrap().name, "Door");
    assert_eq!(
        names_under(tree.dom(), child(tree.dom(), root, &["Panel"])),
        ["Inside"]
    );
}

#[test]
fn a_rename_in_blender_renames_and_a_name_blender_made_does_not() {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Twins"),
    );
    for _ in 0..3 {
        dom.insert(model, InstanceBuilder::new("Folder").with_name("Twin"));
    }
    let tree = edited(&dom, &[model], |nodes| {
        let mut twins = section(nodes, "Objects")
            .iter_mut()
            .filter(|node| node.name == "Model" && name_of(node) == "Twin");
        set_name(twins.next().unwrap(), "Twin.001");
        set_name(twins.next().unwrap(), "Renamed");
    });
    assert_eq!(
        names_under(tree.dom(), tree.roots()[0]),
        ["Twin", "Renamed", "Twin"]
    );
}

#[test]
fn a_ref_to_a_deleted_node_is_left_empty_and_reported() {
    let (dom, model) = small_tree();
    let tree = edited(&dom, &[model], |nodes| {
        section(nodes, "Objects").retain(|node| {
            node.name != "Model" || !["Panel", "Inside"].contains(&name_of(node).as_str())
        });
    });
    let root = tree.roots()[0];
    let link = child(tree.dom(), root, &["Link"]);
    assert_eq!(
        tree.dom()
            .get_by_ref(link)
            .unwrap()
            .properties
            .get(&"Value".into()),
        Some(&Variant::Ref(Ref::none()))
    );
    assert_eq!(
        tree.unresolved(),
        [UnresolvedRef {
            instance: link,
            property: "Value".to_owned(),
            reference: "#2".to_owned(),
        }]
    );
}

#[test]
fn a_node_moved_in_blender_moves_its_instance() {
    let (dom, model) = small_tree();
    let tree = edited(&dom, &[model], |nodes| {
        // Under the model, the node's axes are Blender's: its Z is
        // Roblox's Y.
        property(model_named(nodes, "Panel"), "Lcl Translation").props[6] = Value::F64(7.0);
    });
    let panel = instance_named(tree.dom(), tree.roots()[0], "Panel");
    let Some(Variant::CFrame(cframe)) = panel.properties.get(&"CFrame".into()) else {
        panic!("Panel has a CFrame")
    };
    // On the model's pivot at y = 1.
    assert!((cframe.position.y - 8.0).abs() < 1e-5, "{cframe:?}");
    assert!((cframe.position.x - 5.0).abs() < 1e-5, "{cframe:?}");
}

#[test]
fn custom_properties_are_written_as_blender_writes_them() {
    let (dom, model) = mixed();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let nodes = reader::read(&fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    assert!(generic::is_tree(&objects));
    for object in &objects.objects {
        let names: Vec<&[u8]> = object
            .properties
            .iter()
            .map(|property| property.name.as_bytes())
            .collect();
        assert!(names.is_sorted(), "{}'s custom properties", object.name);
        for property in &object.properties {
            assert!(
                ["KString", "int", "double", "Vector"].contains(&property.kind.as_str()),
                "{}'s {} is a {}",
                object.name,
                property.name,
                property.kind
            );
            assert!(property.name.len() <= 63);
            assert!(Raw::of(property).is_some());
        }
    }
}
