//! Reads the joints of a rigged Roblox model, and joins rigs into the
//! skeleton an FBX is built on.
//!
//! A joint is a Motor6D (or a Motor), an AnimationConstraint or a Bone: the
//! part it moves hangs from the part it is joined to, at C0 on that part and
//! C1 on its own. An AnimationConstraint's C0 and C1 are the CFrames of its
//! `Attachment0` and `Attachment1`, and a Bone's C0 is its CFrame and its C1
//! none. Parts that a Weld (or any other legacy joint that holds its parts), a
//! WeldConstraint or a RigidConstraint holds together move as one, so a welded
//! part is no joint and gets no bone: a joint that hangs from it has its bone
//! under the bone of the part the welds hold it to.

use super::{
    math::{Frame, Mat3},
    model,
};
use anyhow::{Context, bail};
use rbx_dom_weak::{Instance, WeakDom, types::Ref};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The turn from Roblox's space, Y up, to Blender's, Z up: half a turn about
/// Y and then a quarter turn about X, so that Blender's `(x, y, z)` is
/// Roblox's `(-x, z, y)`, as `to-model` and the tree's export have it. A root
/// bone's rest in the armature is its joint's frame turned by it, so that the
/// FBX imports into Blender with its armature upright and facing Blender's
/// front, as a model does (`docs/mapping.md`, Changes to the rules today).
pub const ROBLOX_TO_BLENDER: Mat3 = [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]];

/// `child` hangs from `parent`, by a joint or held to it by a weld.
#[derive(Clone, Copy)]
struct Link {
    child: Ref,
    parent: Ref,
    c0: Frame,
    c1: Frame,
    is_weld: bool,
}

/// One joint or weld of a rig, parents before children.
#[derive(Debug, Clone)]
pub struct RigLink {
    pub name: String,
    /// The part it hangs from, `None` for a root.
    pub parent: Option<String>,
    /// The part's CFrame in the model, or a Bone's frame there.
    pub part: Frame,
    pub c0: Frame,
    pub c1: Frame,
    pub is_weld: bool,
}

/// A rig's joints and welds, parents before children, and each part's
/// attachments by name, in the order the model has them.
#[derive(Debug, Clone)]
pub struct Rig {
    pub links: Vec<RigLink>,
    pub attachments: BTreeMap<String, Vec<(String, Frame)>>,
}

struct Reader<'a> {
    dom: &'a WeakDom,
    links: HashMap<Ref, Link>,
    below: HashMap<Ref, Vec<Link>>,
    joined: Vec<Link>,
    /// The parts and Bones a joint hangs from, in the file's order.
    parents: Vec<Ref>,
    welded: HashMap<Ref, Vec<Link>>,
    primary_parts: HashSet<Ref>,
    anchors: HashMap<Ref, Ref>,
}

