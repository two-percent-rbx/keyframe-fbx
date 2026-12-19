//! Materials and images, slice 4 of `docs/mapping.md`: each part's look, a
//! `SurfaceAppearance` as its `MeshPart`'s material, clothing on the body
//! parts it covers, cards, and the images they hold, coming back unchanged,
//! replaced and removed, through Blender too.

use super::{
    AssetKey, AssetKind, Assets, Tree, assets_needed, check_image, compare_models,
    fbx_files_needed, fbx_to_tree, generic, looks, mesh_file,
    mesh_file_tests::quad_7_00,
    model,
    parts_tests::as_read,
    reader, scene,
    tree::read_tree,
    tree_tests::{ROUND_TRIP, blender, bundled, child, differences, name_of, property, section},
    tree_to_fbx,
    writer::{self, Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{
        CFrame, Color3, Color3uint8, Content, ContentId, Enum, Matrix3, Ref, Variant, Vector3,
    },
};
use std::{collections::BTreeMap, process::Command};

/// A PNG of 2 by 2 pixels, each `colour`, with an alpha channel.
fn png(colour: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&colour.repeat(4)).unwrap();
    writer.finish().unwrap();
    bytes
}

fn uri(id: u32) -> String {
    format!("rbxassetid://{id}")
}

fn at(position: [f32; 3]) -> CFrame {
    CFrame::new(
        Vector3::new(position[0], position[1], position[2]),
        Matrix3::identity(),
    )
}

/// The FBX's nodes, edited, read as a tree.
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

/// The tree with each file's URI put back where its image or mesh is
/// unchanged, as the caller does with a file it already has.
fn put_back(mut tree: Tree) -> Tree {
    let files: Vec<_> = tree
        .files()
        .iter()
        .filter(|file| file.is_unchanged)
        .map(|file| {
            (
                file.instance,
                file.property.clone(),
                file.previous.clone().unwrap(),
            )
        })
        .collect();
    for (instance, property, uri) in files {
        tree.set_content(instance, &property, &uri);
    }
    tree
}

fn assert_same(expected: &WeakDom, root: Ref, tree: &Tree) {
    assert_eq!(tree.roots().len(), 1);
    let found = differences(expected, root, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "{}", found.join("\n"));
    let comparison = compare_models(expected, root, tree.dom(), tree.roots()[0]);
    assert!(comparison.is_match(), "{:?}", comparison.differences);
}

/// Each file of the tree: its name, property, previous URI and whether it
/// is unchanged.
fn files_of(tree: &Tree) -> Vec<(String, String, Option<String>, bool)> {
    let mut files: Vec<_> = tree
        .files()
        .iter()
        .map(|file| {
            (
                file.name.clone(),
                file.property.clone(),
                file.previous.clone(),
                file.is_unchanged,
            )
        })
        .collect();
    files.sort();
    files
}

fn objects_named<'a>(nodes: &'a mut [Node], kind: &str) -> Vec<&'a mut Node> {
    section(nodes, "Objects")
        .iter_mut()
        .filter(|node| node.name == kind)
        .collect()
}

fn id_of(node: &Node) -> i64 {
    let Value::I64(id) = node.props[0] else {
        panic!("a node's id is an i64")
    };
    id
}

/// A mesh's `Model` by name, not a bone named after its part.
fn mesh_named<'a>(nodes: &'a mut [Node], name: &str) -> &'a mut Node {
    section(nodes, "Objects")
        .iter_mut()
        .find(|node| {
            node.name == "Model"
                && name_of(node) == name
                && matches!(&node.props[2], Value::String(kind) if kind == b"Mesh")
        })
        .unwrap()
}

/// The instance of a name anywhere under `root`.
fn found<'a>(dom: &'a WeakDom, root: Ref, name: &str) -> &'a rbx_dom_weak::Instance {
    let mut stack = vec![root];
    while let Some(referent) = stack.pop() {
        let instance = dom.get_by_ref(referent).unwrap();
        if instance.name == name {
            return instance;
        }
        stack.extend_from_slice(instance.children());
    }
    panic!("no {name}")
}

/// The names of the materials in a model's slots, in order.
fn slots(nodes: &mut [Node], model: &str) -> Vec<String> {
    let model_id = id_of(mesh_named(nodes, model));
    let materials: BTreeMap<i64, String> = objects_named(nodes, "Material")
        .into_iter()
        .map(|node| (id_of(node), name_of(node)))
        .collect();
    section(nodes, "Connections")
        .iter()
        .filter_map(|connection| match connection.props.as_slice() {
            [Value::String(kind), Value::I64(child), Value::I64(parent)]
                if kind == b"OO" && *parent == model_id =>
            {
                materials.get(child).cloned()
            }
            _ => None,
        })
        .collect()
}

/// The slot each face of a model's geometry is in.
fn face_slot(nodes: &mut [Node], model: &str) -> i32 {
    let Value::I32(id) = property(mesh_named(nodes, model), generic::ID).props[4] else {
        panic!("roblox_id is an int")
    };
    let geometry = section(nodes, "Objects")
        .iter()
        .find(|node| node.name == "Geometry" && name_of(node) == format!("#{id}"))
        .unwrap();
    let element = geometry
        .children
        .iter()
        .find(|child| child.name == "LayerElementMaterial")
        .unwrap();
    let materials = element
        .children
        .iter()
        .find(|child| child.name == "Materials")
        .unwrap();
    let Value::I32Array(slots) = &materials.props[0] else {
        panic!("a mesh's slots are ints")
    };
    slots[0]
}

/// A material's node by name.
fn material<'a>(nodes: &'a mut [Node], name: &str) -> &'a mut Node {
    section(nodes, "Objects")
        .iter_mut()
        .find(|node| node.name == "Material" && name_of(node) == name)
        .unwrap()
}

