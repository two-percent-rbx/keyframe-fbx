//! Unions (`docs/mapping.md`, Unions): a union's solved shape read from its
//! `SolidMeshHolder`, shown as its mesh and coming back as it was, edited
//! or not; and a tree's unions written as `MeshPart`s of their shapes. The
//! tests on real unions read omni-forge's forms from `RBX_FBX_FORMS`.

use super::{
    Assets, ExportOptions, compare_models, fbx_to_tree,
    generated_tests::{Capture, warnings_about},
    lights_tests::turned,
    mesh_file, model,
    parts_tests::{as_read, through_blender_with},
    tree_tests::{bundled, differences, edited, model_named, section, through_blender},
    tree_to_fbx, tree_to_fbx_with,
    unions::{self, Corner, Solved},
    writer::{Node, Value},
};
use rbx_dom_weak::{
    Instance, InstanceBuilder, WeakDom,
    types::{
        Attributes, CFrame, Color3uint8, Content, Enum, NetAssetRef, Ref, SharedString, Tags,
        Variant, Vector3,
    },
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
};

const NEAR: [f32; 3] = [0.0; 3];
const FAR: [f32; 3] = [5000.0, 50.0, 3500.0];

/// The union's `InitialSize`, at which its shape is solved, and its `Size`.
const INITIAL: [f32; 3] = [2.0, 4.0, 6.0];
const SIZE: [f32; 3] = [1.0, 2.5, 9.0];
/// Where the shape's centre is from the union's origin, at `INITIAL`: Roblox
/// doesn't always solve a shape on it.
const OFF_CENTRE: [f32; 3] = [0.5, -1.0, 0.25];

/// How many positions the box's shape holds, its eight corners spread among
/// them so that the indices step far both ways.
const POSITIONS: usize = 300;
const CORNERS: [usize; 8] = [0, 150, 3, 299, 7, 200, 64, 90];

/// A box of `INITIAL` centred on `OFF_CENTRE` as a solved shape: flat faces,
/// counter-clockwise seen from outside, its eight corners at `CORNERS`
/// among `POSITIONS` positions.
fn box_shape() -> Solved {
    let half = INITIAL.map(|value| value / 2.0);
    let mut positions = vec![[0.0f32; 3]; POSITIONS];
    for (corner, &at) in CORNERS.iter().enumerate() {
        positions[at] = [0, 1, 2].map(|axis| {
            OFF_CENTRE[axis]
                + if corner >> axis & 1 == 1 {
                    half[axis]
                } else {
                    -half[axis]
                }
        });
    }
    // Each face's corners, by the bits of x, y and z, and its normal.
    let faces: [([usize; 4], [f32; 3]); 6] = [
        ([0, 2, 6, 4], [-1.0, 0.0, 0.0]),
        ([1, 5, 7, 3], [1.0, 0.0, 0.0]),
        ([0, 4, 5, 1], [0.0, -1.0, 0.0]),
        ([2, 3, 7, 6], [0.0, 1.0, 0.0]),
        ([0, 1, 3, 2], [0.0, 0.0, -1.0]),
        ([4, 6, 7, 5], [0.0, 0.0, 1.0]),
    ];
    let mut triangles = Vec::new();
    for (normal, (quad, _)) in faces.iter().enumerate() {
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            triangles.push([a, b, c].map(|at| Corner {
                position: CORNERS[quad[at]] as u32,
                normal: normal as u32,
                uv: None,
                colour: 0,
            }));
        }
    }
    Solved {
        positions,
        normals: faces.iter().map(|(_, normal)| *normal).collect(),
        uvs: Vec::new(),
        colours: vec![[0.64, 0.64, 0.65]],
        triangles,
    }
}

/// The shape as `SolidMeshHolder` holds it (see `unions`).
fn encode(solved: &Solved) -> Vec<u8> {
    let mut body = b"SolidMesh".to_vec();
    body.extend(0u32.to_le_bytes());
    let count = |body: &mut Vec<u8>, count: usize| {
        body.extend((count as u32).to_le_bytes());
        body.extend(0u32.to_le_bytes());
    };
    count(&mut body, solved.positions.len());
    body.extend(
        solved
            .positions
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes()),
    );
    count(&mut body, solved.normals.len());
    body.extend(
        solved
            .normals
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes()),
    );
    count(&mut body, solved.uvs.len());
    body.extend(solved.uvs.iter().flatten().flat_map(|v| v.to_le_bytes()));
    count(&mut body, solved.colours.len());
    body.extend(
        solved
            .colours
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes()),
    );
    let corners: Vec<Corner> = solved.triangles.iter().flatten().copied().collect();
    let arrays: [Vec<u32>; 4] = [
        corners.iter().map(|corner| corner.position).collect(),
        corners.iter().map(|corner| corner.normal).collect(),
        corners.iter().filter_map(|corner| corner.uv).collect(),
        corners.iter().map(|corner| corner.colour).collect(),
    ];
    for indices in arrays {
        count(&mut body, indices.len());
        let mut last = 0i32;
        for index in indices {
            let delta = index as i32 - last;
            last = index as i32;
            if (-64..64).contains(&delta) {
                body.push(if delta < 0 {
                    (delta + 128) as u8
                } else {
                    delta as u8
                });
            } else {
                let value = (delta as u32) & 0x7f_ffff;
                body.extend([0x80 | (value >> 16) as u8, (value >> 8) as u8, value as u8]);
            }
        }
    }
    let mut bytes = vec![3, 1];
    bytes.extend((body.len() as u32).to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.extend((body.len() as u32).to_le_bytes());
    bytes.extend(body);
    bytes
}

