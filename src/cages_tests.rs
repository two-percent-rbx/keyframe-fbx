//! Layered clothing's cages, slice 8 of `docs/mapping.md`: a `WrapTarget`
//! on a body part, a `WrapLayer` on a skinned accessory and a
//! `WrapDeformer` on a part, each cage a mesh of its file, and back,
//! unchanged, edited and moved.

use super::{
    AssetKey, Assets, Tree, assets_needed, compare_models, fbx_to_tree,
    generated_tests::{Capture, warnings_about},
    generic,
    lights_tests::turned,
    mesh, mesh_file,
    parts_tests::{as_read, through_blender_with},
    reader, scene,
    skins_tests::{BoneOf, skinned_box},
    takes_tests::{ON_FRAME_10, through_blender_takes},
    tree::read_tree,
    tree_tests::{
        bundled, child, differences, instance_named, model_named, name_of, properties_of, property,
        section, through_blender,
    },
    tree_to_fbx,
    writer::{self, Node, Value},
};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Content, Enum, Matrix3, Ref, Variant, Vector3},
};
use std::collections::BTreeMap;

const TORSO: &str = "rbxassetid://601";
const JACKET: &str = "rbxassetid://602";
const BODY_CAGE: &str = "rbxassetid://603";
const INNER: &str = "rbxassetid://604";
const OUTER: &str = "rbxassetid://605";
const CAPE_CAGE: &str = "rbxassetid://606";

/// The torso's `Size` against its `InitialSize`.
const TORSO_SCALE: [f32; 3] = [1.25, 0.75, 1.25];

const NEAR: [f32; 3] = [0.0; 3];
const FAR: [f32; 3] = [5000.0, 50.0, 3500.0];

fn at(position: [f32; 3]) -> CFrame {
    CFrame::new(
        Vector3::new(position[0], position[1], position[2]),
        Matrix3::identity(),
    )
}

/// A box from `centre` less `half` to `centre` plus `half` as a mesh file,
/// each face's corners with UVs of their own, moved along U by `shift`.
fn box_mesh(centre: [f64; 3], half: [f64; 3], shift: f64) -> Vec<u8> {
    let faces: [[[f64; 3]; 4]; 6] = [
        [[1., -1., -1.], [1., 1., -1.], [1., 1., 1.], [1., -1., 1.]],
        [
            [-1., -1., 1.],
            [-1., 1., 1.],
            [-1., 1., -1.],
            [-1., -1., -1.],
        ],
        [[-1., 1., -1.], [-1., 1., 1.], [1., 1., 1.], [1., 1., -1.]],
        [
            [-1., -1., 1.],
            [-1., -1., -1.],
            [1., -1., -1.],
            [1., -1., 1.],
        ],
        [[-1., -1., 1.], [1., -1., 1.], [1., 1., 1.], [-1., 1., 1.]],
        [
            [1., -1., -1.],
            [-1., -1., -1.],
            [-1., 1., -1.],
            [1., 1., -1.],
        ],
    ];
    let mut triangles = Vec::new();
    for (at, face) in faces.iter().enumerate() {
        let corners = face.map(|signs| mesh::Corner {
            position: [0, 1, 2].map(|axis| centre[axis] + signs[axis] * half[axis]),
            normal: None,
            uv: [
                shift + (at as f64 + (signs[0] + signs[2] + 2.0) / 4.0) / 6.0,
                (signs[1] + 1.0) / 2.0,
            ],
            colour: [1.0; 4],
        });
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            triangles.push([corners[a], corners[b], corners[c]]);
        }
    }
    mesh::write(&triangles)
}

/// A body of a root part and an upper torso on its waist, the torso with a
/// `WrapTarget`; a jacket, an `Accessory` whose skinned `Handle` has a
/// `WrapLayer`; and a cape, a `Part` with a `WrapDeformer`: all at `at`.
fn caged(at_place: [f32; 3]) -> (WeakDom, Ref, Assets) {
    caged_without(at_place, &[])
}