/// The texture connections into a material: each texture's channel.
fn channels(nodes: &mut [Node], name: &str) -> Vec<String> {
    let id = id_of(material(nodes, name));
    let mut found: Vec<String> = section(nodes, "Connections")
        .iter()
        .filter_map(|connection| match connection.props.as_slice() {
            [
                Value::String(kind),
                _,
                Value::I64(parent),
                Value::String(channel),
            ] if kind == b"OP" && *parent == id => {
                Some(String::from_utf8_lossy(channel).into_owned())
            }
            _ => None,
        })
        .collect();
    found.sort();
    found
}

/// Each object's custom property `name` as text, by object name; the
/// materials' too.
fn settings(fbx: &[u8], name: &str) -> BTreeMap<String, String> {
    let nodes = reader::read(fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    let text = |properties: &[scene::UserProperty]| {
        let property = properties.iter().find(|p| p.name == name)?;
        match property.values.first()? {
            reader::Property::String(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
            other => Some(format!("{other:?}")),
        }
    };
    objects
        .objects
        .iter()
        .filter_map(|object| Some((object.name.clone(), text(&object.properties)?)))
        .chain(
            objects
                .materials
                .iter()
                .filter_map(|material| Some((material.name.clone(), text(&material.properties)?))),
        )
        .collect()
}

/// A model of a block `Block` coloured and half see-through.
fn coloured_block() -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Looks"),
    );
    dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Block")
            .with_property("CFrame", at([0.0, 2.0, 0.0]))
            .with_property("Size", Vector3::new(2.0, 1.0, 4.0))
            .with_property("Color", Color3uint8::new(10, 200, 30))
            .with_property("Transparency", 0.25f32),
    );
    as_read(&dom, model)
}

#[test]
fn a_part_s_look_holds_its_colour_and_transparency() {
    let (dom, model) = coloured_block();
    let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    let mut nodes = reader::read(&fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap();
    assert_eq!(objects.materials.len(), 1);
    let look = &objects.materials[0];
    assert_eq!(look.name, "Block");
    assert!(look.properties.is_empty());
    let colour = look.colour.unwrap();
    let expected = [10.0, 200.0, 30.0].map(|channel: f64| looks::linear(channel / 255.0));
    for axis in 0..3 {
        assert!((colour[axis] - expected[axis]).abs() < 1e-6);
    }
    assert_eq!(look.transparency, Some(0.25));
    let block = objects
        .objects
        .iter()
        .find(|object| object.name == "Block")
        .unwrap();
    assert_eq!(block.materials, vec![0]);
    nodes.clear();

    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert!(tree.files().is_empty());
    assert_same(&dom, model, &tree);
}

#[test]
fn a_look_recoloured_in_blender_recolours_its_part() {
    let (dom, model) = coloured_block();
    let tree = edited_with(&dom, &[model], &Assets::new(), |nodes| {
        let look = material(nodes, "Block");
        let colour = property(look, "DiffuseColor");
        colour.props[4] = Value::F64(1.0);
        colour.props[5] = Value::F64(0.0);
        colour.props[6] = Value::F64(0.0);
        property(look, "TransparencyFactor").props[4] = Value::F64(0.5);
    });
    let block = found(tree.dom(), tree.roots()[0], "Block");
    assert_eq!(
        block.properties.get(&"Color".into()),
        Some(&Variant::Color3uint8(Color3uint8::new(255, 0, 0)))
    );
    assert_eq!(
        block.properties.get(&"Transparency".into()),
        Some(&Variant::Float32(0.5))
    );
}

/// The five maps of a `SurfaceAppearance`, each its own image, by property.
fn maps() -> Vec<(&'static str, u32, Vec<u8>)> {
    vec![
        ("ColorMapContent", 501, png([200, 10, 10, 128])),
        ("NormalMapContent", 502, png([128, 128, 255, 255])),
        ("RoughnessMapContent", 503, png([90, 90, 90, 255])),
        ("MetalnessMapContent", 504, png([20, 20, 20, 255])),
        ("EmissiveMaskContent", 505, png([0, 0, 0, 255])),
    ]
}

/// A `MeshPart` with a `SurfaceAppearance` of every map, its alpha
/// transparency; and the images, given where `is_given`.
fn surfaced(is_given: bool) -> (WeakDom, Ref, Assets) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Surfaced"),
    );
    let part = dom.insert(
        model,
        InstanceBuilder::new("MeshPart")
            .with_name("Hull")
            .with_property("CFrame", at([1.0, 2.0, 3.0]))
            .with_property("Size", Vector3::new(2.0, 2.0, 2.0))
            .with_property("Color", Color3uint8::new(40, 50, 60))
            .with_property("TextureContent", Content::from_uri(uri(599))),
    );
    let mut surface = InstanceBuilder::new("SurfaceAppearance")
        .with_name("Paint")
        .with_property("AlphaMode", Enum::from_u32(1));
    let mut assets = Assets::new();
    for (property, id, bytes) in maps() {
        surface = surface.with_property(property, Content::from_uri(uri(id)));
        if is_given {
            assets.0.insert(AssetKey::Uri(uri(id)), bytes);
        }
    }
    dom.insert(part, surface);
    let (dom, model) = as_read(&dom, model);
    (dom, model, assets)
}

