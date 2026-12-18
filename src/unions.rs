//! Unions (`docs/mapping.md`, Unions): a `PartOperation`'s solved shape,
//! the mesh Roblox solved from its operands, read from its
//! `SolidMeshHolder`; the shape as a union's mesh in the FBX; and a tree's
//! unions made `MeshPart`s of their shapes.
//!
//! `SolidMeshHolder` is a `NetAssetRef` whose blob is, little-endian (read
//! on omni-forge's 185 unions, each to its last byte):
//!
//! ```text
//! u8 3, u8 1
//! u32 size: the bytes after these 14
//! u32 0
//! u32 size again
//! "SolidMesh", u32 0
//! positions: u32 count, u32 0, then f32[3] each
//! normals:   u32 count, u32 0, then f32[3] each
//! UVs:       u32 count, u32 0, then f32[2] each
//! colours:   u32 count, u32 0, then f32[3] each
//! then an index array for each of the four, a corner each, three corners
//! a triangle (the UVs' empty where there are none):
//!            u32 count, u32 0, then count deltas
//! ```
//!
//! A delta is a byte below 64 as it is, a byte of 64 to 127 less 128, and a
//! byte of 128 or more the high 7 bits of a 23-bit value whose next two
//! bytes are its low 16, high byte first; each index is the one before it
//! plus its delta, modulo 2^23, from 0. It is the codec of `rbx_mesh`'s
//! `CSGMDL` version 5 faces, which `rbx_mesh` reads only inside its own
//! layout, after a byte length this blob doesn't have, so it is read here.
//! The positions are in the union's frame at its `InitialSize`, their
//! bounds that size centred on the origin, and each triangle is
//! counter-clockwise seen from outside.

use super::{
    generic,
    math::{self, Vec3},
    mesh, native, schema, shapes,
    to_model::BLENDER_TO_ROBLOX,
    tree::{AssetKey, Assets},
};
use anyhow::{Context, bail, ensure};
use log::warn;
use rbx_dom_weak::{
    Instance, InstanceBuilder, WeakDom,
    types::{CFrame, Ref, Variant, Vector3},
};
use rbx_reflection::ReflectionDatabase;
use std::collections::{BTreeSet, HashSet};

/// On a union's mesh: the centre of its shape's bounds, which Roblox doesn't
/// always solve on the union's origin, as a fraction of their extent on each
/// axis, `x,y,z`; written where it isn't the origin. Coming back, the union
/// is that far from its mesh's bounds.
pub const CENTRE: &str = "roblox_shape_centre";

/// The tag the blob names its kind by.
const TAG: &[u8] = b"SolidMesh";

/// The bytes before the tag.
const HEADER: usize = 14;

/// The largest index a delta reaches, 2^23 - 1.
const INDEX_MASK: u32 = 0x7f_ffff;

/// A union's solved shape, as its `SolidMeshHolder` holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Solved {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colours: Vec<[f32; 3]>,
    pub triangles: Vec<[Corner; 3]>,
}

/// A triangle's corner: its index into each of the shape's arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Corner {
    pub position: u32,
    pub normal: u32,
    /// None where the shape has no UVs.
    pub uv: Option<u32>,
    pub colour: u32,
}

