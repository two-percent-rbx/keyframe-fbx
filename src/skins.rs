//! Skinned `MeshPart`s as FBX skins (`docs/mapping.md`, Skinned meshes): a
//! `Skin` deformer on the part's geometry with a `Cluster` for each of its
//! mesh file's bones, on the armature's bone of that name, and a
//! `BindPose`; and back, a skinned mesh file of the clusters' weights.

use super::{
    encoding,
    export::object_name,
    looks,
    math::{self, Frame},
    mesh,
    writer::{Node, Value},
};

/// The custom property of a skinned part's mesh that holds its skin's bones
/// as its mesh file had them.
pub const SKIN: &str = "roblox_skin";
/// The custom property of a skinned part's mesh that holds the hash of its
/// weights, by which the reader knows they weren't changed.
pub const SKIN_HASH: &str = "roblox_skin_hash";
/// The custom property, 1, of a skinned part's mesh whose mesh file has FACS
/// data, which a new mesh file can't hold.
pub const FACS: &str = "roblox_facs";

/// A skin's bone as `roblox_skin` holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub name: String,
    /// Its parent's name, empty for none.
    pub parent: String,
    pub cull_distance: f32,
    /// Whether its cluster's `TransformLink` is its record.
    pub is_linked: bool,
    /// Its frame at bind in the part's space at its `Size`, as a `CFrame`'s
    /// components.
    pub record: [f32; 12],
}

/// `roblox_skin`: each bone an item of its name, its parent's name, its
/// cull distance, `1` where its cluster's link is its record, and its
/// record's twelve components.
pub fn write_stored(stored: &[Stored]) -> String {
    encoding::write_items(stored.iter().map(|bone| {
        let mut fields = vec![
            bone.name.clone(),
            bone.parent.clone(),
            bone.cull_distance.to_string(),
            if bone.is_linked { "1" } else { "0" }.to_owned(),
        ];
        fields.extend(bone.record.iter().map(f32::to_string));
        fields
    }))
}

/// `roblox_skin` read back; `None` where it isn't as the writer writes it.
pub fn read_stored(text: &str) -> Option<Vec<Stored>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    encoding::read_items(text)
        .into_iter()
        .map(|fields| {
            let [name, parent, cull, linked, values @ ..] = &fields[..] else {
                return None;
            };
            if values.len() != 12 {
                return None;
            }
            let mut record = [0.0f32; 12];
            for (value, text) in record.iter_mut().zip(values) {
                *value = text.parse().ok()?;
            }
            Some(Stored {
                name: name.clone(),
                parent: parent.clone(),
                cull_distance: cull.parse().ok()?,
                is_linked: linked == "1",
                record,
            })
        })
        .collect()
}

/// The hash of a skin's weights: each point's bones, by name, and weights
/// out of 255, in the geometry's order.
pub fn weights_hash(points: &[Vec<(String, u8)>]) -> String {
    let mut text = Vec::new();
    for point in points {
        let mut sorted: Vec<&(String, u8)> =
            point.iter().filter(|(_, weight)| *weight > 0).collect();
        sorted.sort();
        for (name, weight) in sorted {
            text.extend_from_slice(name.as_bytes());
            text.push(0);
            text.extend_from_slice(weight.to_string().as_bytes());
            text.push(0);
        }
        text.push(b'\n');
    }
    looks::image_hash(&text)
}

/// A frame as an FBX matrix: 16 values by columns, the move in the last.
pub fn matrix(frame: &Frame) -> Vec<f64> {
    let mut values = Vec::with_capacity(16);
    for column in 0..3 {
        values.extend((0..3).map(|row| frame.rotation[row][column]));
        values.push(0.0);
    }
    values.extend_from_slice(&frame.position);
    values.push(1.0);
    values
}

/// A cluster the writer writes: its bone's model, the bone's world at bind
/// in the file and each point it moves with its weight.
pub struct ClusterOut {
    pub bone: i64,
    pub link: Frame,
    pub points: Vec<(i32, f64)>,
}

/// A skin the writer writes, its frames the file's.
pub struct SkinOut {
    pub name: String,
    pub geometry: i64,
    pub mesh_world: Frame,
    pub armature_world: Frame,
    pub clusters: Vec<ClusterOut>,
    /// The models of the bind pose, each at its world at bind: the mesh, the
    /// armature and the clusters' bones.
    pub pose: Vec<(i64, Frame)>,
}