#[test]
fn a_surface_appearance_is_its_mesh_part_s_material_with_each_map() {
    let (dom, model, assets) = surfaced(true);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    // Its material is the mesh's only one: the part has no look of its own,
    // and its TextureContent isn't asked for.
    assert_eq!(slots(&mut nodes, "Hull"), vec!["Paint".to_owned()]);
    assert_eq!(
        channels(&mut nodes, "Paint"),
        vec![
            "DiffuseColor",
            "EmissiveFactor",
            "NormalMap",
            "ReflectionFactor",
            "ShininessExponent",
            "TransparencyFactor",
        ]
    );
    assert_eq!(objects_named(&mut nodes, "Video").len(), 5);
    let classes = settings(&fbx, generic::CLASS);
    assert_eq!(classes["Paint"], "SurfaceAppearance");
    assert_eq!(settings(&fbx, generic::PARENT)["Paint"], "I32(2)");
    let ids = settings(&fbx, generic::IDS);
    let expected: Vec<String> = maps()
        .iter()
        .map(|(property, id, bytes)| {
            format!("{property};{};{}", uri(*id), looks::image_hash(bytes))
        })
        .collect();
    assert_eq!(ids["Paint"], expected.join(","));
    assert!(!ids.contains_key("Hull"));
    // The images are embedded under their first user's id, with no path.
    let nodes_read = reader::read(&fbx).unwrap();
    let objects = scene::read_objects(&nodes_read).unwrap();
    let paint = &objects.materials[0];
    let mut files: Vec<&str> = paint
        .images
        .iter()
        .map(|(_, image)| image.file.as_str())
        .collect();
    files.sort();
    files.dedup();
    assert_eq!(
        files,
        vec![
            "3.ColorMapContent.png",
            "3.EmissiveMaskContent.png",
            "3.MetalnessMapContent.png",
            "3.NormalMapContent.png",
            "3.RoughnessMapContent.png",
        ]
    );
    assert!(
        paint
            .images
            .iter()
            .all(|(_, image)| image.content.is_some())
    );
    assert!(fbx_files_needed(&fbx).unwrap().is_empty());

    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    let mut expected_files: Vec<_> = maps()
        .iter()
        .map(|(property, id, _)| {
            (
                format!("3.{property}.png"),
                property.to_string(),
                Some(uri(*id)),
                true,
            )
        })
        .collect();
    expected_files.sort();
    assert_eq!(files_of(&tree), expected_files);
    for file in tree.files() {
        let given = maps()
            .into_iter()
            .find(|(property, _, _)| *property == file.property)
            .unwrap();
        assert_eq!(file.bytes, given.2);
        // The SurfaceAppearance is a material, held by its part's mesh.
        assert_eq!(file.node, "Hull");
    }
    let paint = found(tree.dom(), tree.roots()[0], "Paint");
    assert_eq!(
        paint.properties.get(&"ColorMapContent".into()),
        Some(&Variant::Content(Content::none()))
    );
    assert_same(&dom, model, &put_back(tree));
}

#[test]
fn an_image_not_given_keeps_its_uri_and_is_no_texture() {
    let (dom, model, assets) = surfaced(false);
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    assert!(channels(&mut nodes, "Paint").is_empty());
    assert!(objects_named(&mut nodes, "Video").is_empty());
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert!(!settings(&fbx, generic::IDS).contains_key("Paint"));
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert!(tree.files().is_empty());
    assert_same(&dom, model, &tree);
}

/// The id of a `Video` embedding a file of a name.
fn video_named<'a>(nodes: &'a mut [Node], file: &str) -> &'a mut Node {
    section(nodes, "Objects")
        .iter_mut()
        .find(|node| node.name == "Video" && name_of(node) == file)
        .unwrap()
}

#[test]
fn a_replaced_image_is_a_new_file_and_a_removed_one_stays_removed() {
    let (dom, model, assets) = surfaced(true);
    let replaced = png([1, 2, 3, 255]);
    let tree = edited_with(&dom, &[model], &assets, |nodes| {
        let colour = video_named(nodes, "3.ColorMapContent.png");
        let content = colour
            .children
            .iter_mut()
            .find(|child| child.name == "Content")
            .unwrap();
        content.props[0] = Value::Raw(replaced.clone());
        // The normal map's texture is no longer connected.
        let paint = id_of(material(nodes, "Paint"));
        section(nodes, "Connections").retain(|connection| {
            !matches!(
                connection.props.as_slice(),
                [_, _, Value::I64(parent), Value::String(channel)]
                    if *parent == paint && channel == b"NormalMap"
            )
        });
    });
    let files = files_of(&tree);
    assert_eq!(files.len(), 4);
    assert_eq!(
        files[0],
        (
            "3.ColorMapContent.png".to_owned(),
            "ColorMapContent".to_owned(),
            Some(uri(501)),
            false
        )
    );
    assert!(files.iter().all(|file| file.1 != "NormalMapContent"));
    assert!(files[1..].iter().all(|file| file.3));
    let file = tree
        .files()
        .iter()
        .find(|file| file.property == "ColorMapContent")
        .unwrap();
    assert_eq!(file.bytes, replaced);
    let paint = found(tree.dom(), tree.roots()[0], "Paint");
    assert_eq!(
        paint.properties.get(&"NormalMapContent".into()),
        Some(&Variant::Content(Content::none()))
    );
}

/// The R15 rig with a `Humanoid`, wearing a `Shirt`, `Pants` and a
/// `ShirtGraphic`, each with its older id beside its `Content`; and their
/// images.
fn dressed() -> (WeakDom, Ref, Assets) {
    let mut dom = model::read(include_bytes!("../rigs/R15.rbxmx")).unwrap();
    let rig = dom.root().children()[0];
    dom.insert(rig, InstanceBuilder::new("Humanoid").with_name("Humanoid"));
    let clothes = [
        (
            "Shirt",
            "Shirt",
            "ShirtTemplateContent",
            "ShirtTemplate",
            701,
        ),
        (
            "Pants",
            "Pants",
            "PantsTemplateContent",
            "PantsTemplate",
            702,
        ),
        ("ShirtGraphic", "Logo", "TextureContent", "Graphic", 703),
    ];
    let mut assets = Assets::new();
    for (class, name, content, older, id) in clothes {
        dom.insert(
            rig,
            InstanceBuilder::new(class)
                .with_name(name)
                .with_property(content, Content::from_uri(uri(id)))
                .with_property(older, ContentId::from(uri(id))),
        );
        assets
            .0
            .insert(AssetKey::Uri(uri(id)), png([id as u8, 30, 30, 255]));
    }
    let (dom, rig) = as_read(&dom, rig);
    (dom, rig, assets)
}