/// A little-endian reader of the blob.
struct Bytes<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> anyhow::Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len())
            .context("The solved mesh ends early")?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn u8(&mut self) -> anyhow::Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> anyhow::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    /// An array's count, and the zero after it.
    fn count(&mut self, what: &str) -> anyhow::Result<usize> {
        let count = self.u32()?;
        let reserved = self.u32()?;
        ensure!(
            reserved == 0,
            "The {what}' count is followed by {reserved}, not 0"
        );
        Ok(count as usize)
    }

    fn floats<const N: usize>(&mut self, what: &str) -> anyhow::Result<Vec<[f32; N]>> {
        let count = self.count(what)?;
        let bytes = self.take(
            count
                .checked_mul(4 * N)
                .context("The solved mesh's count is too large")?,
        )?;
        Ok(bytes
            .chunks_exact(4 * N)
            .map(|item| {
                std::array::from_fn(|at| {
                    f32::from_le_bytes(item[at * 4..at * 4 + 4].try_into().unwrap())
                })
            })
            .collect())
    }

    fn indices(&mut self, what: &str) -> anyhow::Result<Vec<u32>> {
        let count = self.count(what)?;
        ensure!(
            count <= self.bytes.len() - self.at,
            "The {what}' count is past the end of the solved mesh"
        );
        let mut indices = Vec::with_capacity(count);
        let mut index: u32 = 0;
        for _ in 0..count {
            let first = self.u8()?;
            let delta = match first {
                0..64 => i32::from(first),
                64..128 => i32::from(first) - 128,
                128.. => {
                    let [high, low] = [self.u8()?, self.u8()?];
                    i32::from_be_bytes([0, first - 128, high, low])
                }
            };
            index = index.wrapping_add_signed(delta) & INDEX_MASK;
            indices.push(index);
        }
        Ok(indices)
    }
}

/// The solved shape in a `SolidMeshHolder`'s bytes.
pub fn decode(bytes: &[u8]) -> anyhow::Result<Solved> {
    let mut reader = Bytes { bytes, at: 0 };
    let kind = [reader.u8()?, reader.u8()?];
    ensure!(kind == [3, 1], "It starts {kind:?}, not [3, 1]");
    let size = reader.u32()?;
    let reserved = reader.u32()?;
    let again = reader.u32()?;
    ensure!(
        reserved == 0 && again == size,
        "Its header is {size}, {reserved}, {again}, not a size, 0 and the size again: it may be \
         compressed, which isn't read"
    );
    ensure!(
        size as usize == bytes.len() - HEADER,
        "Its header gives {size} bytes after it, and it has {}",
        bytes.len() - HEADER
    );
    let tag = reader.take(TAG.len())?;
    if tag != TAG {
        bail!(
            "It is tagged {:?}, not SolidMesh",
            String::from_utf8_lossy(tag)
        );
    }
    let reserved = reader.u32()?;
    ensure!(reserved == 0, "Its tag is followed by {reserved}, not 0");

    let positions = reader.floats::<3>("positions")?;
    let normals = reader.floats::<3>("normals")?;
    let uvs = reader.floats::<2>("UVs")?;
    let colours = reader.floats::<3>("colours")?;
    let position_indices = reader.indices("position indices")?;
    let normal_indices = reader.indices("normal indices")?;
    let uv_indices = reader.indices("UV indices")?;
    let colour_indices = reader.indices("colour indices")?;
    ensure!(
        reader.at == bytes.len(),
        "{} bytes follow the solved mesh",
        bytes.len() - reader.at
    );

    let corners = position_indices.len();
    ensure!(
        corners % 3 == 0,
        "It has {corners} corners, which make no whole triangles"
    );
    ensure!(
        normal_indices.len() == corners && colour_indices.len() == corners,
        "It has {corners} positions' corners, {} normals' and {} colours'",
        normal_indices.len(),
        colour_indices.len()
    );
    ensure!(
        uv_indices.is_empty() || uv_indices.len() == corners,
        "It has {corners} corners and {} UVs' corners",
        uv_indices.len()
    );
    for (indices, count, what) in [
        (&position_indices, positions.len(), "position"),
        (&normal_indices, normals.len(), "normal"),
        (&uv_indices, uvs.len(), "UV"),
        (&colour_indices, colours.len(), "colour"),
    ] {
        if let Some(index) = indices.iter().find(|&&index| index as usize >= count) {
            bail!("A corner's {what} is {index}, of {count}");
        }
    }
    let triangles = (0..corners / 3)
        .map(|triangle| {
            std::array::from_fn(|corner| {
                let at = triangle * 3 + corner;
                Corner {
                    position: position_indices[at],
                    normal: normal_indices[at],
                    uv: uv_indices.get(at).copied(),
                    colour: colour_indices[at],
                }
            })
        })
        .collect();
    Ok(Solved {
        positions,
        normals,
        uvs,
        colours,
        triangles,
    })
}

