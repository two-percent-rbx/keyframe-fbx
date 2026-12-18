//! Layered clothing's cages (`docs/mapping.md`, Layered clothing's cages,
//! As built (slice 8)): each cage of a `WrapLayer`, `WrapTarget` or
//! `WrapDeformer` on a part is a mesh of its mesh file under the wrap's
//! node, at its origin on the part, named as Roblox's importer names cages;
//! the wrap's node scaled with its part. Coming back, the cage's mesh file,
//! and its origin where the mesh was moved, the wrap's scale divided out.

use super::{
    generic::{self, Noise},
    geometry,
    math::{self, Affine, Frame, Vec3},
    mesh, mesh_file,
    native::{self, MeshFile},
    scene::Object,
    schema, shapes,
    to_model::{self, BLENDER_TO_ROBLOX},
};
use anyhow::Context;
use log::warn;
use rbx_dom_weak::{
    Instance, WeakDom,
    types::{Content, Ref, Variant},
};
use rbx_reflection::ReflectionDatabase;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};

/// On a cage's mesh: the wrap's property it is.
pub const CAGE: &str = "roblox_cage";
/// On a cage's mesh: the SHA-256 of its point count and each corner's UV,
/// as written, by which an edit Roblox can't pair is told.
pub const CAGE_UVS: &str = "roblox_cage_uvs";
/// On a cage's mesh: what its file holds that a new file can't, a list of
/// `skin` and `FACS`.
pub const CAGE_LOSES: &str = "roblox_cage_loses";

/// One cage of a wrap: the content property of its mesh, the older id
/// serialised beside it, the `CFrame` that places it on the wrap's part,
/// and the suffix of its mesh's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cage {
    pub property: &'static str,
    pub older: &'static str,
    pub origin: &'static str,
    pub suffix: &'static str,
}

/// A `WrapLayer`'s inner cage: its reference mesh.
const INNER: Cage = Cage {
    property: "ReferenceMeshContent",
    older: "ReferenceMeshId",
    origin: "ReferenceOrigin",
    suffix: "_InnerCage",
};

/// A `WrapLayer`'s or a `WrapTarget`'s outer cage.
const OUTER: Cage = Cage {
    property: "CageMeshContent",
    older: "CageMeshId",
    origin: "CageOrigin",
    suffix: "_OuterCage",
};

/// A `WrapDeformer`'s cage.
const DEFORMER: Cage = Cage {
    property: "CageMeshContent",
    older: "CageMeshId",
    origin: "CageOrigin",
    suffix: "_Cage",
};

/// The cages a class's instances have, the inner first.
pub fn cages_of(database: &ReflectionDatabase, class: &str) -> &'static [Cage] {
    if schema::is_a(database, class, "WrapLayer") {
        &[INNER, OUTER]
    } else if schema::is_a(database, class, "WrapTarget") {
        &[OUTER]
    } else if schema::is_a(database, class, "WrapDeformer") {
        &[DEFORMER]
    } else {
        &[]
    }
}

/// The URI a cage's property holds, read by `get`, or else its older id's;
/// `None` for none.
pub fn uri<'v>(get: impl Fn(&str) -> Option<&'v Variant>, cage: &Cage) -> Option<String> {
    let text = |name: &str| match get(name) {
        Some(Variant::Content(content)) => content.as_uri().map(str::to_owned),
        Some(Variant::ContentId(id)) => Some(id.as_str().to_owned()),
        _ => None,
    };
    text(cage.property)
        .filter(|uri| !uri.is_empty())
        .or_else(|| text(cage.older).filter(|uri| !uri.is_empty()))
}

/// A cage's origin on its part, the identity where it has none.
pub fn origin(value: Option<&Variant>) -> Frame {
    match value {
        Some(Variant::CFrame(cframe)) => generic::sanitised(cframe),
        _ => Frame::IDENTITY,
    }
}

/// A part's `Size` and `InitialSize`, where it has both.
fn sizes(part: Option<&Instance>) -> Option<(Vec3, Vec3)> {
    let vector = |name: &str| match part?.properties.get(&name.into()) {
        Some(Variant::Vector3(vector)) => Some([vector.x, vector.y, vector.z].map(f64::from)),
        _ => None,
    };
    Some((vector("Size")?, vector("InitialSize")?))
}

