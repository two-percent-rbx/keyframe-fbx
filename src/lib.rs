//! Converts a skeletal animation in a binary FBX into a Roblox
//! KeyframeSequence, saved as a binary model (`.rbxm`) or an XML one
//! (`.rbxmx`).
//!
//! ```no_run
//! let fbx = std::fs::read("walk.fbx")?;
//! let rbxm = rbx_fbx::fbx_to_keyframe_sequence(&fbx, "walk")?;
//! std::fs::write("walk.rbxm", rbxm)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The format the conversion reads and the way it fits keys are in
//! `docs/conversion.md`.
//!
//! [`keyframe_sequence_to_fbx`] goes the other way, onto the bones of a
//! [`Skeleton`] made of rigged Roblox models.
//!
//! The conversion knows nothing about the rig: each bone becomes a `Pose`
//! named after it, nested as the bones are, and each pose is the bone's local
//! transform against its own rest, `N_rest^-1 * N(t)`. The rest is the bones'
//! static `Lcl` values, which is the pose the scene was in when the file was
//! exported, so a file has to be exported on frame 0 with the skeleton at rest.
//! Frame 0 is never converted: the clip is frames 1 and on, up to the last key.
//!
//! Each animated bone's keys are fitted on their own to its pose at every
//! frame (see `fit`), and a keyframe is written at each frame some bone has a
//! key on, `Time` the nearest float32 to its time from frame 1. A bone is
//! posed only in its own keyframes. A bone with no animation curves isn't
//! animated, and neither is one whose curves leave it at its rest at every
//! frame, within `AT_REST` in `fit`: a bake gives such curves to a bone under
//! one that moves. Where an animated bone below a bone needs it in the chain,
//! the bone is an identity pose of weight 0, which Roblox skips, so that a
//! lower-priority animation shows through.
//!
//! The clip's settings are read from custom properties on a root bone or the
//! node above it (Blender's armature object):
//!
//! - `roblox_looped`: a bool, false when missing
//! - `roblox_priority`: an `AnimationPriority` name such as `"Action2"`, or its
//!   value, `Action` when missing
//! - `roblox_held`: bone names, comma-separated, none when missing. Each is an
//!   identity pose of weight 1 in every keyframe, whatever its curves, so it
//!   holds at rest over lower-priority animations.
//! - `roblox_nlerp`: a bool, which a file exported from a KeyframeSequence
//!   has: whether that sequence plays on Roblox's fast path, which blends two
//!   keys by nlerp. The clip is keyed for that path when true and for the
//!   normal path when false. A file without it, which has only its frames, is
//!   keyed for whichever path needs fewer poses.

use anyhow::{Context, bail};
use log::warn;
use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Content, Enum, Matrix3, Ref, Variant, Vector3},
};
use std::fmt;

mod cages;
mod cards;
mod compare;
mod curves;
mod encoding;
mod export;
mod face_rig;
mod facs;
mod fit;
mod generic;
mod geometry;
mod lights;
mod looks;
mod math;
mod mesh;
mod mesh_file;
mod model;
mod names;
mod native;
mod reader;
mod rig;
mod scene;
mod schema;
mod sequence;
mod shapes;
mod skins;
mod takes;
mod to_model;
mod tree;
mod unions;
mod writer;

pub use compare::{
    ANGLE_TOLERANCE, Comparison, Difference, Furthest, POSITION_TOLERANCE, SKIPPED,
    SKIPPED_PREFIXES, VALUE_TOLERANCE, compare_model_files, compare_models,
};
use fit::{Blend, Easing, Easings, Samples};
use math::{Mat3, Vec3};
use scene::{Interpolation, Scene, TICKS_PER_SECOND};
use std::collections::{BTreeMap, BTreeSet};
pub use tree::{
    AssetKey, AssetKind, AssetRequest, Assets, ExportOptions, MeshNode, Tree, TreeFile,
    UnresolvedRef, assets_needed, check_image, check_mesh, fbx_files_needed, fbx_mesh_nodes,
    fbx_to_tree, read_model_file, tree_to_fbx, tree_to_fbx_with,
};

