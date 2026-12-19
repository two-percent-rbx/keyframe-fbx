//! A head's face rig's take read back into its FACS data (`docs/mapping.md`,
//! The face, As built (slice 11)): the data as it was where the take still
//! plays it, each pose's frame within the unedited level or as Blender's
//! export can have left a frame out (`bone_plays`); otherwise each pose of
//! each face bone decided per component, a move along an axis or a turn
//! about one off its pose's by more than the noise the unedited level and
//! Blender's gimbal lock allow being the edit, and every other as stored.

use super::{
    Absorbed, Matched, Other, TakeIn, bone_plays, bones_under, is_named_through_blender, is_still,
};
use crate::{
    Sampler,
    encoding::{self, Raw},
    face_rig::{self, DATA, RIG, ROOT_FACE_JOINT, SCALE},
    facs::{self, Facs},
    fit, generic, local_matrix,
    math::{self, Affine, Frame, Mat3, Quat, Vec3},
    scene::{self, Kind, Object, Objects},
    skins,
};
use log::{debug, warn};
use std::{cell::RefCell, collections::HashMap};

/// Whether a take's name is a rig's, `rig`, on the armature named
/// `armature`: the rig's own, as Blender names it after trips
/// (`is_named_through_blender`), or as Blender names a take of an action
/// named `<rig>` or `<armature>|<rig>` and its trips after. No sequence's
/// take is named so: a sequence's take escapes `|` in its name
/// (`takes::escape`), and the rig is named apart from every sequence's.
fn is_rig_name(rig: &str, armature: &str, name: &str) -> bool {
    is_named_through_blender(rig, armature, name)
        || is_named_through_blender(&format!("{armature}|{rig}"), armature, name)
}

/// A face rig's take: its head's mesh, by its index among the objects.
pub(super) struct RigIn {
    pub head: usize,
    pub take: TakeIn,
    /// The other takes on the head's armature named as its rig, which are
    /// left out (`choose`).
    pub others: Vec<TakeIn>,
}

/// What a head's `roblox_face_rig` holds.
struct Named {
    take: String,
    root: String,
    scale: Vec3,
    /// Each face bone's name in the FBX, in the data's order.
    bones: Vec<String>,
}

fn setting(object: &Object, name: &str) -> Option<Raw> {
    object
        .properties
        .iter()
        .find(|property| property.name == name)
        .and_then(Raw::of)
}

fn named(object: &Object) -> Option<Named> {
    let text = setting(object, RIG)?;
    let items = encoding::read_items(text.text().ok()?);
    let [take, root, scale] = &items.first()?[..] else {
        return None;
    };
    let scale: Vec<f64> = scale
        .split(' ')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let scale: Vec3 = scale.try_into().ok()?;
    let bones = items[1..]
        .iter()
        .map(|item| item.first().cloned())
        .collect::<Option<Vec<_>>>()?;
    Some(Named {
        take: take.clone(),
        root: root.clone(),
        scale,
        bones,
    })
}

/// The armature above a bone: the node its topmost bone hangs from.
fn armature_of(objects: &Objects, mut index: usize) -> Option<usize> {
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
}

