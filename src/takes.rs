//! A tree's `KeyframeSequence`s as animation takes on its armatures, and
//! back (`docs/mapping.md`, Animations; slice 5). The writer makes each
//! sequence that an FBX can carry a take on the bones of its assembly and
//! stores the sequence on its empty; the reader matches each take to its
//! empty, gives back the stored sequence where the take still plays it, and
//! fits the take again where it doesn't.

use super::{
    FaceChannel, Faces, Sampler, clip_from_scene_with, curves,
    encoding::{Custom, Raw},
    export::{self, Checked},
    fit, frame_tick,
    generic::{self, Read, Walked},
    local_matrix, looks, math,
    math::{Frame, Mat3, Quat, Vec3},
    model, names,
    native::{self, Layout},
    reader::{Node as ReaderNode, Property},
    scene::{self, Axis, Kind, Objects, Scene, TICKS_PER_SECOND},
    schema,
    sequence::{self, FACE_CONTROLS, FRAME_RATES, Sequence},
    to_model::CENTIMETRES_PER_STUD,
    write_keyframe_sequence,
};
use log::{debug, warn};
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{Ref, Variant},
};
use rbx_reflection::ReflectionDatabase;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
};

mod curve_refit;
mod face_rig;

pub use face_rig::FaceOut;

/// The custom property of a sequence's empty that holds the sequence, an
/// `.rbxm` in base64.
pub const SEQUENCE: &str = "roblox_sequence";
pub const NLERP: &str = "roblox_nlerp";
pub const HELD: &str = "roblox_held";
/// The custom property of a face control bone (`docs/mapping.md`, The face,
/// As built (slice 9)): the name of the FACS control it stands for, or empty
/// on the `FaceControls` bone the controls hang from. Such a bone stands for
/// no instance.
pub const FACE_CONTROL: &str = "roblox_face_control";
/// Where the `FaceControls` bone rests on its head's bone, and how far apart
/// its controls rest along its Z, in studs: off each bone's Y, along which
/// Blender's importer joins a bone to its parent's tail and so takes away
/// its moves.
const FACE_CONTROLS_OFFSET: f64 = 0.5;
const FACE_CONTROL_SPACING: f64 = 0.1;

/// A take's name: the sequence's with `%`, `#` and `|` escaped as a URL
/// escapes them, so that it holds no `|` and no `#` but its id's.
pub fn escape(name: &str) -> String {
    name.replace('%', "%25")
        .replace('#', "%23")
        .replace('|', "%7C")
}

/// A name `escape` wrote, as it was.
pub fn unescape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let code = rest.get(at + 1..at + 3).map(str::to_ascii_uppercase);
        match code.as_deref() {
            Some("25") => out.push('%'),
            Some("23") => out.push('#'),
            Some("7C") => out.push('|'),
            _ => {
                out.push('%');
                rest = &rest[at + 1..];
                continue;
            }
        }
        rest = &rest[at + 3..];
    }
    out.push_str(rest);
    out
}

/// A sequence the writer makes a take, found before the walk that leaves out
/// what is under it.
pub struct Chosen {
    pub referent: Ref,
    pub sequence: Sequence,
    pub checked: Checked,
    /// Each pose's bone, by the part the bone carries.
    bones: HashMap<String, Ref>,
    /// The part whose bone the face controls hang from, where the sequence
    /// keys a face control off neutral.
    face_part: Option<Ref>,
    /// The curves of a `CurveAnimation`, which `sequence` plays at every
    /// frame; `None` for a `KeyframeSequence`.
    curves: Option<curves::Clip>,
}

/// Whether a class is an animation clip the writer makes a take.
fn is_clip(class: &str) -> bool {
    class == "KeyframeSequence" || class == CURVE_ANIMATION
}

pub const CURVE_ANIMATION: &str = "CurveAnimation";

/// The sequences of the walk that are takes, at the one frame rate of the
/// file: each `KeyframeSequence` whose poses are bones of its armature, as
/// the clip rules export them. Any other is a generic empty, with a warning.
pub fn choose(
    dom: &WeakDom,
    walked: &[Walked],
    database: &ReflectionDatabase,
) -> (Vec<Chosen>, Option<u32>) {
    let referents: Vec<Ref> = walked.iter().map(|walk| walk.referent).collect();
    let parents: Vec<Option<usize>> = walked.iter().map(|walk| walk.parent).collect();
    let instance = |index: usize| dom.get_by_ref(referents[index]).unwrap();
    let sequences: Vec<usize> = (0..walked.len())
        .filter(|&index| is_clip(&instance(index).class))
        .collect();
    if sequences.is_empty() {
        return (Vec::new(), None);
    }
    let plan = looks::plan(dom, &referents, &parents, database);
    let layout = native::layout(dom, &referents, &parents, &plan, &HashMap::new(), database);
    let armatures = Armatures::new(&layout, walked.len());

    let mut chosen = Vec::new();
    let mut rate: Option<u32> = None;
    // Each armature's head: the pose its face controls are under.
    let mut face_head: HashMap<usize, String> = HashMap::new();
    for index in sequences {
        let ks = instance(index);
        let name = &ks.name;
        let class = &ks.class;
        let why = |reason: &str| {
            warn!(
                "The {class} {name} is a generic empty, with what is under it, as it can't be a take: {reason}"
            );
        };
        let parent_of = |referent: Ref| {
            dom.get_by_ref(referent)
                .and_then(|found| dom.get_by_ref(found.parent()))
        };
        let has_stray_number_pose = ks
            .children()
            .iter()
            .flat_map(|&keyframe| descendants(dom, keyframe))
            .any(|referent| {
                dom.get_by_ref(referent)
                    .is_some_and(|found| found.class == "NumberPose")
                    && !parent_of(referent).is_some_and(|folder| {
                        folder.class == "Folder"
                            && folder.name == FACE_CONTROLS
                            && dom
                                .get_by_ref(folder.parent())
                                .is_some_and(|pose| pose.class == "Pose")
                    })
            });
        if has_stray_number_pose && *class != CURVE_ANIMATION {
            why(&format!(
                "it holds a NumberPose outside a {FACE_CONTROLS} Folder under a Pose, which is no \
                 face's value"
            ));
            continue;
        }
        let Some(armature) = armatures.of_sequence(index, &parents, &|at| {
            schema::is_a(database, &instance(at).class, "Model")
        }) else {
            why("it is in no assembly with bones, and no Model above it has one");
            continue;
        };
        let read = if *class == CURVE_ANIMATION {
            curves::from_instance(dom, ks).and_then(|clip| {
                let sequence = clip.to_sequence(clip.frame_rate())?;
                Ok((sequence, Some(clip)))
            })
        } else {
            sequence::from_instance(dom, ks).map(|sequence| (sequence, None))
        };
        let (sequence, curves) = match read {
            Ok(read) => read,
            Err(error) => {
                why(&format!("{error:#}"));
                continue;
            }
        };
        let bones = armatures.bones(armature, &|part| instance(part).name.clone());
        let bone_parent = |pose: &str| {
            let &bone = bones.get(pose)?;
            Some(
                layout.nodes[bone]
                    .parent
                    .filter(|&parent| armatures.is_bone(parent))
                    .map(|parent| instance(armatures.part_of[&parent]).name.clone()),
            )
        };
        if let Some(clip) = &curves
            && let Err(error) = clip.check_joints(&bone_parent)
        {
            why(&format!("{error:#}"));
            continue;
        }
        let checked = match export::check(&sequence, &bone_parent) {
            Ok(checked) => checked,
            Err(error) => {
                why(&format!("{error:#}"));
                continue;
            }
        };
        let face_names: BTreeSet<&str> = checked
            .faces
            .iter()
            .map(|&face| sequence.faces[face].name.as_str())
            .collect();
        let face_poses: BTreeSet<&str> = checked
            .faces
            .iter()
            .map(|&face| sequence.names[sequence.faces[face].pose].as_str())
            .collect();
        if let Some(name) = face_names
            .iter()
            .find(|name| !is_facs_control(database, name))
        {
            why(&format!(
                "its NumberPose {name} is no FACS control, a property of FaceControls"
            ));
            continue;
        }
        if let Some(name) = std::iter::once(FACE_CONTROLS)
            .chain(face_names.iter().copied())
            .filter(|_| !face_names.is_empty())
            .find(|name| bones.contains_key(*name))
        {
            why(&format!(
                "its face control bone {name} would have the name of a bone of its rig"
            ));
            continue;
        }
        let face_pose = match face_poses.len() {
            0 => None,
            1 => face_poses.first().map(|&pose| pose.to_owned()),
            _ => {
                why("its face controls are under more than one pose");
                continue;
            }
        };
        if let Some(pose) = &face_pose
            && let Some(other) = face_head.get(&armature)
            && other != pose
        {
            why(&format!(
                "its face controls are under {pose}, and another sequence's on its rig under \
                 {other}; a rig has one face"
            ));
            continue;
        }
        // A curve clip's rate divides a second's ticks, as 1000 doesn't, and
        // no other rate joins 1000, so a joined rate keeps its frames whole
        // ticks.
        let joined = match rate {
            None => Some(checked.rate),
            Some(rate) => FRAME_RATES
                .into_iter()
                .find(|&joined| joined % rate == 0 && joined % checked.rate == 0),
        };
        let Some(joined) = joined else {
            why(&format!(
                "its frame rate, {} a second, and the other takes' ({} a second) have no frame \
                 rate in common, and a file has one",
                checked.rate,
                rate.unwrap_or_default()
            ));
            continue;
        };
        rate = Some(joined);
        let bones: HashMap<String, Ref> = bones
            .into_iter()
            .map(|(name, bone)| (name, referents[armatures.part_of[&bone]]))
            .collect();
        let face_part = face_pose.as_ref().map(|pose| bones[pose]);
        if let Some(pose) = face_pose {
            face_head.insert(armature, pose);
        }
        if let Some(tick) = curves.as_ref().and_then(curves::Clip::off_frame_tick) {
            warn!(
                "The CurveAnimation {name} has a key at tick {tick} ({:.5}s), on no frame of 60, \
                 120, 300 or 600 frames a second, so its take is at 600: unedited it comes back \
                 as stored, but an edited take is fitted on its frames, 4 ticks apart, so a key \
                 there comes back up to 3 ticks from where it was",
                f64::from(tick) / f64::from(curves::TICKS_PER_SECOND)
            );
        }
        chosen.push(Chosen {
            referent: referents[index],
            sequence,
            checked,
            bones,
            face_part,
            curves,
        });
    }
    // A curve clip is played at the file's rate, which can be above its own;
    // one that can't be is a generic empty.
    if let Some(rate) = rate {
        chosen.retain_mut(|chosen| {
            let Some(clip) = &chosen.curves else {
                return true;
            };
            if chosen.checked.rate == rate {
                return true;
            }
            let bones = &chosen.bones;
            let parent_name = |name: &str| -> Option<Option<String>> {
                let part = bones.get(name)?;
                let index = walked.iter().position(|walk| walk.referent == *part)?;
                let bone = layout.bone_of[index]?;
                Some(
                    layout.nodes[bone]
                        .parent
                        .filter(|&parent| armatures.is_bone(parent))
                        .map(|parent| instance(armatures.part_of[&parent]).name.clone()),
                )
            };
            let played = clip.to_sequence(rate).and_then(|sequence| {
                let checked = export::check(&sequence, &parent_name)?;
                Ok((sequence, checked))
            });
            match played {
                Ok((sequence, checked)) => {
                    chosen.sequence = sequence;
                    chosen.checked = Checked { rate, ..checked };
                    true
                }
                Err(error) => {
                    warn!(
                        "The CurveAnimation {} is a generic empty, with what is under it, as it \
                         can't be a take at the file's {rate} frames a second: {error:#}",
                        clip.name
                    );
                    false
                }
            }
        });
    }
    (chosen, rate)
}

/// A sequence's take in the walk that leaves out what is under it.
pub struct Take<'a> {
    pub chosen: &'a Chosen,
    /// The sequence's node.
    pub node: usize,
    /// Each keyed pose and the node of its bone.
    pub keyed: Vec<(usize, usize)>,
    /// Each face control off neutral and the node of its bone.
    pub faces: Vec<(usize, usize)>,
    pub name: String,
}

/// The face control bones the writer adds to the layout.
#[derive(Default)]
pub struct FaceBones {
    /// Each one's control's name, by its node; empty for a `FaceControls`
    /// bone.
    pub control_of: HashMap<usize, String>,
    /// Each control's node, by its head's bone's node and its name.
    node_of: HashMap<(usize, String), usize>,
}

