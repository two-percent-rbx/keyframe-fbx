//! A KeyframeSequence read from a model file, played as Roblox plays it, and
//! the frame rate it can be exported at.
//!
//! How Roblox plays a sequence (measured in Studio; `docs/conversion.md`, How
//! Roblox plays a KeyframeSequence):
//!
//! - A keyframe plays at its `Time`, a float32, exactly as stored.
//! - A joint's keys are the keyframes where its pose has a weight above 0. A
//!   weight-0 pose is skipped. Before its first key the joint is at rest, and
//!   after its last it holds that key.
//! - Between two keys the first key's `EasingStyle` and `EasingDirection`
//!   shape the blend. Pose Cubic `In` is TweenService's `Out`, and `Out` its
//!   `In`.
//! - The translation is lerped and the rotation blended as a rotation vector,
//!   each key read from its matrix as G3D's `toAxisAngle` reads it in single
//!   precision. Of the two keys, the one that turns further goes the other way
//!   round its axis when that brings the two nearer.
//! - A sequence whose poses are all Linear, whose every joint is keyed in
//!   every keyframe or in none, and whose keyframes are about evenly spaced
//!   (every gap within 5% of the mean) takes the nlerp path: keyframe `i`
//!   plays at the first one's time plus `i` mean gaps, each key is read as its
//!   matrix's quaternion, and two keys are blended by nlerp.

use super::{
    Priority,
    math::{self, Mat3, Quat, Vec3},
    model,
};
use anyhow::{Context, bail};
use rbx_dom_weak::{Instance, WeakDom, types::Ref};
use std::collections::BTreeMap;

pub const LINEAR: u32 = 0;
pub const CONSTANT: u32 = 1;
pub const CUBIC: u32 = 3;
/// Elastic, Bounce and CubicV2 are in no clip measured, and how Roblox plays
/// them hasn't been.
const EASING_STYLES: [u32; 3] = [LINEAR, CONSTANT, CUBIC];
pub const IN: u32 = 0;
pub const OUT: u32 = 1;
pub const IN_OUT: u32 = 2;

/// How far a gap between keyframes may be from the mean gap, as a share of
/// it, for Roblox to take them as even.
const EVEN_GAP: f64 = 0.05;
/// The frame rates a clip can be exported at, lowest first; the converter
/// reads up to 1000.
pub const FRAME_RATES: [u32; 5] = [60, 120, 300, 600, 1000];
/// How far from a frame a key's time may be and still be on it, in seconds:
/// half a unit of the fourth place, as old clips wrote `Time` to four places,
/// and a little for float32.
pub const KEY_TIME_TOLERANCE: f64 = 0.0000501;
/// The fewest frames a Cubic segment spans and still shows its easing in the
/// frames inside it: one inside for `In` and `Out`, two for `InOut`, whose
/// middle is where Linear's is.
const EASED_SPAN: i64 = 2;
const EASED_IN_OUT_SPAN: i64 = 3;
/// How many times the converter's noise a joint must move over a Cubic
/// segment for its frames to show the easing. Under it the segment is a
/// near-hold, which comes back Linear at any span, so the rate isn't raised.
const EASED_MOVE_NOISE: f64 = 3.0;
const EASED_IN_OUT_MOVE_NOISE: f64 = 6.0;
/// The converter's float noise (`NOISE` in `fit`): two poses this close are
/// one to it.
pub const NOISE_RADIANS: f64 = 0.000005;
pub const NOISE_STUDS: f64 = 0.000002;
/// A pose this close to the identity is at rest: twice the noise. A bake
/// puts a frame up to the noise from the pose keyed, so a joint keyed nearer
/// rest than this could reach the converter within its noise and come back
/// unkeyed.
pub const REST_RADIANS: f64 = 2.0 * NOISE_RADIANS;
pub const REST_STUDS: f64 = 2.0 * NOISE_STUDS;

/// A pose: its translation and rotation, how much it weighs and its easing.
#[derive(Debug, Clone, Copy)]
pub struct Pose {
    pub translation: Vec3,
    pub rotation: Quat,
    pub weight: f64,
    pub style: u32,
    pub direction: u32,
}

pub const REST: (Vec3, Quat) = ([0.0; 3], math::NO_TURN);

/// The name of the `Folder` under a pose that holds its face's values, as
/// Roblox's Animation Editor names it, and of the bone that stands for it.
pub const FACE_CONTROLS: &str = "FaceControls";

