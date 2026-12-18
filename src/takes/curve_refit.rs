//! An edited take of a `CurveAnimation` fitted again as curves
//! (`docs/mapping.md`, Curve animations, As built (slice 10)): each curve,
//! a position's axis, an Euler rotation's angle, a quaternion rotation or a
//! face control, that the take still plays is kept as it was stored, and
//! only those it doesn't are fitted again, each kept curve's instance taking
//! its new keys.

use super::{
    Absorbed, Empty, Other, Sampler, TakeIn, bone_plays, export,
    math::{self, Mat3, Quat, Vec3},
    sequence,
};
use crate::curves::{self, Clip, FloatCurve, Rotation};
use log::warn;
use rbx_dom_weak::{InstanceBuilder, WeakDom, types::Ref};
use std::{cell::RefCell, collections::HashMap};

/// Whether the take plays a bone's poses, by sample (`bone_plays`).
type Plays<'a> = &'a dyn Fn(&dyn Fn(usize) -> (Vec3, Quat)) -> bool;

/// How much of a take's tolerance a fitted curve may use, so that the clip
/// it gives plays the take well within it, as its three angles or axes add.
const FIT_SHARE: f64 = 0.25;

/// The take fitted again under its empty's `CurveAnimation` as the stored
/// clip's curves, each curve the take still plays kept as stored and each
/// it doesn't fitted again, with a joint or face control the clip lacks
/// added. `others` are the armature's other takes (see `bone_plays`).
pub(super) fn refit(
    dom: &mut WeakDom,
    referent: Ref,
    take: &TakeIn,
    empty: &Empty,
    others: &[Other],
) -> anyhow::Result<()> {
    let (mut stored, clip) = curves::read(&empty.stored)?;
    let root = stored.root().children()[0];
    let name = dom.get_by_ref(referent).unwrap().name.clone();
    let scene = &take.scene;
    let sampler = Sampler::new(scene)?;
    let fps = scene.fps;
    let rate = fps.round() as u32;
    let (framed, _) = export::on_frames(&empty.sequence, rate);
    let absorbed = RefCell::new(Vec::new());
    let mut written = Written {
        dom: &mut stored,
        root,
        folders: clip
            .joints
            .iter()
            .map(|joint| (joint.name.clone(), joint.folder))
            .collect(),
        face_folders: clip
            .face_folders
            .iter()
            .map(|&(joint, folder)| (clip.joints[joint].name.clone(), folder))
            .collect(),
    };
    let seconds = |sample: usize| sample as f64 / fps;

    for bone in (0..scene.bones.len()).filter(|bone| !take.face_bones.contains(bone)) {
        let bone_name = &scene.bones[bone].name;
        let joint = clip
            .joints
            .iter()
            .position(|joint| joint.name == *bone_name);
        let tolerance = take.tolerances[bone];
        let plays = |expected: &dyn Fn(usize) -> (Vec3, Quat)| {
            bone_plays(&sampler, bone, tolerance, expected, others, &absorbed)
        };
        let pose = joint.and_then(|joint| {
            framed
                .names
                .iter()
                .position(|name| *name == clip.joints[joint].name)
        });
        let stored_pose = |sample: usize| {
            pose.and_then(|pose| framed.sample(pose, seconds(sample)))
                .unwrap_or(sequence::REST)
        };
        if plays(&stored_pose) {
            continue;
        }
        let poses: Vec<(Vec3, Mat3)> = (0..sampler.count)
            .map(|sample| {
                let pose = sampler.pose(bone, sample);
                (pose.translation, pose.rotation)
            })
            .collect();
        let fitted = Fitted {
            poses: &poses,
            fps,
            tolerance,
        };
        match joint {
            Some(joint) => fitted.joint(&clip, joint, &plays, &mut written),
            None => fitted.new_joint(scene, bone, &mut written),
        }
    }
    for joint in &clip.joints {
        let is_in_take = scene.bones.iter().any(|bone| bone.name == joint.name);
        if !is_in_take && joint.is_driven() {
            warn!(
                "{name}'s take has no bone {}, so its curves are kept as they were stored",
                joint.name
            );
        }
    }

    // The face: each control's curve the take still plays is kept.
    let faces = take.faces(scene, &name);
    for face in &clip.faces {
        let control = take
            .controls
            .iter()
            .find(|control| control.name == face.name);
        let is_played = control.is_some_and(|control| {
            bone_plays(
                &sampler,
                control.bone,
                control.tolerance,
                &|sample| {
                    let value = face.values.sample(seconds(sample)).unwrap_or(0.0);
                    ([value, 0.0, 0.0], math::NO_TURN)
                },
                others,
                &absorbed,
            )
        });
        if is_played {
            continue;
        }
        match faces
            .channels
            .iter()
            .find(|channel| channel.name == face.name)
        {
            Some(channel) => {
                let tolerance = control.map_or(super::fit::TRANSLATION_TOLERANCE, |control| {
                    control.tolerance
                });
                written.set_float(
                    face.curve,
                    &curves::fit_float(&channel.values, fps, FIT_SHARE * tolerance),
                );
            }
            None => {
                if face.values.keys.iter().any(|key| key.value != 0.0) {
                    warn!(
                        "{name} was edited and its take no longer moves the face control {}, so \
                         its curve is left out",
                        face.name
                    );
                }
                written.dom.destroy(face.curve);
            }
        }
    }
    for channel in &faces.channels {
        let head = &scene.bones[channel.head].name;
        let is_stored = clip
            .faces
            .iter()
            .any(|face| face.name == channel.name && clip.joints[face.joint].name == *head);
        if is_stored {
            continue;
        }
        let tolerance = take
            .controls
            .iter()
            .find(|control| control.name == channel.name)
            .map_or(super::fit::TRANSLATION_TOLERANCE, |control| {
                control.tolerance
            });
        let folder = written.face_folder(scene, channel.head);
        let curve = written.dom.insert(
            folder,
            InstanceBuilder::new("FloatCurve").with_name(channel.name.as_str()),
        );
        written.set_float(
            curve,
            &curves::fit_float(&channel.values, fps, FIT_SHARE * tolerance),
        );
    }

    let mut kept: HashMap<(String, usize), f64> = HashMap::new();
    for Absorbed {
        bone,
        axis,
        degrees,
    } in absorbed.into_inner()
    {
        let most = kept.entry((bone, axis)).or_default();
        *most = most.max(degrees);
    }
    let mut kept: Vec<_> = kept.into_iter().collect();
    kept.sort_by(|a, b| a.0.cmp(&b.0));
    for ((bone, axis), degrees) in kept {
        warn!(
            "The take {} of {name} keeps {bone}'s curves that it plays as stored, as Blender's \
             thinning of {bone}'s curve about {} started a turn or half a turn away, up to \
             {degrees:.3} degrees off it: an edit up to that size here can't be told from \
             Blender's thinning",
            take.name,
            ["X", "Y", "Z"][axis]
        );
    }

    let children = stored.get_by_ref(root).unwrap().children().to_vec();
    for child in children {
        stored.transfer(child, dom, referent);
    }
    Ok(())
}

