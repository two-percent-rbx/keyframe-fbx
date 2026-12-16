//! The KeyframeSequence to FBX direction: small clips on the R15 rig, each
//! made to sit on an edge of the round trip and each with the outcome it must
//! have, and the fixtures' round trips from FBX.
//!
//! A clip round trips when it's exported, converted back and judged as
//! `docs/conversion.md` (Accuracy) says: the same settings and path, keys on
//! the original's frames with their easings, no key it needs dropped, held
//! joints back held, and played within `MAX_DEGREES` and `MAX_STUDS` at four
//! samples a frame. The way back exports the converted clip and converts it
//! again, and the two conversions must agree to float noise.

use super::*;
use math::Quat;
use sequence::{CUBIC, IN, IN_OUT, KEY_TIME_TOLERANCE, LINEAR, OUT, Sequence};
use std::{fs, path::Path};

const MAX_DEGREES: f64 = 0.01;
const MAX_STUDS: f64 = 0.0001;
const SAMPLES_PER_FRAME: f64 = 4.0;
/// How far apart two conversions' poses may be and still be the same.
const BACK_DEGREES: f64 = 0.001;
const BACK_STUDS: f64 = 0.00001;
const BACK_SECONDS: f64 = 0.000001;
const NOISE_RADIANS: f64 = sequence::NOISE_RADIANS;
const NOISE_STUDS: f64 = sequence::NOISE_STUDS;
const ROOT: &str = "HumanoidRootPart";

fn r15() -> Skeleton {
    let mut skeleton = Skeleton::new();
    skeleton
        .add_rig(include_bytes!("../rigs/R15.rbxmx"), None)
        .unwrap();
    skeleton
}

#[derive(Debug, Clone, Copy)]
struct Key {
    translation: Vec3,
    /// A rotation vector, in radians.
    turn: Vec3,
    weight: f32,
    style: u32,
    direction: u32,
}

const REST: Key = Key {
    translation: [0.0; 3],
    turn: [0.0; 3],
    weight: 1.0,
    style: LINEAR,
    direction: IN,
};
const UNDRIVEN: Key = Key {
    weight: 0.0,
    ..REST
};

fn turned(turn: Vec3) -> Key {
    Key { turn, ..REST }
}

fn moved(translation: Vec3) -> Key {
    Key {
        translation,
        ..REST
    }
}

impl Key {
    fn eased(self, style: u32, direction: u32) -> Self {
        Self {
            style,
            direction,
            ..self
        }
    }

    fn weighing(self, weight: f32) -> Self {
        Self { weight, ..self }
    }
}

fn every(keys: &[Key]) -> Vec<Option<Key>> {
    keys.iter().copied().map(Some).collect()
}

/// Keyframes the normal path plays, as their gaps are uneven, and ones the
/// nlerp path plays when every pose is Linear.
const UNEVEN: [f64; 3] = [0.0, 0.1, 0.25];
const EVEN: [f64; 3] = [0.0, 0.1, 0.2];

/// A torso and an arm that move, so that the bones under them are baked
/// under moving parents.
fn torso() -> Vec<Option<Key>> {
    every(&[REST, turned([0.0, 0.3, 0.0]), turned([0.0, 0.6, 0.0])])
}

fn arm() -> Vec<Option<Key>> {
    every(&[REST, turned([0.0, 0.0, 0.5]), turned([0.2, 0.0, 0.9])])
}

/// An arm that turns far enough between keys for Roblox's two paths to play
/// them half a degree apart.
fn sweep() -> Vec<Option<Key>> {
    every(&[REST, turned([0.0, 0.0, 1.2]), turned([0.4, 0.0, 2.2])])
}

/// A joint that leaves rest by this much in the middle keyframe of three.
fn off_rest(studs: f64, radians: f64) -> Vec<Option<Key>> {
    every(&[
        REST,
        Key {
            translation: [0.0, studs, 0.0],
            turn: [radians, 0.0, 0.0],
            ..REST
        },
        REST,
    ])
}

/// An arm that eases out of rest over `seconds`, then turns on through two
/// more keys.
fn eased(direction: u32, seconds: f64, expect: Expect) -> Case {
    let arm = arm();
    let keys = vec![
        Some(REST.eased(CUBIC, direction)),
        arm[1],
        arm[2],
        Some(turned([0.2, 0.5, 0.9])),
    ];
    case(
        &[0.0, seconds, 0.5, 0.75],
        vec![("LeftUpperArm", keys)],
        expect,
    )
}

/// An arm that eases over `frames` frames at 60 a second between rest and a
/// pose `studs` away, then turns on through two more keys.
fn near_hold(direction: u32, frames: f64, studs: f64) -> Case {
    let arm = arm();
    let keys = vec![
        Some(REST.eased(CUBIC, direction)),
        Some(moved([0.0, studs, 0.0])),
        arm[1],
        arm[2],
    ];
    let expect = Expect::Fails {
        words: "easing",
        rate: Some(60),
    };
    case(
        &[0.0, frames / 60.0, 0.5, 0.75],
        vec![("LeftUpperArm", keys)],
        expect,
    )
}

/// `count` keyframes a frame apart at 60 a second.
fn every_frame(count: usize) -> Vec<f64> {
    (0..count).map(|index| index as f64 / 60.0).collect()
}

/// How far a swinging joint turns about X from one keyframe to the next, in
/// degrees, and how far from rest it gets. Its turn about Z, in radians,
/// tilts each step's axis, where Roblox's two paths play furthest apart.
const SWING_STEPS: [f64; 5] = [8.0, 14.0, 20.0, 11.0, 17.0];
const SWING_REACH: f64 = 140.0;
const SWING_TILT: f64 = 0.6;