/// Whether a name is a FACS control: a number property of `FaceControls`.
fn is_facs_control(database: &ReflectionDatabase, name: &str) -> bool {
    database
        .classes
        .get("FaceControls")
        .and_then(|class| class.properties.get(name))
        .is_some_and(|property| {
            matches!(
                property.data_type,
                rbx_reflection::DataType::Value(rbx_dom_weak::types::VariantType::Float32)
            )
        })
}

/// The face control bones of the chosen sequences, added to the layout:
/// under the bone of each rig's head, a `FaceControls` bone, and under it a
/// bone for each FACS control a sequence keys off neutral, in name order,
/// each at rest on its parent off its Y.
pub fn add_face_bones(
    layout: &mut Layout,
    chosen: &[Chosen],
    index_of: &HashMap<Ref, usize>,
) -> FaceBones {
    let mut controls: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
    for chosen in chosen {
        let Some(part) = chosen.face_part else {
            continue;
        };
        let Some(head) = layout.bone_of[index_of[&part]] else {
            continue;
        };
        controls.entry(head).or_default().extend(
            chosen
                .checked
                .faces
                .iter()
                .map(|&face| chosen.sequence.faces[face].name.as_str()),
        );
    }
    let mut bones = FaceBones::default();
    let along_z = |distance: f64| Frame {
        rotation: math::IDENTITY,
        position: [0.0, 0.0, distance],
    };
    for (head, names) in controls {
        let world = layout.nodes[head].world.mul(&along_z(FACE_CONTROLS_OFFSET));
        layout.nodes.push(native::Node {
            kind: native::Kind::Bone,
            parent: Some(head),
            world,
            carries: None,
            name: Some(FACE_CONTROLS.to_owned()),
        });
        let folder = layout.nodes.len() - 1;
        bones.control_of.insert(folder, String::new());
        for (at, name) in names.into_iter().enumerate() {
            layout.nodes.push(native::Node {
                kind: native::Kind::Bone,
                parent: Some(folder),
                world: world.mul(&along_z(FACE_CONTROL_SPACING * (at + 1) as f64)),
                carries: None,
                name: Some(name.to_owned()),
            });
            let node = layout.nodes.len() - 1;
            bones.control_of.insert(node, name.to_owned());
            bones.node_of.insert((head, name.to_owned()), node);
        }
    }
    bones
}

/// Each chosen sequence's take in the walk, in the walk's order, named after
/// it: `#` and its id after the escaped name where another sequence of the
/// tree has the same name.
pub fn place<'a>(
    dom: &WeakDom,
    chosen: &'a [Chosen],
    walked: &[Walked],
    layout: &Layout,
    face_bones: &FaceBones,
) -> Vec<Take<'a>> {
    let index_of: HashMap<Ref, usize> = walked
        .iter()
        .enumerate()
        .map(|(index, walk)| (walk.referent, index))
        .collect();
    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for walk in walked {
        let instance = dom.get_by_ref(walk.referent).unwrap();
        if is_clip(&instance.class) {
            *name_counts.entry(instance.name.as_str()).or_default() += 1;
        }
    }
    let bone_of_part = |part: Ref| layout.bone_of[index_of[&part]].unwrap();
    let mut takes: Vec<Take> = chosen
        .iter()
        .map(|chosen| {
            let node = index_of[&chosen.referent];
            let keyed = chosen
                .checked
                .keyed
                .iter()
                .map(|&pose| {
                    let part = chosen.bones[&chosen.sequence.names[pose]];
                    (pose, bone_of_part(part))
                })
                .collect();
            let head = chosen.face_part.map(bone_of_part);
            let faces = head
                .into_iter()
                .flat_map(|head| {
                    chosen.checked.faces.iter().map(move |&face| {
                        let name = chosen.sequence.faces[face].name.clone();
                        (face, face_bones.node_of[&(head, name)])
                    })
                })
                .collect();
            let instance_name = &dom.get_by_ref(chosen.referent).unwrap().name;
            let mut name = escape(instance_name);
            if name_counts[instance_name.as_str()] > 1 {
                name.push_str(&format!("#{}", node + 1));
            }
            Take {
                chosen,
                node,
                keyed,
                faces,
                name,
            }
        })
        .collect();
    takes.sort_by_key(|take| take.node);
    takes
}

/// The custom properties of a take's empty beside its generic ones: the
/// sequence stored whole, and the settings that are a clip's alone.
pub fn settings(dom: &WeakDom, take: &Take) -> anyhow::Result<Vec<(String, Custom)>> {
    let stored = model::write_binary(dom, &[take.chosen.referent])?;
    let held: Vec<&str> = take
        .chosen
        .checked
        .held
        .iter()
        .map(|&pose| take.chosen.sequence.names[pose].as_str())
        .collect();
    let mut found = vec![(SEQUENCE.to_owned(), Custom::Text(base64::encode(stored)))];
    // A curve clip has no fast path.
    if take.chosen.curves.is_none() {
        found.push((
            NLERP.to_owned(),
            Custom::Int(i32::from(take.chosen.sequence.is_nlerp)),
        ));
    }
    if !held.is_empty() {
        found.push((HELD.to_owned(), Custom::Text(held.join(","))));
    }
    Ok(found)
}

fn descendants(dom: &WeakDom, referent: Ref) -> Vec<Ref> {
    let mut found = vec![referent];
    let mut at = 0;
    while at < found.len() {
        if let Some(instance) = dom.get_by_ref(found[at]) {
            found.extend(instance.children());
        }
        at += 1;
    }
    found
}

/// The armatures of a layout: each bone's armature, and the part it carries.
struct Armatures<'a> {
    layout: &'a Layout,
    count: usize,
    /// Each bone's part: the part a joint's bone carries, the root part of a
    /// root bone, or a `Bone`'s own instance, which a pose names as it does
    /// a part.
    part_of: HashMap<usize, usize>,
    /// Each armature's root bone.
    root_bone: HashMap<usize, usize>,
}

impl<'a> Armatures<'a> {
    fn new(layout: &'a Layout, count: usize) -> Self {
        let is_bone = |node: usize| matches!(layout.nodes[node].kind, native::Kind::Bone);
        let mut part_of = HashMap::new();
        let mut root_bone = HashMap::new();
        for (node, layout_node) in layout.nodes.iter().enumerate() {
            if !is_bone(node) {
                continue;
            }
            let is_own = node < count && layout.bone_of[node] == Some(node);
            let part = layout_node.carries.or_else(|| {
                if is_own {
                    return Some(node);
                }
                (0..count).find(|&part| {
                    layout.nodes[part].parent == Some(node)
                        && matches!(layout.nodes[part].kind, native::Kind::Mesh(_))
                })
            });
            if let Some(part) = part {
                part_of.insert(node, part);
            }
            if let Some(parent) = layout_node.parent
                && !is_bone(parent)
            {
                root_bone.insert(parent, node);
            }
        }
        Self {
            layout,
            count,
            part_of,
            root_bone,
        }
    }

    fn is_bone(&self, node: usize) -> bool {
        matches!(self.layout.nodes[node].kind, native::Kind::Bone)
    }

    /// The armature a node hangs from through bones, if any.
    fn above(&self, node: usize) -> Option<usize> {
        let mut at = Some(node);
        let mut top = None;
        while let Some(found) = at {
            if self.is_bone(found) {
                top = Some(found);
            } else if top.is_some() {
                return Some(found);
            }
            at = self.layout.nodes[found].parent;
        }
        None
    }

    /// The instance an armature stands in: itself, or the one its container
    /// hangs under.
    fn host(&self, armature: usize) -> Option<usize> {
        if armature < self.count {
            Some(armature)
        } else {
            self.layout.nodes[armature].parent
        }
    }

    /// A sequence's armature: that of the assembly it is in, or of the
    /// nearest `Model` above it that has one, its own before one below it.
    fn of_sequence(
        &self,
        sequence: usize,
        parents: &[Option<usize>],
        is_model: &dyn Fn(usize) -> bool,
    ) -> Option<usize> {
        let is_under = |mut at: Option<usize>, ancestor: usize| {
            while let Some(found) = at {
                if found == ancestor {
                    return true;
                }
                at = parents[found];
            }
            false
        };
        let mut armatures: Vec<usize> = self.root_bone.keys().copied().collect();
        armatures.sort_unstable();
        let mut at = parents[sequence];
        while let Some(above) = at {
            if let Some(armature) = self.above(above) {
                return Some(armature);
            }
            if is_model(above) {
                let inside: Vec<usize> = armatures
                    .iter()
                    .copied()
                    .filter(|&armature| is_under(self.host(armature), above))
                    .collect();
                if let Some(&own) = inside
                    .iter()
                    .find(|&&armature| self.host(armature) == Some(above))
                    .or(inside.first())
                {
                    return Some(own);
                }
            }
            at = parents[above];
        }
        None
    }

    /// The bones of an armature by the name of the part each carries, that
    /// Blender keeps as they are: one name to a bone, at most 63 bytes.
    fn bones(&self, armature: usize, name_of: &dyn Fn(usize) -> String) -> HashMap<String, usize> {
        let mut found: HashMap<String, Vec<usize>> = HashMap::new();
        for (&bone, &part) in &self.part_of {
            if self.above(bone) == Some(armature) {
                found.entry(name_of(part)).or_default().push(bone);
            }
        }
        found
            .into_iter()
            .filter(|(name, bones)| {
                bones.len() == 1
                    && name.len() <= names::IMPORT_LIMIT
                    && names::node_name(name) == *name
            })
            .map(|(name, bones)| (name, bones[0]))
            .collect()
    }
}

/// Whether a take's name ends in the form Blender's importer cuts a name
/// past 63 bytes to: 55 bytes or fewer, `_` and seven hex digits, from its
/// start or after a `|`. Such a name's id may be cut.
pub fn is_cut(name: &str) -> bool {
    let Some(at) = name.len().checked_sub(8) else {
        return false;
    };
    let tail = &name.as_bytes()[at..];
    if tail[0] != b'_' || !tail[1..].iter().all(u8::is_ascii_hexdigit) {
        return false;
    }
    let stem = &name[..at];
    let starts = std::iter::once(0).chain(
        name.char_indices()
            .filter(|&(_, character)| character == '|')
            .map(|(at, _)| at + 1),
    );
    starts
        .filter(|&start| start <= stem.len())
        .any(|start| stem.len() - start <= 55 && name.len() - start <= names::IMPORT_LIMIT)
}

/// The part of a take's name after its last `|`.
fn own_segment(name: &str) -> &str {
    name.rsplit('|').next().unwrap_or(name)
}

/// The id a take's name holds after its `#`, where its name isn't cut and
/// only digits follow the `#`.
pub fn id_of(name: &str) -> Option<i64> {
    if is_cut(name) {
        return None;
    }
    let (_, id) = own_segment(name).split_once('#')?;
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    id.parse().ok()
}

/// The sequence's name a take's name holds: the part after its last `|`,
/// up to a `#`, unescaped. A cut name is as it is.
pub fn sequence_name(name: &str) -> String {
    let own = own_segment(name);
    if is_cut(name) {
        return own.to_owned();
    }
    unescape(own.split_once('#').map_or(own, |(name, _)| name))
}

/// The most trips through Blender that the naming is replayed for.
const TRIPS: usize = 64;

/// Whether Blender's naming takes the take `original`, on the armature
/// `armature`, to `name` in up to `TRIPS` trips: its importer names an
/// action `<object>|<take>`, the take cut past 63 bytes first, and its
/// exporter writes the take as `<object>|<action>`.
pub fn is_named_through_blender(original: &str, armature: &str, name: &str) -> bool {
    let mut take = original.to_owned();
    for _ in 0..=TRIPS {
        if take == name {
            return true;
        }
        let imported = if take.len() > names::IMPORT_LIMIT {
            names::import_cut(take.as_bytes())
        } else {
            take
        };
        take = format!("{armature}|{armature}|{imported}");
    }
    false
}

/// A take of the file, on one armature.
struct TakeIn {
    name: String,
    /// The armature's node, by its index among the file's objects.
    armature: usize,
    scene: Scene,
    /// Its face control bones, by the control's name.
    controls: Vec<Control>,
    /// The bones of its scene that stand for the face, the `FaceControls`
    /// bone and the controls': no poses.
    face_bones: Vec<usize>,
    /// How far each bone of its scene may be moved and be where it was (see
    /// `translation_tolerance`).
    tolerances: Vec<f64>,
}