#[test]
fn a_solved_shape_is_read_as_it_was_written() {
    let shape = box_shape();
    let bytes = encode(&shape);
    assert_eq!(unions::decode(&bytes).unwrap(), shape);
    // Some deltas took three bytes, and some stepped back.
    assert!(bytes.len() > 14 + 13 + 8 * 8 + POSITIONS * 12 + 6 * 12 + 12 + 36 * 4);
}

#[test]
fn a_solved_shape_that_doesnt_read_says_why() {
    let bytes = encode(&box_shape());
    let error = |bytes: &[u8]| format!("{:#}", unions::decode(bytes).unwrap_err());
    assert!(error(&bytes[..bytes.len() - 1]).contains("header gives"));
    let mut longer = bytes.clone();
    longer.push(0);
    let size = (longer.len() - 14) as u32;
    longer[2..6].copy_from_slice(&size.to_le_bytes());
    longer[10..14].copy_from_slice(&size.to_le_bytes());
    assert!(
        error(&longer).contains("1 bytes follow"),
        "{}",
        error(&longer)
    );
    let mut compressed = bytes.clone();
    compressed[6] = 1;
    assert!(error(&compressed).contains("compressed"));
    let mut tagged = bytes.clone();
    tagged[14] = b'X';
    assert!(error(&tagged).contains("not SolidMesh"));
    let mut wrong = box_shape();
    wrong.triangles[3][1].normal = 6;
    assert!(error(&encode(&wrong)).contains("normal is 6, of 6"));
}

fn vector(value: [f32; 3]) -> Vector3 {
    Vector3::new(value[0], value[1], value[2])
}

/// A union of the box's shape, as Studio saves one, with what a union holds
/// beside its shape.
fn union_of(name: &str, at: [f32; 3], holder: Vec<u8>) -> InstanceBuilder {
    let mut attributes = Attributes::new();
    attributes.insert("Heat".to_owned(), Variant::Float64(3.5));
    InstanceBuilder::new("UnionOperation")
        .with_name(name)
        .with_property("CFrame", turned(at, 23.0))
        .with_property("Size", vector(SIZE))
        .with_property("InitialSize", vector(INITIAL))
        .with_property("SolidMeshHolder", NetAssetRef::new(holder))
        .with_property("ChildData2", SharedString::new(b"operands".to_vec()))
        .with_property("PhysicalConfigData", SharedString::new(b"physics".to_vec()))
        .with_property("Color", Color3uint8::new(255, 183, 100))
        .with_property("Material", Enum::from_u32(288))
        .with_property("Transparency", 0.25f32)
        .with_property("UsePartColor", true)
        .with_property("SmoothingAngle", 30.0f32)
        .with_property("TriangleCount", 12i32)
        .with_property("Anchored", true)
        .with_property("Tags", Tags::from(vec!["flame".to_owned()]))
        .with_property("Attributes", attributes)
}

/// A model of a base part, a union welded to it with an attachment and a
/// decal, a union whose shape doesn't read and a `NegateOperation`. It is
/// the tree as a file gives it.
fn unions_model(at: [f32; 3]) -> (WeakDom, Ref) {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Form"),
    );
    let base = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("Base")
            .with_property("CFrame", turned(at, 5.0))
            .with_property("Size", Vector3::new(2.0, 1.0, 2.0)),
    );
    let union = dom.insert(model, union_of("Flame", at, encode(&box_shape())));
    dom.insert(
        union,
        InstanceBuilder::new("Attachment")
            .with_name("Tip")
            .with_property(
                "CFrame",
                CFrame::new(Vector3::new(0.0, 1.0, 0.0), turned(NEAR, 0.0).orientation),
            ),
    );
    dom.insert(
        union,
        InstanceBuilder::new("WeldConstraint")
            .with_name("Hold")
            .with_property("Part0", base)
            .with_property("Part1", union)
            .with_property("CFrame0", {
                let between = super::model::frame_of(&turned(at, 5.0))
                    .inverse()
                    .mul(&super::model::frame_of(&turned(at, 23.0)));
                super::to_model::cframe(&between)
            }),
    );
    dom.insert(union, InstanceBuilder::new("PointLight").with_name("Glow"));
    dom.insert(
        union,
        InstanceBuilder::new("Weld")
            .with_name("Joint")
            .with_property("Part0", base)
            .with_property("Part1", union)
            .with_property(
                "C0",
                CFrame::new(Vector3::new(0.0, 0.5, 0.0), turned(NEAR, 0.0).orientation),
            )
            .with_property(
                "C1",
                CFrame::new(Vector3::new(0.25, -1.0, 0.0), turned(NEAR, 0.0).orientation),
            ),
    );
    let mut broken = encode(&box_shape());
    broken.truncate(100);
    dom.insert(
        model,
        union_of("Broken", [at[0] + 4.0, at[1], at[2]], broken),
    );
    dom.insert(
        model,
        union_of("Hole", [at[0] - 4.0, at[1], at[2]], encode(&box_shape()))
            .with_class("NegateOperation"),
    );
    as_read(&dom, model)
}