impl<'a> Reader<'a> {
    fn get(&self, referent: Ref) -> &'a Instance {
        self.dom.get_by_ref(referent).unwrap()
    }

    fn hang(&mut self, link: Link) {
        self.links.insert(link.child, link);
        self.below.entry(link.parent).or_default().push(link);
    }

    fn join(&mut self, child: Ref, parent: Ref, c0: Frame, c1: Frame) -> anyhow::Result<()> {
        if self.links.contains_key(&child) {
            bail!("{} hangs from two joints", self.get(child).name);
        }
        if !self.below.contains_key(&parent) {
            self.parents.push(parent);
        }
        let link = Link {
            child,
            parent,
            c0,
            c1,
            is_weld: false,
        };
        self.joined.push(link);
        self.hang(link);
        Ok(())
    }

    /// A weld holds either part to the other, so it's kept both ways until
    /// the joints say which hangs.
    fn weld(&mut self, first: Ref, second: Ref, c0: Frame, c1: Frame) {
        let link = |child, parent, c0, c1| Link {
            child,
            parent,
            c0,
            c1,
            is_weld: true,
        };
        self.welded
            .entry(first)
            .or_default()
            .push(link(second, first, c0, c1));
        self.welded
            .entry(second)
            .or_default()
            .push(link(first, second, c1, c0));
    }

    /// A constraint between two attachments as the link that hangs
    /// `Attachment1`'s part from `Attachment0`'s, or `None` when it lacks one
    /// or one isn't in a part.
    fn between(&self, constraint: &Instance, is_weld: bool) -> anyhow::Result<Option<Link>> {
        let attachment =
            |name| model::referent(constraint, name).and_then(|r| self.dom.get_by_ref(r));
        let (Some(from), Some(to)) = (attachment("Attachment0"), attachment("Attachment1")) else {
            return Ok(None);
        };
        let (parent, child) = (from.parent(), to.parent());
        let is_part = |referent: Ref| {
            self.dom
                .get_by_ref(referent)
                .is_some_and(|instance| model::is_a(instance, "BasePart"))
        };
        if !is_part(parent) || !is_part(child) {
            return Ok(None);
        }
        Ok(Some(Link {
            child,
            parent,
            c0: model::frame(from, "CFrame")?,
            c1: model::frame(to, "CFrame")?,
            is_weld,
        }))
    }

    fn read(&mut self, referent: Ref) -> anyhow::Result<()> {
        let instance = self.get(referent);
        let parts = || {
            (
                model::referent(instance, "Part0"),
                model::referent(instance, "Part1"),
            )
        };
        if model::is_a(instance, "Motor") {
            let (Some(part0), Some(part1)) = parts() else {
                bail!("The {} {} is missing a part", instance.class, instance.name);
            };
            self.join(
                part1,
                part0,
                model::frame(instance, "C0")?,
                model::frame(instance, "C1")?,
            )?;
        } else if model::is_a(instance, "AnimationConstraint") {
            let link = self.between(instance, false)?.with_context(|| {
                format!(
                    "The AnimationConstraint {} is missing an attachment in a part",
                    instance.name
                )
            })?;
            self.join(link.child, link.parent, link.c0, link.c1)?;
        } else if model::is_a(instance, "Bone") {
            let parent = self.dom.get_by_ref(instance.parent());
            if !parent.is_some_and(|parent| {
                model::is_a(parent, "Bone") || model::is_a(parent, "BasePart")
            }) {
                bail!("The Bone {} is in no part or Bone", instance.name);
            }
            self.join(
                referent,
                instance.parent(),
                model::frame(instance, "CFrame")?,
                Frame::IDENTITY,
            )?;
        } else if model::is_a(instance, "JointInstance") {
            if let (Some(part0), Some(part1)) = parts() {
                self.weld(
                    part0,
                    part1,
                    model::frame(instance, "C0")?,
                    model::frame(instance, "C1")?,
                );
            }
        } else if model::is_a(instance, "WeldConstraint") {
            if let (Some(part0), Some(part1)) = parts() {
                let offset = model::frame(self.get(part0), "CFrame")?
                    .inverse()
                    .mul(&model::frame(self.get(part1), "CFrame")?);
                self.weld(part0, part1, offset, Frame::IDENTITY);
            }
        } else if model::is_a(instance, "RigidConstraint") {
            if let Some(link) = self.between(instance, true)? {
                self.weld(link.parent, link.child, link.c0, link.c1);
            }
        } else if model::is_a(instance, "Model")
            && let Some(primary) = model::referent(instance, "PrimaryPart")
        {
            self.primary_parts.insert(primary);
        }
        for &child in instance.children() {
            self.read(child)?;
        }
        Ok(())
    }

    /// The links that hang every part welds hold together with `start`, the
    /// nearest first, each from one nearer.
    fn welded_to(&self, start: Ref) -> Vec<Link> {
        let mut found = Vec::new();
        let mut reached = HashSet::from([start]);
        let mut parts = vec![start];
        let mut index = 0;
        while index < parts.len() {
            for link in self.welded.get(&parts[index]).into_iter().flatten() {
                if reached.insert(link.child) {
                    parts.push(link.child);
                    found.push(*link);
                }
            }
            index += 1;
        }
        found
    }

    fn hang_welded(&mut self, anchor: Ref) -> anyhow::Result<()> {
        self.anchors.insert(anchor, anchor);
        for link in self.welded_to(anchor) {
            if self.links.contains_key(&link.child) {
                bail!(
                    "{} and {} are welded together and each hangs from a joint",
                    self.get(link.child).name,
                    self.get(anchor).name
                );
            }
            self.anchors.insert(link.child, anchor);
            self.hang(link);
        }
        Ok(())
    }
}