/// [`caged`], the caller having no file for the URIs `missing`.
fn caged_without(at_place: [f32; 3], missing: &[&str]) -> (WeakDom, Ref, Assets) {
    let place = |x: f32, y: f32, z: f32| [at_place[0] + x, at_place[1] + y, at_place[2] + z];
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Avatar"),
    );
    let root = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("HumanoidRootPart")
            .with_property("CFrame", at(place(0.0, 3.0, 0.0)))
            .with_property("Size", Vector3::new(2.0, 2.0, 1.0)),
    );
    let mesh_part = |name: &str, cframe: CFrame, size: Vector3, uri: &str| {
        InstanceBuilder::new("MeshPart")
            .with_name(name)
            .with_property("CFrame", cframe)
            .with_property("Size", size)
            .with_property("InitialSize", size)
            .with_property("MeshContent", Content::from_uri(uri))
    };
    // The torso scaled from its mesh's size, as Roblox's body scaling
    // leaves it, by TORSO_SCALE.
    let torso = dom.insert(
        model,
        mesh_part(
            "UpperTorso",
            turned(place(0.0, 3.6, 0.0), 10.0),
            Vector3::new(2.5, 0.6, 1.25),
            TORSO,
        )
        .with_property("InitialSize", Vector3::new(2.0, 0.8, 1.0)),
    );
    dom.insert(
        torso,
        InstanceBuilder::new("Motor6D")
            .with_name("Waist")
            .with_property("Part0", root)
            .with_property("Part1", torso)
            .with_property("C0", at([0.0, 0.6, 0.0]))
            .with_property("C1", turned([0.0; 3], -10.0)),
    );
    dom.insert(
        torso,
        InstanceBuilder::new("WrapTarget")
            .with_name("BodyCage")
            .with_property("CageMeshContent", Content::from_uri(BODY_CAGE))
            .with_property("CageOrigin", turned([0.0, 0.05, 0.02], 3.0))
            .with_property("ImportOrigin", at([0.1, 0.2, 0.3]))
            .with_property("Stiffness", 0.25f32),
    );
    let jacket = dom.insert(model, InstanceBuilder::new("Accessory").with_name("Jacket"));
    let handle = dom.insert(
        jacket,
        mesh_part(
            "Handle",
            turned(place(0.0, 3.65, 0.0), 10.0),
            Vector3::new(2.2, 1.0, 1.2),
            JACKET,
        )
        .with_property("HasSkinnedMesh", true),
    );
    dom.insert(
        handle,
        InstanceBuilder::new("WrapLayer")
            .with_name("JacketWrap")
            .with_property("ReferenceMeshContent", Content::from_uri(INNER))
            .with_property("CageMeshContent", Content::from_uri(OUTER))
            .with_property("ReferenceOrigin", turned([0.01, -0.02, 0.03], -2.0))
            .with_property("CageOrigin", turned([0.02, 0.01, -0.04], 4.0))
            .with_property("ImportOrigin", at([0.0, -1.5, 0.25]))
            .with_property("BindOffset", at([0.0, 0.1, 0.0]))
            .with_property("Order", 2i32)
            .with_property("Puffiness", 1.5f32)
            .with_property("ShrinkFactor", 0.1f32)
            .with_property("AutoSkin", Enum::from_u32(1)),
    );
    let cape = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Cape")
            .with_property("CFrame", turned(place(0.0, 3.5, 0.7), 5.0))
            .with_property("Size", Vector3::new(2.0, 1.5, 0.2)),
    );
    dom.insert(
        cape,
        InstanceBuilder::new("WrapDeformer")
            .with_name("CapeDeformer")
            .with_property("CageMeshContent", Content::from_uri(CAPE_CAGE))
            .with_property("CageOrigin", at([0.0, 0.0, 0.05])),
    );
    dom.get_by_ref_mut(model)
        .unwrap()
        .properties
        .insert("PrimaryPart".into(), Variant::Ref(root));
    let (dom, model) = as_read(&dom, model);
    let (dom, model) = as_read(&dom, model);

    let jacket_bones = [
        BoneOf {
            name: "JacketRoot",
            parent: None,
            position: [0.0, 0.0, 0.0],
            degrees: 0.0,
        },
        BoneOf {
            name: "Sleeve",
            parent: Some(0),
            position: [0.6, 0.1, 0.0],
            degrees: 15.0,
        },
    ];
    let files = [
        (TORSO, box_mesh([0.0; 3], [1.0, 0.4, 0.5], 0.0)),
        (
            JACKET,
            skinned_box([1.1, 0.5, 0.6], &jacket_bones, |position| {
                if position[0] > 0.0 {
                    [(0, 102), (1, 153), (0, 0), (0, 0)]
                } else {
                    [(0, 255), (0, 0), (0, 0), (0, 0)]
                }
            }),
        ),
        (
            BODY_CAGE,
            box_mesh([0.02, 0.03, -0.01], [1.05, 0.45, 0.55], 0.0),
        ),
        (
            INNER,
            box_mesh([0.011, 0.05, 0.007], [1.13, 0.53, 0.63], 0.0),
        ),
        // The jacket's outer cage is skinned, as a new file of it can't be.
        (
            OUTER,
            skinned_box([1.2, 0.6, 0.7], &jacket_bones[..1], |_| {
                [(0, 255), (0, 0), (0, 0), (0, 0)]
            }),
        ),
        (
            CAPE_CAGE,
            box_mesh([0.0, -0.1, 0.03], [1.1, 0.8, 0.15], 0.5),
        ),
    ];
    let mut assets = Assets::new();
    for (uri, bytes) in files {
        if !missing.contains(&uri) {
            assets.0.insert(AssetKey::Uri(uri.to_owned()), bytes);
        }
    }
    (dom, model, assets)
}

/// A content property's URI.
fn uri_of(dom: &WeakDom, instance: Ref, name: &str) -> String {
    match dom
        .get_by_ref(instance)
        .unwrap()
        .properties
        .get(&name.into())
    {
        Some(Variant::Content(content)) => content.as_uri().unwrap_or_default().to_owned(),
        other => panic!("{name} is {other:?}"),
    }
}

/// The path of each wrap and part with a file, under the model.
const HOLDERS: [&[&str]; 5] = [
    &["UpperTorso"],
    &["UpperTorso", "BodyCage"],
    &["Jacket", "Handle"],
    &["Jacket", "Handle", "JacketWrap"],
    &["Cape", "CapeDeformer"],
];

/// Each file the model has, by its holder and property, and its URI.
const FILES: [(&str, &str); 6] = [
    ("BodyCage.CageMeshContent", BODY_CAGE),
    ("CapeDeformer.CageMeshContent", CAPE_CAGE),
    ("Handle.MeshContent", JACKET),
    ("JacketWrap.CageMeshContent", OUTER),
    ("JacketWrap.ReferenceMeshContent", INNER),
    ("UpperTorso.MeshContent", TORSO),
];