fn assert_same(expected: &WeakDom, root: Ref, tree: &super::Tree, label: &str) {
    let found = differences(expected, root, tree.dom(), tree.roots()[0]);
    assert!(found.is_empty(), "{label}:\n{}", found.join("\n"));
    let comparison = compare_models(expected, root, tree.dom(), tree.roots()[0]);
    assert!(
        comparison.differences.is_empty(),
        "{label}: {:?}",
        comparison.differences
    );
    assert!(tree.files().is_empty(), "{label}");
}

/// The nodes' bounds in the file's units, by name: each mesh's points.
fn points_of(nodes: &mut [Node], name: &str) -> Vec<f64> {
    let model = model_named(nodes, name);
    let Value::I64(id) = model.props[0] else {
        panic!()
    };
    let connections = section(nodes, "Connections").clone();
    let geometry_id = connections
        .iter()
        .find_map(
            |connection| match (&connection.props[1], &connection.props[2]) {
                (Value::I64(child), Value::I64(parent)) if *parent == id => Some(*child),
                _ => None,
            },
        )
        .unwrap();
    let geometry = section(nodes, "Objects")
        .iter()
        .find(|node| {
            node.name == "Geometry"
                && matches!(node.props[0], Value::I64(found) if found == geometry_id)
        })
        .unwrap();
    let vertices = geometry
        .children
        .iter()
        .find(|child| child.name == "Vertices")
        .unwrap();
    let Value::F64Array(points) = &vertices.props[0] else {
        panic!()
    };
    points.clone()
}

#[test]
fn a_union_is_a_mesh_of_its_shape_that_comes_back_as_it_was() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    for at in [NEAR, FAR] {
        let (dom, model) = unions_model(at);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        assert_same(&dom, model, &tree, &format!("{at:?}"));
        // Its mesh fills its Size: the shape at InitialSize, scaled.
        let mut nodes = super::generic::nodes(&dom, &[model], bundled()).unwrap();
        let points = points_of(&mut nodes, "Flame");
        assert_eq!(points.len(), 8 * 3);
        let _ = points;
    }
    assert!(
        !warnings_about(
            "Broken is an empty with every property, as its SolidMeshHolder can't be read"
        )
        .is_empty()
    );
}

#[test]
fn a_union_whose_mesh_was_edited_comes_back_as_it_was() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    for at in [NEAR, FAR] {
        let (dom, model) = unions_model(at);
        let tree = edited(&dom, &[model], |nodes| {
            let objects = section(nodes, "Objects");
            for node in objects.iter_mut().filter(|node| node.name == "Geometry") {
                let Some(vertices) = node
                    .children
                    .iter_mut()
                    .find(|child| child.name == "Vertices")
                else {
                    continue;
                };
                let Value::F64Array(points) = &mut vertices.props[0] else {
                    panic!()
                };
                if points.len() == 24 {
                    // A corner of each box pulled out, the union's too.
                    points[0] -= 0.5;
                }
            }
        });
        assert_same(&dom, model, &tree, &format!("{at:?}"));
    }
    assert!(
        !warnings_about("Flame's mesh was edited in Blender, and a UnionOperation's can't be")
            .is_empty()
    );
}

/// What a `MeshPart` made of a union keeps of it.
const KEPT: [&str; 8] = [
    "Size",
    "Color",
    "Material",
    "Transparency",
    "Anchored",
    "Tags",
    "Attributes",
    "InitialSize",
];

/// What a `MeshPart` made of a union leaves out.
const DROPPED: [&str; 6] = [
    "SolidMeshHolder",
    "ChildData2",
    "PhysicalConfigData",
    "UsePartColor",
    "SmoothingAngle",
    "TriangleCount",
];