/// Reads the rig a model file holds.
pub fn read(data: &[u8]) -> anyhow::Result<Rig> {
    let dom = model::read(data)?;
    from_dom(&dom)
}

pub fn from_dom(dom: &WeakDom) -> anyhow::Result<Rig> {
    let mut reader = Reader {
        dom,
        links: HashMap::new(),
        below: HashMap::new(),
        joined: Vec::new(),
        parents: Vec::new(),
        welded: HashMap::new(),
        primary_parts: HashSet::new(),
        anchors: HashMap::new(),
    };
    for &top in dom.root().children() {
        reader.read(top)?;
    }
    if reader.joined.is_empty() {
        bail!(
            "The model has no Motor6D, Motor, AnimationConstraint or Bone: it isn't a rigged model"
        );
    }

    let joined = reader.joined.clone();
    for link in &joined {
        reader.hang_welded(link.child)?;
    }
    for link in &joined {
        if reader.anchors.get(&link.parent) == Some(&link.child) {
            bail!(
                "{} hangs by a joint from {}, which it is welded to",
                reader.get(link.child).name,
                reader.get(link.parent).name
            );
        }
    }

    let mut roots = Vec::new();
    for parent in reader.parents.clone() {
        if reader.anchors.contains_key(&parent) {
            continue;
        }
        let root = reader
            .welded_to(parent)
            .iter()
            .map(|link| link.child)
            .find(|part| reader.primary_parts.contains(part))
            .unwrap_or(parent);
        reader.hang_welded(root)?;
        roots.push(root);
    }

    let mut rig = Rig {
        links: Vec::new(),
        attachments: BTreeMap::new(),
    };
    let mut added = HashSet::new();
    // the names only one part may have, and why
    let mut alone: Vec<(String, &str)> = Vec::new();
    let mut named: HashMap<String, usize> = HashMap::new();
    let mut to_visit: Vec<(Ref, Frame, Option<Link>)> = Vec::new();
    for &root in roots.iter().rev() {
        to_visit.push((root, model::frame(reader.get(root), "CFrame")?, None));
    }
    while let Some((referent, frame, link)) = to_visit.pop() {
        let instance = reader.get(referent);
        let name = instance.name.clone();
        let is_weld = link.is_some_and(|link| link.is_weld);
        added.insert(referent);
        *named.entry(name.clone()).or_default() += 1;
        if !is_weld {
            alone.push((name.clone(), "a pose finds its joint by name"));
        } else if reader.below.contains_key(&referent) {
            alone.push((name.clone(), "others hang from one of them"));
        }
        rig.links.push(RigLink {
            name: name.clone(),
            parent: link.map(|link| reader.get(link.parent).name.clone()),
            part: frame,
            c0: link.map_or(Frame::IDENTITY, |link| link.c0),
            c1: link.map_or(Frame::IDENTITY, |link| link.c1),
            is_weld,
        });
        let attachments = rig.attachments.entry(name).or_default();
        for &child in instance.children() {
            let child = reader.get(child);
            if model::is_a(child, "Attachment") && !model::is_a(child, "Bone") {
                attachments.push((child.name.clone(), model::frame(child, "CFrame")?));
            }
        }
        let hung = reader.below.get(&referent).cloned().unwrap_or_default();
        for link in hung.into_iter().rev() {
            let child = reader.get(link.child);
            let child_frame = if model::is_a(child, "BasePart") {
                model::frame(child, "CFrame")?
            } else {
                frame.mul(&link.c0)
            };
            to_visit.push((link.child, child_frame, Some(link)));
        }
    }
    if let Some(link) = joined.iter().find(|link| !added.contains(&link.child)) {
        bail!(
            "{} hangs from no root: its joints go round in a circle",
            reader.get(link.child).name
        );
    }
    for (name, reason) in alone {
        let count = named[&name];
        if count > 1 {
            bail!("{count} parts are named {name}, and {reason}");
        }
    }
    Ok(rig)
}