/// That a cage's file holds the given file's faces, each corner at its
/// place exactly and with its UV.
fn assert_same_cage(bytes: &[u8], given: &[u8], label: &str) {
    assert!(bytes.starts_with(b"version 2.00\n"), "{label}");
    let read = mesh_file::read(bytes).unwrap();
    let given = mesh_file::read(given).unwrap();
    assert_eq!(read.faces.len(), given.faces.len(), "{label}");
    assert_eq!(read.positions.len(), given.positions.len(), "{label}");
    for (face, given_face) in read.faces.iter().zip(&given.faces) {
        for (&vertex, &given_vertex) in face.iter().zip(given_face) {
            assert_eq!(
                read.positions[vertex as usize], given.positions[given_vertex as usize],
                "{label}"
            );
            let [u, v] = read.uvs[vertex as usize];
            let [given_u, given_v] = given.uvs[given_vertex as usize];
            assert!(
                (u - given_u).abs() <= 1e-7 && (v - given_v).abs() <= 1e-7,
                "{label}: {u} {v} against {given_u} {given_v}"
            );
        }
    }
}

/// That the tree's files are each part's mesh and each wrap's cages,
/// unchanged but for those `changed` names (`JacketWrap.CageMeshContent`),
/// an unchanged cage's file holding its given file's faces; and, each URI
/// put back where a file is unchanged, that the tree is `expected`, but for
/// the paths under the model that `also` starts.
fn assert_caged(
    expected: &WeakDom,
    root: Ref,
    assets: &Assets,
    mut tree: Tree,
    changed: &[&str],
    also: &[&str],
) {
    let tree_root = tree.roots()[0];
    let mut fills = Vec::new();
    let mut labels = Vec::new();
    for file in tree.files() {
        let instance = tree.dom().get_by_ref(file.instance).unwrap();
        let label = format!("{}.{}", instance.name, file.property);
        let path: &[&str] = HOLDERS
            .iter()
            .copied()
            .find(|path| *path.last().unwrap() == instance.name)
            .unwrap_or_else(|| panic!("{label} is no file of the model"));
        let was = child(expected, root, path);
        let uri = uri_of(expected, was, &file.property);
        assert_eq!(file.previous.as_deref(), Some(uri.as_str()), "{label}");
        assert_eq!(
            instance.properties.get(&file.property.as_str().into()),
            Some(&Variant::Content(Content::none())),
            "{label}"
        );
        assert_eq!(
            file.is_unchanged,
            !changed.contains(&label.as_str()),
            "{label}"
        );
        let given = &assets.0[&AssetKey::Uri(uri.clone())];
        if file.property != "MeshContent" && file.is_unchanged {
            assert_same_cage(&file.bytes, given, &label);
        }
        if instance.name == "Handle" {
            assert!(file.bytes.starts_with(b"version 4.00\n"), "{label}");
            assert!(mesh_file::read(&file.bytes).unwrap().skin.is_some());
        }
        if file.is_unchanged {
            fills.push((file.instance, file.property.clone(), uri));
        }
        labels.push(label);
    }
    labels.sort();
    let expected_labels: Vec<String> = FILES
        .iter()
        .filter(|(_, uri)| assets.0.contains_key(&AssetKey::Uri((*uri).to_owned())))
        .map(|(label, _)| (*label).to_owned())
        .collect();
    assert_eq!(labels, expected_labels);
    for (instance, property, uri) in fills {
        tree.set_content(instance, &property, &uri);
    }
    let found: Vec<String> = differences(expected, root, tree.dom(), tree_root)
        .into_iter()
        .filter(|difference| {
            !also
                .iter()
                .any(|path| difference.starts_with(&format!("/Avatar/{path}")))
        })
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
    if changed.is_empty() && also.is_empty() {
        let comparison = compare_models(expected, root, tree.dom(), tree_root);
        assert!(
            comparison.differences.is_empty(),
            "{:#?}",
            comparison.differences
        );
    }
}

#[test]
fn a_caged_body_comes_back_as_it_went_in() {
    for place in [NEAR, FAR] {
        let (dom, model, assets) = caged(place);
        let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
        // Roblox's importer takes `_InnerCage` and `_OuterCage` as cages,
        // and a WrapDeformer's `_Cage` as a mesh like any other; each file's
        // node is its cage's mesh.
        let mesh_nodes = super::fbx_mesh_nodes(&fbx).unwrap();
        for node in &mesh_nodes {
            let is_cage = node.name.ends_with("_InnerCage") || node.name.ends_with("_OuterCage");
            assert_eq!(node.is_cage, is_cage, "{}", node.name);
        }
        assert!(mesh_nodes.iter().any(|node| node.is_cage));
        let mut tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        for file in tree.files() {
            let suffix = match file.property.as_str() {
                "ReferenceMeshContent" => "_InnerCage",
                "CageMeshContent"
                    if tree.dom().get_by_ref(file.instance).unwrap().class == "WrapDeformer" =>
                {
                    "_Cage"
                }
                "CageMeshContent" => "_OuterCage",
                _ => continue,
            };
            assert!(
                file.node.ends_with(suffix),
                "{} {}",
                file.node,
                file.property
            );
            assert!(mesh_nodes.iter().any(|node| node.name == file.node));
        }
        let files: Vec<(String, Vec<u8>)> = tree
            .files()
            .iter()
            .map(|file| (file.name.clone(), file.bytes.clone()))
            .collect();
        let fills: Vec<(Ref, String, String)> = tree
            .files()
            .iter()
            .map(|file| {
                (
                    file.instance,
                    file.property.clone(),
                    file.previous.clone().unwrap(),
                )
            })
            .collect();
        for (instance, property, uri) in fills {
            tree.set_content(instance, &property, &uri);
        }
        // The tree that came back writes the same FBX, and that FBX the
        // same files.
        let again = tree_to_fbx(tree.dom(), tree.roots(), &assets).unwrap();
        assert!(again == fbx, "{place:?}: the FBX written again differs");
        let tree_again = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
        let files_again: Vec<(String, Vec<u8>)> = tree_again
            .files()
            .iter()
            .map(|file| (file.name.clone(), file.bytes.clone()))
            .collect();
        assert!(files_again == files, "{place:?}: the files differ");
        assert_caged(
            &dom,
            model,
            &assets,
            fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap(),
            &[],
            &[],
        );
    }
}