/// The takes of a file apart from its face rigs': each take named as a
/// head's rig through Blender is that head's rig on the head's armature,
/// and Blender's copy of it on another armature, which is left out. Where
/// several on the head's armature are named so, `choose` picks the rig
/// among them; here the one named as the head's rig itself comes first,
/// then the rest by name (the takes' order). `still` are the stacks that
/// move no bone: those named as a head's rig are its rig at rest (the heads
/// given back third), and every other is warned of and left out.
pub(super) fn split(
    takes: Vec<TakeIn>,
    still: &[String],
    objects: &Objects,
) -> (Vec<TakeIn>, Vec<RigIn>, Vec<usize>) {
    let heads: Vec<(usize, String, Option<usize>)> = objects
        .objects
        .iter()
        .enumerate()
        .filter_map(|(index, object)| {
            let named = named(object)?;
            let armature = object
                .clusters
                .first()
                .and_then(|cluster| armature_of(objects, cluster.bone));
            Some((index, named.take, armature))
        })
        .collect();
    let mut still_rigs = Vec::new();
    for name in still {
        let head = heads.iter().find(|(_, take, armature)| {
            let armature_name = armature.map_or("", |armature| &objects.objects[armature].name);
            is_rig_name(take, armature_name, name)
        });
        match head {
            Some(&(head, _, _)) if !still_rigs.contains(&head) => still_rigs.push(head),
            Some(_) => {}
            None => warn!("The take {name} moves no bone of an armature, so it's left out"),
        }
    }
    let mut kept = Vec::new();
    // Each head's takes on its armature, by name.
    let mut found_of: Vec<(usize, Vec<TakeIn>)> = Vec::new();
    for take in takes {
        let armature_name = &objects.objects[take.armature].name;
        let found = heads
            .iter()
            .find(|(_, name, _)| is_rig_name(name, armature_name, &take.name));
        match found {
            Some(&(head, _, armature)) if armature == Some(take.armature) => {
                match found_of.iter_mut().find(|(found, _)| *found == head) {
                    Some((_, list)) => list.push(take),
                    None => found_of.push((head, vec![take])),
                }
            }
            Some((head, _, _)) => debug!(
                "The take {} is Blender's copy of {}'s face rig, so it's left out",
                take.name, objects.objects[*head].name
            ),
            None => {
                warn_of_face_bones(&take, &heads, objects);
                kept.push(take);
            }
        }
    }
    let mut rigs = Vec::new();
    for (head, mut list) in found_of {
        let name = &heads.iter().find(|(found, _, _)| *found == head).unwrap().1;
        let chosen = list.iter().position(|take| take.name == *name).unwrap_or(0);
        let take = list.remove(chosen);
        rigs.push(RigIn {
            head,
            take,
            others: list,
        });
    }
    (kept, rigs, still_rigs)
}

/// Of a head's several takes named as its rig, the rig: the first whose
/// poses aren't its FACS data's, the edited one, else the first (`split`'s
/// order), with a warning naming each left out and whether it was edited
/// too. A user who keys a posed head's edit into a new action named for the
/// rig has two such takes: Blender's own, unedited, and theirs.
pub(super) fn choose(matched: &mut Matched, objects: &Objects) {
    let mut rigs = std::mem::take(&mut matched.rigs);
    for rig in &mut rigs {
        if rig.others.is_empty() {
            continue;
        }
        let object = &objects.objects[rig.head];
        let mut others = std::mem::take(&mut rig.others);
        let edited: Vec<bool> = std::iter::once(&rig.take)
            .chain(&others)
            .map(|take| {
                let (Some(Ok(mut out)), Some(named)) = (face_out(object), named(object)) else {
                    return false;
                };
                read_rig(
                    matched,
                    objects,
                    rig.head,
                    take,
                    &named,
                    &mut out,
                    &mut Vec::new(),
                );
                !out.is_unchanged
            })
            .collect();
        let chosen = edited.iter().position(|&is_edited| is_edited).unwrap_or(0);
        if chosen > 0 {
            std::mem::swap(&mut rig.take, &mut others[chosen - 1]);
        }
        // The left out, in the order they came, each as edited or not.
        let mut left: Vec<(usize, &TakeIn)> = others
            .iter()
            .enumerate()
            .map(|(at, take)| (if at + 1 == chosen { 0 } else { at + 1 }, take))
            .collect();
        left.sort_by_key(|&(at, _)| at);
        let left: Vec<String> = left
            .into_iter()
            .map(|(at, take)| {
                let state = if edited[at] {
                    "edited too"
                } else {
                    "as its FACS data stored"
                };
                format!("{} ({state})", take.name)
            })
            .collect();
        warn!(
            "{}'s face rig has more than one take named for it on its armature: its rig is {}, \
             {}, and {} {} left out",
            object.name,
            rig.take.name,
            if edited[chosen] {
                "the first edited"
            } else {
                "none being edited, the take named as the rig or else the first by name"
            },
            left.join(", "),
            if left.len() == 1 { "is" } else { "are" }
        );
    }
    matched.rigs = rigs;
}