/// A joint keyed in each of `count` keyframes that swings back and forth by
/// `SWING_STEPS`, and holds still from each keyframe in `pause` to the next.
fn swing(count: usize, pause: std::ops::Range<usize>) -> Vec<Option<Key>> {
    let mut keys = Vec::new();
    let (mut angle, mut way) = (0.0f64, 1.0);
    for index in 0..count {
        keys.push(Some(turned([angle.to_radians(), 0.0, SWING_TILT])));
        if pause.contains(&index) {
            continue;
        }
        let step = SWING_STEPS[index % SWING_STEPS.len()];
        if (angle + way * step).abs() > SWING_REACH {
            way = -way;
        }
        angle += way * step;
    }
    keys
}

/// A joint that turns `degrees` one way, then the other, and back to rest.
fn sway(count: usize, degrees: f64) -> Vec<Option<Key>> {
    (0..count)
        .map(|index| {
            let share = (std::f64::consts::TAU * index as f64 / (count - 1) as f64).sin();
            Some(turned([0.0, degrees.to_radians() * share, 0.0]))
        })
        .collect()
}

/// A joint that keeps turning, 3 to 13 degrees a keyframe, about an axis that
/// tilts to and fro. Its last key is Cubic InOut, which plays nothing.
fn roll(count: usize) -> Vec<Option<Key>> {
    (0..count)
        .map(|index| {
            let i = index as f64;
            let key = turned([
                0.14 * i + 0.28 * (i / 3.0).sin(),
                0.2 * (i / 5.0).sin(),
                0.0,
            ]);
            Some(if index == count - 1 {
                key.eased(CUBIC, IN_OUT)
            } else {
                key
            })
        })
        .collect()
}

fn keyed_at(count: usize, keys: &[(usize, Key)]) -> Vec<Option<Key>> {
    (0..count)
        .map(|index| {
            keys.iter()
                .find(|(at, _)| *at == index)
                .map(|(_, key)| *key)
        })
        .collect()
}

enum Expect {
    /// Round trips both ways, holding these joints; on this path and at this
    /// rate where given.
    Trips {
        held: &'static [&'static str],
        is_nlerp: Option<bool>,
        rate: Option<u32>,
    },
    /// Fails with these words, exported at this rate where given.
    Fails {
        words: &'static str,
        rate: Option<u32>,
    },
}

fn trips(held: &'static [&'static str]) -> Expect {
    Expect::Trips {
        held,
        is_nlerp: None,
        rate: None,
    }
}

fn trips_on(held: &'static [&'static str], is_nlerp: bool) -> Expect {
    Expect::Trips {
        held,
        is_nlerp: Some(is_nlerp),
        rate: None,
    }
}

fn trips_at(rate: u32) -> Expect {
    Expect::Trips {
        held: &[],
        is_nlerp: None,
        rate: Some(rate),
    }
}

fn fails(words: &'static str) -> Expect {
    Expect::Fails { words, rate: None }
}