/// The longest clip converted, an hour.
const MAX_SECONDS: f64 = 3600.0;

/// The most poses a clip is fitted to: its frames times its bones that are
/// animated or held. A pose takes about 200 bytes to fit and, if it's keyed,
/// about 1.5 KB to write, so a clip takes 2 GB at most.
const MAX_POSES: usize = 1_250_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Priority {
    Idle,
    Movement,
    Action,
    Action2,
    Action3,
    Action4,
    Core,
}

const PRIORITIES: &[(Priority, &str, u32)] = &[
    (Priority::Idle, "Idle", 0),
    (Priority::Movement, "Movement", 1),
    (Priority::Action, "Action", 2),
    (Priority::Action2, "Action2", 3),
    (Priority::Action3, "Action3", 4),
    (Priority::Action4, "Action4", 5),
    (Priority::Core, "Core", 1000),
];

impl Priority {
    fn from_name(name: &str) -> Option<Self> {
        PRIORITIES
            .iter()
            .find(|(_, n, _)| n.eq_ignore_ascii_case(name))
            .map(|(priority, _, _)| *priority)
    }

    fn from_value(value: i64) -> Option<Self> {
        PRIORITIES
            .iter()
            .find(|(_, _, v)| i64::from(*v) == value)
            .map(|(priority, _, _)| *priority)
    }

    fn value(self) -> u32 {
        PRIORITIES
            .iter()
            .find(|(priority, _, _)| *priority == self)
            .map(|(_, _, value)| *value)
            .unwrap()
    }

    fn name(self) -> &'static str {
        PRIORITIES
            .iter()
            .find(|(priority, _, _)| *priority == self)
            .map(|(_, name, _)| *name)
            .unwrap()
    }
}

/// A bone's pose against its rest.
#[derive(Debug, Clone, Copy)]
struct Pose {
    translation: Vec3,
    rotation: Mat3,
}

struct Clip {
    is_looped: bool,
    priority: Priority,
    names: Vec<String>,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
    /// The keyframes' times in seconds.
    times: Vec<f64>,
    /// Each bone's keys in order: the keyframe, the pose and its easing. A
    /// bone in `roblox_held` is the identity in every keyframe.
    keys: Vec<Vec<(usize, Pose, Easing)>>,
    /// The blend of the path the keys are for, which they are written for.
    blend: Blend,
    /// Each face control's keys, as `NumberPose`s in a `FaceControls` Folder
    /// under its bone's pose.
    faces: Vec<FaceKeys>,
}

/// A face control's keys in a clip: the keyframe, the value and its easing.
struct FaceKeys {
    /// The bone whose pose holds it.
    head: usize,
    name: String,
    keys: Vec<(usize, f64, Easing)>,
}

/// A face control of a take, read off its control bone: the bone whose pose
/// holds it, its name, and its value at each sample.
struct FaceChannel {
    head: usize,
    name: String,
    values: Vec<f64>,
}

/// What a take's face control bones give its clip: the face controls, and
/// the bones that stand for them, which are no poses.
#[derive(Default)]
struct Faces {
    channels: Vec<FaceChannel>,
    bones: Vec<usize>,
}

/// Why an FBX could not be converted. `{}` shows the outermost message, which
/// says what failed, and `{:#}` or [`source`](std::error::Error::source) give
/// the cause.
pub struct Error(anyhow::Error);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.chain().nth(1)
    }
}

/// Converts the FBX in `data` into a `.rbxm` holding one KeyframeSequence
/// named `name`. The same input always gives the same bytes.
pub fn fbx_to_keyframe_sequence(data: &[u8], name: &str) -> Result<Vec<u8>, Error> {
    let clip = read_clip(data).map_err(Error)?;
    write_keyframe_sequence(&clip, name).map_err(Error)
}

/// Converts the FBX in `data` as [`fbx_to_keyframe_sequence`] does, into a
/// `.rbxmx` instead.
pub fn fbx_to_keyframe_sequence_xml(data: &[u8], name: &str) -> Result<Vec<u8>, Error> {
    let rbxm = fbx_to_keyframe_sequence(data, name)?;
    rbxm_to_xml(&rbxm).map_err(Error)
}