/// Warns of a take that is no rig's moving a head's face bones on its
/// armature: it is read as a sequence, and the head's FACS data is as it
/// was, as only the rig's take is read into it.
fn warn_of_face_bones(take: &TakeIn, heads: &[(usize, String, Option<usize>)], objects: &Objects) {
    for (head, rig, armature) in heads {
        if *armature != Some(take.armature) {
            continue;
        }
        let Some(named) = named(&objects.objects[*head]) else {
            continue;
        };
        let moves = take.scene.bones.iter().enumerate().any(|(index, bone)| {
            named.bones.contains(&bone.name)
                && bone.is_animated()
                && is_moved(bone, take.tolerances[index])
        });
        if moves {
            let head = &objects.objects[*head].name;
            warn!(
                "The take {} moves {head}'s face bones: it is read as a sequence, and {head}'s \
                 FACS data is as it was; key it into the action {}|{rig} to edit its poses",
                take.name, objects.objects[take.armature].name
            );
        }
    }
}

/// Whether a bone's curves move it past the levels a rig's poses are read
/// to: along each axis `tolerance`, the take's for the bone, at least
/// `fit`'s (`takes::translation_tolerance`: sixteen float32 steps at the
/// size of the bone's place, as Blender's noise grows far from the origin),
/// and `fit`'s turn. Blender's float32 rebuild of a bone under a
/// turned parent moves it a little past `is_still` (about 0.000002 along a
/// 0.1 offset, run), which is no pose.
fn is_moved(bone: &scene::Bone, tolerance: f64) -> bool {
    let tolerance = tolerance.max(fit::TRANSLATION_TOLERANCE);
    let range = |curve: &scene::Curve| {
        let (low, high) = curve
            .values
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), &value| {
                (low.min(value), high.max(value))
            });
        f64::from(high - low)
    };
    !is_still(bone)
        && (bone
            .translation
            .curves()
            .any(|curve| range(curve) > tolerance)
            || bone
                .rotation
                .curves()
                .any(|curve| range(curve) > fit::ROTATION_TOLERANCE.to_degrees()))
}

/// A head's FACS data coming back.
pub struct FaceOut {
    pub facs: Facs,
    /// Whether it is the data the FBX was written with.
    pub is_unchanged: bool,
    /// The scale of the file's vertices on the part, and each face bone's
    /// axes in the part's space, where the skin has the bone.
    scale: Vec3,
    rotations: Vec<Option<Mat3>>,
}

impl FaceOut {
    /// The data's bytes in a mesh file: in the file it was written with, as
    /// it is; in a new one, whose vertices are in the part's space, each
    /// move scaled as the part scaled the file's.
    pub fn bytes(&self, is_new_file: bool) -> Vec<u8> {
        if !is_new_file || face_rig::is_unscaled(&self.scale) {
            return facs::write(&self.facs);
        }
        let mut set = Vec::new();
        // A bone the skin hasn't has no axes to scale along, so its row is
        // as stored.
        for (bone, rotation) in self.rotations.iter().enumerate() {
            let Some(rotation) = rotation else {
                continue;
            };
            for pose in 0..self.facs.pose_count() {
                let [moved, _] = self.facs.own(bone, pose);
                let scaled = face_rig::scaled(&moved, rotation, &self.scale);
                set.extend((0..3).map(|axis| (axis, bone, pose, scaled[axis])));
            }
        }
        facs::write(&self.facs.with_values(&set))
    }
}