struct Case {
    times: Vec<f64>,
    poses: Vec<(&'static str, Vec<Option<Key>>)>,
    /// Breaks the file's XML once it's written.
    damage: Option<fn(String) -> String>,
    expect: Expect,
}

fn case(times: &[f64], poses: Vec<(&'static str, Vec<Option<Key>>)>, expect: Expect) -> Case {
    Case {
        times: times.to_vec(),
        poses,
        damage: None,
        expect,
    }
}

/// The case's KeyframeSequence as a `.rbxmx`. A keyframe holds each bone's
/// pose under its parent's, as Roblox writes one, with a pose of weight 0 for
/// a bone that has none there and is above one that has. A pose named after
/// no bone goes under the root's.
fn build(case: &Case, skeleton: &Skeleton) -> Vec<u8> {
    let bones = &skeleton.0;
    let parent_of = |name: &str| -> Option<String> {
        if name == ROOT {
            return None;
        }
        Some(
            bones
                .bone(name)
                .and_then(|bone| bones.bones[bone].parent)
                .map_or(ROOT.to_string(), |parent| bones.bones[parent].name.clone()),
        )
    };
    let keyframes = case.times.iter().enumerate().map(|(index, &time)| {
        let entries: BTreeMap<&str, Key> = case
            .poses
            .iter()
            .filter_map(|(name, keys)| keys[index].map(|key| (*name, key)))
            .collect();
        let mut posed: BTreeMap<String, Key> = BTreeMap::new();
        for &name in entries.keys() {
            let mut next = Some(name.to_string());
            while let Some(name) = next {
                if posed.contains_key(&name) {
                    break;
                }
                let key = entries.get(name.as_str()).copied().unwrap_or(UNDRIVEN);
                next = parent_of(&name);
                posed.insert(name, key);
            }
        }
        let roots: Vec<&String> = posed
            .keys()
            .filter(|name| parent_of(name).is_none())
            .collect();
        InstanceBuilder::new("Keyframe")
            .with_name("Keyframe")
            .with_property("Time", time as f32)
            .with_children(
                roots
                    .into_iter()
                    .map(|root| pose_builder(root, &posed, &parent_of)),
            )
    });
    let sequence = InstanceBuilder::new("KeyframeSequence")
        .with_name("edge")
        .with_property("Loop", false)
        .with_property("Priority", Enum::from_u32(Priority::Action.value()))
        .with_children(keyframes);
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let sequence = dom.insert(dom.root_ref(), sequence);
    let mut xml = Vec::new();
    rbx_xml::to_writer_default(&mut xml, &dom, &[sequence]).unwrap();
    match case.damage {
        Some(damage) => damage(String::from_utf8(xml).unwrap()).into_bytes(),
        None => xml,
    }
}

fn pose_builder(
    name: &str,
    posed: &BTreeMap<String, Key>,
    parent_of: &dyn Fn(&str) -> Option<String>,
) -> InstanceBuilder {
    let key = posed[name];
    let rotation = math::mat_from_quat(&math::from_rotation_vector(&key.turn));
    let row = |row: usize| {
        let [a, b, c] = rotation[row].map(|value| value as f32);
        Vector3::new(a, b, c)
    };
    let [x, y, z] = key.translation.map(|value| value as f32);
    let children = posed
        .keys()
        .filter(|child| parent_of(child).as_deref() == Some(name))
        .map(|child| pose_builder(child, posed, parent_of));
    InstanceBuilder::new("Pose")
        .with_name(name)
        .with_property(
            "CFrame",
            CFrame::new(
                Vector3::new(x, y, z),
                Matrix3 {
                    x: row(0),
                    y: row(1),
                    z: row(2),
                },
            ),
        )
        .with_property("EasingStyle", Enum::from_u32(key.style))
        .with_property("EasingDirection", Enum::from_u32(key.direction))
        .with_property("Weight", key.weight)
        .with_children(children)
}

/// Removes the first occurrence of `text`, which must be there.
fn remove_first(xml: String, text: &str) -> String {
    assert!(xml.contains(text), "the XML has no {text}");
    xml.replacen(text, "", 1)
}

/// What a clip's round trip gave: the frame rate it was exported at, the
/// joints it holds and the problems found, or why it wasn't exported.
struct Outcome {
    rate: u32,
    held: Vec<String>,
    is_nlerp: bool,
    problems: Vec<String>,
}

fn convert_back(fbx: &[u8]) -> Sequence {
    let rbxm = fbx_to_keyframe_sequence(fbx, "edge").unwrap();
    sequence::read(&rbxm).unwrap()
}

fn round_trip(data: &[u8], skeleton: &Skeleton) -> Result<Outcome, String> {
    let original = sequence::read(data).map_err(|err| format!("{err:#}"))?;
    let fbx = keyframe_sequence_to_fbx(data, skeleton).map_err(|err| format!("{err:#}"))?;
    let rate = original.frame_rate().unwrap();
    let rbxm = fbx_to_keyframe_sequence(&fbx, "edge").unwrap();
    let converted = sequence::read(&rbxm).unwrap();
    let mut problems = compare_there(&original, &converted, rate);
    match keyframe_sequence_to_fbx(&rbxm, skeleton) {
        Ok(back_fbx) => {
            let back = convert_back(&back_fbx);
            problems.extend(
                compare_sequences(&converted, &back, rate)
                    .into_iter()
                    .map(|problem| format!("back: {problem}")),
            );
        }
        Err(err) => problems.push(format!("back: {err:#}")),
    }
    Ok(Outcome {
        rate,
        held: original
            .held_joints()
            .into_iter()
            .map(|pose| original.names[pose].clone())
            .collect(),
        is_nlerp: original.is_nlerp,
        problems,
    })
}

fn check(case: Case) {
    let skeleton = r15();
    let outcome = round_trip(&build(&case, &skeleton), &skeleton);
    match (&case.expect, outcome) {
        (Expect::Fails { words, .. }, Err(err)) => {
            assert!(
                err.contains(words),
                "should fail with '{words}', and fails with '{err}'"
            );
        }
        (Expect::Fails { words, rate }, Ok(outcome)) => {
            assert!(
                outcome
                    .problems
                    .iter()
                    .any(|problem| problem.contains(words)),
                "should fail with '{words}', and has {:?}",
                outcome.problems
            );
            if let Some(rate) = rate {
                assert_eq!(outcome.rate, *rate, "exported at the wrong rate");
            }
        }
        (Expect::Trips { .. }, Err(err)) => panic!("should round trip, and fails with '{err}'"),
        (
            Expect::Trips {
                held,
                is_nlerp,
                rate,
            },
            Ok(outcome),
        ) => {
            assert!(
                outcome.problems.is_empty(),
                "should round trip, and has {:?}",
                outcome.problems
            );
            let mut outcome_held = outcome.held.clone();
            outcome_held.sort();
            let mut held = held.to_vec();
            held.sort();
            assert_eq!(outcome_held, held, "holds the wrong joints");
            if let Some(is_nlerp) = is_nlerp {
                assert_eq!(outcome.is_nlerp, *is_nlerp, "plays on the wrong path");
            }
            if let Some(rate) = rate {
                assert_eq!(outcome.rate, *rate, "exported at the wrong rate");
            }
        }
    }
}

fn driven(sequence: &Sequence) -> BTreeSet<&str> {
    (0..sequence.names.len())
        .filter(|&pose| sequence.is_driven(pose))
        .map(|pose| sequence.names[pose].as_str())
        .collect()
}

fn is_held(sequence: &Sequence, name: &str) -> bool {
    sequence.index(name).is_some_and(|pose| {
        sequence.keys[pose].len() == sequence.times.len() && !sequence.leaves_rest(pose)
    })
}

fn parent_name<'a>(sequence: &'a Sequence, name: &str) -> Option<&'a str> {
    let pose = sequence.index(name)?;
    sequence.parents[pose].map(|parent| sequence.names[parent].as_str())
}

/// Poses moved under another pose: their names, parents in `first`, then in
/// `second`.
fn moved_poses(first: &Sequence, second: &Sequence) -> Vec<String> {
    first
        .names
        .iter()
        .filter(|name| second.index(name).is_some())
        .filter(|name| parent_name(first, name) != parent_name(second, name))
        .map(|name| {
            format!(
                "{name} is under {:?}, then {:?}",
                parent_name(first, name),
                parent_name(second, name)
            )
        })
        .collect()
}

/// The largest turn in degrees and move in studs between pairs of poses.
fn worst(pairs: impl Iterator<Item = ((Vec3, Quat), (Vec3, Quat))>) -> (f64, f64) {
    pairs.fold((0.0f64, 0.0f64), |(degrees, studs), (a, b)| {
        (
            degrees.max(math::angle_between(&a.1, &b.1).to_degrees()),
            studs.max(math::length(&math::sub(&a.0, &b.0))),
        )
    })
}