/// Each node's custom property `name` as text, by the node's name.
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

/// A model node's `Properties70` entry's three numbers.
fn numbers(node: &mut Node, name: &str) -> [f64; 3] {
    let values = &property(node, name).props[4..7];
    std::array::from_fn(|at| match values[at] {
        Value::F64(value) => value,
        ref other => panic!("{name} holds {other:?}"),
    })
}

#[test]
fn each_cage_is_a_mesh_under_its_wrap_at_its_origin() {
    let (dom, model, assets) = caged(NEAR);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();

    // Named as Roblox's importer names cages, each the property it is.
    let cages = settings(&fbx, super::cages::CAGE);
    let expected: BTreeMap<String, String> = [
        ("UpperTorso_OuterCage", "CageMeshContent"),
        ("Handle_InnerCage", "ReferenceMeshContent"),
        ("Handle_OuterCage", "CageMeshContent"),
        ("Cape_Cage", "CageMeshContent"),
    ]
    .iter()
    .map(|(name, property)| ((*name).to_owned(), (*property).to_owned()))
    .collect();
    assert_eq!(cages, expected);
    // Containers, with no instance of their own.
    let classes = settings(&fbx, generic::CLASS);
    for name in expected.keys() {
        assert_eq!(classes[name], "", "{name}");
    }
    // The wraps hold their cages' URIs, their properties left empty.
    let ids = settings(&fbx, generic::IDS);
    assert_eq!(ids["BodyCage"], format!("CageMeshContent;{BODY_CAGE}"));
    assert_eq!(
        ids["JacketWrap"],
        format!("ReferenceMeshContent;{INNER},CageMeshContent;{OUTER}")
    );
    assert_eq!(ids["CapeDeformer"], format!("CageMeshContent;{CAPE_CAGE}"));
    assert_eq!(settings(&fbx, "CageMeshContent")["JacketWrap"], "");
    assert_eq!(settings(&fbx, "ReferenceMeshContent")["JacketWrap"], "");
    // What a new file of the skinned outer cage would lose.
    let loses = settings(&fbx, super::cages::CAGE_LOSES);
    assert_eq!(loses.len(), 1);
    assert_eq!(loses["Handle_OuterCage"], "skin");

    let nodes = reader::read(&fbx).unwrap();
    let objects = scene::read_objects(&nodes).unwrap().objects;
    let parent = |name: &str| {
        let object = objects.iter().find(|object| object.name == name).unwrap();
        objects[object.parent.unwrap()].name.clone()
    };
    assert_eq!(parent("UpperTorso_OuterCage"), "BodyCage");
    assert_eq!(parent("Handle_InnerCage"), "JacketWrap");
    assert_eq!(parent("Handle_OuterCage"), "JacketWrap");
    assert_eq!(parent("Cape_Cage"), "CapeDeformer");
    assert_eq!(parent("JacketWrap"), "Handle");

    // At its origin on its wrap's node, which is at its part.
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    for (name, wrap, origin) in [
        (
            "UpperTorso_OuterCage",
            "BodyCage",
            turned([0.0, 0.05, 0.02], 3.0),
        ),
        (
            "Handle_InnerCage",
            "JacketWrap",
            turned([0.01, -0.02, 0.03], -2.0),
        ),
        (
            "Handle_OuterCage",
            "JacketWrap",
            turned([0.02, 0.01, -0.04], 4.0),
        ),
        ("Cape_Cage", "CapeDeformer", at([0.0, 0.0, 0.05])),
    ] {
        let node = model_named(&mut nodes, name);
        // Not hidden, as Blender would export a hidden one's stale place.
        assert!(
            !properties_of(node)
                .iter()
                .any(|p| matches!(&p.props[0], Value::String(bytes) if bytes == b"Visibility")),
            "{name}"
        );
        // Blender's object axes: Roblox's (x, y, z) is its (-x, z, y).
        let translation = numbers(node, "Lcl Translation");
        let [x, y, z] = [origin.position.x, origin.position.y, origin.position.z].map(f64::from);
        for (found, expected) in translation.iter().zip([-x, z, y]) {
            assert!((found - expected).abs() < 1e-6, "{name}: {translation:?}");
        }
        // Not scaled itself: its wrap is.
        let scaling = numbers(node, "Lcl Scaling");
        assert_eq!(scaling, [1.0; 3], "{name}");
        let wrap = model_named(&mut nodes, wrap);
        // Scaled with its part, along the part's axes in Blender's.
        let [x, y, z] = if name == "UpperTorso_OuterCage" {
            TORSO_SCALE.map(f64::from)
        } else {
            [1.0; 3]
        };
        let scaling = numbers(wrap, "Lcl Scaling");
        for (found, expected) in scaling.iter().zip([x, z, y]) {
            assert!(
                (found - expected).abs() < 1e-6,
                "{name}'s wrap: {scaling:?}"
            );
        }
        for (label, values) in [
            ("translation", numbers(wrap, "Lcl Translation")),
            ("rotation", numbers(wrap, "Lcl Rotation")),
        ] {
            assert!(
                values.iter().all(|value| value.abs() < 1e-9),
                "{name}'s wrap's {label}: {values:?}"
            );
        }
    }

    // The cages' meshes are asked for, each by its wrap.
    let requests = assets_needed(&dom, &[model]);
    let dom = &dom;
    let users: Vec<(String, String, String)> = requests
        .iter()
        .flat_map(|request| {
            let AssetKey::Uri(uri) = &request.key else {
                panic!("a mesh by its URI")
            };
            request.users.iter().map(move |(user, property)| {
                (
                    uri.clone(),
                    dom.get_by_ref(*user).unwrap().name.clone(),
                    property.clone(),
                )
            })
        })
        .collect();
    let expected_users: Vec<(String, String, String)> = [
        (TORSO, "UpperTorso", "MeshContent"),
        (BODY_CAGE, "BodyCage", "CageMeshContent"),
        (JACKET, "Handle", "MeshContent"),
        (INNER, "JacketWrap", "ReferenceMeshContent"),
        (OUTER, "JacketWrap", "CageMeshContent"),
        (CAPE_CAGE, "CapeDeformer", "CageMeshContent"),
    ]
    .iter()
    .map(|(uri, user, property)| {
        (
            (*uri).to_owned(),
            (*user).to_owned(),
            (*property).to_owned(),
        )
    })
    .collect();
    assert_eq!(users, expected_users);
}