/// A bone of the skeleton: its joint's frame in the space of the rigs, Y up.
#[derive(Debug, Clone)]
pub struct SkeletonBone {
    pub name: String,
    pub parent: Option<usize>,
    pub frame: Frame,
    /// The rig it is a joint of, by the order the rigs were added.
    pub rig: usize,
}

/// A part of the skeleton: where it is, the bone it moves with, and its
/// attachments.
#[derive(Debug, Clone)]
struct Part {
    frame: Frame,
    bone: usize,
    attachments: Vec<(String, Frame)>,
}

/// The bones an FBX is built on: the joints of one or more rigged models,
/// joined as the game joins them.
///
/// The first rig's roots are the skeleton's roots, at their parts' CFrames.
/// Each joint is at the frame of the part it hangs from times its C0, and the
/// part it moves at that times the inverse of its C1, so a skeleton is at the
/// rest Roblox poses the rig at whatever the parts' saved CFrames. Each later
/// rig joins the skeleton by its root:
///
/// - a root named after a part the skeleton has is that part, and the rig's
///   joints hang from it, as a second pair of arms on a torso;
/// - any other root is joined to a part by an attachment, as the game joins
///   an accessory or a watch: a joint whose C0 is the part's attachment and
///   whose C1 is the root's attachment of the same name. The part is the one
///   named as the rig's mount, or else the one part with an attachment named
///   after one of the root's; the root's attachments are tried in order.
///
/// A welded part that nothing hangs from may share its name with another
/// part, as an avatar's accessories' Handles do. No rig joins a part by a
/// name that more than one part has.
#[derive(Debug, Clone, Default)]
pub struct Skeleton {
    pub bones: Vec<SkeletonBone>,
    /// Each rig's parent: the rig of the part it joins, `None` for the first.
    pub rig_parents: Vec<Option<usize>>,
    parts: BTreeMap<String, Part>,
    /// The names more than one part has, and how many have each.
    shared_names: BTreeMap<String, usize>,
}