fn frame_times(length: f64, rate: u32) -> Vec<f64> {
    let step = f64::from(rate) * SAMPLES_PER_FRAME;
    let count = (length * step).round() as usize;
    (0..=count).map(|index| index as f64 / step).collect()
}

/// How far apart the two play the joints both drive, at `times`.
fn played(first: &Sequence, second: &Sequence, times: &[f64]) -> (f64, f64) {
    let names: Vec<&str> = driven(first)
        .intersection(&driven(second))
        .copied()
        .collect();
    worst(times.iter().flat_map(|&time| {
        names.iter().map(move |name| {
            (
                first.sample(first.index(name).unwrap(), time).unwrap(),
                second.sample(second.index(name).unwrap(), time).unwrap(),
            )
        })
    }))
}

fn pose_of(sequence: &Sequence, pose: usize, index: usize) -> Option<sequence::Pose> {
    sequence.poses[pose][index]
}

fn is_same(a: &sequence::Pose, b: &sequence::Pose) -> bool {
    sequence::is_near(
        (&a.translation, &a.rotation),
        (&b.translation, &b.rotation),
        NOISE_RADIANS,
        NOISE_STUDS,
    )
}

fn easing_of(pose: &sequence::Pose) -> (u32, Option<u32>) {
    if pose.style == LINEAR {
        (pose.style, None)
    } else {
        (pose.style, Some(pose.direction))
    }
}

/// The converted clip against the original: settings, held and driven
/// joints, keys and their easings, keys dropped, and play.
fn compare_there(original: &Sequence, converted: &Sequence, rate: u32) -> Vec<String> {
    let mut problems = Vec::new();
    if converted.is_looped != original.is_looped {
        problems.push("Loop changed".to_string());
    }
    if converted.priority != original.priority {
        problems.push("Priority changed".to_string());
    }
    if (converted.length() - original.length()).abs() > KEY_TIME_TOLERANCE {
        problems.push(format!(
            "length {}, was {}",
            converted.length(),
            original.length()
        ));
    }
    if converted.is_nlerp != original.is_nlerp {
        problems.push(format!(
            "is_nlerp {}, was {}",
            converted.is_nlerp, original.is_nlerp
        ));
    }
    problems.extend(moved_poses(original, converted));
    let held: BTreeSet<&str> = original
        .held_joints()
        .into_iter()
        .map(|pose| original.names[pose].as_str())
        .collect();
    for name in &held {
        if !is_held(converted, name) {
            problems.push(format!("{name} is held but doesn't come back held"));
        }
    }
    for name in driven(original).difference(&driven(converted)) {
        if !held.contains(name) && parent_name(original, name).is_some() {
            problems.push(format!("{name} moves but isn't in the FBX's clip"));
        }
    }
    for name in driven(converted).difference(&driven(original)) {
        problems.push(format!("{name} is driven but wasn't"));
    }
    let framed = original.on_frames(rate);
    problems.extend(key_problems(&framed, converted, rate, &held));
    problems.extend(needed_keys_dropped(&framed, converted, rate, &held));
    let times = frame_times(framed.length().max(converted.length()), rate);
    let (degrees, studs) = played(&framed, converted, &times);
    if degrees > MAX_DEGREES || studs > MAX_STUDS {
        problems.push(format!("plays {degrees:.4} deg, {studs:.6} studs off"));
    }
    problems
}

/// Converted keyframes off the original's frames, and converted keys whose
/// easing isn't the original's. A converted key where the original has none
/// is fine where the joint holds still across it, or rests until its first
/// key at rest.
fn key_problems(
    original: &Sequence,
    converted: &Sequence,
    rate: u32,
    held: &BTreeSet<&str>,
) -> Vec<String> {
    let rate = f64::from(rate);
    let is_rest = |sequence: &Sequence, pose: usize, index: usize| {
        sequence::is_at_rest(&pose_of(sequence, pose, index).unwrap())
    };
    let frames: BTreeMap<i64, usize> = original
        .play_times
        .iter()
        .enumerate()
        .map(|(index, time)| ((time * rate).round() as i64, index))
        .collect();
    let mut problems = Vec::new();
    for (index, time) in converted.times.iter().enumerate() {
        let frame = time * rate;
        let found = frames.get(&(frame.round() as i64));
        let Some(&original_index) =
            found.filter(|_| (frame - frame.round()).abs() <= KEY_TIME_TOLERANCE * rate)
        else {
            problems.push(format!("a key at {time}s is off the original's"));
            continue;
        };
        for (pose, name) in converted.names.iter().enumerate() {
            let Some(entry) = pose_of(converted, pose, index) else {
                continue;
            };
            let keys = &converted.keys[pose];
            if entry.weight == 0.0 || held.contains(name.as_str()) || Some(&index) == keys.last() {
                continue;
            }
            let label = format!("{name} at {time}s");
            let source = original.index(name);
            if let Some(source) = source
                .and_then(|pose| pose_of(original, pose, original_index))
                .filter(|source| source.weight > 0.0)
            {
                if easing_of(&source) != easing_of(&entry) {
                    problems.push(format!("easing of {label} isn't the original's"));
                }
                continue;
            }
            let empty = Vec::new();
            let original_keys = source.map_or(&empty, |pose| &original.keys[pose]);
            let before = original_keys
                .iter()
                .rev()
                .find(|&&key| key < original_index);
            let after = original_keys.iter().find(|&&key| key > original_index);
            let is_still = match (source, before, after) {
                (Some(pose), None, Some(&after)) => {
                    is_rest(original, pose, after)
                        && is_rest(converted, pose_index(converted, name), index)
                }
                (Some(pose), Some(&before), Some(&after)) => {
                    let before = pose_of(original, pose, before).unwrap();
                    is_same(&before, &pose_of(original, pose, after).unwrap())
                        && is_same(&before, &entry)
                }
                _ => false,
            };
            if !is_still {
                problems.push(format!(
                    "easing of {label} isn't the original's: it was no key"
                ));
            }
        }
    }
    problems
}