/// A face control's value in a keyframe: a `NumberPose` in the
/// `FaceControls` Folder under a pose.
#[derive(Debug, Clone, Copy)]
pub struct FaceKey {
    pub value: f64,
    pub weight: f64,
    pub style: u32,
    pub direction: u32,
}

/// A face control a sequence keys, a FACS control such as `JawDrop`: its
/// value, 0 neutral and 1 the whole pose, in each keyframe that has it.
#[derive(Debug, Clone)]
pub struct Face {
    /// The pose whose `FaceControls` Folder holds it.
    pub pose: usize,
    pub name: String,
    /// Its entry in each keyframe, `None` where it has none.
    pub entries: Vec<Option<FaceKey>>,
    /// Its keys: the keyframes where it has weight.
    pub keys: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct Sequence {
    pub name: String,
    pub is_looped: bool,
    pub priority: Priority,
    /// The keyframes' times, sorted.
    pub times: Vec<f64>,
    /// The poses' names, in the order the file first has them.
    pub names: Vec<String>,
    /// Each pose's parent pose, `None` for a root.
    pub parents: Vec<Option<usize>>,
    /// Each pose's entry in each keyframe, `None` where it has none.
    pub poses: Vec<Vec<Option<Pose>>>,
    /// Each pose's keys: the keyframes where it has weight.
    pub keys: Vec<Vec<usize>>,
    /// Whether Roblox plays the sequence on its nlerp path.
    pub is_nlerp: bool,
    /// When Roblox plays each keyframe: at its time, or on the nlerp path at
    /// its place among even gaps.
    pub play_times: Vec<f64>,
    /// The face controls it keys, in the order the file first has them.
    pub faces: Vec<Face>,
}

/// A pose as the file holds it, its rotation the matrix's rows: how Roblox
/// reads them depends on the path the whole sequence takes.
struct RawPose {
    translation: Vec3,
    rows: Mat3,
    weight: f64,
    style: u32,
    direction: u32,
}

/// The time of the frame at `rate` nearest `time`, in seconds.
fn on_frame(time: f64, rate: u32) -> f64 {
    (time * f64::from(rate)).round() / f64::from(rate)
}

impl Sequence {
    #[cfg(test)]
    pub fn index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|other| other == name)
    }

    pub fn length(&self) -> f64 {
        *self.times.last().unwrap()
    }

    /// The lowest of `FRAME_RATES` the sequence can be exported at: every
    /// keyframe on a frame of its own, and every Cubic segment a joint moves
    /// over spanning enough frames to show its easing. The error says why no
    /// rate does.
    pub fn frame_rate(&self) -> anyhow::Result<u32> {
        let times = &self.play_times;
        let mut short = None;
        for rate in FRAME_RATES {
            let rate_f = f64::from(rate);
            let frames: Vec<i64> = times
                .iter()
                .map(|time| (time * rate_f).round() as i64)
                .collect();
            let is_unique = frames.windows(2).all(|pair| pair[0] != pair[1]);
            let is_on_frames = times.iter().zip(&frames).all(|(time, &frame)| {
                (time * rate_f - frame as f64).abs() <= KEY_TIME_TOLERANCE * rate_f
            });
            if !is_unique || !is_on_frames {
                continue;
            }
            match self.short_eased_segment(&frames) {
                None => return Ok(rate),
                Some(found) => short = Some((found, rate)),
            }
        }
        let Some(((pose, first, last, span, needed), rate)) = short else {
            let rates: Vec<String> = FRAME_RATES.iter().map(u32::to_string).collect();
            bail!(
                "the keys aren't each on a frame of their own at any of {} frames a second",
                rates.join(", ")
            );
        };
        bail!(
            "{} eases from {}s to {}s, a span of {span} at {rate} frames a second, the highest \
             rate with every key on a frame, and its easing needs a span of {needed} to show in \
             the frames",
            self.names[pose],
            round5(times[first]),
            round5(times[last]),
        )
    }

    /// The first Cubic segment that spans too few of `frames`, the
    /// keyframes' frames, to show its easing, and that its joint moves over:
    /// the joint, the segment's two keyframes, its span and the span it
    /// needs. A segment between two keys of one pose plays the same whatever
    /// its easing, and a joint that never leaves rest is held and unkeyed.
    fn short_eased_segment(&self, frames: &[i64]) -> Option<(usize, usize, usize, i64, i64)> {
        for (pose, keys) in self.keys.iter().enumerate() {
            if !self.leaves_rest(pose) {
                continue;
            }
            let entries = &self.poses[pose];
            for pair in keys.windows(2) {
                let (first, last) = (pair[0], pair[1]);
                let from = entries[first].unwrap();
                if from.style != CUBIC {
                    continue;
                }
                let span = frames[last] - frames[first];
                let is_in_out = from.direction == IN_OUT;
                let needed = if is_in_out {
                    EASED_IN_OUT_SPAN
                } else {
                    EASED_SPAN
                };
                if span >= needed {
                    continue;
                }
                let noise = if is_in_out {
                    EASED_IN_OUT_MOVE_NOISE
                } else {
                    EASED_MOVE_NOISE
                };
                let to = entries[last].unwrap();
                if !is_near(
                    (&from.translation, &from.rotation),
                    (&to.translation, &to.rotation),
                    noise * NOISE_RADIANS,
                    noise * NOISE_STUDS,
                ) {
                    return Some((pose, first, last, span, needed));
                }
            }
        }
        for face in &self.faces {
            for pair in face.keys.windows(2) {
                let (first, last) = (pair[0], pair[1]);
                let (from, to) = (face.entries[first].unwrap(), face.entries[last].unwrap());
                if from.style != CUBIC {
                    continue;
                }
                let span = frames[last] - frames[first];
                let is_in_out = from.direction == IN_OUT;
                let (needed, noise) = if is_in_out {
                    (EASED_IN_OUT_SPAN, EASED_IN_OUT_MOVE_NOISE)
                } else {
                    (EASED_SPAN, EASED_MOVE_NOISE)
                };
                if span < needed && (to.value - from.value).abs() > noise * NOISE_STUDS {
                    return Some((face.pose, first, last, span, needed));
                }
            }
        }
        None
    }

    /// The sequence with each keyframe played on its frame at `rate`, which
    /// is where the key is: an old clip's `Time` holds it to four places only.
    pub fn on_frames(&self, rate: u32) -> Sequence {
        let mut framed = self.clone();
        framed.times = self
            .play_times
            .iter()
            .map(|&time| on_frame(time, rate))
            .collect();
        framed.play_times = framed.times.clone();
        framed
    }

    pub fn is_driven(&self, pose: usize) -> bool {
        !self.keys[pose].is_empty()
    }

    /// Whether a pose with weight takes the joint off rest.
    pub fn leaves_rest(&self, pose: usize) -> bool {
        self.keys[pose]
            .iter()
            .any(|&index| !is_at_rest(&self.poses[pose][index].unwrap()))
    }

    /// The first joint an FBX can't carry, and the time of its first key: one
    /// that rests until a key after the start and jumps to it. The frames
    /// before that key are at rest, and the converter draws a line from the
    /// last of them.
    pub fn late_jump(&self) -> Option<(usize, f64)> {
        (0..self.names.len()).find_map(|pose| {
            if !self.leaves_rest(pose) {
                return None;
            }
            let first = self.keys[pose][0];
            let time = self.play_times[first];
            (time > KEY_TIME_TOLERANCE && !is_at_rest(&self.poses[pose][first].unwrap()))
                .then_some((pose, time))
        })
    }

    /// The first face control an FBX can't carry, and the time of its first
    /// key: one that is neutral until a key after the start and jumps to it.
    pub fn face_late_jump(&self) -> Option<(usize, f64)> {
        (0..self.faces.len()).find_map(|face| {
            if !self.face_leaves_rest(face) {
                return None;
            }
            let first = self.faces[face].keys[0];
            let time = self.play_times[first];
            (time > KEY_TIME_TOLERANCE
                && !is_face_at_rest(self.faces[face].entries[first].unwrap().value))
            .then_some((face, time))
        })
    }

    /// Whether a face control with weight is ever off neutral.
    pub fn face_leaves_rest(&self, face: usize) -> bool {
        let face = &self.faces[face];
        face.keys
            .iter()
            .any(|&index| !is_face_at_rest(face.entries[index].unwrap().value))
    }

    /// A face control's value at `time`, as a pose's translation is played:
    /// neutral before its first key, its last after it, and eased between.
    /// `None` if no key drives it.
    pub fn face_sample(&self, face: usize, time: f64) -> Option<f64> {
        let face = &self.faces[face];
        let times = &self.play_times;
        let (&first_key, &last_key) = (face.keys.first()?, face.keys.last()?);
        if time < times[first_key] {
            return Some(0.0);
        }
        if time >= times[last_key] {
            return Some(face.entries[last_key].unwrap().value);
        }
        let pair = face
            .keys
            .windows(2)
            .find(|pair| time < times[pair[1]])
            .unwrap();
        let (start, end) = (times[pair[0]], times[pair[1]]);
        let from = face.entries[pair[0]].unwrap();
        let to = face.entries[pair[1]].unwrap();
        let alpha = ease(from.style, from.direction, (time - start) / (end - start));
        Some(from.value + (to.value - from.value) * alpha)
    }

    /// The joints a pose with weight drives that never leave rest, which hold
    /// lower-priority animations off. A root pose has no joint, so it's never
    /// one.
    pub fn held_joints(&self) -> Vec<usize> {
        (0..self.names.len())
            .filter(|&pose| {
                self.parents[pose].is_some() && self.is_driven(pose) && !self.leaves_rest(pose)
            })
            .collect()
    }

    /// Why an FBX can't carry the weights: a bone is in an FBX's clip or it
    /// isn't, so a pose's weight comes back as 0 or 1.
    pub fn weight_problem(&self) -> Option<String> {
        let found: Vec<String> = self
            .poses
            .iter()
            .enumerate()
            .flat_map(|(pose, entries)| {
                entries
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, entry)| {
                        let weight = entry.as_ref()?.weight;
                        (weight != 0.0 && weight != 1.0).then(|| {
                            format!(
                                "{} at {}s: {weight}",
                                self.names[pose],
                                round5(self.times[index])
                            )
                        })
                    })
            })
            .chain(self.faces.iter().flat_map(|face| {
                face.entries
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, entry)| {
                        let weight = entry.as_ref()?.weight;
                        (weight != 0.0 && weight != 1.0).then(|| {
                            format!("{} at {}s: {weight}", face.name, round5(self.times[index]))
                        })
                    })
            }))
            .collect();
        if found.is_empty() {
            return None;
        }
        Some(format!(
            "{} poses weigh neither 0 nor 1, which an FBX can't carry ({})",
            found.len(),
            found[..found.len().min(3)].join("; ")
        ))
    }

    /// The pose's translation and rotation at `time`, or `None` if no key
    /// drives it.
    pub fn sample(&self, pose: usize, time: f64) -> Option<(Vec3, Quat)> {
        let keys = &self.keys[pose];
        let entries = &self.poses[pose];
        let times = &self.play_times;
        let (&first_key, &last_key) = (keys.first()?, keys.last()?);
        if time < times[first_key] {
            return Some(REST);
        }
        if time >= times[last_key] {
            let last = entries[last_key].unwrap();
            return Some((last.translation, last.rotation));
        }
        let pair = keys.windows(2).find(|pair| time < times[pair[1]]).unwrap();
        let (start, end) = (times[pair[0]], times[pair[1]]);
        let from = entries[pair[0]].unwrap();
        let to = entries[pair[1]].unwrap();
        let alpha = ease(from.style, from.direction, (time - start) / (end - start));
        let translation = math::lerp(&from.translation, &to.translation, alpha);
        let rotation = if self.is_nlerp {
            math::nlerp(
                &from.rotation,
                &math::same_side(&from.rotation, &to.rotation),
                alpha,
            )
        } else {
            let (a, b) = math::nearer_ways(
                &math::both_ways(&math::rotation_vector(&from.rotation)),
                &math::both_ways(&math::rotation_vector(&to.rotation)),
            );
            math::from_rotation_vector(&math::lerp(&a, &b, alpha))
        };
        Some((translation, rotation))
    }
}