/// The bones a KeyframeSequence is exported onto: the joints of one or more
/// rigged Roblox models, joined as a game joins them.
///
/// ```no_run
/// let mut skeleton = rbx_fbx::Skeleton::new();
/// skeleton.add_rig(&std::fs::read("rigs/R15.rbxmx")?, None)?;
/// skeleton.add_rig(&std::fs::read("watch.rbxm")?, Some("LeftLowerArm"))?;
/// let fbx = rbx_fbx::keyframe_sequence_to_fbx(&std::fs::read("prime.rbxmx")?, &skeleton)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// The first rig's roots are the skeleton's roots. Each later rig joins by
/// its root: a root named after a part the skeleton has is that part, and any
/// other is joined to a part by an attachment the two have of one name, as a
/// game joins an accessory, with the part named by `mount` or, without it, the
/// one part that has such an attachment. Welded parts that nothing hangs
/// from may share a name, as an avatar's accessories' `Handle`s do, and no
/// rig joins a part by a name that more than one part has.
#[derive(Debug, Clone, Default)]
pub struct Skeleton(rig::Skeleton);

impl Skeleton {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads the rig in a `.rbxm` or `.rbxmx` model file and joins it, on
    /// `mount` where given. A rig that can't be read or joined leaves the
    /// skeleton as it was.
    pub fn add_rig(&mut self, model: &[u8], mount: Option<&str>) -> Result<(), Error> {
        let rig = rig::read(model)
            .context("Failed to read the rig")
            .map_err(Error)?;
        self.0
            .add_rig(&rig, mount)
            .context("Failed to join the rig to the skeleton")
            .map_err(Error)
    }

    /// The bones' names, parents before children.
    pub fn bone_names(&self) -> impl Iterator<Item = &str> {
        self.0.bones.iter().map(|bone| bone.name.as_str())
    }
}

/// Exports the KeyframeSequence in `data`, a `.rbxm` or `.rbxmx`, as a binary
/// FBX animation of the skeleton's bones that converts back into the same
/// motion. The same input always gives the same bytes.
pub fn keyframe_sequence_to_fbx(data: &[u8], skeleton: &Skeleton) -> Result<Vec<u8>, Error> {
    let sequence = sequence::read(data)
        .context("Failed to read the KeyframeSequence")
        .map_err(Error)?;
    export::export(&sequence, &skeleton.0).map_err(Error)
}

/// A Roblox model built from an FBX of meshes, and of the armature and
/// empties that hold them, by [`fbx_to_model`].
///
/// ```no_run
/// let fbx = std::fs::read("watch.fbx")?;
/// let mut model = rbx_fbx::fbx_to_model(&fbx, "watch")?;
/// for index in 0..model.parts().len() {
///     let part = &model.parts()[index];
///     let path = format!("watch/{}.mesh", part.name);
///     std::fs::write(format!("content/{path}"), &part.mesh)?;
///     model.set_mesh_id(index, &format!("rbxasset://{path}"));
/// }
/// std::fs::write("watch.rbxm", model.to_rbxm()?)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Each mesh is a `MeshPart` named after it, at its place, its `Size` and
/// `InitialSize` the mesh's bounds; a bone that carries a mesh is a
/// `Motor6D` and a mesh that hangs from another a `Weld`, each named after
/// the part it moves; an empty is an `Attachment`; a custom property sets
/// the Roblox property it's named after, such as `CanCollide`, and is an
/// attribute otherwise. `docs/conversion.md` (Models) has the rules.
#[derive(Debug)]
pub struct Model {
    dom: WeakDom,
    root: Ref,
    parts: Vec<MeshPart>,
}

/// A `MeshPart` of a [`Model`] and the mesh it shows.
#[derive(Debug, Clone)]
pub struct MeshPart {
    /// The part's name, the mesh's in the FBX. No two parts share one.
    pub name: String,
    /// The part in [`Model::dom`].
    pub referent: Ref,
    /// The mesh as a Roblox `.mesh` file, version 2.00, centred on the part.
    pub mesh: Vec<u8>,
    /// The mesh's bounds in studs, which are the part's `Size` and
    /// `InitialSize`.
    pub size: [f32; 3],
}