/// The stored clip's model as the fit writes into it: each joint's folder
/// and each face folder by its joint's name, new ones added.
struct Written<'a> {
    dom: &'a mut WeakDom,
    root: Ref,
    folders: HashMap<String, Ref>,
    face_folders: HashMap<String, Ref>,
}

impl Written<'_> {
    fn set_float(&mut self, curve: Ref, keys: &FloatCurve) {
        self.dom.get_by_ref_mut(curve).unwrap().properties.insert(
            "ValuesAndTimes".into(),
            curves::binary(curves::write_float(keys)),
        );
    }

    fn set_rotation(&mut self, curve: Ref, keys: &curves::RotationCurve) {
        self.dom.get_by_ref_mut(curve).unwrap().properties.insert(
            "ValuesAndTimes".into(),
            curves::binary(curves::write_rotation(keys)),
        );
    }

    /// A bone's joint's folder, made with those above it where the clip has
    /// none: under its parent bone's, or at the clip's top for a root bone.
    fn folder(&mut self, scene: &crate::scene::Scene, bone: usize) -> Ref {
        let name = &scene.bones[bone].name;
        if let Some(&folder) = self.folders.get(name) {
            return folder;
        }
        let parent = match scene.bones[bone].parent {
            Some(parent) => self.folder(scene, parent),
            None => self.root,
        };
        let folder = self.dom.insert(
            parent,
            InstanceBuilder::new("Folder").with_name(name.as_str()),
        );
        self.folders.insert(name.clone(), folder);
        folder
    }

    /// The `FaceControls` Folder under a head bone's joint's folder.
    fn face_folder(&mut self, scene: &crate::scene::Scene, head: usize) -> Ref {
        let name = scene.bones[head].name.clone();
        if let Some(&folder) = self.face_folders.get(&name) {
            return folder;
        }
        let joint = self.folder(scene, head);
        let folder = self.dom.insert(
            joint,
            InstanceBuilder::new("Folder").with_name(sequence::FACE_CONTROLS),
        );
        self.face_folders.insert(name, folder);
        folder
    }

    /// A new XYZ `EulerRotationCurve` `Rotation` under a joint's folder.
    fn euler_curve(&mut self, folder: Ref) -> Ref {
        self.dom.insert(
            folder,
            InstanceBuilder::new("EulerRotationCurve")
                .with_name("Rotation")
                .with_property("RotationOrder", rbx_dom_weak::types::Enum::from_u32(0)),
        )
    }

    /// A curve named `name` of `class` under `parent`, made where it has
    /// none.
    fn curve(&mut self, parent: Ref, existing: Option<Ref>, class: &str, name: &str) -> Ref {
        existing.unwrap_or_else(|| {
            self.dom
                .insert(parent, InstanceBuilder::new(class).with_name(name))
        })
    }
}