impl FaceOut {
    /// Whether every pose's frame shows each face bone at its bind, within
    /// the unedited level: a rig whose take then moves no bone.
    fn is_at_rest(&self) -> bool {
        (0..self.facs.bones.len()).all(|bone| {
            (0..self.facs.pose_count()).all(|pose| {
                let [moved, turned] = self.facs.shown_at(bone, pose);
                let moved = face_rig::scaled(
                    &moved,
                    &self.rotations[bone].unwrap_or(math::IDENTITY),
                    &self.scale,
                );
                math::length(&moved) <= fit::TRANSLATION_TOLERANCE
                    && math::angle_between(
                        &math::quat_from_mat(&facs::turn(&turned)),
                        &math::quat_from_mat(&math::IDENTITY),
                    ) <= fit::ROTATION_TOLERANCE
            })
        })
    }
}

/// The inverse of an affine transform.
fn inverse(affine: &Affine) -> Affine {
    let linear = math::inverse(&affine.linear);
    Affine {
        linear,
        translation: math::mul_vec(&linear, &affine.translation).map(|value| -value),
    }
}

/// A mesh's FACS data as stored, before its rig's take is read into it:
/// `None` where it has no `roblox_facs_data`, the error where that doesn't
/// read.
fn face_out(object: &Object) -> Option<anyhow::Result<FaceOut>> {
    let data = setting(object, DATA)?;
    let decoded = data
        .text()
        .ok()
        .and_then(|text| base64::decode(text).ok())
        .ok_or_else(|| anyhow::anyhow!("it isn't base64"))
        .and_then(|bytes| facs::read(&bytes));
    Some(decoded.map(|facs| {
        let named = named(object);
        // Each face bone's axes in the part's space, from its stored record.
        let stored = match setting(object, skins::SKIN) {
            Some(Raw::Text(text)) => skins::read_stored(&text),
            _ => None,
        };
        let rotations: Vec<Option<Mat3>> = facs
            .bones
            .iter()
            .map(|name| {
                stored
                    .iter()
                    .flatten()
                    .find(|bone| bone.name == *name)
                    .map(|bone| skins::stored_frame(&bone.record).rotation)
            })
            .collect();
        let scale = setting(object, SCALE)
            .and_then(|raw| raw.text().ok().and_then(face_rig::read_scale))
            .or(named.as_ref().map(|named| named.scale))
            .unwrap_or([1.0; 3]);
        FaceOut {
            facs,
            is_unchanged: true,
            scale,
            rotations,
        }
    }))
}

/// Each head's FACS data coming back, by its mesh's index among the
/// objects: every mesh with `roblox_facs_data`.
pub fn read(matched: &Matched, objects: &Objects) -> HashMap<usize, FaceOut> {
    let mut found = HashMap::new();
    for (index, object) in objects.objects.iter().enumerate() {
        let mut out = match face_out(object) {
            None => continue,
            Some(Ok(out)) => out,
            Some(Err(error)) => {
                warn!(
                    "{}'s {DATA} doesn't read, so it is as if its mesh had no FACS data: {error:#}",
                    object.name
                );
                continue;
            }
        };
        let named = named(object);
        let rig = matched.rigs.iter().find(|rig| rig.head == index);
        match (&named, rig) {
            (Some(named), Some(rig)) => {
                check_face_map(object, named, &out.facs);
                let mut notes = Vec::new();
                read_rig(
                    matched, objects, rig.head, &rig.take, named, &mut out, &mut notes,
                );
                for note in notes {
                    warn!("{note}");
                }
            }
            // A rig whose every pose is at rest has a take that moves no
            // bone, which Blender's export leaves out: no take is then its
            // take unedited, as an edit would have moved a bone.
            (Some(named), None) if out.is_at_rest() => {
                check_face_map(object, named, &out.facs);
                debug!(
                    "{}'s face rig's take {} moves no bone or is gone, as its FACS data is at \
                     rest, so its FACS data is as it was",
                    object.name, named.take
                );
            }
            (Some(named), None) if matched.still_rigs.contains(&index) => {
                check_face_map(object, named, &out.facs);
                warn!(
                    "{}'s face rig's take {} moves no bone, though its FACS data's poses move \
                     its face bones: a take with every key taken out isn't read, so its FACS \
                     data is as it was",
                    object.name, named.take
                );
            }
            (Some(named), None) => warn!(
                "{}'s face rig's take {} is gone, so its FACS data is as it was",
                object.name, named.take
            ),
            (None, _) => {}
        }
        found.insert(index, out);
    }
    found
}