/// Whether instances of the class are unions.
pub fn is_union(database: &ReflectionDatabase, class: &str) -> bool {
    schema::is_a(database, class, "PartOperation")
}

/// A union's solved shape: `None` where it has none in `SolidMeshHolder`,
/// as an older or a published union has, and an error where it doesn't read.
pub fn solved(instance: &Instance) -> anyhow::Result<Option<Solved>> {
    match instance.properties.get(&"SolidMeshHolder".into()) {
        Some(Variant::NetAssetRef(holder)) if !holder.data().is_empty() => {
            decode(holder.data()).map(Some)
        }
        _ => Ok(None),
    }
}

/// The solved shape of an instance that is a union and has one that reads.
pub fn of(database: &ReflectionDatabase, instance: &Instance) -> Option<Solved> {
    if !is_union(database, &instance.class) {
        return None;
    }
    solved(instance).ok().flatten()
}

/// Why a union has no mesh, for its warning, where it has none.
pub fn why_none(instance: &Instance) -> Option<String> {
    match solved(instance) {
        Ok(Some(_)) => None,
        Ok(None) => Some(
            "it holds no solved mesh in SolidMeshHolder (an older union's MeshData and a published \
             union's asset aren't read)"
                .to_owned(),
        ),
        Err(error) => Some(format!("its SolidMeshHolder can't be read: {error:#}")),
    }
}

/// The bounds of the points the shape's triangles use, low and high.
fn bounds(solved: &Solved) -> (Vec3, Vec3) {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for triangle in &solved.triangles {
        for corner in triangle {
            let position = solved.positions[corner.position as usize];
            for axis in 0..3 {
                low[axis] = low[axis].min(f64::from(position[axis]));
                high[axis] = high[axis].max(f64::from(position[axis]));
            }
        }
    }
    (low, high)
}

/// The extent of the shape's positions.
fn extent(solved: &Solved) -> Vec3 {
    let (low, high) = bounds(solved);
    [0, 1, 2].map(|axis| (high[axis] - low[axis]).max(0.0))
}

/// The centre of the shape's bounds as a fraction of their extent on each
/// axis, 0 on an axis it has none.
pub fn centre(solved: &Solved) -> Vec3 {
    let (low, high) = bounds(solved);
    [0, 1, 2].map(|axis| {
        let extent = high[axis] - low[axis];
        if extent > 0.0 {
            (low[axis] + high[axis]) / 2.0 / extent
        } else {
            0.0
        }
    })
}

/// Where the centre of a union's shape is from its origin, at its `Size`.
fn centre_offset(instance: &Instance, solved: &Solved, initial: Vec3) -> Vec3 {
    let size = match instance.properties.get(&"Size".into()) {
        Some(Variant::Vector3(size)) => [size.x, size.y, size.z].map(f64::from),
        _ => initial,
    };
    let centre = centre(solved);
    let extent = extent(solved);
    [0, 1, 2].map(|axis| centre[axis] * extent[axis] * size[axis] / initial[axis])
}

/// [`CENTRE`]'s text.
pub fn write_centre(centre: Vec3) -> String {
    format!("{},{},{}", centre[0], centre[1], centre[2])
}

/// [`CENTRE`]'s value, `None` where it isn't three numbers.
pub fn read_centre(text: &str) -> Option<Vec3> {
    let values: Vec<f64> = text
        .split(',')
        .map(|value| value.trim().parse().ok())
        .collect::<Option<_>>()?;
    let centre: Vec3 = values.try_into().ok()?;
    centre
        .iter()
        .all(|value| value.is_finite())
        .then_some(centre)
}

/// The size the shape is solved at: the union's `InitialSize`, or the
/// shape's extent on an axis where that isn't a size.
pub fn initial_size(instance: &Instance, solved: &Solved) -> Vec3 {
    let extent = extent(solved);
    let initial = match instance.properties.get(&"InitialSize".into()) {
        Some(Variant::Vector3(size)) => [size.x, size.y, size.z].map(f64::from),
        _ => extent,
    };
    [0, 1, 2].map(|axis| {
        if initial[axis].is_finite() && initial[axis] > 0.0 {
            initial[axis]
        } else {
            extent[axis]
        }
    })
}