/// What the writer adds for skins: their objects, their connections and
/// how many deformers and poses they are.
#[derive(Default)]
pub struct Written {
    pub objects: Vec<Node>,
    pub connections: Vec<Node>,
    pub deformers: usize,
    pub poses: usize,
}

fn connection(child: i64, parent: i64) -> Node {
    Node::new("C", vec!["OO".into(), child.into(), parent.into()])
}

/// A skin's `Skin` deformer, its clusters, as Blender writes them, and its
/// `BindPose`.
pub fn write(skin: &SkinOut, new_id: &mut dyn FnMut() -> i64, written: &mut Written) {
    let skin_id = new_id();
    written.objects.push(
        Node::new(
            "Deformer",
            vec![
                skin_id.into(),
                object_name(&skin.name, "Deformer"),
                "Skin".into(),
            ],
        )
        .with(Node::new("Version", vec![101i32.into()]))
        .with(Node::new("Link_DeformAcuracy", vec![50.0.into()])),
    );
    written.connections.push(connection(skin_id, skin.geometry));
    written.deformers += 1;
    for cluster in &skin.clusters {
        let id = new_id();
        // The mesh's place on its bone at bind.
        let transform = cluster.link.inverse().mul(&skin.mesh_world);
        let mut node = Node::new(
            "Deformer",
            vec![
                id.into(),
                object_name(&skin.name, "SubDeformer"),
                "Cluster".into(),
            ],
        )
        .with(Node::new("Version", vec![100i32.into()]))
        .with(Node::new("UserData", vec!["".into(), "".into()]));
        if !cluster.points.is_empty() {
            node = node
                .with(Node::new(
                    "Indexes",
                    vec![Value::I32Array(
                        cluster.points.iter().map(|&(point, _)| point).collect(),
                    )],
                ))
                .with(Node::new(
                    "Weights",
                    vec![Value::F64Array(
                        cluster.points.iter().map(|&(_, weight)| weight).collect(),
                    )],
                ));
        }
        written.objects.push(
            node.with(Node::new(
                "Transform",
                vec![Value::F64Array(matrix(&transform))],
            ))
            .with(Node::new(
                "TransformLink",
                vec![Value::F64Array(matrix(&cluster.link))],
            ))
            .with(Node::new(
                "TransformAssociateModel",
                vec![Value::F64Array(matrix(&skin.armature_world))],
            )),
        );
        written.connections.push(connection(id, skin_id));
        written.connections.push(connection(cluster.bone, id));
        written.deformers += 1;
    }
    let pose_id = new_id();
    let mut pose = Node::new(
        "Pose",
        vec![
            pose_id.into(),
            object_name(&skin.name, "Pose"),
            "BindPose".into(),
        ],
    )
    .with(Node::new("Type", vec!["BindPose".into()]))
    .with(Node::new("Version", vec![100i32.into()]))
    .with(Node::new(
        "NbPoseNodes",
        vec![(skin.pose.len() as i32).into()],
    ));
    for (model, world) in &skin.pose {
        pose = pose.with(
            Node::new("PoseNode", vec![])
                .with(Node::new("Node", vec![(*model).into()]))
                .with(Node::new("Matrix", vec![Value::F64Array(matrix(world))])),
        );
    }
    written.objects.push(pose);
    written.poses += 1;
}

/// A vertex's weights as a mesh file holds them: its four largest, scaled
/// to add to 255, a weight's remainder going to the largest remainders.
/// Empty for a vertex with no weight.
pub fn envelope(weights: &[(u16, f64)]) -> mesh::Envelope {
    let mut sorted: Vec<(u16, f64)> = weights
        .iter()
        .copied()
        .filter(|&(_, weight)| weight.is_finite() && weight > 0.0)
        .collect();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    sorted.truncate(4);
    let sum: f64 = sorted.iter().map(|&(_, weight)| weight).sum();
    let mut envelope = [(0u16, 0u8); 4];
    if sum <= 0.0 {
        return envelope;
    }
    let scaled: Vec<f64> = sorted
        .iter()
        .map(|&(_, weight)| weight / sum * 255.0)
        .collect();
    let mut amounts: Vec<u32> = scaled.iter().map(|value| value.floor() as u32).collect();
    let left = 255 - amounts.iter().sum::<u32>().min(255);
    let mut by_remainder: Vec<usize> = (0..scaled.len()).collect();
    by_remainder.sort_by(|&a, &b| {
        let remainder = |at: usize| scaled[at] - scaled[at].floor();
        remainder(b).total_cmp(&remainder(a)).then(a.cmp(&b))
    });
    for at in by_remainder.into_iter().cycle().take(left as usize) {
        amounts[at] += 1;
    }
    let mut slot = 0;
    for (&(bone, _), &amount) in sorted.iter().zip(&amounts) {
        if amount == 0 {
            continue;
        }
        envelope[slot] = (bone, amount as u8);
        slot += 1;
    }
    envelope
}