/// The FBX's nodes, edited, read as a tree.
fn edited(dom: &WeakDom, root: Ref, assets: &Assets, edit: impl FnOnce(&mut Vec<Node>)) -> Tree {
    let mut nodes = generic::nodes_with_assets(dom, &[root], assets, bundled()).unwrap();
    edit(&mut nodes);
    read_tree(
        &writer::write(&nodes),
        &BTreeMap::new(),
        "unused",
        bundled(),
    )
    .unwrap()
}

/// The `Geometry` named `name`'s array `array`: `Vertices`, or `UV` of its
/// UVs.
fn geometry_array<'a>(nodes: &'a mut [Node], name: &str, array: &str) -> &'a mut Vec<f64> {
    let geometry = section(nodes, "Objects")
        .iter_mut()
        .find(|node| node.name == "Geometry" && name_of(node) == name)
        .unwrap_or_else(|| panic!("a geometry named {name}"));
    let element = if array == "Vertices" {
        geometry
    } else {
        geometry
            .children
            .iter_mut()
            .find(|child| child.name == "LayerElementUV")
            .unwrap()
    };
    let Value::F64Array(values) = &mut element
        .children
        .iter_mut()
        .find(|child| child.name == array)
        .unwrap()
        .props[0]
    else {
        panic!("{array} is doubles")
    };
    values
}

fn largest_x(bytes: &[u8]) -> f32 {
    let file = mesh_file::read(bytes).unwrap();
    file.positions
        .iter()
        .fold(f32::NEG_INFINITY, |largest, position| {
            largest.max(position[0])
        })
}

#[test]
fn a_cage_edited_comes_back_as_a_new_file() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model, assets) = caged(NEAR);
    // A point of the jacket's outer cage moved along Roblox's X, which is
    // Blender's -X, and a UV of the body's cage moved.
    let tree = edited(&dom, model, &assets, |nodes| {
        for value in geometry_array(nodes, "Handle_OuterCage", "Vertices")
            .iter_mut()
            .step_by(3)
        {
            if *value < -1.0 {
                *value -= 0.25;
                break;
            }
        }
        geometry_array(nodes, "UpperTorso_OuterCage", "UV")[0] += 0.125;
    });
    let outer = tree
        .files()
        .iter()
        .find(|file| file.previous.as_deref() == Some(OUTER))
        .unwrap();
    assert!((largest_x(&outer.bytes) - 1.45).abs() < 1e-6);
    assert!(outer.bytes.starts_with(b"version 2.00\n"));
    let skin =
        warnings_about("JacketWrap's CageMeshContent is a new mesh, which can't hold the skin");
    assert_eq!(skin.len(), 1, "{skin:?}");
    let uvs = warnings_about("BodyCage's CageMeshContent has other points or UVs");
    assert_eq!(uvs.len(), 1, "{uvs:?}");
    // The jacket's point moved keeps the points and UVs it had.
    assert!(warnings_about("JacketWrap's CageMeshContent has other points").is_empty());
    assert_caged(
        &dom,
        model,
        &assets,
        tree,
        &["JacketWrap.CageMeshContent", "BodyCage.CageMeshContent"],
        &["Jacket/Handle/JacketWrap", "UpperTorso/BodyCage"],
    );
}

#[test]
fn a_cage_on_a_scaled_part_is_edited_at_its_scale() {
    let (dom, model, assets) = caged(FAR);
    // A point of the body's cage moved a quarter along its mesh's X, which
    // is Roblox's X, scaled with the part, in Blender's -X.
    let tree = edited(&dom, model, &assets, |nodes| {
        for value in geometry_array(nodes, "UpperTorso_OuterCage", "Vertices")
            .iter_mut()
            .step_by(3)
        {
            if *value < -1.0 {
                *value -= 0.25;
                break;
            }
        }
    });
    let body = tree
        .files()
        .iter()
        .find(|file| file.previous.as_deref() == Some(BODY_CAGE))
        .unwrap();
    assert!(!body.is_unchanged);
    assert_moved_once(&body.bytes, &assets, 0.25);
    assert_caged(
        &dom,
        model,
        &assets,
        tree,
        &["BodyCage.CageMeshContent"],
        &["UpperTorso/BodyCage"],
    );
}