fn pose_index(sequence: &Sequence, name: &str) -> usize {
    sequence.index(name).unwrap()
}

/// The original's keys that the converted clip has none for and that the
/// joint needs: without them it plays otherwise.
fn needed_keys_dropped(
    original: &Sequence,
    converted: &Sequence,
    rate: u32,
    held: &BTreeSet<&str>,
) -> Vec<String> {
    let rate_f = f64::from(rate);
    let frames: BTreeMap<i64, usize> = converted
        .times
        .iter()
        .enumerate()
        .map(|(index, time)| ((time * rate_f).round() as i64, index))
        .collect();
    let mut needed = Vec::new();
    for (pose, keys) in original.keys.iter().enumerate() {
        let name = &original.names[pose];
        let Some(converted_pose) = converted.index(name) else {
            continue;
        };
        if original.parents[pose].is_none()
            || held.contains(name.as_str())
            || converted.keys[converted_pose].is_empty()
        {
            continue;
        }
        let dropped: Vec<usize> = keys
            .iter()
            .copied()
            .filter(|&index| {
                let at = frames.get(&((original.play_times[index] * rate_f).round() as i64));
                at.is_none_or(|at| !converted.keys[converted_pose].contains(at))
            })
            .collect();
        let mut changed = Vec::new();
        if !dropped.is_empty() && dropped.len() < keys.len() {
            let mut thinned = original.clone();
            thinned.keys[pose].retain(|index| !dropped.contains(index));
            let mut times = frame_times(original.length(), rate);
            times.extend(&original.play_times);
            changed = times
                .into_iter()
                .filter(|&time| {
                    let (a, b) = (
                        original.sample(pose, time).unwrap(),
                        thinned.sample(pose, time).unwrap(),
                    );
                    !sequence::is_near((&a.0, &a.1), (&b.0, &b.1), NOISE_RADIANS, NOISE_STUDS)
                })
                .collect();
        }
        for &index in &dropped {
            let place = keys.iter().position(|&key| key == index).unwrap();
            let start = if place > 0 {
                original.play_times[keys[place - 1]]
            } else {
                f64::NEG_INFINITY
            };
            let end = keys
                .get(place + 1)
                .map_or(f64::INFINITY, |&key| original.play_times[key]);
            if dropped.len() == keys.len() || changed.iter().any(|&time| start < time && time < end)
            {
                needed.push(format!(
                    "{name} at {}s is dropped and needed",
                    original.times[index]
                ));
            }
        }
    }
    needed
}

/// One conversion against the next: the same settings, keys, weights and
/// easings, poses within float noise, and the same play.
fn compare_sequences(first: &Sequence, second: &Sequence, rate: u32) -> Vec<String> {
    let mut problems = Vec::new();
    if first.is_looped != second.is_looped || first.priority != second.priority {
        problems.push("settings changed".to_string());
    }
    if first.is_nlerp != second.is_nlerp {
        problems.push(format!(
            "is_nlerp {}, then {}",
            first.is_nlerp, second.is_nlerp
        ));
    }
    if first.times.len() != second.times.len()
        || first
            .times
            .iter()
            .zip(&second.times)
            .any(|(a, b)| (a - b).abs() > BACK_SECONDS)
    {
        problems.push(format!(
            "key times differ: {} keys, then {}",
            first.times.len(),
            second.times.len()
        ));
        return problems;
    }
    let names: BTreeSet<&String> = first.names.iter().collect();
    if names != second.names.iter().collect() {
        problems.push("poses differ".to_string());
        return problems;
    }
    problems.extend(moved_poses(first, second));
    let mut pairs = Vec::new();
    for (pose, name) in first.names.iter().enumerate() {
        let other = pose_index(second, name);
        for (index, time) in first.times.iter().enumerate() {
            match (pose_of(first, pose, index), pose_of(second, other, index)) {
                (Some(a), Some(b)) => {
                    let is_rest_segment = second.keys[other]
                        .iter()
                        .find(|&&key| key > index)
                        .is_some_and(|&next| {
                            sequence::is_at_rest(&b)
                                && sequence::is_at_rest(&pose_of(second, other, next).unwrap())
                        });
                    if a.weight != b.weight || (easing_of(&a) != easing_of(&b) && !is_rest_segment)
                    {
                        problems.push(format!("{name} at {time}s: weight or easing changed"));
                    }
                    pairs.push(((a.translation, a.rotation), (b.translation, b.rotation)));
                }
                (None, None) => {}
                _ => problems.push(format!(
                    "{name} has a pose in one at {time}s and not the other"
                )),
            }
        }
    }
    let (degrees, studs) = worst(pairs.into_iter());
    if degrees > BACK_DEGREES || studs > BACK_STUDS {
        problems.push(format!("poses {degrees:.5} deg, {studs:.7} studs apart"));
    }
    let mut times = frame_times(first.length().max(second.length()), rate);
    times.extend(&first.play_times);
    times.extend(&second.play_times);
    let (degrees, studs) = played(first, second, &times);
    if degrees > MAX_DEGREES || studs > MAX_STUDS {
        problems.push(format!("plays {degrees:.4} deg, {studs:.6} studs off"));
    }
    problems
}

// No pose drives UpperTorso, which is in the FBX to carry the arm and gets
// curves of float noise under LowerTorso.
#[test]
fn carried_bone() {
    check(case(
        &UNEVEN,
        vec![
            (
                "LowerTorso",
                every(&[REST, UNDRIVEN, turned([1.5, 0.0, 0.0])]),
            ),
            ("UpperTorso", every(&[UNDRIVEN; 3])),
            ("LeftUpperArm", arm()),
        ],
        trips(&[]),
    ));
}