/// Which of a channel's three axes, a position's or an Euler rotation's
/// angles, keep their stored curves: those the take plays with that axis
/// stored and the rest its own (`plays_with` the axes stored), and of an
/// Euler rotation of the order `euler`, its outer and inner angles together
/// where neither plays alone, as near the gimbal lock the two turn about
/// near one axis and the take's angles can share the turn between them
/// otherwise than the stored ones. Where the axes kept don't play together,
/// none is.
fn kept_axes(euler: Option<[usize; 3]>, plays_with: &dyn Fn(&[usize]) -> bool) -> [bool; 3] {
    let mut kept = [0, 1, 2].map(|axis| plays_with(&[axis]));
    if let Some([outer, _, inner]) = euler
        && !kept[outer]
        && !kept[inner]
        && plays_with(&[outer, inner])
    {
        kept[outer] = true;
        kept[inner] = true;
    }
    let all: Vec<usize> = (0..3).filter(|&axis| kept[axis]).collect();
    if all.len() > 1 && !plays_with(&all) {
        return [false; 3];
    }
    kept
}

/// A bone's poses at each sample, against its rest, to fit.
struct Fitted<'a> {
    poses: &'a [(Vec3, Mat3)],
    fps: f64,
    tolerance: f64,
}

/// The XYZ order, `RotationOrder` 0, which a new `EulerRotationCurve` has.
const XYZ: [usize; 3] = [0, 1, 2];