/// The triangles kept: a triangle that uses a point twice, or the points of
/// a triangle before it, is left out, as Blender's importer leaves it out.
fn kept(solved: &Solved) -> Vec<[Corner; 3]> {
    let mut seen = HashSet::new();
    solved
        .triangles
        .iter()
        .copied()
        .filter(|[a, b, c]| {
            a.position != b.position && b.position != c.position && a.position != c.position
        })
        .filter(|triangle| {
            let mut sorted = triangle.map(|corner| corner.position);
            sorted.sort_unstable();
            seen.insert(sorted)
        })
        .collect()
}

/// A union's FBX geometry, in its node's space as `native::geometry` gives a
/// part's: the shape scaled on each axis by `size` over `initial`, as Roblox
/// draws it, each point once and each corner with its normal. The shape's
/// colours aren't kept: a union of `UsePartColor` is drawn in its `Color`.
pub fn geometry(solved: &Solved, size: [f32; 3], initial: Vec3) -> shapes::Mesh {
    let scale: Vec3 = [0, 1, 2].map(|axis| {
        if initial[axis] > 0.0 {
            f64::from(size[axis]) / initial[axis]
        } else {
            1.0
        }
    });
    let triangles = kept(solved);
    let mut point_of = vec![usize::MAX; solved.positions.len()];
    let mut mesh = shapes::Mesh::default();
    for triangle in &triangles {
        let corners = triangle.map(|corner| {
            let at = corner.position as usize;
            if point_of[at] == usize::MAX {
                point_of[at] = mesh.positions.len();
                let position = solved.positions[at];
                mesh.positions.push(
                    [0, 1, 2].map(|axis| shapes::exact(f64::from(position[axis]) * scale[axis])),
                );
            }
            point_of[at]
        });
        let [a, b, c] = corners.map(|point| mesh.positions[point]);
        let face_normal = math::normalize3(&math::cross(&math::sub(&b, &a), &math::sub(&c, &a)))
            .unwrap_or([0.0, 1.0, 0.0]);
        mesh.normals.push(
            triangle
                .iter()
                .map(|corner| {
                    let normal = solved.normals[corner.normal as usize].map(f64::from);
                    // A normal is scaled by the inverse of the scale.
                    let scaled = [0, 1, 2].map(|axis| normal[axis] / scale[axis]);
                    math::normalize3(&scaled)
                        .unwrap_or(face_normal)
                        .map(shapes::exact)
                })
                .collect(),
        );
        mesh.polygons.push(corners.to_vec());
    }
    mesh.turned(&math::transpose(&BLENDER_TO_ROBLOX))
}

/// The shape as a Roblox mesh file, version 2.00, as it is solved: at the
/// union's `InitialSize`, white, with no UVs.
pub fn mesh_file(solved: &Solved) -> Vec<u8> {
    let (low, high) = bounds(solved);
    let middle: Vec3 = std::array::from_fn(|axis| (low[axis] + high[axis]) / 2.0);
    let triangles: Vec<[mesh::Corner; 3]> = kept(solved)
        .iter()
        .map(|triangle| {
            triangle.map(|corner| mesh::Corner {
                position: {
                    let position = solved.positions[corner.position as usize].map(f64::from);
                    math::sub(&position, &middle)
                },
                normal: math::normalize3(&solved.normals[corner.normal as usize].map(f64::from)),
                uv: [0.0, 0.0],
                colour: [1.0; 4],
            })
        })
        .collect();
    mesh::write(&triangles)
}