impl Skeleton {
    pub fn bone(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|bone| bone.name == name)
    }

    /// A bone's rest against its parent bone, or for a root against the
    /// armature: its joint's frame turned into Blender's space.
    pub fn rest(&self, bone: usize) -> Frame {
        let frame = &self.bones[bone].frame;
        match self.bones[bone].parent {
            Some(parent) => self.bones[parent].frame.inverse().mul(frame),
            None => Frame {
                rotation: ROBLOX_TO_BLENDER,
                position: [0.0; 3],
            }
            .mul(frame),
        }
    }

    fn add_bone(
        &mut self,
        name: &str,
        parent: Option<usize>,
        frame: Frame,
    ) -> anyhow::Result<usize> {
        if self.parts.contains_key(name) || self.bone(name).is_some() {
            bail!("The skeleton has {name} already");
        }
        self.bones.push(SkeletonBone {
            name: name.to_owned(),
            parent,
            frame,
            rig: self.rig_parents.len() - 1,
        });
        Ok(self.bones.len() - 1)
    }

    /// Fails where more than one part is named `part`, so `root` can't tell
    /// which it joins.
    fn check_unique(&self, part: &str, root: &str) -> anyhow::Result<()> {
        if let Some(count) = self.shared_names.get(part) {
            bail!("{count} parts are named {part}, so {root} can't tell which to join");
        }
        Ok(())
    }

    /// The part a root joins by attachment, and the attachment on each side.
    fn mount(
        &self,
        root: &str,
        attachments: &[(String, Frame)],
        mount: Option<&str>,
    ) -> anyhow::Result<(String, Frame, Frame)> {
        let matching = |part: &Part| {
            attachments.iter().find_map(|(name, on_root)| {
                part.attachments
                    .iter()
                    .find(|(other, _)| other == name)
                    .map(|(_, on_part)| (*on_part, *on_root))
            })
        };
        if let Some(mount) = mount {
            self.check_unique(mount, root)?;
            let part = self.parts.get(mount).with_context(|| {
                format!("The skeleton has no part named {mount} to mount {root} on")
            })?;
            let (on_part, on_root) = matching(part).with_context(|| {
                format!("{root} has no attachment named after one of {mount}'s")
            })?;
            return Ok((mount.to_owned(), on_part, on_root));
        }
        let found: Vec<(&String, (Frame, Frame))> = self
            .parts
            .iter()
            .filter_map(|(name, part)| Some((name, matching(part)?)))
            .collect();
        for (name, _) in &found {
            self.check_unique(name, root)?;
        }
        match found.as_slice() {
            [(name, (on_part, on_root))] => Ok(((*name).clone(), *on_part, *on_root)),
            [] => bail!(
                "{root} is named after no part of the skeleton and has no attachment named after \
                 one of a part's, so it joins nothing"
            ),
            several => {
                let names: Vec<&str> = several.iter().map(|(name, _)| name.as_str()).collect();
                bail!(
                    "{root} can join {} by an attachment; name the one to mount it on",
                    names.join(", ")
                )
            }
        }
    }

    /// Joins a rig to the skeleton, the first one as its roots, the others
    /// by their roots, on `mount` where given.
    pub fn add_rig(&mut self, rig: &Rig, mount: Option<&str>) -> anyhow::Result<()> {
        let is_first = self.bones.is_empty();
        if is_first && mount.is_some() {
            bail!("The first rig is the skeleton's root, so it mounts on nothing");
        }
        let mut skeleton = self.clone();
        skeleton.rig_parents.push(None);
        let rig_index = skeleton.rig_parents.len() - 1;
        let join_rig = |skeleton: &mut Skeleton, part: &str| {
            let rig = skeleton.bones[skeleton.parts[part].bone].rig;
            skeleton.rig_parents[rig_index].get_or_insert(rig);
        };
        let hung_from: HashSet<&str> = rig
            .links
            .iter()
            .filter_map(|link| link.parent.as_deref())
            .collect();
        for link in &rig.links {
            let attachments = rig.attachments.get(&link.name).cloned().unwrap_or_default();
            let Some(parent) = &link.parent else {
                if !is_first && skeleton.parts.contains_key(&link.name) {
                    skeleton.check_unique(&link.name, &link.name)?;
                    join_rig(&mut skeleton, &link.name);
                    if let Some(part) = skeleton.parts.get_mut(&link.name) {
                        part.attachments.extend(attachments);
                    }
                    continue;
                }
                let (frame, parent) = if is_first {
                    (link.part, None)
                } else {
                    let (part, on_part, on_root) =
                        skeleton.mount(&link.name, &attachments, mount)?;
                    join_rig(&mut skeleton, &part);
                    let part = &skeleton.parts[&part];
                    let joint = part.frame.mul(&on_part);
                    let frame = joint.mul(&on_root.inverse());
                    let bone = skeleton.add_bone(&link.name, Some(part.bone), joint)?;
                    skeleton.parts.insert(
                        link.name.clone(),
                        Part {
                            frame,
                            bone,
                            attachments,
                        },
                    );
                    continue;
                };
                let bone = skeleton.add_bone(&link.name, parent, frame)?;
                skeleton.parts.insert(
                    link.name.clone(),
                    Part {
                        frame,
                        bone,
                        attachments,
                    },
                );
                continue;
            };
            let above = &skeleton.parts[parent];
            let joint = above.frame.mul(&link.c0);
            let frame = joint.mul(&link.c1.inverse());
            let bone = if link.is_weld {
                if skeleton.parts.contains_key(&link.name) || skeleton.bone(&link.name).is_some() {
                    // A welded part nothing hangs from moves no bone, so it
                    // may share a name, which no rig can then join by.
                    if hung_from.contains(link.name.as_str()) {
                        bail!("The skeleton has {} already", link.name);
                    }
                    *skeleton.shared_names.entry(link.name.clone()).or_insert(1) += 1;
                    // Kept so that a rig that would join by one of them is
                    // told the name is shared.
                    if let Some(part) = skeleton.parts.get_mut(&link.name) {
                        part.attachments.extend(attachments);
                    }
                    continue;
                }
                above.bone
            } else {
                let above_bone = above.bone;
                skeleton.add_bone(&link.name, Some(above_bone), joint)?
            };
            skeleton.parts.insert(
                link.name.clone(),
                Part {
                    frame,
                    bone,
                    attachments,
                },
            );
        }
        *self = skeleton;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbx_dom_weak::{
        InstanceBuilder,
        types::{CFrame, Matrix3, Vector3},
    };

    fn at(x: f32, y: f32, z: f32) -> CFrame {
        CFrame::new(Vector3::new(x, y, z), Matrix3::identity())
    }

    fn r15() -> Skeleton {
        let mut skeleton = Skeleton::default();
        skeleton
            .add_rig(&read(include_bytes!("../rigs/R15.rbxmx")).unwrap(), None)
            .unwrap();
        skeleton
    }

    fn parent_name(skeleton: &Skeleton, name: &str) -> Option<String> {
        let bone = skeleton.bone(name)?;
        skeleton.bones[bone]
            .parent
            .map(|parent| skeleton.bones[parent].name.clone())
    }

    /// A watch: a device that holds the wrist's attachment, a dial jointed to
    /// it and a strap welded to it.
    fn watch() -> Rig {
        let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
        let model = dom.insert(
            dom.root_ref(),
            InstanceBuilder::new("Model").with_name("Watch"),
        );
        let device = dom.insert(
            model,
            InstanceBuilder::new("MeshPart")
                .with_name("WristDevice")
                .with_property("CFrame", at(0.0, 10.0, 0.0)),
        );
        dom.insert(
            device,
            InstanceBuilder::new("Attachment")
                .with_name("LeftWristRigAttachment")
                .with_property("CFrame", at(0.0, 0.25, 0.0)),
        );
        let dial = dom.insert(
            model,
            InstanceBuilder::new("MeshPart")
                .with_name("WristDial")
                .with_property("CFrame", at(0.0, 10.5, 0.0)),
        );
        let strap = dom.insert(
            model,
            InstanceBuilder::new("MeshPart")
                .with_name("Strap")
                .with_property("CFrame", at(0.0, 10.0, 0.0)),
        );
        dom.insert(
            dial,
            InstanceBuilder::new("Motor6D")
                .with_name("WristDial")
                .with_property("Part0", device)
                .with_property("Part1", dial)
                .with_property("C0", at(0.0, 0.5, 0.0)),
        );
        dom.insert(
            strap,
            InstanceBuilder::new("WeldConstraint")
                .with_property("Part0", device)
                .with_property("Part1", strap),
        );
        from_dom(&dom).unwrap()
    }

    #[test]
    fn the_r15_rig_has_its_joints() {
        let skeleton = r15();
        assert_eq!(skeleton.bones.len(), 16);
        assert_eq!(parent_name(&skeleton, "HumanoidRootPart"), None);
        assert_eq!(
            parent_name(&skeleton, "LeftHand").as_deref(),
            Some("LeftLowerArm")
        );
        assert_eq!(
            parent_name(&skeleton, "Head").as_deref(),
            Some("UpperTorso")
        );
        // The waist is C0 above LowerTorso, which is at 2.2.
        let waist = skeleton.bones[skeleton.bone("UpperTorso").unwrap()].frame;
        assert!(
            (waist.position[1] - 2.4).abs() < 1e-6,
            "{:?}",
            waist.position
        );
    }

    #[test]
    fn a_welded_part_is_no_bone() {
        let rig = watch();
        let strap = rig.links.iter().find(|link| link.name == "Strap").unwrap();
        assert!(strap.is_weld);
        assert_eq!(strap.parent.as_deref(), Some("WristDevice"));
    }

    #[test]
    fn a_rig_joins_by_an_attachment_on_the_part_named() {
        let mut skeleton = r15();
        skeleton.add_rig(&watch(), Some("LeftLowerArm")).unwrap();
        assert_eq!(
            parent_name(&skeleton, "WristDevice").as_deref(),
            Some("LeftLowerArm")
        );
        assert_eq!(
            parent_name(&skeleton, "WristDial").as_deref(),
            Some("WristDevice")
        );
        assert!(skeleton.bone("Strap").is_none());
        assert_eq!(skeleton.rig_parents, [None, Some(0)]);
        // The joint is at the forearm's wrist attachment, -0.5009 below its
        // centre at 2.7759, and the dial 0.5 above that.
        let device = skeleton.bones[skeleton.bone("WristDevice").unwrap()].frame;
        let dial = skeleton.bones[skeleton.bone("WristDial").unwrap()].frame;
        assert!(
            (device.position[1] - 2.275).abs() < 1e-4,
            "{:?}",
            device.position
        );
        assert!(
            (dial.position[1] - device.position[1] - 0.25).abs() < 1e-4,
            "{:?}",
            dial.position
        );
    }

    #[test]
    fn an_attachment_on_two_parts_needs_a_mount() {
        let mut skeleton = r15();
        let err = skeleton.add_rig(&watch(), None).unwrap_err().to_string();
        assert!(err.contains("can join LeftHand, LeftLowerArm"), "{err}");
        assert_eq!(
            skeleton.bones.len(),
            16,
            "a rig that fails to join changes nothing"
        );
    }

    #[test]
    fn a_mount_without_the_attachment_is_refused() {
        let mut skeleton = r15();
        let err = skeleton
            .add_rig(&watch(), Some("Head"))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("WristDevice has no attachment named after one of Head's"),
            "{err}"
        );
    }

    #[test]
    fn a_root_named_after_a_part_is_that_part() {
        let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
        let model = dom.insert(dom.root_ref(), InstanceBuilder::new("Model"));
        let torso = dom.insert(
            model,
            InstanceBuilder::new("Part")
                .with_name("UpperTorso")
                .with_property("CFrame", at(0.0, 3.2, 0.0)),
        );
        let arm = dom.insert(
            model,
            InstanceBuilder::new("Part")
                .with_name("LeftExtraUpperArm")
                .with_property("CFrame", at(-1.5, 2.5, 0.0)),
        );
        dom.insert(
            arm,
            InstanceBuilder::new("Motor6D")
                .with_property("Part0", torso)
                .with_property("Part1", arm)
                .with_property("C0", at(-1.0, -0.2, -0.35))
                .with_property("C1", at(0.5, 0.5, 0.0)),
        );
        let mut skeleton = r15();
        skeleton.add_rig(&from_dom(&dom).unwrap(), None).unwrap();
        assert_eq!(
            parent_name(&skeleton, "LeftExtraUpperArm").as_deref(),
            Some("UpperTorso")
        );
        assert_eq!(skeleton.rig_parents, [None, Some(0)]);
    }

    // An avatar with two accessories, each a Handle welded by a Weld.
    /// The R15 with a hat welded by a Weld to each of `parts`, each hat a
    /// `Handle` with a `GemAttachment`.
    fn r15_with_hats(parts: &[&str]) -> Rig {
        let mut dom = model::read(include_bytes!("../rigs/R15.rbxmx")).unwrap();
        let model = dom.root().children()[0];
        for &part in parts {
            let part = dom
                .descendants_of(model)
                .find(|instance| instance.name == part)
                .unwrap()
                .referent();
            let handle = dom.insert(
                model,
                InstanceBuilder::new("Part")
                    .with_name("Handle")
                    .with_property("CFrame", at(0.0, 5.0, 0.0))
                    .with_child(
                        InstanceBuilder::new("Attachment")
                            .with_name("GemAttachment")
                            .with_property("CFrame", at(0.0, 0.25, 0.0)),
                    ),
            );
            dom.insert(
                handle,
                InstanceBuilder::new("Weld")
                    .with_property("Part0", part)
                    .with_property("Part1", handle)
                    .with_property("C0", at(0.0, 0.5, 0.0)),
            );
        }
        from_dom(&dom).unwrap()
    }

    /// A gem jointed to nothing, held by a `GemAttachment`.
    fn gem() -> Rig {
        let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
        let model = dom.insert(dom.root_ref(), InstanceBuilder::new("Model"));
        let gem = dom.insert(
            model,
            InstanceBuilder::new("Part")
                .with_name("Gem")
                .with_property("CFrame", at(0.0, 0.0, 0.0))
                .with_child(InstanceBuilder::new("Attachment").with_name("GemAttachment")),
        );
        let tip = dom.insert(
            model,
            InstanceBuilder::new("Part")
                .with_name("GemTip")
                .with_property("CFrame", at(0.0, 0.5, 0.0)),
        );
        dom.insert(
            tip,
            InstanceBuilder::new("Motor6D")
                .with_property("Part0", gem)
                .with_property("Part1", tip)
                .with_property("C0", at(0.0, 0.5, 0.0)),
        );
        from_dom(&dom).unwrap()
    }

    // An avatar with two accessories, each a Handle welded by a Weld.
    #[test]
    fn welded_parts_of_one_name_are_no_bones() {
        let mut skeleton = Skeleton::default();
        skeleton
            .add_rig(&r15_with_hats(&["Head", "UpperTorso"]), None)
            .unwrap();
        assert_eq!(skeleton.bones.len(), 16);
        assert!(skeleton.bone("Handle").is_none());
        skeleton.add_rig(&watch(), Some("LeftLowerArm")).unwrap();
        for mount in [Some("Handle"), None] {
            let err = skeleton
                .clone()
                .add_rig(&gem(), mount)
                .unwrap_err()
                .to_string();
            assert!(err.contains("2 parts are named Handle"), "{err}");
        }
    }

    #[test]
    fn a_rig_joins_a_welded_part_of_its_own_name() {
        for mount in [Some("Handle"), None] {
            let mut skeleton = Skeleton::default();
            skeleton.add_rig(&r15_with_hats(&["Head"]), None).unwrap();
            skeleton.add_rig(&gem(), mount).unwrap();
            // The gem hangs from the Handle's bone, which is the head's.
            assert_eq!(parent_name(&skeleton, "Gem").as_deref(), Some("Head"));
            assert_eq!(parent_name(&skeleton, "GemTip").as_deref(), Some("Gem"));
        }
    }

    #[test]
    fn a_bone_name_twice_is_refused() {
        let mut skeleton = r15();
        let err = skeleton
            .add_rig(&read(include_bytes!("../rigs/R15.rbxmx")).unwrap(), None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("has LowerTorso already"), "{err}");
        assert_eq!(skeleton.bones.len(), 16);
    }

    #[test]
    fn the_first_rig_mounts_on_nothing() {
        let err = Skeleton::default()
            .add_rig(&watch(), Some("LeftLowerArm"))
            .unwrap_err();
        assert!(err.to_string().contains("mounts on nothing"), "{err}");
    }

    #[test]
    fn a_model_without_joints_is_no_rig() {
        let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
        dom.insert(dom.root_ref(), InstanceBuilder::new("Part"));
        assert!(from_dom(&dom).is_err());
    }
}