#[test]
fn clothing_is_a_material_in_a_slot_of_each_body_part_it_covers() {
    let (dom, rig, assets) = dressed();
    let mut nodes = generic::nodes_with_assets(&dom, &[rig], &assets, bundled()).unwrap();
    assert_eq!(
        slots(&mut nodes, "UpperTorso"),
        vec!["UpperTorso", "Shirt", "Pants", "Logo"]
    );
    assert_eq!(face_slot(&mut nodes, "UpperTorso"), 1);
    assert_eq!(
        slots(&mut nodes, "LeftUpperArm"),
        vec!["LeftUpperArm", "Shirt"]
    );
    assert_eq!(face_slot(&mut nodes, "LeftUpperArm"), 1);
    assert_eq!(slots(&mut nodes, "RightFoot"), vec!["RightFoot", "Pants"]);
    assert_eq!(face_slot(&mut nodes, "RightFoot"), 1);
    assert_eq!(slots(&mut nodes, "Head"), vec!["Head"]);
    assert_eq!(face_slot(&mut nodes, "Head"), 0);
    for name in ["Shirt", "Pants", "Logo"] {
        assert_eq!(channels(&mut nodes, name), vec!["DiffuseColor"]);
    }
    let fbx = writer::write(&nodes);
    // The older id moves with its Content.
    let ids = settings(&fbx, generic::IDS);
    assert!(ids["Shirt"].contains(&format!("ShirtTemplate;{}", uri(701))));
    assert!(ids["Logo"].contains(&format!("Graphic;{}", uri(703))));

    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    let files = files_of(&tree);
    assert_eq!(files.len(), 3);
    assert!(files.iter().all(|file| file.3));
    let shirt = found(tree.dom(), tree.roots()[0], "Shirt");
    assert_eq!(
        shirt.properties.get(&"ShirtTemplate".into()),
        Some(&Variant::ContentId(ContentId::new()))
    );
    assert_same(&dom, rig, &put_back(tree));
}

#[test]
fn clothing_with_no_body_is_an_empty_and_asks_for_nothing() {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let folder = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Folder").with_name("Wardrobe"),
    );
    dom.insert(
        folder,
        InstanceBuilder::new("Shirt")
            .with_name("Spare")
            .with_property("ShirtTemplateContent", Content::from_uri(uri(801))),
    );
    let (dom, folder) = as_read(&dom, folder);
    assert!(assets_needed(&dom, &[folder]).is_empty());
    let mut assets = Assets::new();
    assets
        .0
        .insert(AssetKey::Uri(uri(801)), png([1, 1, 1, 255]));
    let fbx = tree_to_fbx(&dom, &[folder], &assets).unwrap();
    let nodes = reader::read(&fbx).unwrap();
    assert!(scene::read_objects(&nodes).unwrap().materials.is_empty());
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert!(tree.files().is_empty());
    assert_same(&dom, folder, &tree);
}

/// A block with a `Decal` on its top and a `Texture` on its front, and a
/// `ParticleEmitter`, and a `MaterialVariant` in a folder; their images.
fn carded() -> (WeakDom, Ref, Assets) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Cards"),
    );
    let block = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Block")
            .with_property("CFrame", at([0.0, 1.0, 0.0]))
            .with_property("Size", Vector3::new(4.0, 2.0, 6.0)),
    );
    dom.insert(
        block,
        InstanceBuilder::new("Decal")
            .with_name("Sticker")
            .with_property("Face", Enum::from_u32(1))
            .with_property("Color3", Color3::new(2.0, 0.25, 1.0))
            .with_property("Transparency", 0.5f32)
            .with_property("TextureContent", Content::from_uri(uri(901))),
    );
    dom.insert(
        block,
        InstanceBuilder::new("Texture")
            .with_name("Tiles")
            .with_property("Face", Enum::from_u32(5))
            .with_property("StudsPerTileU", 2.0f32)
            .with_property("StudsPerTileV", 1.0f32)
            .with_property("TextureContent", Content::from_uri(uri(902))),
    );
    dom.insert(
        block,
        InstanceBuilder::new("ParticleEmitter")
            .with_name("Sparks")
            .with_property("TextureContent", Content::from_uri(uri(903))),
    );
    let folder = dom.insert(model, InstanceBuilder::new("Folder").with_name("Variants"));
    dom.insert(
        folder,
        InstanceBuilder::new("MaterialVariant")
            .with_name("Moss")
            .with_property("StudsPerTile", 8.0f32)
            .with_property("ColorMapContent", Content::from_uri(uri(904)))
            .with_property("NormalMapContent", Content::from_uri(uri(905))),
    );
    let mut assets = Assets::new();
    for id in 901..=905 {
        assets
            .0
            .insert(AssetKey::Uri(uri(id)), png([id as u8, 0, 0, 255]));
    }
    let (dom, model) = as_read(&dom, model);
    (dom, model, assets)
}

/// A mesh model's geometry's vertices, by the model's name.
fn vertices(nodes: &mut [Node], model: &str) -> Vec<[f64; 3]> {
    let Value::I32(id) = property(mesh_named(nodes, model), generic::ID).props[4] else {
        panic!("roblox_id is an int")
    };
    let geometry = section(nodes, "Objects")
        .iter()
        .find(|node| node.name == "Geometry" && name_of(node) == format!("#{id}"))
        .unwrap();
    let Value::F64Array(points) = &geometry
        .children
        .iter()
        .find(|child| child.name == "Vertices")
        .unwrap()
        .props[0]
    else {
        panic!("a mesh's vertices are doubles")
    };
    points
        .chunks(3)
        .map(|point| [point[0], point[1], point[2]])
        .collect()
}