/// That the body's cage file is its given file with the one point that
/// was farthest along X moved `by` along it.
fn assert_moved_once(bytes: &[u8], assets: &Assets, by: f32) {
    let read = mesh_file::read(bytes).unwrap();
    let given = mesh_file::read(&assets.0[&AssetKey::Uri(BODY_CAGE.to_owned())]).unwrap();
    assert!(
        (largest_x(bytes) - 1.07 - by).abs() < 1e-5,
        "{}",
        largest_x(bytes)
    );
    let mut moved = 0;
    for (face, given_face) in read.faces.iter().zip(&given.faces) {
        for (&vertex, &given_vertex) in face.iter().zip(given_face) {
            let [a, b] = [
                read.positions[vertex as usize],
                given.positions[given_vertex as usize],
            ];
            if a != b {
                assert!(
                    (a[0] - b[0] - by).abs() < 1e-5 && a[1] == b[1] && a[2] == b[2],
                    "{a:?} against {b:?}"
                );
                moved += 1;
            }
        }
    }
    // The one point's corners in the faces that hold it.
    assert!((1..=6).contains(&moved), "{moved}");
}

fn cframe_of(dom: &WeakDom, root: Ref, path: &[&str], name: &str) -> CFrame {
    match dom
        .get_by_ref(child(dom, root, path))
        .unwrap()
        .properties
        .get(&name.into())
    {
        Some(Variant::CFrame(cframe)) => *cframe,
        other => panic!("{name} is {other:?}"),
    }
}

#[test]
fn a_cage_moved_or_turned_changes_its_origin_component_by_component() {
    for place in [NEAR, FAR] {
        let (dom, model, assets) = caged(place);
        let tree = edited(&dom, model, &assets, |nodes| {
            // The body's cage a quarter stud up its part's Y, Blender's Z.
            let node = model_named(nodes, "UpperTorso_OuterCage");
            let Value::F64(z) = property(node, "Lcl Translation").props[6] else {
                panic!("a double")
            };
            property(node, "Lcl Translation").props[6] = Value::F64(z + 0.25);
            // The jacket's inner cage turned 20 degrees about Blender's Z.
            let node = model_named(nodes, "Handle_InnerCage");
            let Value::F64(turn) = property(node, "Lcl Rotation").props[6] else {
                panic!("a double")
            };
            property(node, "Lcl Rotation").props[6] = Value::F64(turn + 20.0);
        });
        let root = tree.roots()[0];
        let was = cframe_of(&dom, model, &["UpperTorso", "BodyCage"], "CageOrigin");
        let now = cframe_of(tree.dom(), root, &["UpperTorso", "BodyCage"], "CageOrigin");
        assert_eq!(now.position.x, was.position.x, "{place:?}");
        assert_eq!(now.position.z, was.position.z, "{place:?}");
        assert!(
            (now.position.y - was.position.y - 0.25).abs() < 0.002,
            "{place:?}: {now:?}"
        );
        assert_eq!(now.orientation, was.orientation, "{place:?}");

        let path = ["Jacket", "Handle", "JacketWrap"];
        let was = cframe_of(&dom, model, &path, "ReferenceOrigin");
        let now = cframe_of(tree.dom(), root, &path, "ReferenceOrigin");
        assert_eq!(now.position, was.position, "{place:?}");
        // Turned about Roblox's Y by 20 degrees more, one way or the other.
        let angle =
            |cframe: &CFrame| f64::from(cframe.orientation.x.z.atan2(cframe.orientation.x.x));
        let turned_by = (angle(&now) - angle(&was)).to_degrees().abs();
        assert!((turned_by - 20.0).abs() < 0.01, "{place:?}: {turned_by}");
        // The wrap's other origin stays.
        assert_eq!(
            cframe_of(tree.dom(), root, &path, "CageOrigin"),
            cframe_of(&dom, model, &path, "CageOrigin"),
            "{place:?}"
        );
        // A cage moved is no new mesh.
        assert_caged(
            &dom,
            model,
            &assets,
            tree,
            &[],
            &["UpperTorso/BodyCage", "Jacket/Handle/JacketWrap"],
        );
    }
}

/// Scales of a part along Blender's object axes: uniform, along X, and
/// along Z, which is Roblox's Y, about which the body's cage's origin
/// turns, so that along X its cage is sheared in the world.
const PART_SCALES: [[f64; 3]; 3] = [[1.2; 3], [1.5, 1.0, 1.0], [1.0, 1.0, 1.5]];

/// The mesh node named `name`, not a bone of its name.
fn mesh_named<'a>(nodes: &'a mut [Node], name: &str) -> &'a mut Node {
    section(nodes, "Objects")
        .iter_mut()
        .find(|node| {
            node.name == "Model"
                && name_of(node) == name
                && matches!(node.props.get(2), Some(Value::String(kind)) if kind == b"Mesh")
        })
        .unwrap_or_else(|| panic!("a mesh named {name}"))
}

/// That the torso and the cape came back scaled by `scale` along
/// Blender's object axes, as their `Size`s, and nothing else changed:
/// every file unchanged and every origin as it was.
fn assert_parts_scaled(
    expected: &WeakDom,
    root: Ref,
    assets: &Assets,
    tree: Tree,
    scale: [f64; 3],
    label: &str,
) {
    let size_of = |dom: &WeakDom, root: Ref, name: &str| match dom
        .get_by_ref(child(dom, root, &[name]))
        .unwrap()
        .properties
        .get(&"Size".into())
    {
        Some(Variant::Vector3(size)) => [size.x, size.y, size.z].map(f64::from),
        other => panic!("{name}'s Size is {other:?}"),
    };
    for name in ["UpperTorso", "Cape"] {
        let was = size_of(expected, root, name);
        let now = size_of(tree.dom(), tree.roots()[0], name);
        for (axis, by) in [scale[0], scale[2], scale[1]].into_iter().enumerate() {
            assert!(
                (now[axis] - was[axis] * by).abs() < 1e-4,
                "{label}: {name}'s Size {now:?} against {was:?}"
            );
        }
    }
    assert_caged(
        expected,
        root,
        assets,
        tree,
        &[],
        &["UpperTorso.Size", "Cape.Size"],
    );
}