/// A face control bone of a take.
struct Control {
    /// Its bone in the take's scene.
    bone: usize,
    /// The FACS control it stands for.
    name: String,
    /// The bone whose pose holds the control: the nearest above it that
    /// isn't the face's.
    head: Option<usize>,
    /// How far its value may be from another's and be the same (see
    /// `translation_tolerance`).
    tolerance: f64,
}

/// The control a face control bone's object stands for, `Some("")` for a
/// `FaceControls` bone, `None` for any other.
fn face_control(object: &scene::Object) -> Option<String> {
    object
        .properties
        .iter()
        .find(|property| property.name == FACE_CONTROL)
        .and_then(Raw::of)
        .and_then(|raw| raw.text().ok().map(str::to_owned))
}

/// How far a bone's translation, or a face control's value, may be off and
/// be the same: the unedited level, or sixteen float32 steps at the size of
/// the bone's place in its own units where that is more, as Blender works a
/// bone's `Lcl` values out from places in float32.
fn translation_tolerance(placed: Option<&math::Affine>) -> f64 {
    let Some(placed) = placed else {
        return fit::TRANSLATION_TOLERANCE;
    };
    let scale = math::length(&[
        placed.linear[0][0],
        placed.linear[1][0],
        placed.linear[2][0],
    ]);
    let size = placed
        .translation
        .iter()
        .fold(0.0f64, |largest, value| largest.max(value.abs()))
        / scale.max(f64::MIN_POSITIVE);
    (16.0 * size * f64::from(f32::EPSILON)).max(fit::TRANSLATION_TOLERANCE)
}

impl TakeIn {
    /// Whether a control's bone holds one place along X through the take,
    /// frame 0 too: Blender's exporter gives a bone an action doesn't key
    /// the pose of the scene's current frame at every frame of it, so such a
    /// control isn't the take's.
    fn is_still(&self, control: &Control, count: usize) -> bool {
        let channel = &self.scene.bones[control.bone].translation;
        let first = channel.sample(0.0)[0];
        (0..=count).all(|frame| {
            let tick = frame_tick(frame, self.scene.fps) as f64;
            (channel.sample(tick)[0] - first).abs() <= control.tolerance
        })
    }

    /// The face of a take, to fit: each control it moves, its value at each
    /// sample, read off its bone along X from its rest, between 0 and 1.
    /// `fitting` names what is fitted, for the warnings.
    fn faces(&self, scene: &Scene, fitting: &str) -> Faces {
        let mut faces = Faces {
            channels: Vec::new(),
            bones: self.face_bones.clone(),
        };
        let Ok(sampler) = Sampler::new(scene) else {
            return faces;
        };
        let is_off = |bone: usize, tolerance: f64, sample: usize, along_x: bool| {
            let pose = sampler.pose(bone, sample);
            let translation = if along_x {
                [0.0, pose.translation[1], pose.translation[2]]
            } else {
                pose.translation
            };
            math::length(&translation) > tolerance
                || math::angle_between(&math::quat_from_mat(&pose.rotation), &math::NO_TURN)
                    > fit::ROTATION_TOLERANCE
        };
        for &bone in &self.face_bones {
            let control = self.controls.iter().find(|control| control.bone == bone);
            let tolerance = control.map_or(self.tolerances[bone], |control| control.tolerance);
            if (0..sampler.count).any(|sample| is_off(bone, tolerance, sample, control.is_some())) {
                warn!(
                    "The take {} moves the face bone {} other than a control along its X, which \
                     {fitting} leaves out",
                    self.name, scene.bones[bone].name
                );
            }
        }
        for control in &self.controls {
            let Some(head) = control.head else {
                continue;
            };
            if self.is_still(control, sampler.count) {
                debug!(
                    "The take {} holds {} still, so {fitting} has no value for it",
                    self.name, control.name
                );
                continue;
            }
            let values: Vec<f64> = (0..sampler.count)
                .map(|sample| sampler.pose(control.bone, sample).translation[0])
                .collect();
            if values
                .iter()
                .any(|&value| value < -control.tolerance || value > 1.0 + control.tolerance)
            {
                warn!(
                    "The take {} moves the face control {} past 0 or 1, so {fitting} has it held \
                     between them",
                    self.name, control.name
                );
            }
            faces.channels.push(FaceChannel {
                head,
                name: control.name.clone(),
                values: values
                    .into_iter()
                    .map(|value| value.clamp(0.0, 1.0))
                    .collect(),
            });
        }
        faces
    }
}

/// A sequence's empty that stores its sequence.
struct Empty {
    /// Its node, by its index among the file's objects.
    node: usize,
    /// The name of its instance, as the generic layer reads it.
    name: String,
    id: Option<i64>,
    stored: Vec<u8>,
    /// The stored clip as a sequence: a `CurveAnimation`'s keyed at every
    /// frame of the file's rate, as its take was written.
    sequence: Sequence,
    /// Whether the stored clip is a `CurveAnimation`.
    is_curves: bool,
    is_nlerp: Option<bool>,
    held: Vec<String>,
}

/// The takes of a tree's file and the empties of its sequences, each empty
/// matched to one take at most (`docs/mapping.md`, Animations).
pub struct Matched {
    takes: Vec<TakeIn>,
    empties: Vec<Empty>,
    /// Each empty's take, by index; `None` where its take is gone.
    take_of: Vec<Option<usize>>,
    /// The empty matched as the last one left, which takes its take's name.
    last: Option<usize>,
    /// The heads' face rigs' takes, matched to no empty.
    rigs: Vec<face_rig::RigIn>,
    /// The heads, by index among the objects, whose face rig's take is in
    /// the file but moves no bone, as a rig of FACS data at rest writes it.
    still_rigs: Vec<usize>,
}

impl Matched {
    fn is_taken(&self, take: usize) -> bool {
        self.take_of.contains(&Some(take))
    }
}

/// The takes of a tree's file matched to the empties of the sequences they
/// were, in the order `docs/mapping.md` gives (Animations): by id, through
/// Blender's naming, by play, by name, and the last one left.
pub fn matched(nodes: &[ReaderNode], objects: &Objects) -> anyhow::Result<Matched> {
    let (takes, still) = read_takes(nodes, objects)?;
    let (takes, rigs, still_rigs) = face_rig::split(takes, &still, objects);
    // A file has one frame rate, at which a curve clip's take was written.
    let rate = takes
        .first()
        .map(|take| take.scene.fps.round())
        .filter(|rate| (1.0..=1000.0).contains(rate))
        .map_or(curves::FRAME_RATES[0], |rate| rate as u32);
    let empties = read_empties(objects, rate);
    let mut take_of: Vec<Option<usize>> = vec![None; empties.len()];
    let is_taken = |take_of: &[Option<usize>], take: usize| take_of.contains(&Some(take));

    // 1. By id.
    for (at, take) in takes.iter().enumerate() {
        if let Some(id) = id_of(&take.name)
            && let Some(empty) = (0..empties.len())
                .find(|&empty| take_of[empty].is_none() && empties[empty].id == Some(id))
        {
            take_of[empty] = Some(at);
        }
    }
    // 2. Through Blender's naming.
    for empty in 0..empties.len() {
        if take_of[empty].is_some() {
            continue;
        }
        let escaped = escape(&empties[empty].sequence.name);
        let mut originals = vec![escaped.clone()];
        originals.extend(empties[empty].id.map(|id| format!("{escaped}#{id}")));
        let found = (0..takes.len()).find(|&take| {
            !is_taken(&take_of, take)
                && originals.iter().any(|original| {
                    is_named_through_blender(
                        original,
                        &objects.objects[takes[take].armature].name,
                        &takes[take].name,
                    )
                })
        });
        if let Some(take) = found {
            take_of[empty] = Some(take);
        }
    }
    // 3. By play, beside the other takes as the first two match them.
    let played = played_alone(&takes, &empties, &take_of);
    for (take, take_in) in takes.iter().enumerate() {
        if is_taken(&take_of, take) {
            continue;
        }
        let name = sequence_name(&take_in.name);
        let others = others_of(&takes, take, &played);
        let playing: Vec<usize> = (0..empties.len())
            .filter(|&empty| {
                take_of[empty].is_none() && plays(take_in, &empties[empty], &others).is_some()
            })
            .collect();
        let found = playing
            .iter()
            .copied()
            .find(|&empty| empties[empty].name == name)
            .or(playing.first().copied());
        if let Some(empty) = found {
            take_of[empty] = Some(take);
        }
    }
    // 4. By name.
    for (take, take_in) in takes.iter().enumerate() {
        if is_taken(&take_of, take) {
            continue;
        }
        let name = sequence_name(&take_in.name);
        if let Some(empty) = (0..empties.len())
            .find(|&empty| take_of[empty].is_none() && empties[empty].name == name)
        {
            take_of[empty] = Some(take);
        }
    }
    // 5. The last one.
    let left_takes: Vec<usize> = (0..takes.len())
        .filter(|&take| !is_taken(&take_of, take))
        .collect();
    let left_empties: Vec<usize> = (0..empties.len())
        .filter(|&empty| take_of[empty].is_none())
        .collect();
    let mut last = None;
    if let ([take], [empty]) = (&left_takes[..], &left_empties[..]) {
        take_of[*empty] = Some(*take);
        last = Some(*empty);
    }
    let mut matched = Matched {
        takes,
        empties,
        take_of,
        last,
        rigs,
        still_rigs,
    };
    face_rig::choose(&mut matched, objects);
    Ok(matched)
}

/// Each head's FACS data coming back from its face rig's take, by its
/// mesh's index among the objects (see `face_rig`).
pub fn face_rigs(matched: &Matched, objects: &Objects) -> HashMap<usize, FaceOut> {
    face_rig::read(matched, objects)
}

/// Each bone of an armature with takes at the rest its takes give, their
/// frame 0, in place of its static `Lcl` values, which Blender writes at the
/// scene's current frame: of the takes that key the bone, a matched take
/// whose stored sequence moves it, else one whose curves move it, else any,
/// the matched before the rest and each in name order, with a warning where
/// another that moves it puts it elsewhere. Blender's exporter gives a bone
/// an action doesn't key the pose of the scene's current frame at every
/// frame, so a take that holds a bone still may hold another take's pose. A
/// bone no take keys keeps its static values, and a pose on it is read into
/// its joint as slice 2 reads one, as an edit. A face control bone keeps its
/// own: it stands for no instance.
pub fn put_at_rest(objects: &mut Objects, matched: &Matched) {
    let studs = objects.unit_scale / CENTIMETRES_PER_STUD;
    // The takes, then the face rigs' takes after them.
    let all: Vec<&TakeIn> = matched
        .takes
        .iter()
        .chain(matched.rigs.iter().map(|rig| &rig.take))
        .collect();
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by_key(|&take| take >= matched.takes.len() || !matched.is_taken(take));
    // Each take's claim on a bone's rest: the bone's node, how well the take
    // says where it rests (0 best), its place in the order, the take and the
    // bone in its scene.
    let mut claims: Vec<(usize, u8, usize, usize, usize)> = Vec::new();
    for (place, &take) in order.iter().enumerate() {
        let take_in = all[take];
        let stored = matched
            .take_of
            .iter()
            .position(|&found| found == Some(take))
            .map(|empty| &matched.empties[empty].sequence);
        let bones = bones_under(objects, take_in.armature);
        for (index, bone) in take_in.scene.bones.iter().enumerate() {
            if !bone.is_animated() {
                continue;
            }
            let Some(&node) = bones.get(bone.name.as_str()) else {
                continue;
            };
            if face_control(&objects.objects[node]).is_some() {
                continue;
            }
            let is_moved_by_stored = stored.is_some_and(|stored| {
                stored
                    .names
                    .iter()
                    .position(|name| *name == bone.name)
                    .is_some_and(|pose| stored.leaves_rest(pose))
            });
            let rank = if is_moved_by_stored {
                0
            } else if !is_still(bone) {
                1
            } else {
                2
            };
            claims.push((node, rank, place, take, index));
        }
    }
    claims.sort_unstable();
    let mut rest_of: HashMap<usize, (usize, u8, Vec3, Mat3)> = HashMap::new();
    let mut elsewhere: BTreeMap<(usize, usize), Vec<String>> = BTreeMap::new();
    for (node, rank, _, take, index) in claims {
        let bone = &all[take].scene.bones[index];
        let translation = bone.translation.value;
        let rotation = local_matrix(bone, &bone.rotation.value);
        match rest_of.get(&node) {
            Some(&(first, first_rank, first_translation, first_rotation)) => {
                if rank == 2 || first_rank == 2 {
                    continue;
                }
                let is_same = math::length(&math::sub(&translation, &first_translation)) * studs
                    <= fit::TRANSLATION_TOLERANCE
                    && math::angle_between(
                        &math::quat_from_mat(&rotation),
                        &math::quat_from_mat(&first_rotation),
                    ) <= fit::ROTATION_TOLERANCE;
                if !is_same {
                    elsewhere
                        .entry((first, take))
                        .or_default()
                        .push(bone.name.clone());
                }
            }
            None => {
                let object = &mut objects.objects[node];
                object.local = scene::local_affine(&rotation, &object.scaling, translation);
                rest_of.insert(node, (take, rank, translation, rotation));
            }
        }
    }
    for ((first, other), mut bones) in elsewhere {
        bones.sort();
        warn!(
            "The takes {} and {} put {} at different rests on frame 0; {}'s is taken as the rest",
            all[first].name,
            all[other].name,
            bones.join(", "),
            all[first].name
        );
    }
}

