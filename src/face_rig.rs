//! A dynamic head's face rig (`docs/mapping.md`, The face, As built (slice
//! 11)): its mesh file's FACS data as a take on the face bones of its skin,
//! frame 0 neutral and one FACS pose a frame after it, and the head's mesh
//! node's `Frame<N>` (`Frame0` `Neutral`) and `RootFaceJoint`, as Roblox's
//! importer reads a head.
//! The take is read back in `takes::face_rig`.

use super::{
    encoding::{self, Custom},
    facs::{self, Facs},
    math::{self, Frame, Mat3, Vec3},
    mesh_file,
    native::{self, Layout},
};
use log::warn;
use std::collections::{HashMap, HashSet};

/// The custom property of a head's mesh that holds its file's FACS data, in
/// base64, as a 5.00 file's section has it.
pub const DATA: &str = "roblox_facs_data";
/// The custom property of a head's mesh that holds the scale of its file's
/// vertices on the part, `"sx sy sz"`, which a new file's moves take, rig
/// or no rig.
pub const SCALE: &str = "roblox_facs_scale";
/// The custom property of a head's mesh that names its face rig: items of
/// its take's name, its root face joint's and the scale of its file's
/// vertices on the part; then each face bone's name in the FBX.
pub const RIG: &str = "roblox_face_rig";
/// The face map Roblox's importer reads on a head's mesh: the root face
/// joint, and each frame's pose.
pub const ROOT_FACE_JOINT: &str = "RootFaceJoint";

/// The pose `Frame0` names: Studio's 3D Importer wants a frame of it ("No
/// frame was set to \"Neutral\" in animation.").
pub const NEUTRAL: &str = "Neutral";

/// The frame rate of a file whose only take is a face rig's.
pub const RATE: u32 = 30;

/// The name of the custom property of a frame's pose.
pub fn frame_property(frame: usize) -> String {
    format!("Frame{frame}")
}