fn round5(value: f64) -> f64 {
    (value * 100_000.0).round() / 100_000.0
}

pub fn is_near(a: (&Vec3, &Quat), b: (&Vec3, &Quat), radians: f64, studs: f64) -> bool {
    math::angle_between(a.1, b.1) <= radians && math::length(&math::sub(a.0, b.0)) <= studs
}

/// Whether a face control's value is neutral, within twice the converter's
/// noise as a pose's translation is.
pub fn is_face_at_rest(value: f64) -> bool {
    value.abs() <= REST_STUDS
}

pub fn is_at_rest(pose: &Pose) -> bool {
    is_near(
        (&pose.translation, &pose.rotation),
        (&REST.0, &REST.1),
        REST_RADIANS,
        REST_STUDS,
    )
}

fn is_evenly_spaced(times: &[f64]) -> bool {
    if times.len() < 2 {
        return true;
    }
    let mean = (times[times.len() - 1] - times[0]) / (times.len() - 1) as f64;
    // a gap of exactly 5% off the mean was taken as even in Studio
    times
        .windows(2)
        .all(|pair| (pair[1] - pair[0] - mean).abs() <= EVEN_GAP * mean + 1e-9)
}

fn even_times(times: &[f64]) -> Vec<f64> {
    if times.len() < 2 {
        return times.to_vec();
    }
    let mean = (times[times.len() - 1] - times[0]) / (times.len() - 1) as f64;
    (0..times.len())
        .map(|index| times[0] + index as f64 * mean)
        .collect()
}