impl Model {
    /// The instances, the `Model` under the tree's root.
    pub fn dom(&self) -> &WeakDom {
        &self.dom
    }

    /// The instances, to change what the conversion can't say, such as a
    /// property no custom property sets. Leave the parts in the tree: each
    /// [`MeshPart::referent`] has to stay one of its `MeshPart`s for
    /// [`Model::set_mesh_id`].
    pub fn dom_mut(&mut self) -> &mut WeakDom {
        &mut self.dom
    }

    /// The `Model` instance.
    pub fn root(&self) -> Ref {
        self.root
    }

    /// The parts, by name.
    pub fn parts(&self) -> &[MeshPart] {
        &self.parts
    }

    /// Sets the `MeshId` of the part at `index` in [`Model::parts`]: an
    /// `rbxasset://` path to its mesh file, or the `rbxassetid://` of its
    /// uploaded mesh. A part is written without one until it's set.
    ///
    /// # Panics
    ///
    /// When there is no part at `index`.
    pub fn set_mesh_id(&mut self, index: usize, id: &str) {
        let part = self
            .dom
            .get_by_ref_mut(self.parts[index].referent)
            .expect("a part of the model is in its tree");
        part.properties.insert(
            "MeshContent".into(),
            Variant::Content(Content::from_uri(id)),
        );
    }

    /// Sets the `InitialSize` of the part at `index`, the bounds of the mesh
    /// its `MeshId` names, which Roblox scales to the part's `Size`. A part
    /// starts at [`MeshPart::size`], the bounds of [`MeshPart::mesh`]; a mesh
    /// Roblox made from an upload of the FBX may have others, such as its
    /// size in the file's units, which its model's part gives.
    ///
    /// # Panics
    ///
    /// When there is no part at `index`.
    pub fn set_initial_size(&mut self, index: usize, size: [f32; 3]) {
        let part = self
            .dom
            .get_by_ref_mut(self.parts[index].referent)
            .expect("a part of the model is in its tree");
        part.properties.insert(
            "InitialSize".into(),
            Variant::Vector3(Vector3::new(size[0], size[1], size[2])),
        );
    }

    /// The model as a binary `.rbxm`. The same model always gives the same
    /// bytes.
    pub fn to_rbxm(&self) -> Result<Vec<u8>, Error> {
        model::write_binary(&self.dom, &[self.root])
            .context("Failed to write the model")
            .map_err(Error)
    }
}

/// Builds the Roblox model of the FBX in `data`, a `Model` named `name`, from
/// its meshes, armature and empties. The parts have no `MeshId` until
/// [`Model::set_mesh_id`] gives them one.
pub fn fbx_to_model(data: &[u8], name: &str) -> Result<Model, Error> {
    let built = to_model::build(data, name).map_err(Error)?;
    Ok(Model {
        dom: built.dom,
        root: built.root,
        parts: built
            .parts
            .into_iter()
            .map(|part| MeshPart {
                name: part.name,
                referent: part.referent,
                mesh: part.mesh,
                size: part.size,
            })
            .collect(),
    })
}

fn rbxm_to_xml(rbxm: &[u8]) -> anyhow::Result<Vec<u8>> {
    let dom = model::read(rbxm).context("Failed to read the converted KeyframeSequence")?;
    model::write_xml(&dom, dom.root().children())
        .context("Failed to write the KeyframeSequence as XML")
}

fn read_clip(data: &[u8]) -> anyhow::Result<Clip> {
    let nodes = reader::read(data).context("Failed to read the FBX")?;
    clip_from_scene(&scene::read(&nodes)?)
}

fn clip_from_scene(scene: &Scene) -> anyhow::Result<Clip> {
    clip_from_scene_with(scene, &Faces::default())
}