/// Whether a bone's curves hold it in one place through its take, within
/// float32 noise.
fn is_still(bone: &scene::Bone) -> bool {
    bone.translation
        .curves()
        .chain(bone.rotation.curves())
        .all(|curve| {
            let (low, high) = curve
                .values
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), &value| {
                    (low.min(value), high.max(value))
                });
            f64::from(high - low)
                <= 16.0 * f64::from(f32::EPSILON) * f64::from(high.abs().max(low.abs()).max(1.0))
        })
}

/// The bones under an armature's node, by name; a name two of them have is
/// left out.
fn bones_under(objects: &Objects, armature: usize) -> HashMap<String, usize> {
    let count = objects.objects.len();
    let is_under = |index: usize| {
        let mut at = objects.objects[index].parent;
        let mut depth = 0;
        while let Some(parent) = at
            && depth <= count
        {
            if parent == armature {
                return true;
            }
            at = objects.objects[parent].parent;
            depth += 1;
        }
        false
    };
    let mut bones: HashMap<String, Option<usize>> = HashMap::new();
    for (index, object) in objects.objects.iter().enumerate() {
        if object.kind == Kind::Bone && is_under(index) {
            bones
                .entry(object.name.clone())
                .and_modify(|found| *found = None)
                .or_insert(Some(index));
        }
    }
    bones
        .into_iter()
        .filter_map(|(name, index)| Some((name, index?)))
        .collect()
}

/// The takes of a tree's file, each a `KeyframeSequence` again: each empty
/// matched to a take gets back its stored sequence where the take still
/// plays it and a new fit where it doesn't; a take left over is a new
/// sequence under its armature's instance, and an empty left over gets its
/// stored sequence.
pub fn read(matched: &Matched, objects: &Objects, read: &mut Read) -> anyhow::Result<()> {
    let Matched {
        takes,
        empties,
        take_of,
        last,
        ..
    } = matched;
    if takes.is_empty() && empties.is_empty() {
        return Ok(());
    }
    if let Some(empty) = *last
        && let Some(take) = take_of[empty]
        && let Some(&referent) = read.instances.get(&empties[empty].node)
        && let Some(instance) = read.dom.get_by_ref_mut(referent)
    {
        instance.name = sequence_name(&takes[take].name);
    }

    let played = played_alone(takes, empties, take_of);
    for (at, empty) in empties.iter().enumerate() {
        let Some(&referent) = read.instances.get(&empty.node) else {
            let take = take_of[at].map_or_else(String::new, |take| {
                format!(", and its take {} with it", takes[take].name)
            });
            warn!(
                "{} stores a sequence but stands for no instance, so the sequence is left out{take}",
                objects.objects[empty.node].name
            );
            continue;
        };
        let name = read
            .dom
            .get_by_ref(referent)
            .map(|instance| instance.name.clone())
            .unwrap_or_default();
        match take_of[at] {
            Some(at) => {
                let take = &takes[at];
                if let Some(absorbed) = plays(take, empty, &others_of(takes, at, &played)) {
                    for absorbed in absorbed {
                        warn!(
                            "{}",
                            absorbed.warning(
                                &take.name,
                                &name,
                                "is read as the sequence it stored"
                            )
                        );
                    }
                    restore(&mut read.dom, referent, empty)?;
                } else if let Err(error) = if empty.is_curves {
                    curve_refit::refit(
                        &mut read.dom,
                        referent,
                        take,
                        empty,
                        &others_of(takes, at, &played),
                    )
                } else {
                    refit(&mut read.dom, referent, take, empty)
                } {
                    warn!(
                        "The take {} of {name} was edited but can't be fitted again, so the edit \
                         is dropped and {name} is the sequence it stored: {error:#}",
                        take.name
                    );
                    restore(&mut read.dom, referent, empty)?;
                }
            }
            None => {
                warn!("{name}'s take is gone, so it is the sequence it stored");
                restore(&mut read.dom, referent, empty)?;
            }
        }
    }
    let armature_names: HashSet<&str> = takes
        .iter()
        .map(|take| objects.objects[take.armature].name.as_str())
        .collect();
    for (at, take) in takes.iter().enumerate() {
        if matched.is_taken(at) {
            continue;
        }
        let copied = take_of
            .iter()
            .flatten()
            .map(|&matched| &takes[matched])
            .find(|matched| {
                matched.armature != take.armature
                    && is_blenders_copy(take, matched, &armature_names)
            });
        if let Some(matched) = copied {
            debug!(
                "The take {} is Blender's copy of {} on another armature, so it's left out",
                take.name, matched.name
            );
            continue;
        }
        add_sequence(read, objects, take)?;
    }
    Ok(())
}

/// The name of a take without the armatures' names Blender put in front of
/// it: the action's own.
fn without_armatures<'a>(name: &'a str, armature_names: &HashSet<&str>) -> &'a str {
    let mut rest = name;
    while let Some((first, after)) = rest.split_once('|')
        && armature_names.contains(first)
    {
        rest = after;
    }
    rest
}

/// Whether `take` is the copy Blender's exporter writes of `matched`'s action
/// on another armature with bones of the same names: with all actions on, it
/// writes each action on every armature it can move, as
/// `<armature>|<action>`. A copy has the action's name, past the armatures'
/// names in front, and moves its bones as the action does.
fn is_blenders_copy(take: &TakeIn, matched: &TakeIn, armature_names: &HashSet<&str>) -> bool {
    without_armatures(&take.name, armature_names)
        == without_armatures(&matched.name, armature_names)
        && plays_alike(&take.scene, &matched.scene)
}

/// Whether two takes move the bones of one name alike at every frame,
/// within the unedited level, and the first's other bones are still.
fn plays_alike(scene: &Scene, other: &Scene) -> bool {
    if (scene.fps - other.fps).abs() > 1e-9 {
        return false;
    }
    let (Ok(sampler), Ok(other_sampler)) = (Sampler::new(scene), Sampler::new(other)) else {
        return false;
    };
    if sampler.count != other_sampler.count {
        return false;
    }
    let other_bone = |name: &str| other.bones.iter().position(|bone| bone.name == name);
    scene.bones.iter().enumerate().all(|(bone, scene_bone)| {
        // A bone of no name of the other's moves nothing where it is still:
        // Blender gives a bone an action doesn't key the scene's pose.
        let Some(other_bone) = other_bone(&scene_bone.name) else {
            return !scene_bone.is_animated() || is_still(scene_bone);
        };
        (0..sampler.count).all(|sample| {
            let played = sampler.pose(bone, sample);
            let other_played = other_sampler.pose(other_bone, sample);
            math::length(&math::sub(&played.translation, &other_played.translation))
                <= fit::TRANSLATION_TOLERANCE
                && math::angle_between(
                    &math::quat_from_mat(&played.rotation),
                    &math::quat_from_mat(&other_played.rotation),
                ) <= fit::ROTATION_TOLERANCE
        })
    })
}

/// The takes of the file: each animation stack on the bones of one
/// armature, in name order; and the names of the stacks on no bone, which
/// are left out (`face_rig::split` warns of those that are no face rig's).
fn read_takes(
    nodes: &[ReaderNode],
    objects: &Objects,
) -> anyhow::Result<(Vec<TakeIn>, Vec<String>)> {
    let Some(file_objects) = nodes.iter().find(|node| node.name == "Objects") else {
        return Ok((Vec::new(), Vec::new()));
    };
    let name_of = |node: &ReaderNode| {
        let name = node
            .props
            .get(1)
            .and_then(Property::as_bytes)
            .unwrap_or_default();
        String::from_utf8_lossy(name.split(|&byte| byte == 0).next().unwrap_or_default())
            .into_owned()
    };
    let id_of = |node: &ReaderNode| node.props.first().and_then(Property::as_i64);
    let stacks: Vec<(i64, String)> = file_objects
        .children_named("AnimationStack")
        .filter_map(|node| Some((id_of(node)?, name_of(node))))
        .collect();
    if stacks.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut layers: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut layer_nodes: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut animated: HashMap<i64, Vec<i64>> = HashMap::new();
    let is_layer: HashSet<i64> = file_objects
        .children_named("AnimationLayer")
        .filter_map(id_of)
        .collect();
    let is_curve_node: HashSet<i64> = file_objects
        .children_named("AnimationCurveNode")
        .filter_map(id_of)
        .collect();
    let connections = nodes.iter().find(|node| node.name == "Connections");
    for connection in connections.iter().flat_map(|node| node.children_named("C")) {
        let kind = connection.props.first().and_then(Property::as_bytes);
        let child = connection.props.get(1).and_then(Property::as_i64);
        let parent = connection.props.get(2).and_then(Property::as_i64);
        let (Some(kind), Some(child), Some(parent)) = (kind, child, parent) else {
            continue;
        };
        if kind == b"OO" && is_layer.contains(&child) {
            layers.entry(parent).or_default().push(child);
        } else if kind == b"OO" && is_curve_node.contains(&child) && is_layer.contains(&parent) {
            layer_nodes.entry(parent).or_default().push(child);
        } else if kind == b"OP" && is_curve_node.contains(&child) {
            animated.entry(child).or_default().push(parent);
        }
    }
    let index_of: HashMap<i64, usize> = objects
        .objects
        .iter()
        .enumerate()
        .filter(|(_, object)| object.id != 0)
        .map(|(index, object)| (object.id, index))
        .collect();
    // The armature above a bone: the node its topmost bone hangs from.
    let armature_of = |mut index: usize| {
        let mut depth = 0;
        while let Some(parent) = objects.objects[index].parent
            && depth <= objects.objects.len()
        {
            if objects.objects[parent].kind != Kind::Bone {
                return Some(parent);
            }
            index = parent;
            depth += 1;
        }
        None
    };
    let placed = objects.placed().ok();
    let mut takes = Vec::new();
    let mut still = Vec::new();
    for (stack, name) in stacks {
        let stack_layers = layers.get(&stack).cloned().unwrap_or_default();
        let mut armatures: Vec<usize> = stack_layers
            .iter()
            .flat_map(|layer| layer_nodes.get(layer).into_iter().flatten())
            .flat_map(|node| animated.get(node).into_iter().flatten())
            .filter_map(|model| index_of.get(model).copied())
            .filter(|&index| objects.objects[index].kind == Kind::Bone)
            .filter_map(armature_of)
            .collect();
        armatures.sort_unstable();
        armatures.dedup();
        let Some(&armature) = armatures.first() else {
            still.push(name);
            continue;
        };
        if armatures.len() > 1 {
            warn!(
                "The take {name} moves the bones of more than one armature; only {}'s are read",
                objects.objects[armature].name
            );
        }
        let filter = scene::Take {
            layers: &stack_layers,
            armature: objects.objects[armature].id,
        };
        match scene::read_filtered(nodes, Some(&filter)) {
            Ok(mut scene) => {
                let under = bones_under(objects, armature);
                let mut face_bones = Vec::new();
                let mut controls: Vec<Control> = Vec::new();
                for (index, bone) in scene.bones.iter().enumerate() {
                    let Some(&object) = under.get(bone.name.as_str()) else {
                        continue;
                    };
                    let Some(control) = face_control(&objects.objects[object]) else {
                        continue;
                    };
                    face_bones.push(index);
                    if control.is_empty() {
                        continue;
                    }
                    if controls.iter().any(|found| found.name == control) {
                        warn!(
                            "The take {name} has more than one bone for the face control \
                             {control}; {} is read and {} left out",
                            scene.bones[controls
                                .iter()
                                .find(|found| found.name == control)
                                .unwrap()
                                .bone]
                                .name,
                            bone.name
                        );
                        continue;
                    }
                    controls.push(Control {
                        bone: index,
                        name: control,
                        head: None,
                        tolerance: translation_tolerance(
                            placed.as_ref().and_then(|placed| placed.get(object)),
                        ),
                    });
                }
                for control in &mut controls {
                    let mut at = scene.bones[control.bone].parent;
                    while let Some(found) = at
                        && face_bones.contains(&found)
                    {
                        at = scene.bones[found].parent;
                    }
                    control.head = at;
                }
                // Frame 0 is the rest, but a face control's, which rests at
                // 0 along X whatever frame 0 holds.
                for (index, bone) in scene.bones.iter_mut().enumerate() {
                    bone.translation.value = bone.translation.sample(0.0);
                    bone.rotation.value = bone.rotation.sample(0.0);
                    if controls.iter().any(|control| control.bone == index) {
                        bone.translation.value[0] = 0.0;
                    }
                }
                let tolerances = scene
                    .bones
                    .iter()
                    .map(|bone| {
                        translation_tolerance(
                            under
                                .get(bone.name.as_str())
                                .and_then(|&object| placed.as_ref()?.get(object)),
                        )
                    })
                    .collect();
                takes.push(TakeIn {
                    name,
                    armature,
                    scene,
                    controls,
                    face_bones,
                    tolerances,
                });
            }
            Err(error) => warn!("The take {name} can't be read, so it's left out: {error:#}"),
        }
    }
    takes.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    Ok((takes, still))
}