// The converter leaves a bone unkeyed whose curves stay within its float noise
// of rest, so the exporter holds every joint keyed within twice that.
#[test]
fn translation_under_the_noise() {
    check(case(
        &UNEVEN,
        vec![
            ("UpperTorso", torso()),
            ("LeftUpperArm", arm()),
            ("Head", off_rest(0.75 * NOISE_STUDS, 0.0)),
        ],
        trips(&["Head"]),
    ));
}

#[test]
fn translation_a_little_over_the_noise() {
    check(case(
        &UNEVEN,
        vec![
            ("UpperTorso", torso()),
            ("LeftUpperArm", arm()),
            ("LeftHand", off_rest(1.1 * NOISE_STUDS, 0.0)),
        ],
        trips(&["LeftHand"]),
    ));
}

#[test]
fn translation_over_the_noise() {
    check(case(
        &UNEVEN,
        vec![
            ("UpperTorso", torso()),
            ("LeftUpperArm", arm()),
            ("Head", off_rest(4.0 * NOISE_STUDS, 0.0)),
        ],
        trips(&[]),
    ));
}

// The normal path reads a key's angle from its matrix's trace, as no turn or
// as 0.028 degrees and nothing between, so only the nlerp path plays a turn
// this small.
#[test]
fn turn_under_the_noise() {
    check(case(
        &EVEN,
        vec![
            ("UpperTorso", torso()),
            ("LeftUpperArm", arm()),
            ("Head", off_rest(0.0, 0.6 * NOISE_RADIANS)),
        ],
        trips_on(&["Head"], true),
    ));
}

#[test]
fn turn_a_little_over_the_noise() {
    check(case(
        &EVEN,
        vec![
            ("UpperTorso", torso()),
            ("LeftUpperArm", arm()),
            ("LeftHand", off_rest(0.0, 1.1 * NOISE_RADIANS)),
        ],
        trips_on(&["LeftHand"], true),
    ));
}

#[test]
fn turn_over_the_noise() {
    check(case(
        &EVEN,
        vec![
            ("UpperTorso", torso()),
            ("LeftUpperArm", arm()),
            ("Head", off_rest(0.0, 4.0 * NOISE_RADIANS)),
        ],
        trips_on(&[], true),
    ));
}

#[test]
fn turn_under_the_noise_read_from_the_trace() {
    check(case(
        &UNEVEN,
        vec![
            ("UpperTorso", torso()),
            ("LeftUpperArm", arm()),
            ("Head", off_rest(0.0, 0.6 * NOISE_RADIANS)),
        ],
        trips(&["Head"]),
    ));
}

#[test]
fn within_the_noise_in_every_keyframe() {
    check(case(
        &[0.0, 0.5, 1.0],
        vec![
            (ROOT, every(&[REST; 3])),
            ("LowerTorso", every(&[REST; 3])),
            (
                "UpperTorso",
                every(&[turned([0.6 * NOISE_RADIANS, 0.0, 0.0]); 3]),
            ),
            ("Head", every(&[moved([0.75 * NOISE_STUDS, 0.0, 0.0]); 3])),
            (
                "RightUpperArm",
                every(&[REST, turned([0.5, 0.2, 0.0]), REST]),
            ),
        ],
        trips_on(&["Head", "LowerTorso", "UpperTorso"], true),
    ));
}

// The path a clip plays on comes back, as the FBX's `roblox_nlerp` says which
// it is: these are keyed at every frame, where the two paths play alike.
#[test]
fn bake_that_holds_for_longer_than_it_swings() {
    check(case(
        &every_frame(121),
        vec![
            ("UpperTorso", sway(121, 2.0)),
            ("RightUpperArm", swing(121, 25..95)),
        ],
        trips_on(&[], true),
    ));
}

#[test]
fn one_joint_keyed_at_every_frame() {
    check(case(
        &every_frame(31),
        vec![
            (
                "UpperTorso",
                keyed_at(
                    31,
                    &[
                        (0, REST),
                        (12, turned([0.0, 2f64.to_radians(), 0.0])),
                        (30, REST),
                    ],
                ),
            ),
            ("RightUpperArm", swing(31, 0..0)),
        ],
        trips_on(&[], false),
    ));
}

#[test]
fn slow_joints_keyed_at_every_frame() {
    let mut head = sway(121, 5.0);
    head[50] = None;
    check(case(
        &every_frame(121),
        vec![("UpperTorso", sway(121, 2.0)), ("Head", head)],
        trips_on(&[], false),
    ));
}

// Off the nlerp path by an easing that plays nothing, its last key's.
#[test]
fn off_the_path_by_a_last_key() {
    check(case(
        &EVEN,
        vec![
            (
                "UpperTorso",
                every(&[REST, turned([0.0, 0.02, 0.0]), turned([0.01, 0.03, 0.0])]),
            ),
            (
                "LeftUpperArm",
                every(&[
                    REST,
                    turned([0.0, 0.0, 0.03]),
                    turned([0.01, 0.0, 0.05]).eased(CUBIC, IN_OUT),
                ]),
            ),
        ],
        trips_on(&[], false),
    ));
}

#[test]
fn every_frame_off_the_path_by_a_last_key() {
    check(case(
        &every_frame(240),
        vec![
            ("LowerTorso", every(&[REST; 240])),
            ("UpperTorso", every(&[REST; 240])),
            ("RightUpperArm", roll(240)),
        ],
        trips_on(&["LowerTorso", "UpperTorso"], false),
    ));
}

// Roblox takes keyframes as even when every gap is within 5% of the mean.
#[test]
fn gaps_a_little_inside_even() {
    check(case(
        &[0.0, 0.476, 1.0],
        vec![("UpperTorso", torso()), ("LeftUpperArm", sweep())],
        trips_on(&[], true),
    ));
}