/// The eased share of the way from a key to the next, `alpha` of the way
/// through their segment and short of 1.
pub fn ease(style: u32, direction: u32, alpha: f64) -> f64 {
    match (style, direction) {
        (LINEAR, _) => alpha,
        (CONSTANT, IN) => f64::from(u8::from(alpha > 0.0)),
        (CONSTANT, OUT) => 0.0,
        (CONSTANT, _) => f64::from(u8::from(alpha >= 0.5)),
        (_, IN) => 1.0 - (1.0 - alpha).powi(3),
        (_, OUT) => alpha.powi(3),
        _ if alpha < 0.5 => 4.0 * alpha.powi(3),
        _ => 1.0 - (2.0 - 2.0 * alpha).powi(3) / 2.0,
    }
}

/// Reads the KeyframeSequence a model file holds: the first instance in it.
pub fn read(data: &[u8]) -> anyhow::Result<Sequence> {
    let dom = model::read(data)?;
    let sequence = dom
        .root()
        .children()
        .first()
        .and_then(|&referent| dom.get_by_ref(referent))
        .filter(|instance| instance.class == "KeyframeSequence")
        .context("The file holds no KeyframeSequence")?;
    from_instance(&dom, sequence)
}

pub fn from_instance(dom: &WeakDom, sequence: &Instance) -> anyhow::Result<Sequence> {
    let mut names: Vec<String> = Vec::new();
    let mut parents: Vec<Option<usize>> = Vec::new();
    let mut face_names: Vec<(usize, String)> = Vec::new();
    let mut keyframes: Vec<(f64, KeyframeEntries)> = Vec::new();
    for keyframe in children(dom, sequence).filter(|child| child.class == "Keyframe") {
        let time = f64::from(model::number(keyframe, "Time")? as f32);
        let mut read = ReadPoses {
            names: &mut names,
            parents: &mut parents,
            face_names: &mut face_names,
            poses: BTreeMap::new(),
            faces: BTreeMap::new(),
        };
        for pose in children(dom, keyframe) {
            read_pose(dom, pose, None, &mut read)?;
        }
        let (poses, faces) = (read.poses, read.faces);
        keyframes.push((time, (poses, faces)));
    }
    if keyframes.is_empty() {
        bail!("The KeyframeSequence has no Keyframe");
    }
    keyframes.sort_by(|a, b| a.0.total_cmp(&b.0));

    let priority = model::enum_value(sequence, "Priority")?;
    let priority = Priority::from_value(priority.into())
        .with_context(|| format!("Priority {priority} is not an AnimationPriority"))?;
    let times: Vec<f64> = keyframes.iter().map(|(time, ..)| *time).collect();
    let raw: Vec<Vec<Option<&RawPose>>> = (0..names.len())
        .map(|pose| {
            keyframes
                .iter()
                .map(|(_, (poses, _))| poses.get(&pose))
                .collect()
        })
        .collect();
    let faces: Vec<Face> = face_names
        .into_iter()
        .enumerate()
        .map(|(face, (pose, name))| {
            let entries: Vec<Option<FaceKey>> = keyframes
                .iter()
                .map(|(_, (_, faces))| faces.get(&face).copied())
                .collect();
            let keys = (0..entries.len())
                .filter(|&index| entries[index].is_some_and(|entry| entry.weight > 0.0))
                .collect();
            Face {
                pose,
                name,
                entries,
                keys,
            }
        })
        .collect();
    if let Some((face, entry)) = faces.iter().find_map(|face| {
        face.entries
            .iter()
            .flatten()
            .find(|entry| !EASING_STYLES.contains(&entry.style))
            .map(|entry| (face, entry))
    }) {
        bail!(
            "{} has EasingStyle {}, which isn't supported",
            face.name,
            entry.style
        );
    }
    for (pose, entries) in raw.iter().enumerate() {
        if let Some(entry) = entries
            .iter()
            .flatten()
            .find(|entry| !EASING_STYLES.contains(&entry.style))
        {
            bail!(
                "{} has EasingStyle {}, which isn't supported",
                names[pose],
                entry.style
            );
        }
    }
    let keys: Vec<Vec<usize>> = raw
        .iter()
        .map(|entries| {
            (0..entries.len())
                .filter(|&index| entries[index].is_some_and(|entry| entry.weight > 0.0))
                .collect()
        })
        .collect();
    let is_nlerp = raw
        .iter()
        .flatten()
        .flatten()
        .all(|entry| entry.style == LINEAR)
        && keys
            .iter()
            .all(|keys| keys.is_empty() || keys.len() == times.len())
        && is_evenly_spaced(&times);
    let poses = raw
        .iter()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    entry.map(|entry| Pose {
                        translation: entry.translation,
                        rotation: if is_nlerp {
                            math::quat_from_mat(&entry.rows)
                        } else {
                            math::from_rotation_vector(&math::axis_angle(&entry.rows))
                        },
                        weight: entry.weight,
                        style: entry.style,
                        direction: entry.direction,
                    })
                })
                .collect()
        })
        .collect();
    let play_times = if is_nlerp {
        even_times(&times)
    } else {
        times.clone()
    };
    Ok(Sequence {
        name: sequence.name.clone(),
        is_looped: model::boolean(sequence, "Loop")?,
        priority,
        times,
        names,
        parents,
        poses,
        keys,
        is_nlerp,
        play_times,
        faces,
    })
}