#[test]
fn a_part_scaled_keeps_its_cages_files_and_origins() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    for place in [NEAR, FAR] {
        for scale in PART_SCALES {
            let (dom, model, assets) = caged(place);
            let tree = edited(&dom, model, &assets, |nodes| {
                for name in ["UpperTorso", "Cape"] {
                    let node = mesh_named(nodes, name);
                    for (at, value) in scale.into_iter().enumerate() {
                        property(node, "Lcl Scaling").props[4 + at] = Value::F64(value);
                    }
                }
            });
            assert_parts_scaled(
                &dom,
                model,
                &assets,
                tree,
                scale,
                &format!("{place:?} {scale:?}"),
            );
        }
    }
    // The cape, a Part, has no InitialSize to keep its cage's scale by.
    let cape = warnings_about("Cape is scaled in Blender, and CapeDeformer's cages with it");
    assert!(!cape.is_empty());
    assert!(warnings_about("UpperTorso is scaled in Blender").is_empty());
    // A part scaled is no scale of its wraps' own.
    for wrap in ["BodyCage", "CapeDeformer"] {
        assert!(
            warnings_about(&format!("{wrap}'s empty is scaled")).is_empty(),
            "{wrap}"
        );
    }
}

#[test]
fn a_wraps_own_scale_is_dropped_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    for place in [NEAR, FAR] {
        let (dom, model, assets) = caged(place);
        let tree = edited(&dom, model, &assets, |nodes| {
            let node = model_named(nodes, "JacketWrap");
            for at in 4..7 {
                let Value::F64(value) = property(node, "Lcl Scaling").props[at] else {
                    panic!("a double")
                };
                property(node, "Lcl Scaling").props[at] = Value::F64(value * 1.1);
            }
        });
        // Its cages come back as they were: files unchanged, origins exact.
        assert_caged(&dom, model, &assets, tree, &[], &[]);
    }
    let warned = warnings_about("JacketWrap's empty is scaled in Blender, which is dropped");
    assert_eq!(warned.len(), 2, "{warned:?}");
}

#[test]
fn a_wrap_with_children_has_its_cages_written_unscaled() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model, assets) = caged(FAR);
    let mut dom = dom;
    let wrap = child(&dom, model, &["UpperTorso", "BodyCage"]);
    dom.insert(wrap, InstanceBuilder::new("Folder").with_name("Notes"));
    let (dom, model) = as_read(&dom, model);
    let mut nodes = generic::nodes_with_assets(&dom, &[model], &assets, bundled()).unwrap();
    let warned = warnings_about(
        "BodyCage has children of its own, so its cages are written at their files' size, not \
         scaled with UpperTorso",
    );
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(
        numbers(model_named(&mut nodes, "BodyCage"), "Lcl Scaling"),
        [1.0; 3]
    );
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    assert_caged(&dom, model, &assets, tree, &[], &[]);
}

#[test]
fn a_cage_whose_file_wasnt_given_keeps_its_uri() {
    let (dom, model, assets) = caged_without(NEAR, &[INNER]);
    let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
    assert!(!settings(&fbx, super::cages::CAGE).contains_key("Handle_InnerCage"));
    let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
    let wrap = instance_named(
        tree.dom(),
        child(tree.dom(), tree.roots()[0], &["Jacket", "Handle"]),
        "JacketWrap",
    );
    assert_eq!(
        wrap.properties.get(&"ReferenceMeshContent".into()),
        Some(&Variant::Content(Content::from_uri(INNER)))
    );
    assert_caged(&dom, model, &assets, tree, &[], &[]);
}

fn model_id(nodes: &mut [Node], name: &str) -> i64 {
    let Value::I64(id) = model_named(nodes, name).props[0] else {
        panic!("a model's id is an i64")
    };
    id
}

#[test]
fn a_cage_moved_off_its_wrap_is_left_out_with_a_warning() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let (dom, model, assets) = caged(NEAR);
    // The jacket's outer cage hung from the model, which has no cages.
    let tree = edited(&dom, model, &assets, |nodes| {
        let cage = model_id(nodes, "Handle_OuterCage");
        let avatar = model_id(nodes, "Avatar");
        let connection = section(nodes, "Connections")
            .iter_mut()
            .find(|node| matches!(node.props.get(1), Some(Value::I64(child)) if *child == cage))
            .unwrap();
        connection.props[2] = Value::I64(avatar);
    });
    let left_out = warnings_about(
        "Handle_OuterCage is the cage CageMeshContent of Avatar, a Model, which has no such cage",
    );
    assert_eq!(left_out.len(), 1, "{left_out:?}");
    let gone = warnings_about("JacketWrap's CageMeshContent has no cage mesh under it any more");
    assert_eq!(gone.len(), 1, "{gone:?}");
    let root = tree.roots()[0];
    let wrap = child(tree.dom(), root, &["Jacket", "Handle", "JacketWrap"]);
    assert_eq!(uri_of(tree.dom(), wrap, "CageMeshContent"), "");
    assert!(
        !tree
            .files()
            .iter()
            .any(|file| file.previous.as_deref() == Some(OUTER))
    );
}