#[test]
fn gaps_a_little_outside_even() {
    check(case(
        &[0.0, 0.474, 1.0],
        vec![("UpperTorso", torso()), ("LeftUpperArm", sweep())],
        trips_on(&[], false),
    ));
}

// A Cubic segment needs the frames inside it that show its easing: one for an
// In or an Out, two for an InOut.
#[test]
fn eased_in_over_one_frame() {
    check(eased(IN, 1.0 / 60.0, trips_at(120)));
}

#[test]
fn eased_out_over_two_frames() {
    check(eased(OUT, 2.0 / 60.0, trips_at(60)));
}

#[test]
fn eased_in_out_over_two_frames() {
    check(eased(IN_OUT, 2.0 / 60.0, trips_at(120)));
}

#[test]
fn eased_in_out_over_three_frames() {
    check(eased(IN_OUT, 3.0 / 60.0, trips_at(60)));
}

#[test]
fn eased_over_too_little_for_any_rate() {
    check(eased(IN, 0.001, fails("its easing needs a span of 2")));
}

// A near-hold's frames show no easing, so it comes back Linear, which the
// round trip fails on, and the rate isn't raised for it.
#[test]
fn near_hold_in_over_one_frame() {
    check(near_hold(IN, 1.0, 2.0 * NOISE_STUDS));
}

#[test]
fn near_hold_in_over_two_frames() {
    check(near_hold(IN, 2.0, 2.0 * NOISE_STUDS));
}

#[test]
fn near_hold_in_out_over_twelve_frames() {
    check(near_hold(IN_OUT, 12.0, 3.0 * NOISE_STUDS));
}

// A joint keyed first after the start, at rest or within the noise of it,
// plays as the converter's key at rest from the start does.
#[test]
fn joint_first_keyed_late_at_rest() {
    let arm = arm();
    check(case(
        &UNEVEN,
        vec![
            ("UpperTorso", torso()),
            ("LeftUpperArm", vec![Some(UNDRIVEN), Some(REST), arm[2]]),
        ],
        trips(&[]),
    ));
}

#[test]
fn joint_first_keyed_late_near_rest() {
    let arm = arm();
    check(case(
        &UNEVEN,
        vec![
            ("UpperTorso", torso()),
            (
                "LeftUpperArm",
                vec![
                    Some(UNDRIVEN),
                    Some(moved([0.0, 1.5 * NOISE_STUDS, 0.0])),
                    arm[2],
                ],
            ),
        ],
        trips(&[]),
    ));
}

#[test]
fn joint_first_keyed_after_the_start() {
    let arm = arm();
    check(case(
        &UNEVEN,
        vec![
            ("UpperTorso", torso()),
            ("LeftUpperArm", vec![Some(UNDRIVEN), arm[1], arm[2]]),
        ],
        fails("LeftUpperArm rests until its first key at 0.1s"),
    ));
}

// The root's pose has no joint and is never held: within the noise it comes
// back undriven, which changes nothing.
#[test]
fn root_moved_within_the_noise() {
    check(case(
        &UNEVEN,
        vec![
            (
                ROOT,
                every(&[
                    REST.eased(CUBIC, IN_OUT),
                    moved([0.0, 0.25 * NOISE_STUDS, 0.0]).eased(CUBIC, IN),
                    REST,
                ]),
            ),
            ("LeftUpperArm", arm()),
        ],
        trips(&[]),
    ));
}

#[test]
fn one_keyframe() {
    check(case(
        &[0.0],
        vec![
            ("UpperTorso", every(&[REST])),
            ("LeftUpperArm", vec![arm()[1]]),
        ],
        trips(&["UpperTorso"]),
    ));
}

// An FBX's clip is as long as its curves.
#[test]
fn one_keyframe_at_rest() {
    check(case(
        &[0.0],
        vec![
            (ROOT, every(&[REST])),
            ("UpperTorso", every(&[REST])),
            ("LeftUpperArm", every(&[REST])),
        ],
        fails("no pose takes a bone off its rest"),
    ));
}

#[test]
fn every_pose_at_rest() {
    check(case(
        &UNEVEN,
        vec![
            (ROOT, every(&[REST; 3])),
            ("UpperTorso", every(&[REST; 3])),
            ("LeftUpperArm", every(&[REST; 3])),
            ("Head", every(&[REST; 3])),
        ],
        fails("no pose takes a bone off its rest"),
    ));
}

#[test]
fn only_the_root_driven() {
    check(case(
        &UNEVEN,
        vec![
            (ROOT, every(&[REST; 3])),
            ("LeftUpperArm", every(&[UNDRIVEN; 3])),
        ],
        fails("no pose takes a bone off its rest"),
    ));
}

#[test]
fn nothing_driven() {
    check(case(
        &UNEVEN,
        vec![
            ("UpperTorso", every(&[UNDRIVEN; 3])),
            ("LeftUpperArm", every(&[UNDRIVEN; 3])),
        ],
        fails("no pose takes a bone off its rest"),
    ));
}

#[test]
fn half_a_weight() {
    check(case(
        &UNEVEN,
        vec![(
            "LeftUpperArm",
            every(&[
                REST,
                turned([0.0, 0.0, 0.5]).weighing(0.5),
                turned([0.2, 0.0, 0.9]),
            ]),
        )],
        fails("weigh neither 0 nor 1"),
    ));
}

#[test]
fn pose_of_no_bone() {
    check(case(
        &UNEVEN,
        vec![("LeftUpperArm", arm()), ("Tail", arm())],
        fails("the pose Tail is no bone of the skeleton"),
    ));
}