fn children<'a>(dom: &'a WeakDom, instance: &'a Instance) -> impl Iterator<Item = &'a Instance> {
    instance
        .children()
        .iter()
        .filter_map(|&referent: &Ref| dom.get_by_ref(referent))
}

/// A keyframe's poses and face controls, by index.
type KeyframeEntries = (BTreeMap<usize, RawPose>, BTreeMap<usize, FaceKey>);

/// What the poses of a keyframe are read into: the sequence's pose and face
/// names, and the keyframe's entries.
struct ReadPoses<'a> {
    names: &'a mut Vec<String>,
    parents: &'a mut Vec<Option<usize>>,
    /// Each face control's pose and name.
    face_names: &'a mut Vec<(usize, String)>,
    poses: BTreeMap<usize, RawPose>,
    faces: BTreeMap<usize, FaceKey>,
}

fn read_pose(
    dom: &WeakDom,
    instance: &Instance,
    parent: Option<usize>,
    read: &mut ReadPoses,
) -> anyhow::Result<()> {
    if instance.class != "Pose" {
        return Ok(());
    }
    let ReadPoses { names, parents, .. } = read;
    let index = match names.iter().position(|name| *name == instance.name) {
        Some(index) => {
            if parents[index] != parent {
                bail!("{} has more than one parent", instance.name);
            }
            index
        }
        None => {
            names.push(instance.name.clone());
            parents.push(parent);
            names.len() - 1
        }
    };
    let frame = model::frame(instance, "CFrame")?;
    read.poses.insert(
        index,
        RawPose {
            translation: frame.position,
            rows: frame.rotation,
            weight: model::number(instance, "Weight")?,
            style: model::enum_value(instance, "EasingStyle")?,
            direction: model::enum_value(instance, "EasingDirection")?,
        },
    );
    for child in children(dom, instance) {
        if child.class == "Folder" && child.name == FACE_CONTROLS {
            for number in children(dom, child).filter(|number| number.class == "NumberPose") {
                let key = (index, number.name.clone());
                let face = match read.face_names.iter().position(|found| *found == key) {
                    Some(face) => face,
                    None => {
                        read.face_names.push(key);
                        read.face_names.len() - 1
                    }
                };
                let entry = FaceKey {
                    value: model::number(number, "Value")?,
                    weight: model::number(number, "Weight")?,
                    style: model::enum_value(number, "EasingStyle")?,
                    direction: model::enum_value(number, "EasingDirection")?,
                };
                if read.faces.insert(face, entry).is_some() {
                    bail!(
                        "{}'s {FACE_CONTROLS} has more than one {} in a keyframe",
                        instance.name,
                        number.name
                    );
                }
            }
        }
        read_pose(dom, child, Some(index), read)?;
    }
    Ok(())
}