/// Whether a custom property's name is one of a head's face map.
pub fn is_face_map(name: &str) -> bool {
    name == ROOT_FACE_JOINT
        || name
            .strip_prefix("Frame")
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// A head's face rig as the writer writes it.
pub struct RigOut {
    /// The head's node.
    pub part: usize,
    pub take: String,
    pub facs: Facs,
    /// Each face bone, in the data's order: its node and its frame at bind
    /// in the part's space.
    pub bones: Vec<(usize, Frame)>,
    /// The scale of the file's vertices on the part, along each of its axes.
    pub scale: Vec3,
    pub root: Option<String>,
}

/// A move in the file's units, in a bone's own axes, as the part has it:
/// in the bone's axes again after its axes in the part's space take it to
/// the part's scale.
pub fn scaled(move_in_file: &Vec3, rotation: &Mat3, scale: &Vec3) -> Vec3 {
    let in_part = math::mul_vec(rotation, move_in_file);
    let scaled: Vec3 = [0, 1, 2].map(|axis| in_part[axis] * scale[axis]);
    math::mul_vec(&math::transpose(rotation), &scaled)
}

/// `scaled` undone.
pub fn unscaled(move_in_part: &Vec3, rotation: &Mat3, scale: &Vec3) -> Vec3 {
    let in_part = math::mul_vec(rotation, move_in_part);
    let unscaled: Vec3 = [0, 1, 2].map(|axis| in_part[axis] / scale[axis]);
    math::mul_vec(&math::transpose(rotation), &unscaled)
}

/// Whether a scale is one, within the float32 noise of a part's `Size`
/// over its file's extent: a move needs no scaling.
pub fn is_unscaled(scale: &Vec3) -> bool {
    scale.iter().all(|&axis| (axis - 1.0).abs() <= 1e-6)
}

/// The face rigs of the skins whose files have FACS data that reads, each
/// take named after its head, apart from `taken`, the takes' names.
pub fn plan(
    layout: &Layout,
    skinned: &HashMap<usize, mesh_file::Mesh>,
    sizes: &dyn Fn(usize) -> [f32; 3],
    node_names: &[String],
    taken: &[String],
) -> Vec<RigOut> {
    let mut names: HashSet<String> = taken.iter().cloned().collect();
    let mut rigs = Vec::new();
    for skin in &layout.skins {
        let file = &skinned[&skin.part];
        let head = &node_names[skin.part];
        let Some(facs) = &file.facs else {
            if let Some(error) = &file.facs_error {
                warn!(
                    "{head}'s FACS data doesn't read, so it has no face rig; its data is kept \
                     while its mesh is unchanged: {error}"
                );
            }
            continue;
        };
        let file_skin = file
            .skin
            .as_ref()
            .expect("a skinned part's file has its skin");
        if facs.pose_count() == 0 {
            warn!(
                "{head}'s FACS data has no pose, so it has no face rig; its data is kept, in a \
                 new mesh file too"
            );
            continue;
        }
        let bone_at = |name: &str| file_skin.bones.iter().position(|bone| bone.name == name);
        let missing: Vec<&str> = facs
            .bones
            .iter()
            .filter(|name| bone_at(name).is_none())
            .map(String::as_str)
            .collect();
        if !missing.is_empty() {
            warn!(
                "{head}'s FACS data moves {}, which its skin has no bone of, so it has no face \
                 rig; its data is kept, in a new mesh file too",
                missing.join(", ")
            );
            continue;
        }
        let bones: Vec<(usize, Frame)> = facs
            .bones
            .iter()
            .map(|name| {
                let at = bone_at(name).unwrap();
                (skin.bones[at], skin.records[at])
            })
            .collect();
        // The root face joint: the bone above every face bone, nearest them,
        // that is no face bone.
        let is_face = |at: usize| facs.bones.contains(&file_skin.bones[at].name);
        let roots: HashSet<Option<u16>> = facs
            .bones
            .iter()
            .map(|name| {
                let mut at = bone_at(name).map(|at| at as u16);
                let mut depth = 0;
                while let Some(found) = at
                    && is_face(usize::from(found))
                    && depth <= file_skin.bones.len()
                {
                    at = file_skin.bones[usize::from(found)].parent;
                    depth += 1;
                }
                at
            })
            .collect();
        let root = match roots.into_iter().collect::<Vec<_>>()[..] {
            [Some(root)] => Some(file_skin.bones[usize::from(root)].name.clone()),
            _ => {
                warn!(
                    "{head}'s face bones hang from no one bone, so its face map names no \
                     RootFaceJoint"
                );
                None
            }
        };
        let mut take = super::takes::escape(head);
        if names.contains(&take) {
            take.push_str(&format!("#{}", skin.part + 1));
        }
        names.insert(take.clone());
        rigs.push(RigOut {
            part: skin.part,
            take,
            facs: facs.clone(),
            bones,
            scale: native::file_space(file, sizes(skin.part)).scale,
            root,
        });
    }
    rigs
}

impl RigOut {
    /// The custom properties of the head's mesh: the rig, and its face map.
    pub fn customs(&self, node_names: &[String]) -> Vec<(String, Custom)> {
        let mut items = vec![vec![
            self.take.clone(),
            self.root.clone().unwrap_or_default(),
            self.scale.map(|axis| axis.to_string()).join(" "),
        ]];
        items.extend(
            self.bones
                .iter()
                .map(|&(node, _)| vec![node_names[node].clone()]),
        );
        let mut customs = vec![(RIG.to_owned(), Custom::Text(encoding::write_items(items)))];
        if let Some(root) = &self.root {
            customs.push((ROOT_FACE_JOINT.to_owned(), Custom::Text(root.clone())));
        }
        customs.push((frame_property(0), Custom::Text(NEUTRAL.to_owned())));
        for pose in 0..self.facs.pose_count() {
            customs.push((
                frame_property(pose + 1),
                Custom::Text(self.facs.pose_name(pose)),
            ));
        }
        customs
    }

    /// A face bone's place on its parent at each frame of the take: its
    /// rest `rest` at frame 0, then at each pose's frame its rest moved and
    /// turned as the pose's frame shows it.
    pub fn channels(&self, bone: usize, rest: &Frame) -> [Vec<Vec3>; 2] {
        let (_, bind) = self.bones[bone];
        let mut translations = vec![rest.position];
        let mut rotations = vec![math::euler_xyz(&rest.rotation, None)];
        for pose in 0..self.facs.pose_count() {
            let [moved, turned] = self.facs.shown_at(bone, pose);
            let local = rest.mul(&Frame {
                rotation: facs::turn(&turned),
                position: scaled(&moved, &bind.rotation, &self.scale),
            });
            translations.push(local.position);
            rotations.push(math::euler_xyz(&local.rotation, rotations.last()));
        }
        [translations, rotations]
    }
}

/// A scale as `SCALE` holds it.
pub fn scale_text(scale: &Vec3) -> Custom {
    Custom::Text(scale.map(|axis| axis.to_string()).join(" "))
}

/// A scale `SCALE` holds.
pub fn read_scale(text: &str) -> Option<Vec3> {
    let scale: Vec<f64> = text
        .split(' ')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    scale.try_into().ok()
}

/// The head's FACS data as `DATA` holds it.
pub fn data(facs: &Facs) -> Custom {
    Custom::Text(base64::encode(facs::write(facs)))
}