/// The tree with each union under `roots` that has a solved shape made a
/// `MeshPart` of it, each instance at its own referent, so that every Ref
/// to a union is one to its `MeshPart`; and the assets with each such
/// `MeshPart`'s mesh file, by its instance. A `MeshPart` keeps each
/// property of the union's that `MeshPart` has but the physics data Roblox
/// works out from a mesh, and its tags, attributes and children; the rest
/// are left out, as one warning lists. A `NegateOperation`, which a
/// `MeshPart` would make solid, and a union whose shape can't be read stay
/// as they are, with a warning.
pub fn as_mesh_parts(
    dom: &WeakDom,
    roots: &[Ref],
    assets: &Assets,
    database: &ReflectionDatabase,
) -> anyhow::Result<(WeakDom, Assets)> {
    let mut converted = copy(dom);
    let mut assets = assets.clone();
    let mut left_out: BTreeSet<String> = BTreeSet::new();
    let mut no_colour = Vec::new();
    let mut moved = Vec::new();
    for referent in generic::walk(dom, roots)?
        .into_iter()
        .map(|walk| walk.referent)
    {
        let instance = dom.get_by_ref(referent).unwrap();
        if !is_union(database, &instance.class) {
            continue;
        }
        if schema::is_a(database, &instance.class, "NegateOperation") {
            warn!(
                "{} stays a NegateOperation: a MeshPart of its shape would be solid",
                instance.name
            );
            continue;
        }
        // One that can't be read stays an empty, as the writer warns.
        let Ok(Some(solved)) = solved(instance) else {
            continue;
        };
        if matches!(
            instance.properties.get(&"UsePartColor".into()),
            Some(Variant::Bool(false))
        ) {
            no_colour.push(instance.name.clone());
        }
        let part = converted.get_by_ref_mut(referent).unwrap();
        let class = part.class.as_str().to_owned();
        part.properties.retain(|name, _| {
            let is_kept = schema::SET_APART.contains(&name.as_str())
                || match schema::lookup(database, "MeshPart", name) {
                    schema::Known::Serialised { name, .. } => !native::PHYSICS.contains(&name),
                    schema::Known::Unknown => !matches!(
                        schema::lookup(database, &class, name),
                        schema::Known::Serialised { .. }
                    ),
                    _ => false,
                };
            if !is_kept {
                left_out.insert(name.to_string());
            }
            is_kept
        });
        part.class = "MeshPart".into();
        let initial = initial_size(instance, &solved);
        moved.push((referent, centre_offset(instance, &solved, initial)));
        part.properties.insert(
            "InitialSize".into(),
            Variant::Vector3({
                let [x, y, z] = initial.map(|value| value as f32);
                rbx_dom_weak::types::Vector3::new(x, y, z)
            }),
        );
        assets
            .0
            .insert(AssetKey::Instance(referent), mesh_file(&solved));
    }
    for (referent, offset) in moved {
        move_to_centre(&mut converted, referent, offset, database);
    }
    if !left_out.is_empty() {
        warn!(
            "The unions made MeshParts leave out what a MeshPart doesn't have, or works out again \
             from its mesh: {}",
            left_out.into_iter().collect::<Vec<_>>().join(", ")
        );
    }
    if !no_colour.is_empty() {
        warn!(
            "{} had UsePartColor off, and as MeshParts they are drawn in their Color, not their \
             operands' colours",
            no_colour.join(", ")
        );
    }
    Ok((converted, assets))
}

/// The classes Roblox places at their part's centre, or on its faces, which
/// move with a `MeshPart` made of a shape off its union's origin.
const AT_CENTRE: [&str; 10] = [
    "Light",
    "Sound",
    "Fire",
    "Smoke",
    "Sparkles",
    "ParticleEmitter",
    "BillboardGui",
    "ProximityPrompt",
    "SurfaceGui",
    "Decal",
];