/// The clip of a scene whose bones `faces.bones` stand for the face controls
/// `faces.channels`, which are fitted with the poses and keyed as
/// `NumberPose`s.
fn clip_from_scene_with(scene: &Scene, faces: &Faces) -> anyhow::Result<Clip> {
    let sampler = Sampler::new(scene)?;
    let count = sampler.count;
    let bone_count = scene.bones.len();

    // A held bone's curves are ignored: they're float noise under a moving
    // parent.
    let animated: Vec<usize> = (0..bone_count)
        .filter(|bone| {
            scene.bones[*bone].is_animated()
                && !scene.held.contains(bone)
                && !faces.bones.contains(bone)
        })
        .collect();
    let poses = count.saturating_mul(animated.len() + scene.held.len() + faces.channels.len());
    if poses > MAX_POSES {
        bail!(
            "FBX's animation is {count} frames of {} bones, {poses} poses, and at most {MAX_POSES} \
             are converted; shorten it or lower its frame rate",
            animated.len() + scene.held.len() + faces.channels.len()
        );
    }
    // So are the curves of a bone they leave at its rest, which is then
    // keyed only if `roblox_held` names it.
    let (fitted_bones, samples): (Vec<usize>, Vec<Samples>) = animated
        .into_iter()
        .map(|bone| {
            let poses = (0..count).map(|sample| sampler.pose(bone, sample));
            (bone, Samples::new(poses))
        })
        .filter(|(_, samples)| !samples.is_at_rest())
        .unzip();
    // A face control is fitted as a translation along X by its value.
    let (fitted_faces, face_samples): (Vec<&FaceChannel>, Vec<Samples>) = faces
        .channels
        .iter()
        .map(|channel| {
            let poses = (0..count).map(|sample| Pose {
                translation: [channel.values.get(sample).copied().unwrap_or(0.0), 0.0, 0.0],
                rotation: math::IDENTITY,
            });
            (channel, Samples::new(poses))
        })
        .filter(|(_, samples)| !samples.is_at_rest())
        .unzip();
    if fitted_bones.is_empty() && scene.held.is_empty() && fitted_faces.is_empty() {
        bail!(
            "FBX's animation leaves every bone at its rest; name the bones to key there in \
             roblox_held"
        );
    }
    for (&bone, samples) in fitted_bones.iter().zip(&samples) {
        if !samples.is_finite() {
            bail!(
                "FBX moves {} farther than a float32 holds",
                scene.bones[bone].name
            );
        }
    }
    let named = scene.is_nlerp.map(|is_nlerp| {
        if is_nlerp {
            Blend::Nlerp
        } else {
            Blend::RotationVector
        }
    });
    let body_count = samples.len();
    let samples: Vec<Samples> = samples.into_iter().chain(face_samples).collect();
    let fitted = fit::fit(&samples, count, named);

    // A held bone is keyed in every keyframe.
    let keyframe_samples: BTreeSet<usize> = [0, count - 1]
        .into_iter()
        .chain(fitted.joints.iter().flatten().map(|key| key.0))
        .collect();
    let held_keys: Vec<Vec<fit::Key>> = scene
        .held
        .iter()
        .map(|_| {
            keyframe_samples
                .iter()
                .map(|&sample| (sample, Easings::ALL))
                .collect()
        })
        .collect();
    let easings = fit::pick_easings(&fitted, &held_keys, &samples);

    let index_of: BTreeMap<usize, usize> = keyframe_samples
        .iter()
        .enumerate()
        .map(|(index, &sample)| (sample, index))
        .collect();
    let mut keys = vec![Vec::new(); bone_count];
    let rest = Pose {
        translation: [0.0; 3],
        rotation: math::IDENTITY,
    };
    let (body_easings, after_body) = easings.split_at(body_count);
    let (face_easings, held_easings) = after_body.split_at(fitted_faces.len());
    let faces_keys = fitted_faces
        .iter()
        .zip(face_easings)
        .map(|(channel, face_keys)| FaceKeys {
            head: channel.head,
            name: channel.name.clone(),
            keys: face_keys
                .iter()
                .map(|&(sample, easing)| (index_of[&sample], channel.values[sample], easing))
                .collect(),
        })
        .collect();
    for (&bone, bone_keys) in fitted_bones
        .iter()
        .chain(&scene.held)
        .zip(body_easings.iter().chain(held_easings))
    {
        keys[bone] = bone_keys
            .iter()
            .map(|&(sample, easing)| {
                let pose = if scene.held.contains(&bone) {
                    rest
                } else {
                    sampler.pose(bone, sample)
                };
                (index_of[&sample], pose, easing)
            })
            .collect();
    }

    Ok(Clip {
        is_looped: scene.is_looped.unwrap_or(false),
        priority: scene.priority.unwrap_or(Priority::Action),
        names: scene.bones.iter().map(|bone| bone.name.clone()).collect(),
        children: scene
            .bones
            .iter()
            .map(|bone| bone.children.clone())
            .collect(),
        roots: (0..bone_count)
            .filter(|&index| scene.bones[index].parent.is_none())
            .collect(),
        times: keyframe_samples
            .iter()
            .map(|&sample| key_time(sample, scene.fps))
            .collect(),
        keys,
        blend: if fitted.is_fast_path {
            Blend::Nlerp
        } else {
            Blend::RotationVector
        },
        faces: faces_keys,
    })
}