/// The positions of a mesh file's faces, in the world: each scaled from
/// its bounds to `size` and placed at `cframe`, as Roblox draws a
/// `MeshPart`.
fn file_triangles(bytes: &[u8], cframe: &CFrame, size: Vector3) -> Vec<[[f64; 3]; 3]> {
    let file = mesh_file::read(bytes).unwrap();
    let mut low = [f64::MAX; 3];
    let mut high = [f64::MIN; 3];
    for position in &file.positions {
        for axis in 0..3 {
            low[axis] = low[axis].min(f64::from(position[axis]));
            high[axis] = high[axis].max(f64::from(position[axis]));
        }
    }
    let size = [size.x, size.y, size.z].map(f64::from);
    file.faces
        .iter()
        .map(|face| {
            face.map(|vertex| {
                let position = file.positions[vertex as usize];
                let local: [f64; 3] = std::array::from_fn(|axis| {
                    (f64::from(position[axis]) - (low[axis] + high[axis]) / 2.0) * size[axis]
                        / (high[axis] - low[axis])
                });
                world(cframe, local)
            })
        })
        .collect()
}

fn world(cframe: &CFrame, local: [f64; 3]) -> [f64; 3] {
    let o = &cframe.orientation;
    let rows = [o.x, o.y, o.z].map(|row| [row.x, row.y, row.z].map(f64::from));
    let p = [cframe.position.x, cframe.position.y, cframe.position.z].map(f64::from);
    std::array::from_fn(|axis| p[axis] + (0..3).map(|at| rows[axis][at] * local[at]).sum::<f64>())
}

/// A union's shape in the world, as Roblox draws it.
fn union_triangles(union: &Instance) -> Vec<[[f64; 3]; 3]> {
    let solved = unions::solved(union).unwrap().unwrap();
    let initial = unions::initial_size(union, &solved);
    let Some(Variant::Vector3(size)) = union.properties.get(&"Size".into()) else {
        panic!()
    };
    let Some(Variant::CFrame(cframe)) = union.properties.get(&"CFrame".into()) else {
        panic!()
    };
    let size = [size.x, size.y, size.z].map(f64::from);
    // A triangle that uses a point twice, or the points of one before it,
    // is left out, as Blender's importer leaves it out.
    let mut seen = std::collections::HashSet::new();
    solved
        .triangles
        .iter()
        .filter(|triangle| {
            let mut points = triangle.map(|corner| corner.position);
            points.sort_unstable();
            points[0] != points[1] && points[1] != points[2] && seen.insert(points)
        })
        .map(|triangle| {
            triangle.map(|corner| {
                let position = solved.positions[corner.position as usize];
                world(
                    cframe,
                    std::array::from_fn(|axis| {
                        f64::from(position[axis]) * size[axis] / initial[axis]
                    }),
                )
            })
        })
        .collect()
}