/// Moves a point of the jacket's outer cage along Blender's -X, Roblox's
/// +X, by a quarter stud.
const CAGE_EDITED: &str = r#"
cage = bpy.data.objects["Handle_OuterCage"]
assert cage.type == "MESH", cage.type
vertex = min(cage.data.vertices, key=lambda vertex: vertex.co.x)
vertex.co.x -= 0.25
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_caged_body_comes_back_through_blender() {
    for place in [NEAR, FAR] {
        let (dom, model, assets) = caged(place);
        let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
        for (what, again) in [
            ("default export", through_blender(&fbx)),
            (
                "default export on frame 10",
                through_blender_with(&fbx, ON_FRAME_10),
            ),
            ("Fixture's export", through_blender_takes(&fbx, "")),
            (
                "Fixture's export on frame 10",
                through_blender_takes(&fbx, ON_FRAME_10),
            ),
        ] {
            println!("{place:?} {what}");
            let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
            assert_caged(&dom, model, &assets, tree, &[], &[]);
            if what == "default export" {
                let twice = through_blender(&again);
                let tree = fbx_to_tree(&twice, &BTreeMap::new(), "unused").unwrap();
                assert_caged(&dom, model, &assets, tree, &[], &[]);
            }
        }
    }
}

/// Moves a point of the body's cage a quarter stud in the world along its
/// mesh's -X, Roblox's X, which is less along the mesh as the part is
/// scaled.
const SCALED_CAGE_EDITED: &str = r#"
cage = bpy.data.objects["UpperTorso_OuterCage"]
vertex = min(cage.data.vertices, key=lambda vertex: vertex.co.x)
vertex.co.x -= 0.25 / cage.matrix_world.to_scale().x
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_cage_on_a_scaled_part_edited_in_blender_comes_back_at_its_scale() {
    for place in [NEAR, FAR] {
        let (dom, model, assets) = caged(place);
        let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
        let again = through_blender_with(&fbx, SCALED_CAGE_EDITED);
        let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
        let body = tree
            .files()
            .iter()
            .find(|file| file.previous.as_deref() == Some(BODY_CAGE))
            .unwrap();
        assert_moved_once(&body.bytes, &assets, 0.25 / TORSO_SCALE[0]);
        assert_caged(
            &dom,
            model,
            &assets,
            tree,
            &["BodyCage.CageMeshContent"],
            &["UpperTorso/BodyCage"],
        );
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_part_scaled_in_blender_keeps_its_cages_files_and_origins() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    for place in [NEAR, FAR] {
        let (dom, model, assets) = caged(place);
        let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
        for [x, y, z] in PART_SCALES {
            let script = format!(
                "for name in ['UpperTorso', 'Cape']:\n    \
                 bpy.data.objects[name].scale *= Vector(({x}, {y}, {z}))\n\
                 bpy.context.view_layer.update()\n"
            );
            let again =
                through_blender_with(&fbx, &format!("from mathutils import Vector\n{script}"));
            let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
            assert_parts_scaled(
                &dom,
                model,
                &assets,
                tree,
                [x, y, z],
                &format!("{place:?} {x} {y} {z}"),
            );
        }
    }
    // A part scaled is no scale of its wraps' own.
    for wrap in ["BodyCage", "CapeDeformer"] {
        assert!(
            warnings_about(&format!("{wrap}'s empty is scaled")).is_empty(),
            "{wrap}"
        );
    }
}

/// Hides every cage as Blender's `H` does, in the view layer, and moves
/// the parts they're on a stud along Blender's X: the jacket's skinned
/// `Handle` by its armature.
const CAGES_HIDDEN: &str = r#"
cages = [o for o in bpy.data.objects if o.name.endswith(("_InnerCage", "_OuterCage", "_Cage"))]
assert len(cages) == 4, [o.name for o in cages]
for cage in cages:
    cage.hide_set(True)
for name in ["UpperTorso", "Jacket", "Cape"]:
    bpy.data.objects[name].location.x += 1.0
bpy.context.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn cages_hidden_in_blender_stay_on_their_parts() {
    for place in [NEAR, FAR] {
        let (dom, model, assets) = caged(place);
        let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
        let again = through_blender_with(&fbx, CAGES_HIDDEN);
        let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
        // The parts moved, and each cage with its part: every file
        // unchanged and every origin as it was.
        let root = tree.roots()[0];
        let cape = |dom: &WeakDom, root: Ref| cframe_of(dom, root, &["Cape"], "CFrame").position.x;
        let moved = cape(tree.dom(), root) - cape(&dom, model);
        assert!((moved + 1.0).abs() < 0.001, "{place:?}: {moved}");
        for (path, origins) in [
            (&["UpperTorso", "BodyCage"][..], &["CageOrigin"][..]),
            (
                &["Jacket", "Handle", "JacketWrap"],
                &["CageOrigin", "ReferenceOrigin"],
            ),
            (&["Cape", "CapeDeformer"], &["CageOrigin"]),
        ] {
            for origin in origins {
                let was = cframe_of(&dom, model, path, origin);
                let now = cframe_of(tree.dom(), root, path, origin);
                assert_eq!(now, was, "{place:?} {path:?} {origin}");
            }
        }
        assert_caged(
            &dom,
            model,
            &assets,
            tree,
            &[],
            &["UpperTorso", "Jacket", "Cape"],
        );
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_cage_vertex_moved_in_blender_comes_back_as_a_new_file() {
    for place in [NEAR, FAR] {
        let (dom, model, assets) = caged(place);
        let fbx = tree_to_fbx(&dom, &[model], &assets).unwrap();
        let again = through_blender_with(&fbx, CAGE_EDITED);
        let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
        let outer = tree
            .files()
            .iter()
            .find(|file| file.previous.as_deref() == Some(OUTER))
            .unwrap();
        assert!(
            (largest_x(&outer.bytes) - 1.45).abs() < 1e-6,
            "{place:?}: {}",
            largest_x(&outer.bytes)
        );
        // The clothing's own skinned mesh comes back unchanged, as
        // assert_caged checks of every file but the one edited.
        assert_caged(
            &dom,
            model,
            &assets,
            tree,
            &["JacketWrap.CageMeshContent"],
            &["Jacket/Handle/JacketWrap"],
        );
    }
}