/// How far the cages on `part` are scaled along each of its axes, which
/// are Roblox's on the part: its `Size` against its `InitialSize`, as
/// Roblox scales a `MeshPart`'s mesh, 1 along an axis either doesn't give.
/// Inferred, not checked in Studio: Roblox's body scaling resizes
/// `MeshPart`s and layered clothing still fits them, so a cage scales with
/// its part.
pub fn scale_of(part: Option<&Instance>) -> Vec3 {
    let Some((size, initial)) = sizes(part) else {
        return [1.0; 3];
    };
    [0, 1, 2].map(|axis| {
        let scale = size[axis] / initial[axis];
        if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        }
    })
}

/// A wrap node's `Lcl Scaling`: its part's `scale` ([`scale_of`]) along
/// Blender's object axes, which its cages inherit, their origins' places
/// with them.
pub fn scaling(scale: Vec3) -> Vec3 {
    [scale[0], scale[2], scale[1]]
}

/// A cage's mesh as the FBX holds it, and what keeps it unchanged.
pub struct Written {
    /// The file's vertices as they are, in its node's space.
    pub mesh: shapes::Mesh,
    pub hash: String,
    pub uvs: String,
    /// What the file holds that a new one can't.
    pub loses: Vec<&'static str>,
}

/// A cage's mesh from its file; `None` for a file with no faces.
pub fn written(file: &mesh_file::Mesh) -> Option<Written> {
    let mesh = native::file_geometry_as_it_is(file);
    if mesh.polygons.is_empty() {
        return None;
    }
    let triangles = mesh.triangles_with_uvs();
    let mut loses = Vec::new();
    if file.is_skinned {
        loses.push("skin");
    }
    if file.has_facs {
        loses.push("FACS");
    }
    Some(Written {
        hash: hash(&triangles),
        uvs: uvs_hash(
            mesh.positions.len(),
            triangles.iter().flatten().map(|(_, uv)| *uv),
        ),
        mesh,
        loses,
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A cage's `roblox_mesh_hash`: the SHA-256 of the `.mesh` built from its
/// triangles and UVs in its node's space as they are, the normals the
/// faces' own. Unlike a part's, the positions aren't scaled to a box, as a
/// cage's size is its own and no `Size` holds it.
pub fn hash(triangles: &[[(Vec3, [f64; 2]); 3]]) -> String {
    let corners: Vec<[mesh::Corner; 3]> = triangles
        .iter()
        .map(|triangle| {
            triangle.map(|(position, uv)| mesh::Corner {
                position,
                normal: None,
                uv,
                colour: [1.0; 4],
            })
        })
        .collect();
    hex(&Sha256::digest(mesh::write(&corners)))
}

/// The SHA-256 of a cage's point count and each corner's UV, as float32s.
fn uvs_hash(points: usize, uvs: impl Iterator<Item = [f64; 2]>) -> String {
    let mut hasher = Sha256::new();
    hasher.update((points as u64).to_le_bytes());
    for uv in uvs {
        for value in uv {
            hasher.update((value as f32).to_le_bytes());
        }
    }
    hex(&hasher.finalize())
}

/// What a cage's mesh node holds besides its geometry.
pub struct CageNode {
    pub property: String,
    pub hash: Option<String>,
    pub uvs: Option<String>,
    pub loses: Option<String>,
}

/// What the reader knows of the file for the cages' pass.
pub struct ReadCages<'s, 'a> {
    pub objects: &'s [Object<'a>],
    /// The cages' meshes, by node.
    pub cages: &'s BTreeMap<usize, CageNode>,
    pub classes: &'s [Option<String>],
    pub referents: &'s HashMap<usize, Ref>,
    /// Each instance's parent.
    pub parents: &'s HashMap<usize, Option<usize>>,
    pub affines: &'s [Affine],
    /// Each node's place in Roblox's world.
    pub worlds: &'s [Frame],
    pub noise: &'s [Noise],
    pub ids: &'s HashMap<usize, i64>,
    /// `roblox_ids` of each node with one: the URI each property held as a
    /// file had, by property.
    pub held: &'s HashMap<usize, BTreeMap<String, String>>,
    /// The parts whose mesh comes back a new file, their `InitialSize` the
    /// new mesh's.
    pub new_meshes: &'s HashSet<Ref>,
}

/// A cage's mesh read back: the corners of its file, in its own space, and
/// its hash and UVs' hash.
struct ReadMesh {
    corners: Vec<[mesh::Corner; 3]>,
    hash: String,
    uvs: String,
}

/// Whether a matrix is the identity within float32 noise, as an object
/// Blender doesn't scale or skew has its rotation's inverse times its
/// transform.
fn is_identity(matrix: &math::Mat3) -> bool {
    (0..3).all(|row| {
        (0..3).all(|column| {
            let expected = if row == column { 1.0 } else { 0.0 };
            (matrix[row][column] - expected).abs() <= 0.000_001
        })
    })
}

/// A cage's mesh in its node's space, as its file has it: each point taken
/// through the node's own scale, which a scale of the cage in Blender gives
/// it, and in Roblox's axes. `affine` is the cage's world with its wrap's
/// scale divided out ([`unscaled`]).
fn read_mesh(object: &Object, affine: &Affine) -> anyhow::Result<Option<ReadMesh>> {
    let failed = || format!("Failed to read the cage {}", object.name);
    let node = object.geometry.context("A mesh has no geometry")?;
    let geometry = geometry::read(node).with_context(failed)?;
    if geometry.triangles.is_empty() {
        return Ok(None);
    }
    let rotation = math::rotation_of(&affine.linear)
        .with_context(|| format!("{} is scaled flat", object.name))?;
    let mut shape = math::mul(&math::transpose(&rotation), &affine.linear);
    if is_identity(&shape) {
        shape = math::IDENTITY;
    }
    let is_mirrored = math::determinant(&shape) < 0.0;
    let normal_matrix = math::mul(&BLENDER_TO_ROBLOX, &math::transpose(&math::inverse(&shape)));
    let place = |position: &Vec3| math::mul_vec(&shape, position).map(shapes::exact);
    let mut triangles: Vec<[(Vec3, [f64; 2]); 3]> = Vec::new();
    let mut points = HashSet::new();
    let mut uvs = Vec::new();
    for triangle in &geometry.triangles {
        let mut corners =
            triangle.map(|corner| (place(&corner.position), corner.uv.unwrap_or([0.0; 2])));
        for corner in triangle {
            points.insert(corner.vertex);
            uvs.push(corner.uv.unwrap_or([0.0; 2]));
        }
        if is_mirrored {
            corners.swap(1, 2);
        }
        triangles.push(corners);
    }
    // Each point of each UV is one vertex of the file, as it was: its
    // normal the mean of its corners', so that a normal Blender split
    // doesn't make it two.
    let key = |corner: &geometry::Corner| {
        let [u, v] = corner
            .uv
            .unwrap_or([0.0; 2])
            .map(|value| (value as f32).to_bits());
        (corner.vertex, u, v)
    };
    let mut normals: HashMap<(usize, u32, u32), Vec3> = HashMap::new();
    for triangle in &geometry.triangles {
        let [a, b, c] = triangle.map(|corner| corner.position);
        let face = math::normalize3(&math::cross(&math::sub(&b, &a), &math::sub(&c, &a)))
            .unwrap_or([0.0, 0.0, 1.0]);
        for corner in triangle {
            let normal = corner.normal.unwrap_or(face);
            let sum = normals.entry(key(corner)).or_insert([0.0; 3]);
            *sum = math::add(sum, &normal);
        }
    }
    let corners = geometry
        .triangles
        .iter()
        .map(|triangle| {
            let mut corners = triangle.map(|corner| mesh::Corner {
                position: math::mul_vec(&BLENDER_TO_ROBLOX, &place(&corner.position)),
                normal: math::normalize3(&math::mul_vec(&normal_matrix, &normals[&key(&corner)])),
                uv: corner.uv.unwrap_or([0.0; 2]),
                colour: [1.0; 4],
            });
            if is_mirrored {
                corners.swap(1, 2);
            }
            corners
        })
        .collect();
    Ok(Some(ReadMesh {
        corners,
        hash: hash(&triangles),
        uvs: uvs_hash(points.len(), uvs.into_iter()),
    }))
}

/// A cage's world `cage` with its wrap's scale divided out: on the wrap's
/// node `wrap` turned and moved as it is but not scaled. The scale is the
/// wrap's own, as written, times any its part was given in Blender, so a
/// part scaled in Blender and a `Size` changed are one: the cage's file
/// and origin come back as they were, its part's `Size` its own edit.
fn unscaled(wrap: &Affine, cage: &Affine) -> Option<Affine> {
    let rotation = math::rotation_of(&wrap.linear)?;
    if math::determinant(&wrap.linear).abs() < 1e-12 {
        return None;
    }
    let inverse = math::inverse(&wrap.linear);
    let offset = math::sub(&cage.translation, &wrap.translation);
    Some(Affine {
        linear: math::mul(&rotation, &math::mul(&inverse, &cage.linear)),
        translation: math::add(
            &wrap.translation,
            &math::mul_vec(&rotation, &math::mul_vec(&inverse, &offset)),
        ),
    })
}

/// How far a node is scaled along each of its axes, from its world.
fn scale_in(affine: &Affine) -> Vec3 {
    [0, 1, 2].map(|axis| math::length(&math::column(&affine.linear, axis)))
}

/// Reads the cages back into the tree: each cage's mesh a file for its
/// wrap's property, which is left empty, and its origin where its mesh was
/// moved on its part.
pub fn read(
    scene: &ReadCages,
    dom: &mut WeakDom,
    database: &ReflectionDatabase,
) -> anyhow::Result<Vec<MeshFile>> {
    let class = |node: usize| scene.classes[node].as_deref().unwrap_or_default();
    let mut files = Vec::new();
    let mut found: HashSet<(usize, &'static str)> = HashSet::new();
    let mut unscalable: HashSet<usize> = HashSet::new();
    let mut rescaled: HashSet<usize> = HashSet::new();
    for (&node, cage_node) in scene.cages {
        let object = &scene.objects[node];
        let mut wrap = object.parent;
        while let Some(above) = wrap
            && !scene.referents.contains_key(&above)
        {
            wrap = scene.objects[above].parent;
        }
        let Some(wrap) = wrap else {
            warn!(
                "{} is a cage with no wrap above it, so it's left out",
                object.name
            );
            continue;
        };
        let referent = scene.referents[&wrap];
        let wrap_name = dom.get_by_ref(referent).unwrap().name.clone();
        let Some(cage) = cages_of(database, class(wrap))
            .iter()
            .find(|cage| cage.property == cage_node.property)
        else {
            warn!(
                "{} is the cage {} of {wrap_name}, a {}, which has no such cage, so it's left out",
                object.name,
                cage_node.property,
                class(wrap)
            );
            continue;
        };
        if !found.insert((wrap, cage.property)) {
            warn!(
                "{} is a second {} of {wrap_name}, so it's left out",
                object.name, cage.property
            );
            continue;
        }
        let affine = unscaled(&scene.affines[wrap], &scene.affines[node])
            .with_context(|| format!("{wrap_name} is scaled flat"))?;
        // A part with no InitialSize gives its cages no scale to keep one
        // given in Blender by.
        if let Some(part) = scene.parents[&wrap]
            && let Some(&part_referent) = scene.referents.get(&part)
            && let Some(part_instance) = dom.get_by_ref(part_referent)
            && sizes(Some(part_instance)).is_none()
            && scale_in(&scene.affines[part])
                .iter()
                .any(|scale| (scale - 1.0).abs() > 0.0001)
            && unscalable.insert(wrap)
        {
            warn!(
                "{} is scaled in Blender, and {wrap_name}'s cages with it, but it has no \
                 InitialSize to scale them by, so they come back at their files' size and the \
                 next export draws them so",
                part_instance.name
            );
        }
        // The wrap's own empty scaled in Blender: its world scale isn't its
        // part's `Size` against `InitialSize` as they come back, which hold
        // a scale of the part in Blender, or for a part with no
        // `InitialSize`, written unscaled, the part's scale in Blender. A
        // wrap with children is written unscaled, and a new mesh's
        // `InitialSize` is its own, so neither is told.
        if let Some(part) = scene.parents[&wrap]
            && let Some(&part_referent) = scene.referents.get(&part)
            && !scene.new_meshes.contains(&part_referent)
            && dom.get_by_ref(referent).unwrap().children().is_empty()
            && let Some(part_instance) = dom.get_by_ref(part_referent)
        {
            let expected = if sizes(Some(part_instance)).is_some() {
                scaling(scale_of(Some(part_instance)))
            } else {
                scale_in(&scene.affines[part])
            };
            let wrap_scale = scale_in(&scene.affines[wrap]);
            let is_rescaled = (0..3).any(|axis| {
                let expected = expected[axis];
                (wrap_scale[axis] - expected).abs() > 0.0001 * expected.abs().max(1.0)
            });
            if is_rescaled && rescaled.insert(wrap) {
                warn!(
                    "{wrap_name}'s empty is scaled in Blender, which is dropped: its cages come \
                     back at their files' size, as a wrap's scale is its part's"
                );
            }
        }
        let Some(read) = read_mesh(object, &affine)? else {
            warn!(
                "{} has no faces, so {wrap_name}'s {} comes back empty with no file",
                object.name, cage.property
            );
            set_empty(dom, referent, cage);
            continue;
        };
        let previous = scene
            .held
            .get(&wrap)
            .and_then(|held| held.get(cage.property))
            .filter(|uri| !uri.is_empty())
            .cloned();
        let is_unchanged = previous.is_some() && cage_node.hash.as_deref() == Some(&read.hash);
        if !is_unchanged {
            if let Some(uvs) = &cage_node.uvs
                && *uvs != read.uvs
            {
                warn!(
                    "{wrap_name}'s {} has other points or UVs than it had, and Roblox pairs a \
                     cage's vertices by their UVs, so the clothing may no longer fit",
                    cage.property
                );
            }
            if let Some(loses) = cage_node.loses.as_deref().filter(|loses| !loses.is_empty()) {
                warn!(
                    "{wrap_name}'s {} is a new mesh, which can't hold the {} its mesh file had, \
                     so they're dropped",
                    cage.property,
                    loses.replace(',', " and ")
                );
            }
        }

        // The origin, where the mesh, its wrap's scale divided out, isn't
        // where the generic value puts it on the wrap's part.
        let part_world = scene.parents[&wrap].map_or(Frame::IDENTITY, |part| scene.worlds[part]);
        let noise = scene.noise[node];
        let instance = dom.get_by_ref_mut(referent).unwrap();
        let generic = origin(instance.properties.get(&cage.origin.into()));
        let world = Frame {
            rotation: math::mul(
                &math::rotation_of(&affine.linear).unwrap_or(BLENDER_TO_ROBLOX),
                &math::transpose(&BLENDER_TO_ROBLOX),
            ),
            position: affine.translation,
        };
        if !generic::agree_at(&part_world.mul(&generic), &world, noise) {
            let stored = match instance.properties.get(&cage.origin.into()) {
                Some(Variant::CFrame(cframe)) => *cframe,
                _ => to_model::cframe(&Frame::IDENTITY),
            };
            let native = part_world.inverse().mul(&world);
            instance.properties.insert(
                cage.origin.into(),
                Variant::CFrame(generic::merged_cframe(Some(&stored), &native, noise)),
            );
        }
        set_empty(dom, referent, cage);
        let id = scene.ids.get(&wrap).copied().unwrap_or_default();
        files.push(MeshFile {
            name: format!("{id}.{}.mesh", cage.property),
            node,
            bytes: mesh::write(&read.corners),
            instance: referent,
            property: cage.property.to_owned(),
            previous,
            is_unchanged,
        });
    }

    // A cage the FBX held whose mesh is gone.
    let mut wraps: Vec<usize> = scene.held.keys().copied().collect();
    wraps.sort_unstable();
    for wrap in wraps {
        let Some(&referent) = scene.referents.get(&wrap) else {
            continue;
        };
        for cage in cages_of(database, class(wrap)) {
            let was_held = scene.held[&wrap]
                .get(cage.property)
                .is_some_and(|uri| !uri.is_empty());
            if was_held && !found.contains(&(wrap, cage.property)) {
                let name = &dom.get_by_ref(referent).unwrap().name;
                warn!(
                    "{name}'s {} has no cage mesh under it any more, deleted or moved in \
                     Blender, so it comes back empty with no file",
                    cage.property
                );
            }
        }
    }
    Ok(files)
}

/// Leaves a wrap's cage property empty, and the older id beside it.
fn set_empty(dom: &mut WeakDom, referent: Ref, cage: &Cage) {
    let instance = dom.get_by_ref_mut(referent).unwrap();
    instance
        .properties
        .insert(cage.property.into(), Variant::Content(Content::none()));
    if instance.properties.contains_key(&cage.older.into()) {
        instance
            .properties
            .insert(cage.older.into(), Variant::ContentId(Default::default()));
    }
}