#[test]
fn cards_hold_their_images_and_come_back_as_they_were() {
    let (dom, model, assets) = carded();
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    for (card, channel_list) in [
        ("Sticker", vec!["DiffuseColor"]),
        ("Tiles", vec!["DiffuseColor"]),
        ("Sparks", vec!["DiffuseColor"]),
        ("Moss", vec!["DiffuseColor", "NormalMap"]),
    ] {
        assert_eq!(slots(&mut nodes, card), vec![card.to_owned()]);
        assert_eq!(channels(&mut nodes, card), channel_list, "{card}");
    }
    // The decal's card fills the block's top, a little above it, in
    // Blender's object axes, Roblox's +Y its +Z.
    let sticker = vertices(&mut nodes, "Sticker");
    assert_eq!(sticker.len(), 4);
    for point in &sticker {
        assert!((point[2] - 1.001).abs() < 1e-6, "{point:?}");
        assert!((point[0].abs() - 2.0).abs() < 1e-6, "{point:?}");
        assert!((point[1].abs() - 3.0).abs() < 1e-6, "{point:?}");
    }
    let moss = vertices(&mut nodes, "Moss");
    assert!(moss.iter().all(|point| (point[0].abs() - 4.0).abs() < 1e-6));

    let fbx = writer::write(&nodes);
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_eq!(tree.files().len(), 5);
    assert!(tree.files().iter().all(|file| file.is_unchanged));
    assert_same(&dom, model, &put_back(tree));
}

#[test]
fn a_decal_recoloured_in_blender_has_a_new_colour() {
    let (dom, model, assets) = carded();
    let tree = edited_with(&dom, &[model], &assets, |nodes| {
        let sticker = material(nodes, "Sticker");
        let colour = property(sticker, "DiffuseColor");
        colour.props[4] = Value::F64(0.0);
        colour.props[5] = Value::F64(1.0);
        colour.props[6] = Value::F64(0.0);
        property(sticker, "TransparencyFactor").props[4] = Value::F64(0.0);
    });
    let sticker = found(tree.dom(), tree.roots()[0], "Sticker");
    assert_eq!(
        sticker.properties.get(&"Color3".into()),
        Some(&Variant::Color3(Color3::new(0.0, 1.0, 0.0)))
    );
    assert_eq!(
        sticker.properties.get(&"Transparency".into()),
        Some(&Variant::Float32(0.0))
    );
}

/// A block with a `SpecialMesh` of a mesh file, scaled, and its mesh where
/// `is_given`.
fn special_mesh(is_given: bool) -> (WeakDom, Ref, Assets) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Special"),
    );
    let block = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Block")
            .with_property("CFrame", at([0.0, 1.0, 0.0])),
    );
    dom.insert(
        block,
        InstanceBuilder::new("SpecialMesh")
            .with_name("Shape")
            .with_property("MeshType", Enum::from_u32(5))
            .with_property("Scale", Vector3::new(2.0, 3.0, 4.0))
            .with_property("MeshContent", Content::from_uri(uri(950))),
    );
    let mut assets = Assets::new();
    if is_given {
        assets.0.insert(AssetKey::Uri(uri(950)), quad_7_00());
    }
    let (dom, model) = as_read(&dom, model);
    (dom, model, assets)
}

#[test]
fn a_file_mesh_is_its_mesh_scaled_and_comes_back_unchanged() {
    let (dom, model, assets) = special_mesh(true);
    let needed = assets_needed(&dom, &[model]);
    assert_eq!(needed.len(), 1);
    assert_eq!(needed[0].kind, AssetKind::Mesh);
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    let file = mesh_file::read(&quad_7_00()).unwrap();
    let points = vertices(&mut nodes, "Shape");
    assert_eq!(points.len(), file.positions.len());
    let fbx = writer::write(&nodes);
    assert_eq!(
        settings(&fbx, generic::IDS)["Shape"],
        format!("MeshContent;{}", uri(950))
    );
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_eq!(
        files_of(&tree),
        vec![(
            "3.MeshContent.mesh".to_owned(),
            "MeshContent".to_owned(),
            Some(uri(950)),
            true
        )]
    );
    assert_same(&dom, model, &put_back(tree));
}

#[test]
fn a_file_mesh_not_given_is_a_placeholder_kept_as_it_was() {
    let (dom, model, assets) = special_mesh(false);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert_eq!(settings(&fbx, generic::PLACEHOLDER)["Shape"], "I32(1)");
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert!(tree.files().is_empty());
    assert_same(&dom, model, &tree);
}