/// Warns of a face map edited on the head, which isn't written back.
fn check_face_map(object: &Object, named: &Named, facs: &Facs) {
    let text =
        |name: &str| setting(object, name).and_then(|raw| raw.text().ok().map(str::to_owned));
    let mut wanted: Vec<(String, String)> = (0..facs.pose_count())
        .map(|pose| (face_rig::frame_property(pose + 1), facs.pose_name(pose)))
        .collect();
    wanted.push((face_rig::frame_property(0), face_rig::NEUTRAL.to_owned()));
    if !named.root.is_empty() {
        wanted.push((ROOT_FACE_JOINT.to_owned(), named.root.clone()));
    }
    let changed: Vec<&str> = wanted
        .iter()
        .filter(|(name, value)| text(name).as_deref() != Some(value.as_str()))
        .map(|(name, _)| name.as_str())
        .collect();
    let extra: Vec<&str> = object
        .properties
        .iter()
        .map(|property| property.name.as_str())
        .filter(|name| {
            face_rig::is_face_map(name) && !wanted.iter().any(|(found, _)| found == name)
        })
        .collect();
    if !changed.is_empty() || !extra.is_empty() {
        let mut names: Vec<&str> = changed.into_iter().chain(extra).collect();
        names.sort_unstable();
        warn!(
            "{}'s face map ({}) isn't as its FACS data names its poses, which an edit there \
             doesn't change: the data's own poses are kept",
            object.name,
            names.join(", ")
        );
    }
}

/// A pose of a bone: its move in the FBX, in the bone's own axes, and its
/// turn's Euler angles in degrees.
type Shown = [Vec3; 2];