// A file is loaded as Roblox loads one, a property it lacks taking the
// class's default: a Keyframe without its `Time` is at 0, beside the first.
#[test]
fn keyframe_without_a_time() {
    let mut case = case(
        &UNEVEN,
        vec![("LeftUpperArm", arm())],
        fails("on a frame of their own"),
    );
    case.damage = Some(|xml| remove_first(xml, r#"<float name="Time">0.1</float>"#));
    check(case);
}

// And a Pose without its `Name` is named `Pose`.
#[test]
fn pose_without_a_name() {
    let mut case = case(
        &UNEVEN,
        vec![("LeftUpperArm", arm())],
        fails("the pose Pose is no bone"),
    );
    case.damage = Some(|xml| remove_first(xml, r#"<string name="Name">LeftUpperArm</string>"#));
    check(case);
}

#[test]
fn a_pose_under_the_wrong_parent_is_refused() {
    let skeleton = r15();
    let mut data = String::from_utf8(build(
        &case(&UNEVEN, vec![("LeftUpperArm", arm())], trips(&[])),
        &skeleton,
    ))
    .unwrap();
    data = data.replace(
        "<string name=\"Name\">UpperTorso</string>",
        "<string name=\"Name\">Head</string>",
    );
    let err = round_trip(data.as_bytes(), &skeleton).err().unwrap();
    assert!(
        err.contains("the pose Head is under LowerTorso, its bone under UpperTorso"),
        "{err}"
    );
}

#[test]
fn export_is_deterministic() {
    let skeleton = r15();
    let data = build(
        &case(
            &UNEVEN,
            vec![("UpperTorso", torso()), ("LeftUpperArm", arm())],
            trips(&[]),
        ),
        &skeleton,
    );
    let first = keyframe_sequence_to_fbx(&data, &skeleton).unwrap();
    assert_eq!(first, keyframe_sequence_to_fbx(&data, &skeleton).unwrap());
}

#[test]
fn the_fbx_carries_the_settings_and_the_whole_rig() {
    let skeleton = r15();
    let mut case = case(
        &EVEN,
        vec![("LeftUpperArm", arm()), ("Head", every(&[REST; 3]))],
        trips(&[]),
    );
    case.damage = Some(|xml| {
        xml.replace(
            r#"<bool name="Loop">false</bool>"#,
            r#"<bool name="Loop">true</bool>"#,
        )
        .replace(
            r#"<token name="Priority">2</token>"#,
            r#"<token name="Priority">4</token>"#,
        )
    });
    let fbx = keyframe_sequence_to_fbx(&build(&case, &skeleton), &skeleton).unwrap();
    let scene = scene::read(&reader::read(&fbx).unwrap()).unwrap();
    assert_eq!(scene.fps, 60.0);
    assert_eq!(scene.is_looped, Some(true));
    assert_eq!(scene.priority, Some(Priority::Action3));
    assert_eq!(scene.is_nlerp, Some(true));
    let held: Vec<&str> = scene
        .held
        .iter()
        .map(|&bone| scene.bones[bone].name.as_str())
        .collect();
    assert_eq!(held, ["Head"]);
    let mut names: Vec<&str> = scene.bones.iter().map(|bone| bone.name.as_str()).collect();
    let mut expected: Vec<&str> = skeleton.bone_names().collect();
    names.sort();
    expected.sort();
    assert_eq!(names, expected);
    let animated: Vec<&str> = scene
        .bones
        .iter()
        .filter(|bone| bone.is_animated())
        .map(|bone| bone.name.as_str())
        .collect();
    assert_eq!(animated, ["LeftUpperArm"]);
}

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);
    fs::read(&path).unwrap_or_else(|err| panic!("Failed to read {}: {err}", path.display()))
}

/// Each bone animated in either file, posed against its rest at every frame
/// in both: the two must be within `MAX_DEGREES` and `MAX_STUDS`.
fn compare_fbx(first: &[u8], second: &[u8]) -> (f64, f64) {
    let first = scene::read(&reader::read(first).unwrap()).unwrap();
    let second = scene::read(&reader::read(second).unwrap()).unwrap();
    assert_eq!(first.fps, second.fps, "the frame rate changed");
    let (a, b) = (
        Sampler::new(&first).unwrap(),
        Sampler::new(&second).unwrap(),
    );
    assert_eq!(a.count, b.count, "the length changed");
    let bone = |scene: &Scene, name: &str| scene.bones.iter().position(|bone| bone.name == name);
    let mut pairs = Vec::new();
    for (index, first_bone) in first.bones.iter().enumerate() {
        let other = bone(&second, &first_bone.name);
        if !first_bone.is_animated() && other.is_none_or(|other| !second.bones[other].is_animated())
        {
            continue;
        }
        let other = other.unwrap_or_else(|| panic!("{} is in one FBX only", first_bone.name));
        for sample in 0..a.count {
            let (p, q) = (a.pose(index, sample), b.pose(other, sample));
            pairs.push((
                (p.translation, math::quat_from_mat(&p.rotation)),
                (q.translation, math::quat_from_mat(&q.rotation)),
            ));
        }
    }
    worst(pairs.into_iter())
}

// A real bake converted, exported and converted again: the second FBX and
// conversion are the first's.
#[test]
fn prime_fixture_round_trips_from_fbx() {
    let skeleton = r15();
    let fbx = fixture("prime.fbx");
    let first = fbx_to_keyframe_sequence(&fbx, "prime").unwrap();
    let back_fbx = keyframe_sequence_to_fbx(&first, &skeleton).unwrap();
    let (degrees, studs) = compare_fbx(&fbx, &back_fbx);
    assert!(
        degrees <= MAX_DEGREES && studs <= MAX_STUDS,
        "the FBX moved {degrees} deg, {studs} studs"
    );
    let first = sequence::read(&first).unwrap();
    let second = convert_back(&back_fbx);
    let rate = first.frame_rate().unwrap();
    let problems = compare_sequences(&first, &second, rate);
    assert!(problems.is_empty(), "{problems:?}");
}