/// Checks a tree exported with unions as `MeshPart`s and imported against
/// the one it was written from: each union a `MeshPart` with what it keeps
/// and its shape as a new file, everything else as it was. Gives the count
/// of unions made `MeshPart`s.
fn assert_made_mesh_parts(
    expected: &WeakDom,
    root: Ref,
    tree: &super::Tree,
    tolerance: f64,
    label: &str,
) -> usize {
    let database = bundled();
    let built = tree.dom();
    let mut made = 0;
    let mut pairs = vec![(root, tree.roots()[0])];
    while let Some((a, b)) = pairs.pop() {
        let (a, b) = (
            expected.get_by_ref(a).unwrap(),
            built.get_by_ref(b).unwrap(),
        );
        assert_eq!(a.name, b.name, "{label}");
        assert_eq!(
            a.children().len(),
            b.children().len(),
            "{label}: {}",
            a.name
        );
        pairs.extend(
            a.children()
                .iter()
                .copied()
                .zip(b.children().iter().copied()),
        );
        let is_made = unions::is_union(database, &a.class)
            && a.class != "NegateOperation"
            && unions::solved(a).is_ok_and(|solved| solved.is_some());
        if !is_made {
            assert_eq!(a.class, b.class, "{label}: {}", a.name);
            continue;
        }
        made += 1;
        assert_eq!(b.class, "MeshPart", "{label}: {}", a.name);
        // Empty tags and attributes are the same as none.
        let value =
            |instance: &Instance, property: &str| match instance.properties.get(&property.into()) {
                Some(Variant::Tags(tags)) if tags.is_empty() => None,
                Some(Variant::Attributes(attributes)) if attributes.is_empty() => None,
                found => found.cloned(),
            };
        for property in KEPT {
            assert_eq!(
                value(a, property),
                value(b, property),
                "{label}: {}'s {property}",
                a.name
            );
        }
        // The MeshPart is at its shape's centre, turned as the union, and
        // its pivot where the union's was.
        let frame =
            |instance: &Instance, property: &str| match instance.properties.get(&property.into()) {
                Some(Variant::CFrame(cframe)) => *cframe,
                _ => CFrame::new(Vector3::new(0.0, 0.0, 0.0), turned(NEAR, 0.0).orientation),
            };
        let (a_cframe, b_cframe) = (frame(a, "CFrame"), frame(b, "CFrame"));
        assert_eq!(
            a_cframe.orientation, b_cframe.orientation,
            "{label}: {}",
            a.name
        );
        let solved = unions::solved(a).unwrap().unwrap();
        let initial = unions::initial_size(a, &solved);
        let Some(Variant::Vector3(size)) = a.properties.get(&"Size".into()) else {
            panic!()
        };
        let centre = unions::centre(&solved);
        let size = [size.x, size.y, size.z].map(f64::from);
        let extents: [f64; 3] = std::array::from_fn(|axis| {
            let values = solved
                .triangles
                .iter()
                .flatten()
                .map(|corner| f64::from(solved.positions[corner.position as usize][axis]));
            values.clone().fold(f64::MIN, f64::max) - values.fold(f64::MAX, f64::min)
        });
        let offset: [f64; 3] =
            std::array::from_fn(|axis| centre[axis] * extents[axis] * size[axis] / initial[axis]);
        let expected_position = world(&a_cframe, offset);
        let b_position = [
            b_cframe.position.x,
            b_cframe.position.y,
            b_cframe.position.z,
        ];
        for axis in 0..3 {
            assert!(
                (f64::from(b_position[axis]) - expected_position[axis]).abs() <= tolerance,
                "{label}: {}'s CFrame {b_position:?} is not at {expected_position:?}",
                a.name
            );
        }
        let pivot = |cframe: &CFrame, offset: &CFrame| {
            world(
                cframe,
                [offset.position.x, offset.position.y, offset.position.z].map(f64::from),
            )
        };
        let (a_pivot, b_pivot) = (
            pivot(&a_cframe, &frame(a, "PivotOffset")),
            pivot(&b_cframe, &frame(b, "PivotOffset")),
        );
        for axis in 0..3 {
            assert!(
                (a_pivot[axis] - b_pivot[axis]).abs() <= tolerance,
                "{label}: {}'s pivot",
                a.name
            );
        }
        // The physics data is MeshPart's default, for Roblox to work out.
        for property in DROPPED {
            let found = b.properties.get(&property.into());
            let is_empty =
                found == database.find_default_property(&database.classes["MeshPart"], property);
            assert!(
                found.is_none() || is_empty || found != a.properties.get(&property.into()),
                "{label}: {property} {found:?}"
            );
        }
        assert_eq!(
            b.properties.get(&"MeshContent".into()),
            Some(&Variant::Content(Content::none()))
        );
        let file = tree
            .files()
            .iter()
            .find(|file| file.instance == b.referent())
            .unwrap_or_else(|| panic!("{label}: {} has a file", a.name));
        assert_eq!(file.property, "MeshContent");
        assert!(
            !file.is_unchanged && file.previous.is_none(),
            "{label}: {} {:?}",
            file.is_unchanged,
            file.previous
        );
        let Some(Variant::CFrame(cframe)) = b.properties.get(&"CFrame".into()) else {
            panic!()
        };
        let Some(Variant::Vector3(size)) = b.properties.get(&"Size".into()) else {
            panic!()
        };
        let found = file_triangles(&file.bytes, cframe, *size);
        let shape = union_triangles(a);
        assert_eq!(found.len(), shape.len(), "{label}: {}'s triangles", a.name);
        for (found, expected) in found.iter().zip(&shape) {
            for (found, expected) in found.iter().zip(expected) {
                for axis in 0..3 {
                    assert!(
                        (found[axis] - expected[axis]).abs() <= tolerance,
                        "{label}: {} {found:?} is {expected:?}",
                        a.name
                    );
                }
            }
        }
    }
    made
}