/// Reads a rig's take into its head's FACS data, what it warns of noted.
fn read_rig(
    matched: &Matched,
    objects: &Objects,
    head_index: usize,
    take: &TakeIn,
    named: &Named,
    out: &mut FaceOut,
    notes: &mut Vec<String>,
) {
    macro_rules! warn {
        ($($argument:tt)*) => {
            notes.push(format!($($argument)*))
        };
    }
    let head = &objects.objects[head_index].name;
    let scene = &take.scene;
    let facs = &out.facs;
    let count = facs.pose_count();
    let sampler = match Sampler::new(scene) {
        Ok(sampler) => sampler,
        Err(error) => {
            warn!(
                "{head}'s face rig's take {} can't be read, so its FACS data is as it was: \
                 {error:#}",
                take.name
            );
            return;
        }
    };
    let bone_of = |name: &str| scene.bones.iter().position(|bone| bone.name == name);
    let bones: Vec<Option<usize>> = named.bones.iter().map(|name| bone_of(name)).collect();
    let missing: Vec<&str> = named
        .bones
        .iter()
        .zip(&bones)
        .filter(|(_, bone)| bone.is_none())
        .map(|(name, _)| name.as_str())
        .collect();
    if bones.len() != facs.bones.len() || !missing.is_empty() {
        warn!(
            "{head}'s face rig's take {} has no bone {}, so its poses are as stored",
            take.name,
            missing.join(", ")
        );
    }
    // Every other bone the take moves is no face bone's, but for a leaf
    // bone Blender's importer adds, which has no `roblox_class`.
    let under = bones_under(objects, take.armature);
    let is_written = |name: &str| {
        under.get(name).is_some_and(|&object| {
            objects.objects[object]
                .properties
                .iter()
                .any(|property| property.name == generic::CLASS)
        })
    };
    let moved_others: Vec<&str> = scene
        .bones
        .iter()
        .enumerate()
        .filter(|(index, bone)| {
            !bones.contains(&Some(*index))
                && bone.is_animated()
                && !is_still(bone)
                && is_written(&bone.name)
        })
        .map(|(_, bone)| bone.name.as_str())
        .collect();
    if !moved_others.is_empty() {
        warn!(
            "{head}'s face rig's take {} moves {}, which are no face bones of its FACS data, so \
             that is left out",
            take.name,
            moved_others.join(", ")
        );
    }
    // Each face bone's bind on its parent, from its cluster's link and its
    // parent's, and its place on frame 0: the poses are read against the
    // bind, Roblox's neutral.
    let binds = binds(objects, head_index, take, &bones, named);
    let firsts: Vec<Option<Frame>> = bones
        .iter()
        .map(|bone| {
            let bone = &scene.bones[(*bone)?];
            Some(Frame {
                rotation: local_matrix(bone, &bone.rotation.value),
                position: bone.translation.value,
            })
        })
        .collect();
    let off: Vec<&str> = (0..bones.len())
        .filter(|&at| {
            let (Some(bind), Some(first), Some(bone)) = (binds[at], firsts[at], bones[at]) else {
                return false;
            };
            let tolerance = take.tolerances[bone];
            math::length(&math::sub(&first.position, &bind.position)) > tolerance
                || math::angle_between(
                    &math::quat_from_mat(&first.rotation),
                    &math::quat_from_mat(&bind.rotation),
                ) > fit::ROTATION_TOLERANCE + generic::euler_noise(&first.rotation)
        })
        .map(|at| named.bones[at].as_str())
        .collect();
    if !off.is_empty() {
        warn!(
            "{head}'s face rig's take {} puts {} off its bind on frame 0, Roblox's neutral, which \
             a mesh file can't hold, so that is left out",
            take.name,
            off.join(", ")
        );
    }
    // From a place against the bind to one against frame 0, and back.
    let to_first: Vec<Frame> = (0..bones.len())
        .map(|at| match (binds[at], firsts[at]) {
            (Some(bind), Some(first)) => first.inverse().mul(&bind),
            _ => Frame::IDENTITY,
        })
        .collect();
    let usable = sampler.count.min(count);
    if sampler.count < count {
        warn!(
            "{head}'s face rig's take {} ends at frame {}, before its last pose's, {count}: the \
             poses after it are as stored",
            take.name, sampler.count
        );
    }

    let others: Vec<Other> = matched
        .takes
        .iter()
        .filter(|other| other.armature == take.armature)
        .map(|other| Other {
            scene: &other.scene,
            played: None,
        })
        .collect();
    let stored: Vec<Vec<Shown>> = (0..facs.bones.len())
        .map(|bone| {
            (0..count)
                .map(|pose| {
                    let [moved, turned] = facs.shown_at(bone, pose);
                    [
                        face_rig::scaled(
                            &moved,
                            &out.rotations[bone].unwrap_or(math::IDENTITY),
                            &out.scale,
                        ),
                        turned,
                    ]
                })
                .collect()
        })
        .collect();
    let expected = |bone: usize, pose: usize| -> (Vec3, Quat) {
        let [moved, turned] = stored[bone][pose];
        let placed = to_first[bone].mul(&Frame {
            rotation: facs::turn(&turned),
            position: moved,
        });
        (placed.position, math::quat_from_mat(&placed.rotation))
    };
    let actual = |index: usize, sample: usize| -> (Vec3, Quat) {
        let pose = sampler.pose(index, sample);
        (pose.translation, math::quat_from_mat(&pose.rotation))
    };

    // Each pose of each bone as the take shows it, where an edit changed
    // it, by component (three moves, three turns).
    let mut edits: Vec<Vec<[Option<f64>; 6]>> = vec![vec![[None; 6]; count]; facs.bones.len()];
    let mut absorbed_all: Vec<Absorbed> = Vec::new();
    let mut moved_after: Vec<&str> = Vec::new();
    for (bone, &index) in bones.iter().enumerate() {
        let Some(index) = index else {
            continue;
        };
        let tolerance = take.tolerances[index];
        let absorbed = RefCell::new(Vec::new());
        let held = |sample: usize| expected(bone, sample.min(count - 1));
        if bone_plays(&sampler, index, tolerance, &held, &others, &absorbed) {
            absorbed_all.extend(absorbed.into_inner());
            continue;
        }
        let noted: RefCell<Vec<Absorbed>> = RefCell::new(Vec::new());
        let scene_name = &scene.bones[index].name;
        // The most a turn kept as stored was allowed past the unedited
        // level for Blender's gimbal noise, in radians.
        let mut noise_kept = 0.0_f64;
        // Whether one sample plays its pose, every other as the take has it,
        // what Blender's noise or thinning absorbed where it does noted.
        let sample_plays = |sample: usize| {
            let wanted = |at: usize| {
                if at == sample {
                    held(at)
                } else {
                    actual(index, at)
                }
            };
            let found = RefCell::new(Vec::new());
            let plays = bone_plays(&sampler, index, tolerance, &wanted, &others, &found);
            if plays {
                noted.borrow_mut().extend(found.into_inner());
            }
            plays
        };
        if (count..sampler.count).any(|sample| !sample_plays(sample)) {
            moved_after.push(&named.bones[bone]);
        }
        let scene_bone = &scene.bones[index];
        let rest = local_matrix(scene_bone, &scene_bone.rotation.value);
        for pose in 0..usable {
            if sample_plays(pose) {
                continue;
            }
            let on_first = sampler.pose(index, pose);
            let played = to_first[bone].inverse().mul(&Frame {
                rotation: on_first.rotation,
                position: on_first.translation,
            });
            let played = crate::Pose {
                translation: played.position,
                rotation: played.rotation,
            };
            let [moved, turned] = stored[bone][pose];
            // A move past the level along any axis is the edit along all
            // three: an edit along one of the take's axes is spread over the
            // bone's own, each part of it under the level far out.
            if (0..3).any(|axis| (played.translation[axis] - moved[axis]).abs() > tolerance) {
                for (edit, value) in edits[bone][pose].iter_mut().zip(played.translation) {
                    *edit = Some(value);
                }
            }
            let allowed =
                fit::ROTATION_TOLERANCE + generic::euler_noise(&math::mul(&rest, &played.rotation));
            let wanted = facs::turn(&turned);
            let apart = |rotation: &Mat3| {
                math::angle_between(
                    &math::quat_from_mat(rotation),
                    &math::quat_from_mat(&played.rotation),
                )
            };
            let is_noise = allowed > fit::ROTATION_TOLERANCE;
            if apart(&wanted) <= allowed {
                if apart(&wanted) > fit::ROTATION_TOLERANCE {
                    noise_kept = noise_kept.max(allowed);
                }
                continue;
            }
            let found = facs::angles(&played.rotation, &turned);
            let mixed: Vec3 = [0, 1, 2].map(|axis| {
                if (found[axis] - turned[axis]).abs() <= allowed.to_degrees() {
                    turned[axis]
                } else {
                    found[axis]
                }
            });
            let chosen = if apart(&facs::turn(&mixed)) <= allowed {
                if is_noise
                    && (0..3).any(|axis| {
                        mixed[axis] == turned[axis]
                            && (found[axis] - turned[axis]).abs()
                                > fit::ROTATION_TOLERANCE.to_degrees()
                    })
                {
                    noise_kept = noise_kept.max(allowed);
                }
                mixed
            } else {
                found
            };
            for axis in 0..3 {
                if chosen[axis] != turned[axis] {
                    edits[bone][pose][3 + axis] = Some(chosen[axis]);
                }
            }
        }
        absorbed_all.extend(noted.into_inner());
        if noise_kept > 0.0 {
            absorbed_all.push(Absorbed::Noise {
                bone: scene_name.clone(),
                degrees: noise_kept.to_degrees(),
            });
        }
    }
    // Each bone's and axis's largest, once.
    let mut largest: Vec<Absorbed> = Vec::new();
    for absorbed in absorbed_all {
        match largest
            .iter_mut()
            .find(|found| found.key() == absorbed.key())
        {
            Some(found) if found.degrees() < absorbed.degrees() => *found = absorbed,
            Some(_) => {}
            None => largest.push(absorbed),
        }
    }
    for absorbed in largest {
        warn!(
            "{}",
            absorbed.warning(&take.name, head, "is read as the FACS data it stored")
        );
    }
    if !moved_after.is_empty() {
        warn!(
            "{head}'s face rig's take {} moves {} after its last pose's frame, {count}, which no \
             pose holds, so that is left out",
            take.name,
            moved_after.join(", ")
        );
    }

    // Each pose's own values: a control's what its frame shows, a
    // corrective's what its frame shows less the poses it shows with it,
    // where any of those changed.
    let mut set = Vec::new();
    for bone in 0..facs.bones.len() {
        let mut owns: Vec<[f64; 6]> = Vec::with_capacity(count);
        let mut changed: Vec<[bool; 6]> = Vec::with_capacity(count);
        for pose in 0..count {
            let [own_move, own_turn] = facs.own(bone, pose);
            let stored_own = [
                own_move[0],
                own_move[1],
                own_move[2],
                own_turn[0],
                own_turn[1],
                own_turn[2],
            ];
            let others: Vec<usize> = facs
                .shown(pose)
                .into_iter()
                .filter(|&other| other != pose)
                .collect();
            let [shown_move, shown_turn] = facs.shown_at(bone, pose);
            // What the frame shows, the move in the file's units.
            let edit = edits[bone][pose];
            let mut shown = [
                shown_move[0],
                shown_move[1],
                shown_move[2],
                shown_turn[0],
                shown_turn[1],
                shown_turn[2],
            ];
            if edit[..3].iter().any(Option::is_some) {
                let fbx: Vec3 =
                    [0, 1, 2].map(|axis| edit[axis].unwrap_or(stored[bone][pose][0][axis]));
                let in_file = face_rig::unscaled(
                    &fbx,
                    &out.rotations[bone].unwrap_or(math::IDENTITY),
                    &out.scale,
                );
                for axis in 0..3 {
                    if edit[axis].is_some() {
                        shown[axis] = in_file[axis];
                    }
                }
            }
            for axis in 0..3 {
                if let Some(value) = edit[3 + axis] {
                    shown[3 + axis] = value;
                }
            }
            let mut own = stored_own;
            let mut is_changed = [false; 6];
            for component in 0..6 {
                let is_moved = edit[component].is_some()
                    || others.iter().any(|&other| changed[other][component]);
                if is_moved {
                    own[component] = shown[component]
                        - others
                            .iter()
                            .map(|&other| owns[other][component])
                            .sum::<f64>();
                    is_changed[component] = true;
                    set.push((component, bone, pose, own[component]));
                }
            }
            owns.push(own);
            changed.push(is_changed);
        }
    }
    if !set.is_empty() {
        out.facs = out.facs.with_values(&set);
        out.is_unchanged = false;
    }
}

/// Each face bone's bind on its parent, in the FBX: its cluster's link on
/// its parent's, where the head's skin has both.
fn binds(
    objects: &Objects,
    head: usize,
    take: &TakeIn,
    bones: &[Option<usize>],
    named: &Named,
) -> Vec<Option<Frame>> {
    let head = &objects.objects[head];
    let under = bones_under(objects, take.armature);
    let link_of = |object: usize| {
        head.clusters
            .iter()
            .find(|cluster| cluster.bone == object)
            .and_then(|cluster| cluster.link)
    };
    (0..bones.len())
        .map(|at| {
            bones[at]?;
            let &object = under.get(&named.bones[at])?;
            let parent = objects.objects[object].parent?;
            let bind = inverse(&link_of(parent)?).mul(&link_of(object)?);
            Some(Frame {
                rotation: math::rotation_of(&bind.linear)?,
                position: bind.translation,
            })
        })
        .collect()
}