impl Fitted<'_> {
    fn axis(&self, axis: usize) -> Vec<f64> {
        self.poses.iter().map(|pose| pose.0[axis]).collect()
    }

    fn float(&self, values: &[f64], tolerance: f64) -> FloatCurve {
        curves::fit_float(values, self.fps, FIT_SHARE * tolerance)
    }

    /// The take's Euler angles of the order `axes` at each sample, each
    /// solved nearest `reference`'s angles there, or the sample before's
    /// where there is none, and each angle then moved by whole turns to run
    /// on from the sample before.
    fn angles(&self, axes: [usize; 3], reference: Option<&dyn Fn(usize) -> Vec3>) -> Vec<Vec3> {
        let mut found: Vec<Vec3> = Vec::with_capacity(self.poses.len());
        for (sample, pose) in self.poses.iter().enumerate() {
            let near = match reference {
                Some(reference) => reference(sample),
                None => found.last().copied().unwrap_or([0.0; 3]),
            };
            let mut angles = curves::euler_angles(&pose.1, axes, &near);
            if let Some(previous) = found.last() {
                for axis in 0..3 {
                    let turn = std::f64::consts::TAU;
                    angles[axis] += ((previous[axis] - angles[axis]) / turn).round() * turn;
                }
            }
            found.push(angles);
        }
        found
    }

    /// A joint of the clip the take moves otherwise: each of its curves the
    /// take still plays, the take's pose with that curve's values in place
    /// of its own (`plays`), kept, and each other fitted again into its
    /// instance, or into a new one.
    fn joint(&self, clip: &Clip, joint: usize, plays: Plays, written: &mut Written) {
        let stored = &clip.joints[joint];
        let folder = stored.folder;
        let seconds = |sample: usize| sample as f64 / self.fps;
        let stored_at = |sample: usize| stored.sample(seconds(sample));
        let take_quat = |sample: usize| math::quat_from_mat(&self.poses[sample].1);

        // The position, axis by axis.
        let position_curve = stored.position.as_ref().map(|position| position.curve);
        let mut position = None;
        let kept = kept_axes(None, &|axes: &[usize]| {
            plays(&|sample| {
                let mut translation = self.poses[sample].0;
                for &axis in axes {
                    translation[axis] = stored_at(sample).0[axis];
                }
                (translation, take_quat(sample))
            })
        });
        for axis in (0..3).filter(|&axis| !kept[axis]) {
            let parent = *position.get_or_insert_with(|| {
                written.curve(folder, position_curve, "Vector3Curve", "Position")
            });
            let existing = stored
                .position
                .as_ref()
                .and_then(|position| position.axes[axis].as_ref().map(|(curve, _)| *curve));
            let curve = written.curve(parent, existing, "FloatCurve", ["X", "Y", "Z"][axis]);
            written.set_float(curve, &self.float(&self.axis(axis), self.tolerance));
        }

        // The rotation, angle by angle, or whole as a quaternion.
        match &stored.rotation {
            Some(Rotation::Quaternion { curve, .. }) => {
                let is_played = plays(&|sample| {
                    (
                        self.poses[sample].0,
                        math::quat_from_mat(&stored_at(sample).1),
                    )
                });
                if !is_played {
                    let turns: Vec<Quat> = (0..self.poses.len()).map(take_quat).collect();
                    written.set_rotation(
                        *curve,
                        &curves::fit_rotation(
                            &turns,
                            self.fps,
                            FIT_SHARE * super::fit::ROTATION_TOLERANCE,
                        ),
                    );
                }
            }
            Some(Rotation::Euler {
                curve,
                axes,
                angles: stored_angles,
            }) => {
                let reference = |sample: usize| {
                    [0, 1, 2].map(|axis| {
                        stored_angles[axis]
                            .as_ref()
                            .and_then(|(_, curve)| curve.sample(seconds(sample)))
                            .unwrap_or(0.0)
                    })
                };
                self.euler_angles(
                    *axes,
                    Some(&reference),
                    *curve,
                    stored_angles,
                    plays,
                    written,
                );
            }
            None => {
                let rotation = {
                    let is_played = plays(&|sample| (self.poses[sample].0, math::NO_TURN));
                    (!is_played).then(|| written.euler_curve(folder))
                };
                if let Some(curve) = rotation {
                    self.euler_angles(XYZ, None, curve, &[None, None, None], &|_| false, written);
                }
            }
        }
    }

    /// The angles of an Euler rotation: each the take still plays, the take's
    /// pose with that angle the stored one, kept, and each other fitted
    /// again, solved nearest the stored angles so that those kept are the
    /// take's.
    fn euler_angles(
        &self,
        axes: [usize; 3],
        reference: Option<&dyn Fn(usize) -> Vec3>,
        curve: Ref,
        stored: &[Option<(Ref, FloatCurve)>; 3],
        plays: Plays,
        written: &mut Written,
    ) {
        let angles = self.angles(axes, reference);
        let kept = kept_axes(Some(axes), &|kept: &[usize]| {
            plays(&|sample| {
                let mut mixed = angles[sample];
                for &axis in kept {
                    mixed[axis] = reference.map_or(0.0, |reference| reference(sample)[axis]);
                }
                (
                    self.poses[sample].0,
                    math::quat_from_mat(&curves::euler_turn(axes, &mixed)),
                )
            })
        });
        for axis in (0..3).filter(|&axis| !kept[axis]) {
            let existing = stored[axis].as_ref().map(|(curve, _)| *curve);
            let child = written.curve(curve, existing, "FloatCurve", ["X", "Y", "Z"][axis]);
            let values: Vec<f64> = angles.iter().map(|angles| angles[axis]).collect();
            written.set_float(child, &self.float(&values, super::fit::ROTATION_TOLERANCE));
        }
    }

    /// A bone the clip has no joint for, which the take moves: a folder for
    /// it, with a `Position` where it moves and an XYZ `EulerRotationCurve`
    /// where it turns.
    fn new_joint(&self, scene: &crate::scene::Scene, bone: usize, written: &mut Written) {
        let folder = written.folder(scene, bone);
        let moves = self
            .poses
            .iter()
            .any(|pose| math::length(&pose.0) > sequence::REST_STUDS);
        let turns = self.poses.iter().any(|pose| {
            math::angle_between(&math::quat_from_mat(&pose.1), &math::NO_TURN)
                > sequence::REST_RADIANS
        });
        if moves {
            let position = written.curve(folder, None, "Vector3Curve", "Position");
            for axis in 0..3 {
                let curve = written.curve(position, None, "FloatCurve", ["X", "Y", "Z"][axis]);
                written.set_float(curve, &self.float(&self.axis(axis), self.tolerance));
            }
        }
        if turns {
            let rotation = written.euler_curve(folder);
            self.euler_angles(
                XYZ,
                None,
                rotation,
                &[None, None, None],
                &|_| false,
                written,
            );
        }
    }
}