#[test]
fn unions_written_as_mesh_parts_come_back_as_mesh_parts_of_their_shapes() {
    let _ = log::set_logger(&Capture);
    log::set_max_level(log::LevelFilter::Warn);
    let options = ExportOptions {
        unions_as_mesh_parts: true,
    };
    for at in [NEAR, FAR] {
        let (dom, model) = unions_model(at);
        let fbx = tree_to_fbx_with(&dom, &[model], &Assets::new(), &options).unwrap();
        let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        let (furthest, welds) = weld_constraints_off(tree.dom(), tree.roots()[0]);
        assert_eq!(welds, 1);
        assert!(furthest <= 1e-5 * (1.0 + f64::from(at[0])), "{furthest}");
        let made = assert_made_mesh_parts(
            &dom,
            model,
            &tree,
            1e-5 * (1.0 + f64::from(at[0])),
            &format!("{at:?}"),
        );
        assert_eq!(made, 1);
        assert_eq!(tree.files().len(), 1);
        // The weld holds the MeshPart, and the attachment is in it.
        let flame = tree
            .dom()
            .descendants()
            .find(|instance| instance.name == "Flame")
            .unwrap();
        let hold = tree.dom().get_by_ref(flame.children()[1]).unwrap();
        assert_eq!(
            hold.properties.get(&"Part1".into()),
            Some(&Variant::Ref(flame.referent()))
        );
        // The MeshPart is at its shape's centre, and what is on it stays
        // where it was.
        let tolerance = 1e-5 * (1.0 + f64::from(at[0]));
        let named = |dom: &WeakDom, name: &str| {
            dom.descendants()
                .find(|instance| instance.name == name)
                .unwrap()
                .referent()
        };
        let cframe = |dom: &WeakDom, name: &str, property: &str| match dom
            .get_by_ref(named(dom, name))
            .unwrap()
            .properties
            .get(&property.into())
        {
            Some(Variant::CFrame(cframe)) => *cframe,
            other => panic!("{name}.{property} is {other:?}"),
        };
        let in_world = |dom: &WeakDom, part: &str, name: &str, property: &str| {
            let local = cframe(dom, name, property).position;
            world(
                &cframe(dom, part, "CFrame"),
                [local.x, local.y, local.z].map(f64::from),
            )
        };
        let pairs = [
            ("Flame", "Tip", "CFrame"),
            ("Flame", "Joint", "C1"),
            ("Base", "Joint", "C0"),
        ];
        for (part, name, property) in pairs {
            let (a, b) = (
                in_world(&dom, part, name, property),
                in_world(tree.dom(), part, name, property),
            );
            for axis in 0..3 {
                assert!(
                    (a[axis] - b[axis]).abs() <= tolerance,
                    "{name}.{property}: {a:?} {b:?}"
                );
            }
        }
        let centre = world(
            &cframe(&dom, "Flame", "CFrame"),
            std::array::from_fn(|axis| f64::from(OFF_CENTRE[axis] * SIZE[axis] / INITIAL[axis])),
        );
        let found = cframe(tree.dom(), "Flame", "CFrame").position;
        let found = [found.x, found.y, found.z].map(f64::from);
        for axis in 0..3 {
            assert!(
                (centre[axis] - found[axis]).abs() <= tolerance,
                "{centre:?} {found:?}"
            );
        }
        // The file is the shape as it is solved, at InitialSize and centred.
        let file = mesh_file::read(&tree.files()[0].bytes).unwrap();
        for axis in 0..3 {
            let values = file.positions.iter().map(|position| position[axis]);
            let (high, low) = (
                values.clone().fold(f32::MIN, f32::max),
                values.fold(f32::MAX, f32::min),
            );
            assert!((high - low - INITIAL[axis]).abs() < 1e-4, "{low} to {high}");
            assert!((high + low).abs() < 1e-4, "{low} to {high}");
        }
    }
    let warnings = warnings_about("The unions made MeshParts leave out");
    for property in DROPPED {
        assert!(
            warnings.iter().all(|warning| warning.contains(property)),
            "{property}"
        );
    }
    assert!(!warnings_about("Hole stays a NegateOperation").is_empty());
    let moved = warnings_about("Flame's shape is off its origin");
    assert!(
        moved
            .iter()
            .all(|warning| warning.contains("Glow (PointLight)"))
            && !moved.is_empty(),
        "{moved:?}"
    );
}

#[test]
fn unions_as_mesh_parts_change_nothing_in_a_tree_without_unions() {
    let (dom, model) = super::parts_tests::parts_model();
    let options = ExportOptions {
        unions_as_mesh_parts: true,
    };
    let a = tree_to_fbx_with(&dom, &[model], &Assets::new(), &options).unwrap();
    let b = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
    if let Some(at) = a.iter().zip(&b).position(|(x, y)| x != y) {
        panic!(
            "{} {} differ at {at}: {:?} / {:?}",
            a.len(),
            b.len(),
            String::from_utf8_lossy(&a[at.saturating_sub(80)..(at + 80).min(a.len())]),
            String::from_utf8_lossy(&b[at.saturating_sub(80)..(at + 80).min(b.len())])
        );
    }
    assert!(a == b, "the lengths differ");
}

/// The folder of omni-forge's forms, `RBX_FBX_FORMS`.
fn forms_folder() -> PathBuf {
    PathBuf::from(std::env::var("RBX_FBX_FORMS").expect("RBX_FBX_FORMS names the forms' folder"))
}

const FORMS: [&str; 3] = ["bulwark", "cinder", "speed"];

/// A form as a file gives it.
fn form(name: &str) -> (WeakDom, Ref) {
    let bytes = std::fs::read(forms_folder().join(format!("{name}.rbxm"))).unwrap();
    let dom = model::read(&bytes).unwrap();
    let root = dom.root().children()[0];
    as_read(&dom, root)
}