/// Whether two frames in a part's space are one within the float32 noise of
/// the larger of their coordinates and the part's place.
pub fn is_same_record(a: &Frame, b: &Frame, scale: f64, turn: f64) -> bool {
    let tolerance = |value: f64| {
        let larger = value.abs().max(scale.abs()) as f32;
        (16.0 * f64::from(larger.next_up() - larger)).max(super::generic::NOISE_FLOOR)
    };
    let is_near = (0..3).all(|axis| {
        (a.position[axis] - b.position[axis]).abs()
            <= tolerance(a.position[axis].abs().max(b.position[axis].abs()))
    });
    let is_turned_alike = (0..3).all(|row| {
        (0..3).all(|column| {
            (a.rotation[row][column] - b.rotation[row][column]).abs() <= 0.0001 + turn
        })
    });
    is_near && is_turned_alike && math::determinant(&a.rotation) > 0.0
}

/// A cluster as the reader sees it: its bone's name, the names of the bones
/// above it, nearest first, its bone's world at bind in Roblox's world, and
/// each point it moves with its weight.
pub struct ClusterIn {
    pub name: String,
    pub ancestors: Vec<String>,
    pub link: Frame,
    /// How far, in radians, its bind may come back turned past the unedited
    /// level: Blender rebuilds a bone from its head and tail in float32, so a
    /// short bone far from the origin comes back turned (see
    /// `generic::Noise`).
    pub turn: f64,
    pub weights: Vec<(usize, f64)>,
}

/// A skinned part's mesh as the reader has it.
pub struct ReadSkin<'a> {
    /// The part's name, whose bone takes a point that no cluster moves.
    pub name: &'a str,
    /// Its triangles in its part's space, and each corner's point.
    pub triangles: &'a [[mesh::Corner; 3]],
    pub points: &'a [[usize; 3]],
    /// Its mesh's place.
    pub frame: Frame,
    pub clusters: &'a [ClusterIn],
    pub stored: Option<&'a [Stored]>,
    pub stored_hash: Option<&'a str>,
    /// The largest coordinate of the mesh's place, the scale of its noise.
    pub scale: f64,
}

/// A skinned mesh file the reader writes.
pub struct ReadOut {
    pub bytes: Vec<u8>,
    /// Whether the skin is the one the FBX was written with.
    pub is_unchanged: bool,
    /// How many points no cluster moves.
    pub unweighted: usize,
    /// How many points more than four bones move, which keep the four
    /// largest.
    pub over_four: usize,
    /// The bones whose record is the one stored only within the turn
    /// Blender's float32 rebuild of a bone allows (`ClusterIn::turn`), with
    /// that turn in radians: an edit up to it can't be told from the noise.
    pub kept_in_noise: Vec<(String, f64)>,
}

/// A record as a frame, its rotation made one.
pub fn stored_frame(record: &[f32; 12]) -> Frame {
    super::native::record_frame(
        record,
        &super::native::Space {
            centre: [0.0; 3],
            scale: [1.0; 3],
        },
    )
}