/// A part moved by `offset` in its own frame, to the centre of its mesh, as
/// a `MeshPart` is at its mesh's centre and a union's shape may be off its
/// origin: what is placed on it, its pivot, the `Attachment`s under it, the
/// joints' `C0` and `C1` on it and a `WeldConstraint`'s `CFrame0`, stays
/// where it was. What Roblox places at its centre moves with it, with a
/// warning.
fn move_to_centre(dom: &mut WeakDom, part: Ref, offset: Vec3, database: &ReflectionDatabase) {
    if offset == [0.0; 3] {
        return;
    }
    // T(-offset) * cframe: a place in the part's frame, kept in the world.
    let back = |cframe: &mut CFrame| {
        let [x, y, z] = offset.map(|value| value as f32);
        let position = cframe.position;
        cframe.position = Vector3::new(position.x - x, position.y - y, position.z - z);
    };
    // cframe * T(offset): a place moved along its own axes.
    let along = |cframe: &mut CFrame| {
        let [x, y, z] = offset.map(|value| value as f32);
        let turn = cframe.orientation;
        let along = |row: Vector3| row.x * x + row.y * y + row.z * z;
        let position = cframe.position;
        cframe.position = Vector3::new(
            position.x + along(turn.x),
            position.y + along(turn.y),
            position.z + along(turn.z),
        );
    };
    let instance = dom.get_by_ref_mut(part).unwrap();
    let name = instance.name.clone();
    if let Some(Variant::CFrame(cframe)) = instance.properties.get_mut(&"CFrame".into()) {
        along(cframe);
    }
    if let Some(Variant::CFrame(pivot)) = instance.properties.get_mut(&"PivotOffset".into()) {
        back(pivot);
    }
    let children = instance.children().to_vec();
    let mut at_centre = Vec::new();
    for child in children {
        let child = dom.get_by_ref_mut(child).unwrap();
        if (child.class == "Attachment" || child.class == "Bone")
            && let Some(Variant::CFrame(cframe)) = child.properties.get_mut(&"CFrame".into())
        {
            back(cframe);
        } else if AT_CENTRE
            .iter()
            .any(|class| schema::is_a(database, &child.class, class))
        {
            at_centre.push(format!("{} ({})", child.name, child.class));
        }
    }
    if !at_centre.is_empty() {
        warn!(
            "{name}'s shape is off its origin, so as a MeshPart it is {:.3} studs from where it \
             was, and so is what Roblox places at its centre or on its faces: {}",
            math::length(&offset),
            at_centre.join(", ")
        );
    }
    let joints: Vec<Ref> = dom
        .descendants()
        .filter(|instance| {
            ["Part0", "Part1"].iter().any(|name| {
                matches!(instance.properties.get(&(*name).into()), Some(Variant::Ref(to)) if *to == part)
            })
        })
        .map(|instance| instance.referent())
        .collect();
    for joint in joints {
        let joint = dom.get_by_ref_mut(joint).unwrap();
        let is_on = |joint: &Instance, end: &str| matches!(joint.properties.get(&end.into()), Some(Variant::Ref(to)) if *to == part);
        let (is_part0, is_part1) = (is_on(joint, "Part0"), is_on(joint, "Part1"));
        for (is_moved, frame) in [(is_part0, "C0"), (is_part1, "C1")] {
            if is_moved
                && let Some(Variant::CFrame(cframe)) = joint.properties.get_mut(&frame.into())
            {
                back(cframe);
            }
        }
        // A WeldConstraint's CFrame0 is Part1 in Part0's frame.
        if let Some(Variant::CFrame(cframe)) = joint.properties.get_mut(&"CFrame0".into()) {
            if is_part1 {
                along(cframe);
            }
            if is_part0 {
                back(cframe);
            }
        }
    }
}

/// A copy of the tree, each instance at its own referent.
fn copy(dom: &WeakDom) -> WeakDom {
    let builder = |instance: &Instance| {
        InstanceBuilder::new(instance.class)
            .with_referent(instance.referent())
            .with_name(instance.name.clone())
            .with_properties(instance.properties.clone())
    };
    let mut copied = WeakDom::new(builder(dom.root()));
    let mut stack: Vec<Ref> = dom.root().children().iter().rev().copied().collect();
    while let Some(referent) = stack.pop() {
        let instance = dom.get_by_ref(referent).unwrap();
        copied.insert(instance.parent(), builder(instance));
        // `insert` gives a new UniqueId to one it holds already, as each
        // instance of a tree written with none has 0.
        if let Some(unique_id) = instance.properties.get(&"UniqueId".into()) {
            copied
                .get_by_ref_mut(referent)
                .unwrap()
                .properties
                .insert("UniqueId".into(), unique_id.clone());
        }
        stack.extend(instance.children().iter().rev());
    }
    copied
}