#[test]
fn the_assets_needed_name_each_image_once_with_its_users() {
    let (dom, rig, _) = dressed();
    let needed = assets_needed(&dom, &[rig]);
    let images: Vec<_> = needed
        .iter()
        .filter(|request| request.kind == AssetKind::Image)
        .map(|request| {
            (
                request.key.clone(),
                request
                    .users
                    .iter()
                    .map(|(_, property)| property.clone())
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        images,
        vec![
            (
                AssetKey::Uri(uri(701)),
                vec!["ShirtTemplateContent".to_owned()]
            ),
            (
                AssetKey::Uri(uri(702)),
                vec!["PantsTemplateContent".to_owned()]
            ),
            (AssetKey::Uri(uri(703)), vec!["TextureContent".to_owned()]),
        ]
    );
    let (dom, model, _) = surfaced(true);
    let needed = assets_needed(&dom, &[model]);
    let keys: Vec<&AssetKey> = needed.iter().map(|request| &request.key).collect();
    // The MeshPart's TextureContent isn't asked for under a SurfaceAppearance.
    assert!(!keys.contains(&&AssetKey::Uri(uri(599))));
    assert_eq!(
        needed
            .iter()
            .filter(|request| request.kind == AssetKind::Image)
            .count(),
        5
    );
}

#[test]
fn an_image_is_told_by_its_header() {
    assert_eq!(check_image(&png([0, 0, 0, 255])).unwrap(), "png");
    assert!(check_image(b"version 2.00\n").is_err());
    assert!(check_image(&[]).is_err());
}

#[test]
fn the_same_tree_with_images_gives_the_same_bytes() {
    let (dom, rig, assets) = dressed();
    assert_eq!(
        tree_to_fbx(&dom, &[rig], &assets).unwrap(),
        tree_to_fbx(&dom, &[rig], &assets).unwrap()
    );
}

#[test]
fn an_image_blender_left_beside_the_fbx_is_read_from_there() {
    let (dom, model, assets) = surfaced(true);
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    // Blender's export can write the path absolute; only its file name is
    // read.
    for video in objects_named(&mut nodes, "Video") {
        video.children.retain(|child| child.name != "Content");
        for child in &mut video.children {
            if child.name == "RelativeFilename" {
                let Value::String(name) = &child.props[0] else {
                    panic!("a file name is a string")
                };
                let mut path = b"C:\\Users\\someone\\Models\\tree.fbm\\".to_vec();
                path.extend_from_slice(name);
                child.props[0] = Value::String(path);
            }
        }
    }
    for texture in objects_named(&mut nodes, "Texture") {
        for child in &mut texture.children {
            if child.name == "RelativeFilename" {
                let Value::String(name) = &child.props[0] else {
                    panic!("a file name is a string")
                };
                let mut path = b"/home/someone/".to_vec();
                path.extend_from_slice(name);
                child.props[0] = Value::String(path);
            }
        }
    }
    let fbx = writer::write(&nodes);
    let mut needed = fbx_files_needed(&fbx).unwrap();
    needed.sort();
    let expected: Vec<String> = {
        let mut names: Vec<String> = maps()
            .iter()
            .map(|(property, _, _)| format!("3.{property}.png"))
            .collect();
        names.sort();
        names
    };
    assert_eq!(needed, expected);
    let beside: BTreeMap<String, Vec<u8>> = maps()
        .into_iter()
        .map(|(property, _, bytes)| (format!("3.{property}.png"), bytes))
        .collect();
    let tree = fbx_to_tree(&fbx, &beside, "unused").unwrap();
    assert_eq!(tree.files().len(), 5);
    assert!(tree.files().iter().all(|file| file.is_unchanged));
    assert_same(&dom, model, &put_back(tree));
}

/// The FBX after Blender imports it, runs `script` and exports it with its
/// images embedded, as a user who exports with Path Mode Copy and Embed
/// Textures does.
fn through_blender_embedding(fbx: &[u8], script: &str) -> Vec<u8> {
    let (_folder, destination) =
        through_blender_exporting(fbx, script, "path_mode='COPY', embed_textures=True");
    std::fs::read(destination).unwrap()
}

/// Blender imports the FBX, runs `script` and exports it with the export
/// options `options` added to the custom properties; the folder it wrote
/// into, kept while the first is held, and the FBX it wrote.
fn through_blender_exporting(
    fbx: &[u8],
    script: &str,
    options: &str,
) -> (tempfile::TempDir, std::path::PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("export.py");
    let source = folder.path().join("tree.fbx");
    let destination = folder.path().join("tree_again.fbx");
    let export = "bpy.ops.export_scene.fbx(filepath=destination, use_custom_props=True, \
                  use_selection=bool(names))";
    assert!(ROUND_TRIP.contains(export));
    let separator = if options.is_empty() { "" } else { ", " };
    let round_trip = ROUND_TRIP.replace(
        export,
        &format!(
            "{script}\nbpy.ops.export_scene.fbx(filepath=destination, use_custom_props=True\
             {separator}{options}, use_selection=bool(names))"
        ),
    );
    std::fs::write(&path, round_trip).unwrap();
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
        .arg(&path)
        .arg("--")
        .arg(&source)
        .arg(&destination)
        .output()
        .expect("Blender runs; set BLENDER to its path");
    assert!(
        output.status.success(),
        "Blender failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (folder, destination)
}

/// The files `fbx_files_needed` names, read as the command line reads them:
/// beside the FBX, or in the `.fbm` folder Blender copies images into.
fn files_beside(destination: &std::path::Path, fbx: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let folder = destination.parent().unwrap();
    let copied = folder.join(format!(
        "{}.fbm",
        destination.file_stem().unwrap().to_str().unwrap()
    ));
    fbx_files_needed(fbx)
        .unwrap()
        .into_iter()
        .filter_map(|name| {
            let bytes = std::fs::read(folder.join(&name))
                .or_else(|_| std::fs::read(copied.join(&name)))
                .ok()?;
            Some((name, bytes))
        })
        .collect()
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn blender_s_default_export_keeps_each_image_s_uri() {
    let (dom, model, assets) = carded();
    let (_folder, destination) =
        through_blender_exporting(&tree_to_fbx(&dom, &[model], &assets).unwrap(), "", "");
    let again = std::fs::read(&destination).unwrap();
    let needed = fbx_files_needed(&again).unwrap();
    assert!(
        needed
            .iter()
            .all(|name| !name.contains('/') && !name.contains('\\')),
        "{needed:?}"
    );
    let tree = fbx_to_tree(&again, &files_beside(&destination, &again), "unused").unwrap();
    // No image is in the FBX or beside it, so each keeps the URI it had,
    // and the tree is the one written.
    let files = files_of(&tree);
    assert!(files.is_empty(), "{files:?}");
    assert_same(&dom, model, &tree);
}

/// Blender's script: the `Shirt` material's Base Color image replaced by a
/// PNG saved in a folder of its own beside the export.
const SHIRT_FROM_DISK: &str = r#"
import os
folder = os.path.join(os.path.dirname(destination), "elsewhere")
os.makedirs(folder, exist_ok=True)
image = bpy.data.images.new("NewShirt", 2, 2, alpha=True)
image.pixels[:] = [0.0, 0.0, 1.0, 1.0] * 4
image.filepath_raw = os.path.join(folder, "new_shirt.png")
image.file_format = 'PNG'
image.save()
tree = bpy.data.materials["Shirt"].node_tree
for node in tree.nodes:
    if node.type == 'TEX_IMAGE' and any(link.to_socket.name == "Base Color" for link in node.outputs["Color"].links):
        node.image = image
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_export_that_copies_its_images_is_read_from_its_fbm_folder() {
    let (dom, rig, assets) = dressed();
    let (_folder, destination) = through_blender_exporting(
        &tree_to_fbx(&dom, &[rig], &assets).unwrap(),
        SHIRT_FROM_DISK,
        "path_mode='COPY'",
    );
    let again = std::fs::read(&destination).unwrap();
    let needed = fbx_files_needed(&again).unwrap();
    let beside = files_beside(&destination, &again);
    let listing = files_under(destination.parent().unwrap());
    // Blender copies an image that is a file on disk into `<name>.fbm`, and
    // writes no packed image, embedded on import, at all.
    assert_eq!(
        beside.keys().collect::<Vec<_>>(),
        vec!["new_shirt.png"],
        "{needed:?} {listing:?}"
    );
    let tree = fbx_to_tree(&again, &beside, "unused").unwrap();
    let files = files_of(&tree);
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].1, "ShirtTemplateContent");
    assert_eq!(files[0].2, Some(uri(701)));
    assert!(!files[0].3);
    // The others keep the URIs they had, as the default export's do.
    let pants = found(tree.dom(), tree.roots()[0], "Pants");
    assert_eq!(
        pants.properties.get(&"PantsTemplateContent".into()),
        Some(&Variant::Content(Content::from_uri(uri(702))))
    );
    assert_eq!(
        pants.properties.get(&"PantsTemplate".into()),
        Some(&Variant::ContentId(ContentId::from(uri(702))))
    );
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_part_s_colour_and_material_survive_blender() {
    let (mut dom, model) = coloured_block();
    let block = child(&dom, model, &["Block"]);
    dom.get_by_ref_mut(block)
        .unwrap()
        .properties
        .insert("Material".into(), Variant::Enum(Enum::from_u32(1040)));
    let (dom, model) = as_read(&dom, model);
    let again =
        through_blender_embedding(&tree_to_fbx(&dom, &[model], &Assets::new()).unwrap(), "");
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    assert!(tree.files().is_empty());
    assert_same(&dom, model, &tree);
}

/// Blender's script: the `Sticker` material's Base Color green set to 0.
const STICKER_GREEN_OFF: &str = r#"
for node in bpy.data.materials["Sticker"].node_tree.nodes:
    if node.type == 'BSDF_PRINCIPLED':
        colour = list(node.inputs["Base Color"].default_value)
        colour[1] = 0.0
        node.inputs["Base Color"].default_value = colour
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_tint_past_one_survives_an_edit_to_another_channel_in_blender() {
    let (dom, model, assets) = carded();
    let again = through_blender_embedding(
        &tree_to_fbx(&dom, &[model], &assets).unwrap(),
        STICKER_GREEN_OFF,
    );
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let sticker = found(tree.dom(), tree.roots()[0], "Sticker");
    assert_eq!(
        sticker.properties.get(&"Color3".into()),
        Some(&Variant::Color3(Color3::new(2.0, 0.0, 1.0)))
    );
    assert_eq!(
        sticker.properties.get(&"Transparency".into()),
        Some(&Variant::Float32(0.5))
    );
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_surface_appearance_s_maps_survive_blender() {
    let (dom, model, assets) = surfaced(true);
    let again = through_blender_embedding(&tree_to_fbx(&dom, &[model], &assets).unwrap(), "");
    assert!(fbx_files_needed(&again).unwrap().is_empty());
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let files = files_of(&tree);
    assert_eq!(files.len(), 5, "{files:?}");
    assert!(files.iter().all(|file| file.3), "{files:?}");
    assert_same(&dom, model, &put_back(tree));
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_r15_wearing_clothes_comes_back_with_all_three_through_blender() {
    let (dom, rig, assets) = dressed();
    let again = through_blender_embedding(&tree_to_fbx(&dom, &[rig], &assets).unwrap(), "");
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let files = files_of(&tree);
    assert_eq!(files.len(), 3, "{files:?}");
    assert!(files.iter().all(|file| file.3), "{files:?}");
    assert_same(&dom, rig, &put_back(tree));
}

/// Blender's script: the `Paint` material's Base Color image replaced by a
/// new one of other pixels, and its normal map's image node deleted.
const REPLACE_AND_DELETE: &str = r#"
material = bpy.data.materials["Paint"]
tree = material.node_tree
for node in list(tree.nodes):
    if node.type != 'TEX_IMAGE':
        continue
    used = [link.to_socket.name for link in node.outputs["Color"].links]
    normal = any(link.to_node.type == 'NORMAL_MAP' for link in node.outputs["Color"].links)
    if normal:
        tree.nodes.remove(node)
    elif "Base Color" in used:
        image = bpy.data.images.new("Replaced", 2, 2, alpha=True)
        image.pixels[:] = [0.0, 1.0, 0.0, 1.0] * 4
        image.filepath_raw = bpy.path.abspath("//") + "replaced.png"
        image.file_format = 'PNG'
        image.pack()
        node.image = image
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn an_image_replaced_in_blender_is_a_new_file_and_a_deleted_one_stays_deleted() {
    let (dom, model, assets) = surfaced(true);
    let again = through_blender_embedding(
        &tree_to_fbx(&dom, &[model], &assets).unwrap(),
        REPLACE_AND_DELETE,
    );
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let files = files_of(&tree);
    assert!(
        files.iter().all(|file| file.1 != "NormalMapContent"),
        "{files:?}"
    );
    let colour = files
        .iter()
        .find(|file| file.1 == "ColorMapContent")
        .unwrap();
    assert_eq!(colour.2, Some(uri(501)));
    assert!(!colour.3, "{files:?}");
    let colour = tree
        .files()
        .iter()
        .find(|file| file.property == "ColorMapContent")
        .unwrap();
    assert_eq!(check_image(&colour.bytes).unwrap(), "png");
    assert_ne!(colour.bytes, maps()[0].2);
    let paint = found(tree.dom(), tree.roots()[0], "Paint");
    assert_eq!(
        paint.properties.get(&"NormalMapContent".into()),
        Some(&Variant::Content(Content::none()))
    );
    // Through Blender again, the deleted map stays deleted.
    let twice = through_blender_embedding(&again, "");
    let tree = fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap();
    assert!(
        tree.files()
            .iter()
            .all(|file| file.property != "NormalMapContent")
    );
    let paint = found(tree.dom(), tree.roots()[0], "Paint");
    assert_eq!(
        paint.properties.get(&"NormalMapContent".into()),
        Some(&Variant::Content(Content::none()))
    );
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn cards_come_back_through_blender() {
    let (dom, model, assets) = carded();
    let again = through_blender_embedding(&tree_to_fbx(&dom, &[model], &assets).unwrap(), "");
    let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
    let files = files_of(&tree);
    assert_eq!(files.len(), 5, "{files:?}");
    assert!(files.iter().all(|file| file.3), "{files:?}");
    assert_same(&dom, model, &put_back(tree));
}

#[test]
fn a_file_mesh_edited_in_blender_is_a_new_file() {
    let (dom, model, assets) = special_mesh(true);
    let tree = edited_with(&dom, &[model], &assets, |nodes| {
        let Value::I32(id) = property(mesh_named(nodes, "Shape"), generic::ID).props[4] else {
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
    });
    assert_eq!(
        files_of(&tree),
        vec![(
            "3.MeshContent.mesh".to_owned(),
            "MeshContent".to_owned(),
            Some(uri(950)),
            false
        )]
    );
    let shape = found(tree.dom(), tree.roots()[0], "Shape");
    assert_eq!(
        shape.properties.get(&"MeshContent".into()),
        Some(&Variant::Content(Content::none()))
    );
}

#[test]
fn an_image_the_fbx_doesn_t_hold_keeps_the_uri_it_had() {
    let (dom, rig, assets) = dressed();
    let mut nodes = generic::nodes_with_assets(&dom, &[rig], &assets, bundled()).unwrap();
    for video in objects_named(&mut nodes, "Video") {
        video.children.retain(|child| child.name != "Content");
    }
    let tree = read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap();
    // Each template and its older id are back as they were, with no file.
    assert!(tree.files().is_empty());
    assert_same(&dom, rig, &tree);
}

#[test]
fn a_tint_past_one_comes_back_as_it_was() {
    let (dom, model, assets) = carded();
    let tree = fbx_to_tree(
        &tree_to_fbx(&dom, &[model], &assets).unwrap(),
        &BTreeMap::new(),
        "unused",
    )
    .unwrap();
    let sticker = found(tree.dom(), tree.roots()[0], "Sticker");
    assert_eq!(
        sticker.properties.get(&"Color3".into()),
        Some(&Variant::Color3(Color3::new(2.0, 0.25, 1.0)))
    );
}

#[test]
fn a_tint_past_one_survives_an_edit_to_another_channel() {
    let (dom, model, assets) = carded();
    // Red as written, past 1, and as Blender writes it back, clamped to 1.
    for red in [looks::linear(2.0), 1.0] {
        let tree = edited_with(&dom, &[model], &assets, |nodes| {
            let colour = property(material(nodes, "Sticker"), "DiffuseColor");
            colour.props[4] = Value::F64(red);
            colour.props[5] = Value::F64(0.0);
        });
        let sticker = found(tree.dom(), tree.roots()[0], "Sticker");
        assert_eq!(
            sticker.properties.get(&"Color3".into()),
            Some(&Variant::Color3(Color3::new(2.0, 0.0, 1.0))),
            "{red}"
        );
    }
}

#[test]
fn clothing_below_the_character_s_children_isn_t_worn() {
    let mut dom = model::read(include_bytes!("../rigs/R15.rbxmx")).unwrap();
    let rig = dom.root().children()[0];
    dom.insert(rig, InstanceBuilder::new("Humanoid").with_name("Humanoid"));
    let bag = dom.insert(rig, InstanceBuilder::new("Folder").with_name("Bag"));
    dom.insert(
        bag,
        InstanceBuilder::new("Shirt")
            .with_name("Spare")
            .with_property("ShirtTemplateContent", Content::from_uri(uri(811))),
    );
    let (dom, rig) = as_read(&dom, rig);
    assert!(
        assets_needed(&dom, &[rig])
            .iter()
            .all(|request| request.key != AssetKey::Uri(uri(811)))
    );
    let mut assets = Assets::new();
    assets
        .0
        .insert(AssetKey::Uri(uri(811)), png([2, 2, 2, 255]));
    let mut nodes = generic::nodes_with_assets(&dom, &[rig], &assets, bundled()).unwrap();
    assert_eq!(slots(&mut nodes, "UpperTorso"), vec!["UpperTorso"]);
    assert!(objects_named(&mut nodes, "Video").is_empty());
    let tree = fbx_to_tree(&writer::write(&nodes), &BTreeMap::new(), "unused").unwrap();
    assert!(tree.files().is_empty());
    assert_same(&dom, rig, &tree);
}

/// Every file under a folder, by its path, to say what Blender wrote.
fn files_under(folder: &std::path::Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push(path.display().to_string());
        }
    }
    found
}