/// The skinned mesh file of a part's mesh and its clusters: a bone for each
/// bone `roblox_skin` names that still has a cluster, then each other bone
/// whose cluster moves a point; each record the stored one where it holds,
/// else its cluster's bind in the part's space; a record whose cluster binds
/// elsewhere (a joint's bone) is always the stored one.
pub fn read(skin: &ReadSkin) -> ReadOut {
    let point_count = skin
        .points
        .iter()
        .flatten()
        .copied()
        .chain(
            skin.clusters
                .iter()
                .flat_map(|cluster| cluster.weights.iter().map(|&(point, _)| point)),
        )
        .max()
        .map_or(0, |last| last + 1);
    let mut by_point: Vec<Vec<(String, u8)>> = vec![Vec::new(); point_count];
    for cluster in skin.clusters {
        for &(point, weight) in &cluster.weights {
            let amount = (weight * 255.0).round().clamp(0.0, 255.0) as u8;
            if amount > 0 {
                by_point[point].push((cluster.name.clone(), amount));
            }
        }
    }
    let is_weights_unchanged = skin.stored_hash == Some(weights_hash(&by_point).as_str());

    // The bones: the stored ones with a cluster, then the new ones.
    let has_cluster = |name: &str| skin.clusters.iter().any(|cluster| cluster.name == name);
    let mut list: Vec<(String, Option<&Stored>)> = Vec::new();
    for stored in skin.stored.into_iter().flatten() {
        if has_cluster(&stored.name) && !list.iter().any(|(name, _)| *name == stored.name) {
            list.push((stored.name.clone(), Some(stored)));
        }
    }
    for cluster in skin.clusters {
        let moves = cluster.weights.iter().any(|&(_, weight)| weight > 0.0);
        if moves && !list.iter().any(|(name, _)| *name == cluster.name) {
            list.push((cluster.name.clone(), None));
        }
    }
    let index_of = |name: &str| {
        list.iter()
            .position(|(found, _)| found == name)
            .map(|at| at as u16)
    };
    let mut is_unchanged =
        is_weights_unchanged && skin.stored.is_some_and(|stored| stored.len() == list.len());
    let mut kept_in_noise = Vec::new();
    let bones: Vec<super::mesh_file::Bone> = list
        .iter()
        .map(|(name, stored)| {
            let cluster = skin
                .clusters
                .iter()
                .find(|cluster| cluster.name == *name)
                .expect("a bone of the list has its cluster");
            let parent = stored
                .and_then(|stored| index_of(&stored.parent))
                .or_else(|| {
                    cluster
                        .ancestors
                        .iter()
                        .find_map(|ancestor| index_of(ancestor))
                })
                .filter(|&parent| list[usize::from(parent)].0 != *name);
            let bound = skin.frame.inverse().mul(&cluster.link);
            // Roblox bends a part-named bone's vertices by its part's `CFrame`,
            // not its record, so a record whose cluster binds at a joint's
            // bone stays as stored where the joint's pivot moves.
            let record = match stored {
                Some(stored) if !stored.is_linked => stored.record,
                Some(stored)
                    if is_same_record(
                        &stored_frame(&stored.record),
                        &bound,
                        skin.scale,
                        cluster.turn,
                    ) =>
                {
                    if !is_same_record(&stored_frame(&stored.record), &bound, skin.scale, 0.0) {
                        kept_in_noise.push((name.clone(), cluster.turn));
                    }
                    stored.record
                }
                _ => {
                    is_unchanged = false;
                    super::native::record_values(&bound)
                }
            };
            super::mesh_file::Bone {
                name: name.clone(),
                parent,
                cull_distance: stored.map_or(0.0, |stored| stored.cull_distance),
                cframe: record,
            }
        })
        .collect();

    // Each point's weights, by its bones' places in the list.
    let mut weights: Vec<Vec<(u16, f64)>> = vec![Vec::new(); point_count];
    for cluster in skin.clusters {
        let Some(bone) = index_of(&cluster.name) else {
            continue;
        };
        for &(point, weight) in &cluster.weights {
            match weights[point].iter_mut().find(|(found, _)| *found == bone) {
                Some((_, sum)) => *sum += weight,
                None => weights[point].push((bone, weight)),
            }
        }
    }
    let own = index_of(skin.name).unwrap_or(0);
    let found: Vec<mesh::Envelope> = weights.iter().map(|weights| envelope(weights)).collect();
    // A point no face uses isn't written, so it doesn't count.
    let mut is_used = vec![false; point_count];
    for &point in skin.points.iter().flatten() {
        is_used[point] = true;
    }
    let unweighted = (0..point_count)
        .filter(|&point| is_used[point] && found[point][0].1 == 0)
        .count();
    let over_four = (0..point_count)
        .filter(|&point| {
            is_used[point] && weights[point].iter().filter(|&&(_, w)| w > 0.0).count() > 4
        })
        .count();
    let envelopes_by_point: Vec<mesh::Envelope> = found
        .into_iter()
        .map(|found| {
            if found[0].1 == 0 {
                [(own, 255), (0, 0), (0, 0), (0, 0)]
            } else {
                found
            }
        })
        .collect();
    let envelopes: Vec<[mesh::Envelope; 3]> = skin
        .points
        .iter()
        .map(|points| points.map(|point| envelopes_by_point[point]))
        .collect();
    ReadOut {
        bytes: mesh::write_skinned(skin.triangles, &envelopes, &bones),
        is_unchanged,
        unweighted,
        over_four,
        kept_in_noise,
    }
}