fn local_matrix(bone: &scene::Bone, rotation: &Vec3) -> Mat3 {
    let rotation = math::euler(bone.rotation_order, rotation);
    match &bone.pre_post {
        Some((pre, post_inverse)) => math::mul(pre, &math::mul(&rotation, post_inverse)),
        None => rotation,
    }
}

/// Frame `frame`'s time in ticks.
fn frame_tick(frame: usize, fps: f64) -> i64 {
    (frame as f64 * TICKS_PER_SECOND / fps).round() as i64
}

/// The time in seconds of sample `index`, frame 1 being sample 0.
fn key_time(index: usize, fps: f64) -> f64 {
    index as f64 / fps
}

/// A scene's bones posed against their rests at the clip's samples: its
/// frames from frame 1, frame 0 being the rest.
struct Sampler<'a> {
    scene: &'a Scene,
    /// Each bone's rest translation, and its rest rotation inverted.
    rests: Vec<(Vec3, Mat3)>,
    /// How many samples the clip has, up to its last key.
    count: usize,
}

impl<'a> Sampler<'a> {
    fn new(scene: &'a Scene) -> anyhow::Result<Self> {
        let curves = || {
            scene
                .bones
                .iter()
                .flat_map(|bone| bone.translation.curves().chain(bone.rotation.curves()))
        };

        let end = curves()
            .map(|curve| *curve.times.last().unwrap())
            .max()
            .context("FBX has a skeleton but no animation")?;
        let last_frame = (end as f64 * scene.fps / TICKS_PER_SECOND).round();
        if last_frame < 1.0 {
            bail!("FBX has no keys after frame 0, which holds the rest");
        }
        if last_frame > MAX_SECONDS * scene.fps {
            bail!("FBX's animation runs past {MAX_SECONDS} seconds");
        }

        if curves().any(|curve| curve.interpolations.contains(&Interpolation::Cubic)) {
            warn!(
                "FBX has cubic keys, which are read as linear; bake the animation to keep its shape"
            );
        }

        Ok(Self {
            scene,
            rests: scene
                .bones
                .iter()
                .map(|bone| {
                    let rotation = local_matrix(bone, &bone.rotation.value);
                    (bone.translation.value, math::transpose(&rotation))
                })
                .collect(),
            count: last_frame as usize,
        })
    }

    /// A bone's pose at a sample.
    fn pose(&self, bone: usize, sample: usize) -> Pose {
        let tick = frame_tick(sample + 1, self.scene.fps) as f64;
        let (rest_translation, rest_inverse) = &self.rests[bone];
        let bone = &self.scene.bones[bone];
        let translation = bone.translation.sample(tick);
        let rotation = local_matrix(bone, &bone.rotation.sample(tick));
        Pose {
            translation: math::mul_vec(rest_inverse, &math::sub(&translation, rest_translation)),
            rotation: math::mul(rest_inverse, &rotation),
        }
    }
}

fn cframe(pose: &Pose, blend: Blend) -> CFrame {
    let [x, y, z] = pose.translation.map(|value| value as f32);
    let rotation = fit::written(&pose.rotation, blend);
    let row = |row: usize| {
        let [a, b, c] = rotation[row].map(|value| value as f32);
        Vector3::new(a, b, c)
    };

    CFrame::new(
        Vector3::new(x, y, z),
        Matrix3 {
            x: row(0),
            y: row(1),
            z: row(2),
        },
    )
}