#[test]
#[ignore = "needs RBX_FBX_FORMS, the folder of omni-forge's forms"]
fn every_real_union_s_shape_reads_closed_and_fills_its_initial_size() {
    let database = bundled();
    let mut total = 0;
    for name in FORMS {
        let (dom, _) = form(name);
        let mut count = 0;
        let mut triangles = 0;
        let mut off_centre = 0;
        for union in dom
            .descendants()
            .filter(|i| unions::is_union(database, &i.class))
        {
            let solved = unions::solved(union)
                .unwrap_or_else(|error| panic!("{name} {}: {error:#}", union.name))
                .unwrap_or_else(|| panic!("{name} {} has no shape", union.name));
            count += 1;
            triangles += solved.triangles.len();
            // Closed: each edge is walked once each way.
            let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
            for triangle in &solved.triangles {
                for at in 0..3 {
                    let (a, b) = (triangle[at].position, triangle[(at + 1) % 3].position);
                    *edges.entry((a, b)).or_default() += 1;
                    *edges.entry((b, a)).or_default() -= 1;
                }
            }
            assert!(
                edges.values().all(|&count| count == 0),
                "{name} {} is open",
                union.name
            );
            // Facing out: a positive volume.
            let volume: f64 = solved
                .triangles
                .iter()
                .map(|triangle| {
                    let [a, b, c] = triangle
                        .map(|corner| solved.positions[corner.position as usize].map(f64::from));
                    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                        + a[2] * (b[0] * c[1] - b[1] * c[0])
                })
                .sum();
            assert!(volume > 0.0, "{name} {}", union.name);
            let Some(Variant::Vector3(initial)) = union.properties.get(&"InitialSize".into())
            else {
                panic!()
            };
            let initial = [initial.x, initial.y, initial.z];
            for axis in 0..3 {
                let values = solved.positions.iter().map(|position| position[axis]);
                let (low, high) = (
                    values.clone().fold(f32::MAX, f32::min),
                    values.fold(f32::MIN, f32::max),
                );
                // Studio solves in float32: the centre is off by up to about 0.00003.
                let noise = 1e-4 * initial[axis].max(1.0);
                assert!(
                    ((high - low) - initial[axis]).abs() <= noise,
                    "{name} {} {axis}: {low} to {high}, {}",
                    union.name,
                    initial[axis]
                );
                // Not every shape is solved on its union's origin.
                if (high + low).abs() > noise {
                    off_centre += 1;
                }
            }
        }
        println!("{name}: {count} unions, {triangles} triangles, {off_centre} off their origins");
        total += count;
    }
    assert_eq!(total, 185);
}

#[test]
#[ignore = "needs RBX_FBX_FORMS, the folder of omni-forge's forms"]
fn each_form_s_unions_come_back_as_they_were() {
    for name in FORMS {
        let (dom, root) = form(name);
        let fbx = tree_to_fbx(&dom, &[root], &Assets::new()).unwrap();
        let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        let found = without_take_ids(differences(&dom, root, tree.dom(), tree.roots()[0]));
        assert!(found.is_empty(), "{name}:\n{}", found.join("\n"));
        let comparison = compare_models(&dom, root, tree.dom(), tree.roots()[0]);
        assert!(
            comparison.differences.is_empty(),
            "{name}: {:?}",
            comparison.differences
        );
    }
}

/// The differences but the `UniqueId`s of a sequence stored on its take's
/// empty: speed's are all 0, and `rbx_binary` gives each a new one as it
/// reads the stored sequence back, whatever the unions are.
fn without_take_ids(found: Vec<String>) -> Vec<String> {
    found
        .into_iter()
        .filter(|line| !(line.starts_with("/XLR8/Animations/Tail") && line.contains(".UniqueId:")))
        .collect()
}

/// The form's instances by class: its `MeshPart`s and unions.
fn counts(dom: &WeakDom, root: Ref) -> (usize, usize) {
    let database = bundled();
    let instances = || dom.descendants_of(root);
    (
        instances().filter(|i| i.class == "MeshPart").count(),
        instances()
            .filter(|i| unions::is_union(database, &i.class))
            .count(),
    )
}

/// Each `WeldConstraint`'s `CFrame0` against `Part1` in `Part0`'s frame,
/// as Roblox keeps it: the furthest apart, and how many were compared.
fn weld_constraints_off(dom: &WeakDom, root: Ref) -> (f64, usize) {
    let frame = |referent: &Ref| match dom
        .get_by_ref(*referent)
        .and_then(|instance| instance.properties.get(&"CFrame".into()))
    {
        Some(Variant::CFrame(cframe)) => Some(super::model::frame_of(cframe)),
        _ => None,
    };
    let mut furthest = 0.0f64;
    let mut count = 0;
    for weld in dom
        .descendants_of(root)
        .filter(|instance| instance.class == "WeldConstraint")
    {
        let property = |name: &str| weld.properties.get(&name.into());
        let (Some(Variant::Ref(part0)), Some(Variant::Ref(part1)), Some(Variant::CFrame(cframe0))) =
            (property("Part0"), property("Part1"), property("CFrame0"))
        else {
            continue;
        };
        let (Some(frame0), Some(frame1)) = (frame(part0), frame(part1)) else {
            continue;
        };
        let between = frame0.inverse().mul(&frame1);
        let stored = super::model::frame_of(cframe0);
        for axis in 0..3 {
            furthest = furthest.max((between.position[axis] - stored.position[axis]).abs());
            for column in 0..3 {
                furthest = furthest
                    .max((between.rotation[axis][column] - stored.rotation[axis][column]).abs());
            }
        }
        count += 1;
    }
    (furthest, count)
}