/// The empties that store a sequence or a curve clip, by id, a curve clip
/// played at `rate`.
fn read_empties(objects: &Objects, rate: u32) -> Vec<Empty> {
    let mut empties = Vec::new();
    for (node, object) in objects.objects.iter().enumerate() {
        let setting = |name: &str| {
            object
                .properties
                .iter()
                .find(|property| property.name == name)
                .and_then(Raw::of)
        };
        let Some(stored) = setting(SEQUENCE) else {
            continue;
        };
        let class = setting(generic::CLASS)
            .and_then(|raw| raw.text().ok().map(str::to_owned))
            .filter(|class| is_clip(class));
        let Some(class) = class else {
            continue;
        };
        let is_curves = class == CURVE_ANIMATION;
        let bytes = stored
            .text()
            .ok()
            .and_then(|text| base64::decode(text).ok());
        let read = |bytes: &[u8]| {
            if is_curves {
                curves::read(bytes)
                    .ok()
                    .and_then(|(_, clip)| clip.to_sequence(rate).ok())
            } else {
                sequence::read(bytes).ok()
            }
        };
        let Some((stored, sequence)) = bytes.and_then(|bytes| Some((bytes.clone(), read(&bytes)?)))
        else {
            warn!(
                "{}'s {SEQUENCE} isn't a {class}, so it's left out",
                object.name
            );
            continue;
        };
        let roblox_name = setting(generic::NAME);
        empties.push(Empty {
            node,
            name: generic::instance_name(
                &object.name,
                roblox_name.as_ref().and_then(|raw| raw.text().ok()),
            ),
            id: setting(generic::ID).and_then(|raw| raw.int().ok()),
            stored,
            sequence,
            is_curves,
            is_nlerp: setting(NLERP)
                .and_then(|raw| raw.int().ok())
                .map(|value| value != 0),
            held: setting(HELD)
                .and_then(|raw| raw.text().ok().map(str::to_owned))
                .map(|text| {
                    text.split(',')
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        });
    }
    empties.sort_by_key(|empty| empty.id.unwrap_or(i64::MAX));
    empties
}

/// Another take on a take's armature, whose poses can start the take's
/// curves (`euler_branches`): its scene, and its stored sequence where it
/// plays that on its own (`played_alone`).
#[derive(Clone, Copy)]
struct Other<'a> {
    scene: &'a Scene,
    played: Option<&'a Played>,
}

/// A take's stored sequence on the take's frames.
struct Played {
    framed: Sequence,
    rate: u32,
    /// Its frames after the rest.
    count: usize,
}

/// A rotation axis of a bone a take plays its stored sequence on only as
/// Blender thins its curve in a branch a turn or half a turn from the
/// file's, one an export on another frame can have started it in
/// (`euler_branches`), leaving out frames the file's own branch would have
/// kept (`past_own`): how far its curve is off the stored sequence where it
/// does, at most, in degrees. An edit up to that size can't be told from it.
///
/// Or a bone a take plays its stored sequence on only within Blender's
/// float32 noise near the gimbal lock of its `Lcl Rotation`
/// (`generic::euler_noise`): the most its turn was allowed off the stored
/// sequence where it needed that, in degrees. An edit up to that size can't
/// be told from the noise.
enum Absorbed {
    Thinned {
        bone: String,
        axis: usize,
        degrees: f64,
    },
    Noise {
        bone: String,
        degrees: f64,
    },
}

impl Absorbed {
    /// The bone, and the rotation axis where a thinning absorbed it.
    fn key(&self) -> (String, Option<usize>) {
        match self {
            Self::Thinned { bone, axis, .. } => (bone.clone(), Some(*axis)),
            Self::Noise { bone, .. } => (bone.clone(), None),
        }
    }

    fn degrees(&self) -> f64 {
        match self {
            Self::Thinned { degrees, .. } | Self::Noise { degrees, .. } => *degrees,
        }
    }

    /// Why the take `take` of `name` is read as it is (`read`, what it
    /// does): the warning.
    fn warning(&self, take: &str, name: &str, read: &str) -> String {
        match self {
            Self::Thinned {
                bone,
                axis,
                degrees,
            } => format!(
                "The take {take} of {name} {read}, as Blender's thinning of {bone}'s curve about \
                 {} started a turn or half a turn away, up to {degrees:.3} degrees off it: an \
                 edit up to that size here can't be told from Blender's thinning",
                ["X", "Y", "Z"][*axis]
            ),
            Self::Noise { bone, degrees } => format!(
                "The take {take} of {name} {read}, as {bone} turns near Blender's gimbal lock, \
                 where Blender's float32 Euler angles are noisy: an edit up to {degrees:.3} \
                 degrees here can't be told from Blender's float32 noise"
            ),
        }
    }
}

/// Each take's stored sequence on its frames, where `take_of` matches the
/// take to an empty whose sequence it plays with no other take's poses (see
/// `Other`).
fn played_alone(
    takes: &[TakeIn],
    empties: &[Empty],
    take_of: &[Option<usize>],
) -> Vec<Option<Played>> {
    (0..takes.len())
        .map(|take| {
            let empty = &empties[take_of.iter().position(|&found| found == Some(take))?];
            plays(&takes[take], empty, &[])?;
            let rate = takes[take].scene.fps.round() as u32;
            let (framed, count) = export::on_frames(&empty.sequence, rate);
            Some(Played {
                framed,
                rate,
                count,
            })
        })
        .collect()
}

/// The takes on `takes[at]`'s armature but it, each with its stored
/// sequence where `played` has it (see `played_alone`).
fn others_of<'a>(takes: &'a [TakeIn], at: usize, played: &'a [Option<Played>]) -> Vec<Other<'a>> {
    takes
        .iter()
        .zip(played)
        .enumerate()
        .filter(|&(other, (take, _))| other != at && take.armature == takes[at].armature)
        .map(|(_, (take, played))| Other {
            scene: &take.scene,
            played: played.as_ref(),
        })
        .collect()
}

/// Whether a take still plays an empty's stored sequence: its frames at the
/// take's frame rate, its length, every pose at every frame within the
/// unedited level, and its held joints the empty's. A frame Blender's export
/// left out of a curve is the one exception (see `bone_plays`), where the
/// poses of `others`, the armature's other takes, count too. Where it plays,
/// each axis it plays only as Blender thins it in another branch than the
/// file's, past the file's own thresholds (`Absorbed`).
fn plays(take: &TakeIn, empty: &Empty, others: &[Other]) -> Option<Vec<Absorbed>> {
    let scene = &take.scene;
    let rate = scene.fps.round();
    if (scene.fps - rate).abs() > 1e-9 || !(1.0..=1000.0).contains(&rate) {
        return None;
    }
    let rate = rate as u32;
    let sampler = Sampler::new(scene).ok()?;
    let stored = &empty.sequence;
    let (framed, last) = export::on_frames(stored, rate);
    if sampler.count != last {
        return None;
    }
    let mut held: Vec<&str> = stored
        .held_joints()
        .into_iter()
        .map(|pose| stored.names[pose].as_str())
        .collect();
    let mut empty_held: Vec<&str> = empty.held.iter().map(String::as_str).collect();
    held.sort_unstable();
    empty_held.sort_unstable();
    if held != empty_held {
        return None;
    }
    let bone_of = |name: &str| scene.bones.iter().position(|bone| bone.name == name);
    if (0..stored.names.len())
        .any(|pose| stored.leaves_rest(pose) && bone_of(&stored.names[pose]).is_none())
    {
        return None;
    }
    let absorbed = RefCell::new(vec![]);
    let is_body_played = (0..scene.bones.len())
        .filter(|bone| !take.face_bones.contains(bone))
        .all(|bone| {
            let pose = stored
                .names
                .iter()
                .position(|name| *name == scene.bones[bone].name);
            bone_plays(
                &sampler,
                bone,
                take.tolerances[bone],
                &|sample| {
                    pose.and_then(|pose| framed.sample(pose, sample as f64 / f64::from(rate)))
                        .unwrap_or(sequence::REST)
                },
                others,
                &absorbed,
            )
        });
    (is_body_played && faces_play(take, &sampler, &framed, rate, others, &absorbed))
        .then(|| absorbed.into_inner())
}

/// Whether a take's face control bones play a stored sequence's face: each
/// control it keys off neutral by its bone, within the bone's tolerance or
/// as Blender's export leaves frames out (see `bone_plays`), and every other
/// control bone still or neutral.
fn faces_play(
    take: &TakeIn,
    sampler: &Sampler,
    framed: &Sequence,
    rate: u32,
    others: &[Other],
    absorbed: &RefCell<Vec<Absorbed>>,
) -> bool {
    let used: Vec<usize> = (0..framed.faces.len())
        .filter(|&face| framed.face_leaves_rest(face))
        .collect();
    let control_plays = |control: &Control, face: Option<usize>| {
        bone_plays(
            sampler,
            control.bone,
            control.tolerance,
            &|sample| {
                let value = face
                    .and_then(|face| framed.face_sample(face, sample as f64 / f64::from(rate)))
                    .unwrap_or(0.0);
                ([value, 0.0, 0.0], math::NO_TURN)
            },
            others,
            absorbed,
        )
    };
    let are_used_played = used.iter().all(|&face| {
        take.controls
            .iter()
            .find(|control| control.name == framed.faces[face].name)
            .is_some_and(|control| control_plays(control, Some(face)))
    });
    let are_folders_still = take
        .face_bones
        .iter()
        .filter(|&&bone| !take.controls.iter().any(|control| control.bone == bone))
        .all(|&bone| {
            bone_plays(
                sampler,
                bone,
                take.tolerances[bone],
                &|_| sequence::REST,
                others,
                absorbed,
            )
        });
    are_used_played
        && are_folders_still
        && take
            .controls
            .iter()
            .filter(|control| {
                !used
                    .iter()
                    .any(|&face| framed.faces[face].name == control.name)
            })
            .all(|control| take.is_still(control, sampler.count) || control_plays(control, None))
}

/// Blender's exporter's threshold for two values of a curve at its default
/// `bake_anim_simplify_factor` of 1 (`fbx_utils.py`'s `simplify`): they
/// differ where they are more than a thousandth of the two's size apart, or
/// a ten-thousandth where they're near 0.
fn blender_threshold(a: f64, b: f64) -> f64 {
    const FACTOR: f64 = 0.001;
    const NEAR_ZERO: f64 = 0.1;
    FACTOR * (a.abs() + b.abs()).max(NEAR_ZERO)
}

/// Whether a value is one Blender's exporter leaves out of a curve beside
/// the key before it, at its default `bake_anim_simplify_factor` of 1: one
/// that doesn't differ from it by Blender's threshold. `noise` is how far
/// the value Blender had may be from `value`: its float32 work, and the
/// float32 the file holds the key in.
fn is_left_out_by_blender(value: f64, key: f64, noise: f64) -> bool {
    (value - key).abs() <= blender_threshold(value, key) + noise
}

/// A curve's value at each frame as Blender's exporter writes it at its
/// default `bake_anim_simplify_factor` of 1 and its importer reads it back:
/// the frames `fbx_utils.py`'s `simplify` keeps, the first and the last,
/// and a straight line between them. A frame is kept where it differs from
/// the frame beside it, or from the frame kept last before it (the first
/// where none is), unless it equals the frame before. A bone's curves keep
/// the first and the last whatever else they keep, as Blender's defaults
/// (`bake_anim_use_all_bones` and `bake_anim_force_startend_keying`) key
/// them.
pub fn blender_thinned(values: &[f64]) -> Vec<f64> {
    through_kept(values, &blender_kept(values))
}

/// The frames of a curve `blender_thinned` keeps.
fn blender_kept(values: &[f64]) -> Vec<bool> {
    let count = values.len();
    let mut is_kept = vec![false; count];
    for frame in 1..count {
        if (values[frame] - values[frame - 1]).abs()
            > blender_threshold(values[frame], values[frame - 1])
        {
            is_kept[frame - 1] = true;
            is_kept[frame] = true;
        }
    }
    let mut kept_last = 0;
    for frame in 1..count {
        if is_kept[frame] {
            kept_last = frame;
        } else if values[frame] != values[frame - 1]
            && (values[frame] - values[kept_last]).abs()
                > blender_threshold(values[frame], values[kept_last])
        {
            is_kept[frame] = true;
            kept_last = frame;
        }
    }
    if count > 0 {
        is_kept[0] = true;
        is_kept[count - 1] = true;
    }
    is_kept
}

/// A curve's values at the frames `is_kept` keeps, the first and the last
/// among them, and a straight line between them.
fn through_kept(values: &[f64], is_kept: &[bool]) -> Vec<f64> {
    let mut thinned = values.to_vec();
    let mut before = 0;
    for after in (1..values.len()).filter(|&frame| is_kept[frame]) {
        for (frame, value) in thinned.iter_mut().enumerate().take(after).skip(before + 1) {
            let along = (frame - before) as f64 / (after - before) as f64;
            *value = values[before] + (values[after] - values[before]) * along;
        }
        before = after;
    }
    thinned
}

/// How far, in degrees, the angles Blender's float32 work gives a pose can
/// be from the pose's own, where it turns one side of half a turn or the
/// other (`blender_eulers` and `blender_starts`): about eight times the
/// float32 noise Blender's re-bake left in a turn (0.00012 degrees, see
/// `docs/mapping.md`, Animations), a sixth of the unedited level.
pub const EULER_NOISE: f64 = 0.001;

/// The Euler angles, in degrees, Blender's `to_euler('XYZ')` can give a
/// rotation, as `fbx_utils.py`'s `fbx_object_tx` calls it for the pose an
/// export starts its curves compatible with (`mathutils`'
/// `mat3_normalized_to_eul`): of the rotation's two solutions, the one whose
/// angles' sizes sum less, the first where they tie. `margins` are how far
/// the angles Blender had may be from the rotation's, on each axis: within
/// them the other solution too, and an angle at ±180 on either side.
fn blender_eulers(rotation: &Mat3, margins: &Vec3) -> Vec<Vec3> {
    let [first, second] = math::euler_xyz_solutions(rotation);
    let size = |angles: &Vec3| angles.iter().map(|angle| angle.abs()).sum::<f64>();
    let mut eulers: Vec<Vec3> = vec![];
    for (angles, other) in [(first, second), (second, first)] {
        if size(&angles) <= size(&other) + 2.0 * margins.iter().sum::<f64>() {
            eulers.push(angles);
        }
    }
    for axis in 0..3 {
        for at in 0..eulers.len() {
            let angle = eulers[at][axis];
            if angle.abs() >= 180.0 - margins[axis] {
                let mut other = eulers[at];
                other[axis] = angle - 360.0 * angle.signum();
                eulers.push(other);
            }
        }
    }
    eulers
}

/// The Euler angles, in degrees, Blender 5.3's exporter can start a bone's
/// `Lcl Rotation` curves at, the bone at `rest` (its two solutions, as
/// `math::euler_xyz_solutions` gives them) on their first frame, compatible
/// with the angles `reference` (`fbx_object_tx`'s `rot_euler_compat`,
/// `mathutils`' `to_euler('XYZ', compat)`): each solution with each angle
/// moved by whole turns where it is more than half a turn from the
/// reference's, to within half a turn of it, and of the two the one nearer
/// it, summing the angles' distances, the first where they tie. Within its
/// axis's `margins` of half a turn an angle is taken either way, and within
/// them of each other both solutions.
fn blender_starts(rest: &[Vec3; 2], reference: &Vec3, margins: &Vec3) -> Vec<Vec3> {
    let mut found: Vec<(Vec3, f64)> = vec![];
    for solution in rest {
        let ways = [0, 1, 2].map(|axis| {
            let apart = solution[axis] - reference[axis];
            let turns = if apart.abs() > 180.0 {
                (apart.abs() / 360.0 + 0.5).floor() * apart.signum()
            } else {
                0.0
            };
            let angle = solution[axis] - 360.0 * turns;
            let apart = angle - reference[axis];
            let mut ways = vec![angle];
            if apart.abs() >= 180.0 - margins[axis] {
                ways.push(angle - 360.0 * apart.signum());
            }
            ways
        });
        for &x in &ways[0] {
            for &y in &ways[1] {
                for &z in &ways[2] {
                    let angles = [x, y, z];
                    let distance = (0..3)
                        .map(|axis| (angles[axis] - reference[axis]).abs())
                        .sum();
                    found.push((angles, distance));
                }
            }
        }
    }
    let nearest = found
        .iter()
        .map(|&(_, distance)| distance)
        .fold(f64::INFINITY, f64::min);
    found
        .into_iter()
        .filter(|&(_, distance)| distance <= nearest + 2.0 * margins.iter().sum::<f64>())
        .map(|(angles, _)| angles)
        .collect()
}

/// How a curve Blender started at `begun` is thinned as against one started
/// at `start`, the same rotation's angles: each axis's branch, the turn by
/// which its curve is moved from the other's (`thinnings`). Started a whole
/// number of turns away on each axis, it is those turns. Started in the
/// other solution, its X and Z angles are half a turn and some turns away,
/// and its Y angle the other's reflected, `k - y` for some `k` half a turn
/// and some turns, which Blender thins as it thins `y - k` (its threshold is
/// of the angles' size, and a line reflected is a line): the branch `-k`.
/// Near the gimbal lock, where neither holds, `None`.
fn branch_between(start: &Vec3, begun: &Vec3) -> Option<Vec3> {
    /// How far the two may be from that apart, in degrees: they are worked
    /// out of one rotation in f64.
    const NEAR: f64 = 0.01;
    let off = |apart: f64, by: f64| {
        let turns = ((apart - by) / 360.0).round();
        ((apart - by - 360.0 * turns).abs() <= NEAR).then_some(by + 360.0 * turns)
    };
    let turned = (0..3)
        .map(|axis| off(begun[axis] - start[axis], 0.0))
        .collect::<Option<Vec<f64>>>();
    if let Some(turned) = turned {
        return Some([turned[0], turned[1], turned[2]]);
    }
    let x = off(begun[0] - start[0], 180.0)?;
    let reflected = off(begun[1] + start[1], 180.0)?;
    let z = off(begun[2] - start[2], 180.0)?;
    Some([x, -reflected, z])
}

/// The branches, in degrees, in which an earlier trip through Blender can
/// have thinned each axis of a bone's `Lcl Rotation` curves, as against the
/// file's, whose curves start (frame 0, the rest) at `start`: none, and
/// each turn, or half turn, by which Blender can have started them away
/// from the file's (`branch_between`). Blender's exporter starts a bone's
/// curves compatible with the pose the bone has with the scene on the
/// frame it exports on (`fbx_utils.py`'s `fbx_object_tx`, called by
/// `export_fbx_bin.py`'s `fbx_animations_do` before its bake) and keeps each
/// frame compatible with the one before (the bake), so a curve keeps its
/// branch from its start on. That pose is the armature's active action's,
/// whatever action it bakes: the importer makes the first take of a file
/// active, and the exporter puts it back before each action. So the start
/// depends on the pose at the export frame of any take on the armature, and
/// `exports` is each pose that can be, its rotation and how far its angles
/// may be from Blender's on each axis (as for `blender_eulers`): the take's
/// own and, from another take, as `poses_of` gives them. Each gives Blender's
/// `to_euler` of it (`blender_eulers`) and the start compatible with that
/// (`blender_starts`). Blender exported on frame 0 starts at the rest's own
/// angles, and on frame 10 of a take at 195 degrees (-165) about X a rest of
/// 30 degrees starts at -330; a curve whose rest is within half a turn of
/// every take's pose starts in its branch on every trip, however far it
/// turns later. Turned, its angles would have Blender's threshold of angles
/// a turn (or half one) from them, a thousandth of their size: 0.72 degrees
/// near 360 in place of a ten-thousandth near 0, and an edit that size
/// would read as thinned.
pub fn euler_branches(start: &Vec3, exports: &[(Mat3, Vec3)]) -> [Vec<f64>; 3] {
    let rest = math::euler_xyz_solutions(&math::euler([0, 1, 2], start));
    let mut branches = [vec![0.0], vec![0.0], vec![0.0]];
    for (rotation, margins) in exports {
        for reference in blender_eulers(rotation, margins) {
            for begun in blender_starts(&rest, &reference, margins) {
                let Some(turned) = branch_between(start, &begun) else {
                    continue;
                };
                for (axis, branch) in turned.into_iter().enumerate() {
                    if !branches[axis].contains(&branch) {
                        branches[axis].push(branch);
                    }
                }
            }
        }
    }
    branches
}

/// An axis's curve as one and two of Blender's default exports thin it
/// (`blender_thinned`): the first in each of `branches`, turns or half turns
/// of the curve's angles (`euler_branches`), and the second in the file's.
pub fn thinnings(curve: &[f64], branches: &[f64]) -> Vec<Vec<f64>> {
    branches
        .iter()
        .flat_map(|&branch| {
            let shifted: Vec<f64> = curve.iter().map(|value| value + branch).collect();
            let once: Vec<f64> = blender_thinned(&shifted)
                .into_iter()
                .map(|value| value - branch)
                .collect();
            let twice = blender_thinned(&once);
            [once, twice]
        })
        .collect()
}

/// For each of an axis's curves `thinnings` gives, at each frame, how far
/// past the thresholds of the curve's own angles Blender left out the frames
/// that give the frame its value, at most, in degrees: 0 where Blender's
/// `simplify` in the file's branch leaves out every one of them too, and so
/// can give the frame that value with the same keys. Thinned in a branch a
/// turn or half a turn away, a frame is left out by the threshold of its
/// angles turned so, and the file's branch would have kept one that differs
/// from the frame before or after it, or from the key kept before it, by
/// more than its own (`left_out_past`). A frame the first thinning leaves out
/// takes its value from the frames between the keys kept either side of it,
/// and one the second leaves out from those of the first's between the keys
/// the second kept either side of it. Where the turned threshold is the
/// narrower, as past ±180, the first can keep a frame the file's own would
/// have left out (`own_keeps`), and the second, in the file's branch, leave
/// it out: the frames between the second's keys either side of it are then
/// left out of the curve as one thinning in the file's branch would leave
/// them, from the key before, and are past its thresholds as far as they
/// differ from that key, or the frames beside them, by more.
pub fn past_own(curve: &[f64], branches: &[f64]) -> Vec<Vec<f64>> {
    branches
        .iter()
        .flat_map(|&branch| {
            let shifted: Vec<f64> = curve.iter().map(|value| value + branch).collect();
            let kept = blender_kept(&shifted);
            let once_past = most_between_keys(&kept, &left_out_past(curve, curve, &kept));
            let once: Vec<f64> = through_kept(&shifted, &kept)
                .into_iter()
                .map(|value| value - branch)
                .collect();
            let kept_twice = blender_kept(&once);
            let mut twice_past = most_between_keys(&kept_twice, &once_past);
            let is_own = own_keeps(curve, &kept);
            let as_once = left_out_past(curve, &once, &kept_twice);
            let mut before = 0;
            for after in (1..curve.len()).filter(|&frame| kept_twice[frame]) {
                let between = before + 1..after;
                if between.clone().any(|frame| kept[frame] && !is_own[frame]) {
                    let top = as_once[between.clone()].iter().copied().fold(0.0, f64::max);
                    for past in &mut twice_past[between] {
                        *past = past.max(top);
                    }
                }
                before = after;
            }
            [once_past, twice_past]
        })
        .collect()
}

/// How far past the thresholds of `curve`'s own angles (`blender_threshold`)
/// each frame `is_kept` leaves out differs from the frame before it or after
/// it, or, unless it equals the frame before, from the key kept before it,
/// `keys` holding each key's value, as `blender_thinned` keeps a frame that
/// does: 0 where it differs from none past them, and at a frame kept.
fn left_out_past(curve: &[f64], keys: &[f64], is_kept: &[bool]) -> Vec<f64> {
    let past = |a: f64, b: f64| (a - b).abs() - blender_threshold(a, b);
    let mut kept_last = 0;
    (0..curve.len())
        .map(|frame| {
            if is_kept[frame] {
                kept_last = frame;
                return 0.0;
            }
            let mut most = 0.0_f64;
            if frame > 0 {
                most = most.max(past(curve[frame], curve[frame - 1]));
                if curve[frame] != curve[frame - 1] {
                    most = most.max(past(curve[frame], keys[kept_last]));
                }
            }
            if frame + 1 < curve.len() {
                most = most.max(past(curve[frame + 1], curve[frame]));
            }
            most
        })
        .collect()
}

/// Whether the thresholds of `curve`'s own angles keep each frame `is_kept`
/// keeps, as `blender_thinned` keeps a frame against the keys `is_kept`
/// keeps before it: the first and the last, and one that differs from the
/// frame before or after it, or, unless it equals the frame before, from
/// the key before it, by more. No frame it leaves out.
fn own_keeps(curve: &[f64], is_kept: &[bool]) -> Vec<bool> {
    let is_past = |a: f64, b: f64| (a - b).abs() > blender_threshold(a, b);
    let mut kept_last = 0;
    (0..curve.len())
        .map(|frame| {
            if !is_kept[frame] {
                return false;
            }
            let before = std::mem::replace(&mut kept_last, frame);
            frame == 0
                || frame + 1 == curve.len()
                || is_past(curve[frame], curve[frame - 1])
                || is_past(curve[frame + 1], curve[frame])
                || (curve[frame] != curve[frame - 1] && is_past(curve[frame], curve[before]))
        })
        .collect()
}

/// `values` at each frame `is_kept` keeps, and at each it leaves out the
/// most of them from the key kept before it through the one after.
fn most_between_keys(is_kept: &[bool], values: &[f64]) -> Vec<f64> {
    let mut most = values.to_vec();
    let mut before = 0;
    for after in (1..is_kept.len()).filter(|&frame| is_kept[frame]) {
        let top = values[before..=after].iter().copied().fold(0.0, f64::max);
        most[before + 1..after].fill(top);
        before = after;
    }
    most
}

/// What a bone's `Lcl` curves would hold at each frame, frame 0 its rest,
/// if they played `expected`, each axis as it is and as one and two of
/// Blender's default exports thin it (`thinnings`): the first in the file's
/// branch of its Euler angles or one `euler_branches` allows, the second in
/// the file's.
struct Wanted {
    /// By frame, then translation and rotation.
    values: Vec<[Vec3; 2]>,
    /// By translation and rotation, then axis: each thinned curve, by
    /// frame.
    thinned: [[Vec<Vec<f64>>; 3]; 2],
    /// By rotation axis, as `thinned`: how far past the thresholds of the
    /// file's own angles each thinned curve left frames out (`past_own`).
    past: [Vec<Vec<f64>>; 3],
}

impl Wanted {
    /// `others` are the armature's other takes, whose poses can start the
    /// bone's curves (`euler_branches`).
    fn new(
        sampler: &Sampler,
        bone: usize,
        expected: &dyn Fn(usize) -> (Vec3, Quat),
        others: &[Other],
    ) -> Self {
        let scene_bone = &sampler.scene.bones[bone];
        let rest_rotation = local_matrix(scene_bone, &scene_bone.rotation.value);
        // The pose at each frame, its rotation as `expected` gives it: what
        // Blender had, to its float32 noise.
        let mut exports = vec![(rest_rotation, [EULER_NOISE; 3])];
        let mut values = vec![[scene_bone.translation.value, scene_bone.rotation.value]];
        for sample in 0..sampler.count {
            let (translation, turn) = expected(sample);
            let tick = frame_tick(sample + 1, sampler.scene.fps) as f64;
            let rotation = math::mul(&rest_rotation, &math::mat_from_quat(&turn));
            values.push([
                math::add(
                    &scene_bone.translation.value,
                    &math::mul_vec(&rest_rotation, &translation),
                ),
                math::euler_xyz(&rotation, Some(&scene_bone.rotation.sample(tick))),
            ]);
            exports.push((rotation, [EULER_NOISE; 3]));
        }
        exports.extend(
            others
                .iter()
                .flat_map(|other| poses_of(other, &scene_bone.name)),
        );
        let branches = euler_branches(&scene_bone.rotation.value, &exports);
        let thinned = [0, 1].map(|channel| {
            [0, 1, 2].map(|axis| {
                let curve: Vec<f64> = values.iter().map(|value| value[channel][axis]).collect();
                let branches = if channel == 0 {
                    vec![0.0]
                } else {
                    branches[axis].clone()
                };
                thinnings(&curve, &branches)
            })
        });
        let past = [0, 1, 2].map(|axis| {
            let curve: Vec<f64> = values.iter().map(|value| value[1][axis]).collect();
            past_own(&curve, &branches[axis])
        });
        Self {
            values,
            thinned,
            past,
        }
    }

    /// The values Blender can have held on an axis at a frame: the wanted,
    /// and the wanted thinned, each with whether it is the file's own
    /// branch's, the wanted or a thinning there (the first branch
    /// `thinnings` is given, as `euler_branches` gives it first).
    fn candidates(
        &self,
        channel: usize,
        axis: usize,
        frame: usize,
    ) -> impl Iterator<Item = (f64, bool)> + Clone {
        std::iter::once((self.values[frame][channel][axis], true)).chain(
            self.thinned[channel][axis]
                .iter()
                .enumerate()
                .map(move |(at, curve)| (curve[frame], at < 2)),
        )
    }

    /// Of the values Blender can have held on a rotation axis at a frame
    /// (`candidates`) that `holds` takes, the least past the thresholds of
    /// the file's own angles any had Blender leave frames out (`past_own`):
    /// 0 where the wanted or a thinning in the file's branch is one, and
    /// infinite where none is.
    fn least_past_own(&self, axis: usize, frame: usize, holds: impl Fn(f64, bool) -> bool) -> f64 {
        self.candidates(1, axis, frame)
            .zip(std::iter::once(0.0).chain(self.past[axis].iter().map(|past| past[frame])))
            .filter(|&((candidate, is_own), _)| holds(candidate, is_own))
            .map(|(_, past)| past)
            .fold(f64::INFINITY, f64::min)
    }
}

/// The rotation of the bone named `name` at each frame of another take, its
/// rest the first, and how far Blender's pose may be from it on each axis
/// (for `euler_branches`). Where the take plays its stored sequence on its
/// own, its poses are that sequence's, to Blender's float32 noise
/// (`EULER_NOISE`). Where it doesn't, they are its `Lcl Rotation` curves',
/// to that noise on a frame an axis's curve keys, and on one the curve
/// leaves out two of Blender's thresholds on that axis more, as far as a
/// curve thinned twice can be from the frames it left out (see
/// `bone_plays`). None where the bone isn't one Blender's rotation order
/// reads so.
fn poses_of(other: &Other, name: &str) -> Vec<(Mat3, Vec3)> {
    let scene = other.scene;
    let Some(bone) = scene.bones.iter().find(|bone| bone.name == name) else {
        return vec![];
    };
    if bone.pre_post.is_some() || bone.rotation_order != [0, 1, 2] {
        return vec![];
    }
    let rest = local_matrix(bone, &bone.rotation.value);
    if let Some(played) = other.played {
        let pose = played
            .framed
            .names
            .iter()
            .position(|stored| stored.as_str() == name);
        return std::iter::once(rest)
            .chain((0..played.count).map(|sample| {
                let (_, turn) = pose
                    .and_then(|pose| {
                        played
                            .framed
                            .sample(pose, sample as f64 / f64::from(played.rate))
                    })
                    .unwrap_or(sequence::REST);
                math::mul(&rest, &math::mat_from_quat(&turn))
            }))
            .map(|rotation| (rotation, [EULER_NOISE; 3]))
            .collect();
    }
    let frame_of = |time: i64| (time as f64 * scene.fps / TICKS_PER_SECOND).round() as usize;
    let last = bone
        .rotation
        .curves()
        .filter_map(|curve| curve.times.last())
        .max()
        .map_or(0, |&end| frame_of(end));
    (0..=last)
        .map(|frame| {
            let angles = bone.rotation.sample(frame_tick(frame, scene.fps) as f64);
            let margins = [0, 1, 2].map(|axis| {
                let is_keyed = match &bone.rotation.axes[axis] {
                    Axis::Curve(curve) => curve.times.iter().any(|&time| frame_of(time) == frame),
                    Axis::Held(_) => true,
                };
                if is_keyed {
                    EULER_NOISE
                } else {
                    EULER_NOISE + 2.0 * blender_threshold(angles[axis], angles[axis])
                }
            });
            (local_matrix(bone, &angles), margins)
        })
        .collect()
}

/// Whether a bone of a take plays `expected`, the pose at each sample: at
/// every frame within the unedited level (its translation within
/// `translation_tolerance`), where each axis of its `Lcl` curves holds a
/// value Blender's default export gives it there. Blender's default export
/// drops a frame that differs little from the key before it, and the curve
/// between the keys it keeps strays from the frame past the unedited level:
/// that is no edit. Taken through Blender again, the curve it bakes is that
/// straight line, so a frame the first export dropped can be a key on the
/// line. So an axis keyed at the frame is held to the unedited level
/// against the value the stored sequence gives it, or that value thinned
/// once or twice as Blender thins it (`blender_thinned`); an axis with no
/// key at the frame is one Blender would have left out beside the key
/// before it, from any of those values. Only a bone with Blender's rotation
/// order and no pre- or post-rotation is read so. `others` are the
/// armature's other takes (see `euler_branches`). Where it plays, each
/// rotation axis held at some frame only by a thinning in a branch other
/// than the file's that left frames out the file's own branch would have
/// kept (`Off`) goes in `absorbed`, with how far its curve is off the stored
/// sequence over the frames read so.
fn bone_plays(
    sampler: &Sampler,
    bone: usize,
    translation_tolerance: f64,
    expected: &dyn Fn(usize) -> (Vec3, Quat),
    others: &[Other],
    absorbed: &RefCell<Vec<Absorbed>>,
) -> bool {
    let scene_bone = &sampler.scene.bones[bone];
    let fps = sampler.scene.fps;
    let rest_rotation = local_matrix(scene_bone, &scene_bone.rotation.value);
    let rest_inverse = math::transpose(&rest_rotation);
    let can_be_left_out = scene_bone.pre_post.is_none() && scene_bone.rotation_order == [0, 1, 2];
    // The most a turn was allowed past the unedited level for Blender's
    // gimbal noise, in radians, where it needed it.
    let noise_needed = std::cell::Cell::new(0.0_f64);
    // A turn agrees within the unedited level and, for a bone whose `Lcl
    // Rotation` is plain XYZ Euler angles (`rest_rotation` times the turn is
    // then their matrix), near Blender's gimbal lock the noise its float32
    // Euler angles leave there (`generic::euler_noise`, `docs/mapping.md`,
    // Conflicts), where `with_noise` allows it, noted in `noise_needed`.
    let is_within = |translation: &Vec3,
                     rotation: &Mat3,
                     (to_translation, to_rotation): &(Vec3, Quat),
                     with_noise: bool| {
        if math::length(&math::sub(translation, to_translation)) > translation_tolerance {
            return false;
        }
        let apart = math::angle_between(&math::quat_from_mat(rotation), to_rotation);
        if apart <= fit::ROTATION_TOLERANCE {
            return true;
        }
        if !with_noise || !can_be_left_out {
            return false;
        }
        let allowed =
            fit::ROTATION_TOLERANCE + generic::euler_noise(&math::mul(&rest_rotation, rotation));
        let is_noise = apart <= allowed;
        if is_noise {
            noise_needed.set(noise_needed.get().max(allowed));
        }
        is_noise
    };
    // How far an axis of each channel may be from a value Blender held: the
    // translation's tolerance, and the unedited level's turn in degrees, as
    // `Lcl Rotation` is.
    let noises = [translation_tolerance, fit::ROTATION_TOLERANCE.to_degrees()];
    let mut wanted: Option<Wanted> = None;
    // Each rotation axis's frames read so (`Off`).
    let mut offs = [Off::default(); 3];
    // The pose a sample has where Blender can have left the frame out of a
    // curve: each axis's value Blender can have held there, noting its
    // rotation axes in `offs`; `None` where an axis holds none.
    let mut left_out_pose = |sample: usize, offs: &mut [Off; 3]| -> Option<(Vec3, Mat3)> {
        let wanted = wanted.get_or_insert_with(|| Wanted::new(sampler, bone, expected, others));
        let frame = sample + 1;
        let tick = frame_tick(frame, fps) as f64;
        let mut values = [[0.0; 3]; 2];
        for (channel, lcl) in [&scene_bone.translation, &scene_bone.rotation]
            .into_iter()
            .enumerate()
        {
            let noise = noises[channel];
            for (axis, curve) in lcl.axes.iter().enumerate() {
                let candidates = wanted.candidates(channel, axis, frame);
                let value = wanted.values[frame][channel][axis];
                let key = match curve {
                    Axis::Curve(curve) => {
                        let keyed = curve
                            .times
                            .iter()
                            .rposition(|&time| {
                                (time as f64 * fps / TICKS_PER_SECOND).round() as usize <= frame
                            })
                            .unwrap_or(0);
                        let key_frame =
                            (curve.times[keyed] as f64 * fps / TICKS_PER_SECOND).round() as usize;
                        if key_frame == frame {
                            // A key on a line a thinning left, off the value.
                            let sampled = curve.sample(tick);
                            let is_thinned = candidates.clone().any(|(candidate, _)| {
                                (sampled - candidate).abs() <= noise
                                    && (candidate - value).abs() > noise
                            });
                            if channel == 1 {
                                let past = if is_thinned {
                                    wanted.least_past_own(axis, frame, |candidate, _| {
                                        (sampled - candidate).abs() <= noise
                                    })
                                } else {
                                    0.0
                                };
                                offs[axis].note(sampled, value, past, noise);
                            }
                            values[channel][axis] = if is_thinned { value } else { sampled };
                            continue;
                        }
                        f64::from(curve.values[keyed])
                    }
                    Axis::Held(held) => *held,
                };
                let there = match curve {
                    Axis::Curve(curve) => curve.sample(tick),
                    Axis::Held(held) => *held,
                };
                // Where the file leaves the frame out, a value its own
                // branch's thinning can have held is one Blender would leave
                // out beside the key before; one a thinning in another
                // branch held is the file's line there, to the unedited
                // level, as on a key: that branch's threshold isn't the
                // file's, and any value within the file's of the key would
                // hide an edit it left out.
                let holds = |candidate: f64, is_own: bool| {
                    if is_own {
                        is_left_out_by_blender(candidate, key, noise)
                    } else {
                        (there - candidate).abs() <= noise
                    }
                };
                if !candidates
                    .clone()
                    .any(|(candidate, is_own)| holds(candidate, is_own))
                {
                    return None;
                }
                if channel == 1 {
                    let past = wanted.least_past_own(axis, frame, holds);
                    offs[axis].note(there, value, past, noise);
                }
                values[channel][axis] = value;
            }
        }
        let translation = math::mul_vec(
            &rest_inverse,
            &math::sub(&values[0], &scene_bone.translation.value),
        );
        let rotation = math::mul(&rest_inverse, &local_matrix(scene_bone, &values[1]));
        Some((translation, rotation))
    };
    // A sample agrees as the bone plays it or as Blender can have left it
    // out (`left_out_pose`), each within the unedited level, and only where neither
    // does, within the gimbal noise too, so that a bone is warned of only
    // where it needs that.
    let is_played = (0..sampler.count).all(|sample| {
        let pose = expected(sample);
        let played = sampler.pose(bone, sample);
        if is_within(&played.translation, &played.rotation, &pose, false) {
            return true;
        }
        if !can_be_left_out {
            return false;
        }
        let mut trial = offs;
        let left_out = left_out_pose(sample, &mut trial);
        for with_noise in [false, true] {
            if let Some((translation, rotation)) = &left_out
                && is_within(translation, rotation, &pose, with_noise)
            {
                offs = trial;
                return true;
            }
            if !with_noise && is_within(&played.translation, &played.rotation, &pose, true) {
                return true;
            }
        }
        false
    });
    if is_played {
        let mut absorbed = absorbed.borrow_mut();
        absorbed.extend((0..3).filter(|&axis| offs[axis].is_turned).map(|axis| {
            Absorbed::Thinned {
                bone: scene_bone.name.clone(),
                axis,
                degrees: offs[axis].degrees,
            }
        }));
        if noise_needed.get() > 0.0 {
            absorbed.push(Absorbed::Noise {
                bone: scene_bone.name.clone(),
                degrees: noise_needed.get().to_degrees(),
            });
        }
    }
    is_played
}

/// A rotation axis of a bone over the frames `bone_plays` reads its curve
/// at, against the values Blender can have held there.
#[derive(Clone, Copy, Default)]
struct Off {
    /// How far the curve is off the stored sequence, at most, in degrees.
    degrees: f64,
    /// Whether at some frame every value Blender can have held there that
    /// gives the curve its value had Blender leave frames out past the
    /// thresholds of the file's own angles by more than the unedited level,
    /// or near half a turn by more than `NEAR_HALF_A_TURN_PAST`
    /// (`Wanted::least_past_own`): only a thinning in a branch a turn or half
    /// a turn from the file's gives it, and no thinning in the file's own
    /// branch, once or twice, can. Where the other branch's threshold is the
    /// narrower, as on the side of ±180 the file's angles are past it, every
    /// frame it leaves out the file's own leaves out too, but a second trip,
    /// in the file's branch, can leave out a frame it kept that the file's
    /// own threshold would have left out, and the frames beside it with it.
    is_turned: bool,
}

impl Off {
    /// How far from ±180, in degrees, an angle is near half a turn, where a
    /// thinning a turn away can leave out frames past the file's own
    /// thresholds by up to `NEAR_HALF_A_TURN_PAST` with no warning.
    const NEAR_HALF_A_TURN: f64 = 36.0;
    /// How far past the file's own thresholds, in degrees, frames left out
    /// near half a turn (`NEAR_HALF_A_TURN`) are allowed: there the two
    /// branches' thresholds are near alike, and speed's `Tail01`, thinned a
    /// turn away and then in its own branch, is 0.105 past (see
    /// `docs/mapping.md`).
    const NEAR_HALF_A_TURN_PAST: f64 = 0.2;

    /// Notes the curve at `there` at a frame where the stored sequence has
    /// `value`, `past` as `Wanted::least_past_own` gives it and `noise` the
    /// unedited level.
    fn note(&mut self, there: f64, value: f64, past: f64, noise: f64) {
        self.degrees = self.degrees.max((there - value).abs());
        let is_near_half_a_turn = (value.abs() % 360.0 - 180.0).abs() <= Self::NEAR_HALF_A_TURN;
        self.is_turned |= past
            > if is_near_half_a_turn {
                Self::NEAR_HALF_A_TURN_PAST
            } else {
                noise
            };
    }
}

/// The stored sequence's keyframes, markers and attributes, put under its
/// empty's `KeyframeSequence`.
fn restore(dom: &mut WeakDom, referent: Ref, empty: &Empty) -> anyhow::Result<()> {
    let mut stored = model::read(&empty.stored)?;
    let sequence = stored.root().children()[0];
    let children = stored.get_by_ref(sequence).unwrap().children().to_vec();
    for child in children {
        stored.transfer(child, dom, referent);
    }
    Ok(())
}

/// The take fitted again under its empty's `KeyframeSequence`, with the
/// empty's clip settings, and each marker and named keyframe of the stored
/// sequence on the keyframe at its frame.
fn refit(dom: &mut WeakDom, referent: Ref, take: &TakeIn, empty: &Empty) -> anyhow::Result<()> {
    let mut scene = take.scene.clone();
    scene.is_nlerp = empty.is_nlerp;
    scene.held = empty
        .held
        .iter()
        .filter_map(|name| scene.bones.iter().position(|bone| bone.name == *name))
        .collect();
    scene.held.sort_unstable();
    let name = dom.get_by_ref(referent).unwrap().name.clone();
    let faces = take.faces(&scene, &name);
    for face in
        (0..empty.sequence.faces.len()).filter(|&face| empty.sequence.face_leaves_rest(face))
    {
        let control = &empty.sequence.faces[face].name;
        if !faces
            .channels
            .iter()
            .any(|channel| channel.name == *control)
        {
            warn!(
                "{name} was edited and its take no longer moves the face control {control}, so \
                 its fit has no value for it"
            );
        }
    }
    let clip = clip_from_scene_with(&scene, &faces)?;
    let mut fitted = model::read(&write_keyframe_sequence(&clip, "Fitted")?)?;
    let fitted_sequence = fitted.root().children()[0];
    let keyframes = fitted
        .get_by_ref(fitted_sequence)
        .unwrap()
        .children()
        .to_vec();
    for keyframe in keyframes {
        fitted.transfer(keyframe, dom, referent);
    }

    let mut stored = model::read(&empty.stored)?;
    let stored_sequence = stored.root().children()[0];
    let has_lost = descendants(&stored, stored_sequence)
        .into_iter()
        .filter_map(|referent| stored.get_by_ref(referent))
        .filter(|instance| instance.class == "Keyframe" || instance.class == "Pose")
        .any(|instance| {
            let has = |name: &str| match instance.properties.get(&name.into()) {
                Some(Variant::Attributes(attributes)) => !attributes.is_empty(),
                Some(Variant::Tags(tags)) => !tags.is_empty(),
                _ => false,
            };
            has("Attributes") || has("Tags")
        });
    if has_lost {
        warn!(
            "{name} was edited and is fitted again, so the attributes and tags of its Keyframes \
             and Poses are lost"
        );
    }
    let fps = scene.fps;
    let frame_of = |time: f64| (time * fps).round() as i64;
    let stored_keyframes: Vec<Ref> = stored
        .get_by_ref(stored_sequence)
        .unwrap()
        .children()
        .to_vec();
    for keyframe in stored_keyframes {
        let instance = stored.get_by_ref(keyframe).unwrap();
        if instance.class != "Keyframe" {
            continue;
        }
        let markers: Vec<Ref> = instance
            .children()
            .iter()
            .copied()
            .filter(|&child| {
                stored
                    .get_by_ref(child)
                    .is_some_and(|child| child.class == "KeyframeMarker")
            })
            .collect();
        let is_named = instance.name != "Keyframe";
        if !is_named && markers.is_empty() {
            continue;
        }
        let frame = frame_of(f64::from(model::number(instance, "Time")? as f32));
        let keyframe_name = instance.name.clone();
        let target = dom
            .get_by_ref(referent)
            .unwrap()
            .children()
            .iter()
            .copied()
            .find(|&child| {
                dom.get_by_ref(child).is_some_and(|child| {
                    child.class == "Keyframe"
                        && model::number(child, "Time")
                            .is_ok_and(|time| frame_of(f64::from(time as f32)) == frame)
                })
            });
        let target = match target {
            Some(target) => target,
            None => dom.insert(
                referent,
                InstanceBuilder::new("Keyframe")
                    .with_name("Keyframe")
                    .with_property("Time", (frame as f64 / fps) as f32),
            ),
        };
        if is_named {
            dom.get_by_ref_mut(target).unwrap().name = keyframe_name;
        }
        for marker in markers {
            stored.transfer(marker, dom, target);
        }
    }
    Ok(())
}

/// A take left over as a new `KeyframeSequence` under its armature's
/// instance, named after the take, with the armature's clip settings.
fn add_sequence(read: &mut Read, objects: &Objects, take: &TakeIn) -> anyhow::Result<()> {
    let name = sequence_name(&take.name);
    if is_cut(&take.name) {
        warn!(
            "The take {} has a name Blender cut, so its new KeyframeSequence is named {name}",
            take.name
        );
    }
    let faces = take.faces(&take.scene, &format!("the new sequence {name}"));
    let clip = match clip_from_scene_with(&take.scene, &faces) {
        Ok(clip) => clip,
        Err(error) => {
            warn!("The take {} is left out: {error:#}", take.name);
            return Ok(());
        }
    };
    let mut built = model::read(&write_keyframe_sequence(&clip, &name)?)?;
    let sequence = built.root().children()[0];
    let mut at = Some(take.armature);
    let mut parent = None;
    while let Some(index) = at {
        if let Some(&referent) = read.instances.get(&index) {
            parent = Some(referent);
            break;
        }
        at = objects.objects[index].parent;
    }
    match parent {
        Some(parent) => built.transfer(sequence, &mut read.dom, parent),
        None => {
            let root = read.dom.root_ref();
            built.transfer(sequence, &mut read.dom, root);
            read.roots.push(sequence);
        }
    }
    Ok(())
}