/// The pose of `bone` and the poses below it in keyframe `keyframe`, or
/// `None` when none of them is keyed in it.
fn pose_builder(clip: &Clip, keyframe: usize, bone: usize) -> Option<InstanceBuilder> {
    let mut children: Vec<InstanceBuilder> = clip.children[bone]
        .iter()
        .filter_map(|&child| pose_builder(clip, keyframe, child))
        .collect();
    let numbers: Vec<InstanceBuilder> = clip
        .faces
        .iter()
        .filter(|face| face.head == bone)
        .filter_map(|face| {
            let index = face
                .keys
                .binary_search_by_key(&keyframe, |key| key.0)
                .ok()?;
            let (_, value, easing) = face.keys[index];
            let (style, direction) = easing.style_and_direction();
            Some(
                InstanceBuilder::new("NumberPose")
                    .with_name(face.name.as_str())
                    .with_property("Value", value)
                    .with_property("EasingStyle", Enum::from_u32(style))
                    .with_property("EasingDirection", Enum::from_u32(direction))
                    .with_property("Weight", 1.0f32),
            )
        })
        .collect();
    if !numbers.is_empty() {
        children.push(
            InstanceBuilder::new("Folder")
                .with_name(sequence::FACE_CONTROLS)
                .with_children(numbers),
        );
    }
    let keys = &clip.keys[bone];
    let key = keys
        .binary_search_by_key(&keyframe, |key| key.0)
        .ok()
        .map(|index| &keys[index]);
    let (cframe, weight, easing) = match key {
        Some((_, pose, easing)) => (cframe(pose, clip.blend), 1.0f32, *easing),
        // A pose that only carries the ones below it is skipped by its
        // weight of 0.
        None if !children.is_empty() => (CFrame::identity(), 0.0, Easing::Linear),
        None => return None,
    };
    let (style, direction) = easing.style_and_direction();

    Some(
        InstanceBuilder::new("Pose")
            .with_name(clip.names[bone].as_str())
            .with_property("CFrame", cframe)
            .with_property("EasingStyle", Enum::from_u32(style))
            .with_property("EasingDirection", Enum::from_u32(direction))
            .with_property("Weight", weight)
            .with_children(children),
    )
}

fn write_keyframe_sequence(clip: &Clip, name: &str) -> anyhow::Result<Vec<u8>> {
    let sequence = InstanceBuilder::new("KeyframeSequence")
        .with_name(name)
        .with_property("Loop", clip.is_looped)
        .with_property("Priority", Enum::from_u32(clip.priority.value()))
        .with_children(clip.times.iter().enumerate().map(|(keyframe, time)| {
            InstanceBuilder::new("Keyframe")
                .with_name("Keyframe")
                .with_property("Time", *time as f32)
                .with_children(
                    clip.roots
                        .iter()
                        .filter_map(|&root| pose_builder(clip, keyframe, root)),
                )
        }));

    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let sequence = dom.insert(dom.root_ref(), sequence);

    model::write_binary(&dom, &[sequence]).context("Failed to write the KeyframeSequence")
}

#[cfg(test)]
mod animation_constraints_tests;
#[cfg(test)]
mod assets_tests;
#[cfg(test)]
mod cages_tests;
#[cfg(test)]
mod classes_tests;
#[cfg(test)]
mod curve_animation_tests;
#[cfg(test)]
mod curves_tests;
#[cfg(test)]
mod encoding_tests;
#[cfg(test)]
mod face_rig_tests;
#[cfg(test)]
mod face_tests;
#[cfg(test)]
mod far_tests;
#[cfg(test)]
mod generated_tests;
#[cfg(test)]
mod lights_tests;
#[cfg(test)]
mod looks_tests;
#[cfg(test)]
mod mesh_file_tests;
#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod parts_tests;
#[cfg(test)]
mod skins_tests;
#[cfg(test)]
mod takes_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod to_fbx_tests;
#[cfg(test)]
mod tree_tests;
#[cfg(test)]
mod unions_tests;