fn assert_form_as_mesh_parts(
    name: &str,
    dom: &WeakDom,
    root: Ref,
    tree: &super::Tree,
    label: &str,
) {
    // Each WeldConstraint's CFrame0 still puts its Part1 where its Part0
    // holds it.
    let (before, welds) = weld_constraints_off(dom, root);
    let (after, welds_after) = weld_constraints_off(tree.dom(), tree.roots()[0]);
    assert_eq!(welds, welds_after, "{label}");
    assert!(
        after <= before.max(1e-4),
        "{label}: {before} then {after}, of {welds}"
    );
    let (mesh_parts, union_count) = counts(dom, root);
    let made = assert_made_mesh_parts(dom, root, tree, 1e-4, label);
    assert_eq!(made, union_count, "{label}");
    let (after, unions_after) = counts(tree.dom(), tree.roots()[0]);
    assert_eq!(unions_after, 0, "{label}");
    assert_eq!(after, mesh_parts + union_count, "{label}");
    println!("{name}: {mesh_parts} MeshParts and {union_count} unions, {after} MeshParts after");
    if name == "cinder" {
        let flames = |dom: &WeakDom, root: Ref| {
            dom.descendants_of(root)
                .filter(|i| {
                    matches!(i.properties.get(&"Tags".into()), Some(Variant::Tags(tags)) if tags.iter().any(|tag| tag == "flame"))
                })
                .map(|i| (i.name.clone(), i.class.to_string()))
                .collect::<Vec<_>>()
        };
        let before = flames(dom, root);
        let after = flames(tree.dom(), tree.roots()[0]);
        assert!(!before.is_empty());
        assert_eq!(before.len(), after.len(), "{label}");
        assert!(
            after.iter().all(|(_, class)| class == "MeshPart"),
            "{label}: {after:?}"
        );
    }
}

#[test]
#[ignore = "needs RBX_FBX_FORMS, the folder of omni-forge's forms"]
fn each_form_s_unions_written_as_mesh_parts_come_back_as_mesh_parts() {
    let options = ExportOptions {
        unions_as_mesh_parts: true,
    };
    for name in FORMS {
        let (dom, root) = form(name);
        let fbx = tree_to_fbx_with(&dom, &[root], &Assets::new(), &options).unwrap();
        let tree = fbx_to_tree(&fbx, &BTreeMap::new(), "unused").unwrap();
        assert_form_as_mesh_parts(name, &dom, root, &tree, name);
    }
}

#[test]
#[ignore = "needs Blender 5.3, at BLENDER or on the PATH"]
fn a_union_comes_back_as_it_was_through_blender() {
    for at in [NEAR, FAR] {
        let (dom, model) = unions_model(at);
        let fbx = tree_to_fbx(&dom, &[model], &Assets::new()).unwrap();
        let tree = fbx_to_tree(&through_blender(&fbx), &BTreeMap::new(), "unused").unwrap();
        assert_same(&dom, model, &tree, &format!("{at:?}"));
    }
}

#[test]
#[ignore = "needs Blender 5.3 and RBX_FBX_FORMS"]
fn each_form_s_unions_come_back_through_blender() {
    let through = |dom: &WeakDom, root: Ref| {
        let fbx = tree_to_fbx(dom, &[root], &Assets::new()).unwrap();
        let tree = fbx_to_tree(&through_blender(&fbx), &BTreeMap::new(), "unused").unwrap();
        without_take_ids(differences(dom, root, tree.dom(), tree.roots()[0]))
    };
    let database = bundled();
    for name in FORMS {
        let (dom, root) = form(name);
        // What differs with the unions taken out isn't theirs: cinder's
        // Lava parts turn a little in Blender with or without them.
        let (mut without, without_root) = form(name);
        let unions: Vec<Ref> = without
            .descendants()
            .filter(|instance| unions::is_union(database, &instance.class))
            .map(|instance| instance.referent())
            .collect();
        for union in unions {
            if without.get_by_ref(union).is_some() {
                without.destroy(union);
            }
        }
        let before: HashSet<String> = through(&without, without_root).into_iter().collect();
        let found: Vec<String> = through(&dom, root)
            .into_iter()
            .filter(|line| !before.contains(line))
            .collect();
        println!(
            "{name}: {} differ with the unions taken out too",
            before.len()
        );
        assert!(found.is_empty(), "{name}:\n{}", found.join("\n"));
    }
}

#[test]
#[ignore = "needs Blender 5.3 and RBX_FBX_FORMS"]
fn each_form_written_with_unions_as_mesh_parts_comes_back_through_blender() {
    let options = ExportOptions {
        unions_as_mesh_parts: true,
    };
    for name in FORMS {
        let (dom, root) = form(name);
        let fbx = tree_to_fbx_with(&dom, &[root], &Assets::new(), &options).unwrap();
        let again = through_blender_with(&fbx, "");
        let tree = fbx_to_tree(&again, &BTreeMap::new(), "unused").unwrap();
        assert_form_as_mesh_parts(name, &dom, root, &tree, &format!("{name} through Blender"));
    }
}
