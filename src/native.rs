//! The native layer of `docs/mapping.md` for parts and joints (slice 2):
//! where each node of a tree hangs in the FBX and what it is. A part is a
//! mesh the library makes (`shapes`), a `Motor6D` or an
//! `AnimationConstraint` that the walk of its assembly reaches is a bone of
//! the assembly's armature, and a weld it reaches hangs the moved part's mesh
//! from the other's (Joints). Every other instance is an empty under the node
//! of its parent, as the generic layer has it.

use super::{
    cages,
    cards::Card,
    generic, lights,
    looks::{Form, Plan},
    math::{self, Frame, Vec3},
    mesh, mesh_file, names, scene, schema,
    shapes::{self, Made},
    to_model::{self, BLENDER_TO_ROBLOX},
    unions,
};
use rbx_dom_weak::{
    Instance, WeakDom,
    types::{Content, Ref, Variant},
};
use rbx_reflection::ReflectionDatabase;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// What a node of the FBX is.
#[derive(Debug, Clone)]
pub enum Kind {
    Null,
    /// A part's mesh, made for its shape.
    Mesh(Made),
    Bone,
    /// A card's mesh (`cards`), at its parent's place.
    Card(Card),
    /// An FBX material in the slots of parts' meshes, no `Model`: a
    /// `SurfaceAppearance` or clothing (`looks`). Its node's parent is its
    /// instance's parent's, which its children hang from in its place.
    Material,
    /// A `PointLight`, `SpotLight` or `SurfaceLight`: an FBX light, at the
    /// place the instance it is in puts it, its own axes shining down -Y
    /// (`lights`).
    Light(lights::LightKind),
    /// A `Camera`: an FBX camera at its `CFrame`.
    Camera,
    /// A wrap's cage: a mesh of its mesh file under the wrap's node, at its
    /// origin on the wrap's part (`cages`). A container.
    Cage(cages::Cage),
}

/// A node of the FBX: an instance's, at the instance's index, or a
/// container's, after them.
#[derive(Debug, Clone)]
pub struct Node {
    pub kind: Kind,
    /// The node it hangs from.
    pub parent: Option<usize>,
    /// Its place in Roblox's world.
    pub world: Frame,
    /// For a joint's bone, the part it carries, the joint's `Part1`.
    pub carries: Option<usize>,
    /// A container's name; an instance's node is named after it.
    pub name: Option<String>,
}

impl Node {
    pub fn is_joint(&self) -> bool {
        self.carries.is_some()
    }
}

/// The nodes of a tree: one for each instance, in the writer's walk, and
/// then the containers.
pub struct Layout {
    pub nodes: Vec<Node>,
    pub instance_count: usize,
    /// For each instance, the bone that moves it: a part's joint's or its
    /// assembly's root bone, and a `Bone`'s own node.
    pub bone_of: Vec<Option<usize>>,
    /// The skinned parts, each hanging from its armature.
    pub skins: Vec<SkinLayout>,
}

/// A skinned part's skin in the FBX (`docs/mapping.md`, Skinned meshes).
#[derive(Debug, Clone)]
pub struct SkinLayout {
    pub part: usize,
    /// The node of its armature, which its mesh hangs from.
    pub armature: usize,
    /// The bone of each of the skin's bones, by its place in the file's.
    pub bones: Vec<usize>,
    /// Each of the skin's bones' frame at bind, in the part's space at its
    /// `Size`, as the vertices are.
    pub records: Vec<Frame>,
    /// Whether a bone's bind in the FBX is its record, which it is for a
    /// `Bone` and a bone of the skin's own, or its bone's rest, for a
    /// joint's bone and an assembly's root bone.
    pub is_linked: Vec<bool>,
}

impl Layout {
    /// The instance the reader takes a node's parent to be where it has no
    /// `roblox_parent` (`docs/mapping.md`, Parents, order and containers):
    /// a joint's bone is under the part it carries, and any other node under
    /// the instance of its nearest node above that is no container and no
    /// joint's bone and, for a part, no part.
    pub fn fallback(&self, index: usize, is_part: &dyn Fn(usize) -> bool) -> Option<usize> {
        if let Some(carried) = self.nodes[index].carries {
            return Some(carried);
        }
        let is_index_part = is_part(index);
        let mut at = self.nodes[index].parent;
        while let Some(node) = at {
            let is_passed = node >= self.instance_count
                || self.nodes[node].is_joint()
                || (is_index_part && is_part(node));
            if !is_passed {
                return Some(node);
            }
            at = self.nodes[node].parent;
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JointKind {
    /// A `Motor6D`, or a `Motor`.
    Motor,
    /// An `AnimationConstraint`.
    Animation,
    /// A `Weld`, `WeldConstraint`, `RigidConstraint` or any other joint that
    /// holds its parts at rest (see `is_weld_class`), which holds either part
    /// to the other.
    Weld,
}

/// A joint between two parts of the tree that have meshes.
#[derive(Debug, Clone, Copy)]
struct Joint {
    /// The joint's instance.
    index: usize,
    kind: JointKind,
    part0: usize,
    part1: usize,
    /// `Part1`'s place on `Part0`'s: `C0` times `C1` inverted.
    offset: Frame,
    /// The joint's frame on `Part0`, a bone's rest: `C0`, or
    /// `Attachment0`'s `CFrame`.
    frame: Frame,
}

/// Whether the class is a joint whose `Part0` and `Part1` a weld holds, with
/// `C0` and `C1`: a `JointInstance` that is no `Motor`. That is `Weld`,
/// `ManualWeld`, `Snap`, `Glue` and `ManualGlue`, and the legacy hinges
/// `Rotate`, `RotateP`, `RotateV` and `VelocityMotor`, which at rest hold
/// their parts as a weld does.
pub fn is_weld_class(database: &ReflectionDatabase, class: &str) -> bool {
    schema::is_a(database, class, "JointInstance") && !schema::is_a(database, class, "Motor")
}

fn cframe(instance: &Instance, name: &str) -> Frame {
    match instance.properties.get(&name.into()) {
        Some(Variant::CFrame(cframe)) => generic::sanitised(cframe),
        _ => Frame::IDENTITY,
    }
}

fn referent(instance: &Instance, name: &str) -> Option<Ref> {
    match instance.properties.get(&name.into()) {
        Some(Variant::Ref(referent)) if referent.is_some() => Some(*referent),
        _ => None,
    }
}

/// The nodes of the instances `referents`, each under `parents`' instance,
/// with the reflection database `database`, the forms of `plan` among them,
/// and the mesh file of each part of `skinned`, which is skinned.
pub fn layout(
    dom: &WeakDom,
    referents: &[Ref],
    parents: &[Option<usize>],
    plan: &Plan,
    skinned: &HashMap<usize, mesh_file::Mesh>,
    database: &ReflectionDatabase,
) -> Layout {
    let count = referents.len();
    let index_of: HashMap<Ref, usize> = referents
        .iter()
        .enumerate()
        .map(|(index, &referent)| (referent, index))
        .collect();
    let instance = |index: usize| dom.get_by_ref(referents[index]).unwrap();
    let is_a = |index: usize, class: &str| schema::is_a(database, &instance(index).class, class);
    let made: Vec<Option<Made>> = (0..count)
        .map(|index| shapes::of(database, instance(index)))
        .collect();
    let has_mesh = |index: usize| made[index].is_some();
    let generic_place = |index: usize| cframe(instance(index), "CFrame");
    // Each `Bone`'s part: the one it is under, through `Bone`s only.
    let bone_part: Vec<Option<usize>> = {
        let mut found: Vec<Option<usize>> = vec![None; count];
        for index in 0..count {
            if !is_a(index, "Bone") {
                continue;
            }
            found[index] = parents[index].and_then(|parent| {
                if is_a(parent, "Bone") {
                    found[parent]
                } else {
                    has_mesh(parent).then_some(parent)
                }
            });
        }
        found
    };

    // The joints between parts with meshes.
    let mut joints = Vec::new();
    for index in 0..count {
        let joint = instance(index);
        let part = |name: &str| {
            referent(joint, name)
                .and_then(|referent| index_of.get(&referent).copied())
                .filter(|&part| has_mesh(part))
        };
        // An attachment's part, and the attachment's CFrame on it.
        let attached = |name: &str| {
            let attachment = referent(joint, name).and_then(|r| index_of.get(&r).copied())?;
            if !is_a(attachment, "Attachment") {
                return None;
            }
            let part = parents[attachment].filter(|&part| has_mesh(part))?;
            Some((part, cframe(instance(attachment), "CFrame")))
        };
        let is_motor = is_a(index, "Motor");
        let found = if is_motor || is_weld_class(database, &joint.class) {
            part("Part0").zip(part("Part1")).map(|(part0, part1)| {
                let c0 = cframe(joint, "C0");
                let c1 = cframe(joint, "C1");
                let kind = if is_motor {
                    JointKind::Motor
                } else {
                    JointKind::Weld
                };
                (kind, part0, part1, c0.mul(&c1.inverse()), c0)
            })
        } else if is_a(index, "WeldConstraint") {
            part("Part0").zip(part("Part1")).map(|(part0, part1)| {
                let offset = generic_place(part0).inverse().mul(&generic_place(part1));
                (JointKind::Weld, part0, part1, offset, offset)
            })
        } else if is_a(index, "AnimationConstraint") || is_a(index, "RigidConstraint") {
            attached("Attachment0").zip(attached("Attachment1")).map(
                |((part0, a0), (part1, a1))| {
                    let kind = if is_a(index, "AnimationConstraint") {
                        JointKind::Animation
                    } else {
                        JointKind::Weld
                    };
                    (kind, part0, part1, a0.mul(&a1.inverse()), a0)
                },
            )
        } else {
            None
        };
        // A disabled joint holds nothing, so it places no part.
        let is_enabled = !matches!(
            joint.properties.get(&"Enabled".into()),
            Some(Variant::Bool(false))
        );
        if let Some((kind, part0, part1, offset, frame)) = found
            && part0 != part1
            && is_enabled
        {
            joints.push(Joint {
                index,
                kind,
                part0,
                part1,
                offset,
                frame,
            });
        }
    }

    let mut touching: HashMap<usize, Vec<usize>> = HashMap::new();
    for (at, joint) in joints.iter().enumerate() {
        touching.entry(joint.part0).or_default().push(at);
        touching.entry(joint.part1).or_default().push(at);
    }
    let moved_by_joint: HashSet<usize> = joints
        .iter()
        .filter(|joint| joint.kind != JointKind::Weld)
        .map(|joint| joint.part1)
        .collect();
    let primary: HashSet<usize> = (0..count)
        .filter(|&index| is_a(index, "Model"))
        .filter_map(|index| referent(instance(index), "PrimaryPart"))
        .filter_map(|referent| index_of.get(&referent).copied())
        .collect();
    let welded_group = |start: usize| -> Vec<usize> {
        let mut group = vec![start];
        let mut at = 0;
        while at < group.len() {
            for &joint in touching.get(&group[at]).into_iter().flatten() {
                let joint = &joints[joint];
                if joint.kind != JointKind::Weld {
                    continue;
                }
                for part in [joint.part0, joint.part1] {
                    if !group.contains(&part) {
                        group.push(part);
                    }
                }
            }
            at += 1;
        }
        group
    };

    // Each assembly walked from its root, Part0 to Part1, a weld either
    // way; the joint that first reaches a part is its native form.
    let mut place: Vec<Option<Frame>> = vec![None; count];
    let mut reached_by: Vec<Option<(usize, usize)>> = vec![None; count];
    let mut decided = vec![false; joints.len()];
    let mut is_native = vec![false; joints.len()];
    let mut assemblies: Vec<Vec<usize>> = Vec::new();
    let parts: Vec<usize> = (0..count).filter(|&index| has_mesh(index)).collect();
    let starts = parts
        .iter()
        .copied()
        .filter(|part| !moved_by_joint.contains(part))
        .chain(parts.iter().copied());
    for start in starts {
        if place[start].is_some() {
            continue;
        }
        let root = welded_group(start)
            .into_iter()
            .filter(|part| primary.contains(part))
            .min()
            .unwrap_or(start);
        place[root] = Some(generic_place(root));
        let mut assembly = vec![root];
        let mut queue = VecDeque::from([root]);
        while let Some(from) = queue.pop_front() {
            for &at in touching.get(&from).into_iter().flatten() {
                if decided[at] {
                    continue;
                }
                let joint = joints[at];
                let (to, offset) = if from == joint.part0 {
                    (joint.part1, joint.offset)
                } else if joint.kind == JointKind::Weld {
                    (joint.part0, joint.offset.inverse())
                } else {
                    continue;
                };
                decided[at] = true;
                if place[to].is_some() {
                    continue;
                }
                is_native[at] = true;
                place[to] = Some(place[from].unwrap().mul(&offset));
                reached_by[to] = Some((at, from));
                assembly.push(to);
                queue.push_back(to);
            }
        }
        assemblies.push(assembly);
    }
    let native_joint: HashMap<usize, Joint> = joints
        .iter()
        .zip(&is_native)
        .filter(|(_, is_native)| **is_native)
        .map(|(joint, _)| (joint.index, *joint))
        .collect();
    let is_bone = |index: usize| {
        native_joint
            .get(&index)
            .is_some_and(|joint| joint.kind != JointKind::Weld)
    };

    let mut nodes: Vec<Node> = (0..count)
        .map(|index| Node {
            kind: match (made[index], &plan.forms[index]) {
                (Some(made), _) => Kind::Mesh(made),
                (None, _) if is_bone(index) => Kind::Bone,
                (None, Some(Form::Card(card))) => Kind::Card(*card),
                (None, Some(Form::Material { .. })) => Kind::Material,
                (None, None) => match lights::light_kind(database, &instance(index).class) {
                    Some(kind) => Kind::Light(kind),
                    None if lights::is_camera(database, &instance(index).class) => Kind::Camera,
                    None => Kind::Null,
                },
            },
            parent: parents[index],
            world: Frame::IDENTITY,
            carries: None,
            name: None,
        })
        .collect();
    // The instance above `index` whose node a part that hangs from no joint
    // goes under: the nearest that has no mesh and is no bone.
    let outer = |index: usize| {
        let mut at = parents[index];
        while let Some(above) = at {
            if !has_mesh(above) && !is_bone(above) {
                return Some(above);
            }
            at = parents[above];
        }
        None
    };
    let ancestors = |index: usize| {
        let mut found = Vec::new();
        let mut at = parents[index];
        while let Some(above) = at {
            found.push(above);
            at = parents[above];
        }
        found
    };

    // Each assembly's armature: the nearest instance above every part of it
    // that is no part, if it has bones.
    // An armature is never inside a part: Blender's importer makes every
    // node between an armature and its bones a bone, so one inside a part
    // that hangs from another armature's bone would merge with it. There it
    // is a container under the nearest instance above with no part above it.
    let is_in_part = |index: usize| {
        ancestors(index)
            .into_iter()
            .any(|above| has_mesh(above) || is_bone(above))
    };
    let mut is_moved_out = vec![false; assemblies.len()];
    let hosts: Vec<Option<Option<usize>>> = assemblies
        .iter()
        .enumerate()
        .map(|(at, assembly)| {
            let has_bones = assembly.iter().any(|&part| {
                reached_by[part].is_some_and(|(at, _)| joints[at].kind != JointKind::Weld)
                    || skinned.contains_key(&part)
                    || bone_part.contains(&Some(part))
            });
            if !has_bones {
                return None;
            }
            let mut common = ancestors(assembly[0]);
            for &part in &assembly[1..] {
                let above = ancestors(part);
                common.retain(|candidate| above.contains(candidate));
            }
            let candidates: Vec<usize> = common
                .into_iter()
                .filter(|&candidate| !has_mesh(candidate) && !is_bone(candidate))
                .collect();
            let host = candidates
                .iter()
                .copied()
                .find(|&candidate| !is_in_part(candidate));
            is_moved_out[at] = candidates.first().copied() != host;
            Some(host)
        })
        .collect();
    // An instance is an armature itself only where it is the one assembly's
    // and holds no other's: Blender makes an empty between an armature and
    // another's bones a bone of the outer one. Elsewhere the armature is a
    // container under it.
    let is_own_armature = |host: usize| {
        hosts
            .iter()
            .flatten()
            .filter(|&&other| other == Some(host))
            .count()
            == 1
            && !hosts
                .iter()
                .flatten()
                .flatten()
                .any(|&other| ancestors(other).contains(&host))
    };
    let mut bone_of: Vec<Option<usize>> = vec![None; count];
    let mut armature_of: Vec<Option<usize>> = vec![None; count];
    for ((assembly, host), is_moved_out) in assemblies.iter().zip(&hosts).zip(is_moved_out) {
        let root = assembly[0];
        if let Some(above) = *host {
            let armature = match above {
                Some(above) if !is_moved_out && is_own_armature(above) => Some(above),
                _ => {
                    nodes.push(Node {
                        kind: Kind::Null,
                        parent: above,
                        world: Frame::IDENTITY,
                        carries: None,
                        name: Some("Armature".to_owned()),
                    });
                    Some(nodes.len() - 1)
                }
            };
            nodes.push(Node {
                kind: Kind::Bone,
                parent: armature,
                world: place[root].unwrap(),
                carries: None,
                name: Some(instance(root).name.clone()),
            });
            let root_bone = nodes.len() - 1;
            nodes[root].parent = Some(root_bone);
            bone_of[root] = Some(root_bone);
            for &part in assembly {
                armature_of[part] = armature;
            }
        } else {
            nodes[root].parent = outer(root);
        }
        for &part in &assembly[1..] {
            let (at, from) = reached_by[part].unwrap();
            let joint = joints[at];
            match joint.kind {
                JointKind::Weld => {
                    nodes[part].parent = Some(from);
                    bone_of[part] = bone_of[from];
                    nodes[joint.index].parent = Some(part);
                }
                JointKind::Motor | JointKind::Animation => {
                    nodes[part].parent = Some(joint.index);
                    bone_of[part] = Some(joint.index);
                    nodes[joint.index].parent = bone_of[from];
                    nodes[joint.index].carries = Some(part);
                }
            }
        }
    }

    // A skinned part's mesh hangs from its armature, where a joint or the
    // root moves it; one a weld holds is only its geometry.
    let is_skin_held = |part: usize| {
        skinned.contains_key(&part)
            && armature_of[part].is_some()
            && reached_by[part].is_none_or(|(at, _)| joints[at].kind != JointKind::Weld)
    };
    for part in 0..count {
        if is_skin_held(part) {
            nodes[part].parent = armature_of[part];
        }
    }
    // A `Bone` under a part of an armature is a bone, under its parent's.
    for index in 0..count {
        let Some(part) = bone_part[index] else {
            continue;
        };
        let Some(above) = (if parents[index] == Some(part) {
            bone_of[part]
        } else {
            parents[index]
        }) else {
            continue;
        };
        if armature_of[part].is_none() {
            continue;
        }
        nodes[index].kind = Kind::Bone;
        nodes[index].parent = Some(above);
        bone_of[index] = Some(index);
    }

    // A `CharacterMesh`'s card hangs from the part it replaces.
    for (&card, &body) in &plan.body_of {
        nodes[card].parent = Some(body);
    }

    // What is under a material hangs from its parent's node.
    for index in 0..count {
        let mut parent = nodes[index].parent;
        while let Some(above) = parent
            && above < count
            && matches!(nodes[above].kind, Kind::Material)
        {
            parent = nodes[above].parent;
        }
        if !matches!(nodes[index].kind, Kind::Material) {
            nodes[index].parent = parent;
        }
    }

    // Places, parents before children; a container's is filled in above.
    for index in 0..count {
        let world = if let Some(place) = place[index] {
            place
        } else if let Some(joint) = native_joint.get(&index) {
            match joint.kind {
                // At the part it hangs under, the one the weld moved.
                JointKind::Weld => world_of(&nodes, &place, nodes[index].parent.unwrap()),
                JointKind::Motor | JointKind::Animation => {
                    place[joint.part0].unwrap().mul(&joint.frame)
                }
            }
        } else if let Kind::Light(kind) = nodes[index].kind {
            let parent = nodes[index]
                .parent
                .map_or(Frame::IDENTITY, |parent| world_of(&nodes, &place, parent));
            let size = parents[index]
                .filter(|&part| has_mesh(part))
                .map(|part| size(database, instance(part)));
            lights::light_frame(
                &parent,
                kind,
                lights::face_of(database, instance(index)),
                size,
            )
        } else {
            let parent_world = |nodes: &[Node]| {
                nodes[index]
                    .parent
                    .map_or(Frame::IDENTITY, |parent| world_of(nodes, &place, parent))
            };
            match generic::place_of(database, &instance(index).class) {
                Some(generic::Place::Part) => generic_place(index),
                Some(generic::Place::Model) => generic::generic_place(
                    generic::Place::Model,
                    instance(index).properties.get(&"WorldPivotData".into()),
                ),
                Some(generic::Place::Attachment) => {
                    let on = parents[index]
                        .map_or(Frame::IDENTITY, |parent| world_of(&nodes, &place, parent));
                    on.mul(&generic_place(index))
                }
                None => parent_world(&nodes),
            }
        };
        nodes[index].world = world;
    }
    // A container armature is at its parent's place.
    for index in count..nodes.len() {
        if matches!(nodes[index].kind, Kind::Null) {
            nodes[index].world = nodes[index]
                .parent
                .map_or(Frame::IDENTITY, |parent| nodes[parent].world);
        }
    }

    // Each skinned part's skin: each of its bones on the bone of its name
    // in the part's armature, a `Bone` first, then a part's bone, else a
    // bone of its own at its record.
    let assembly_of: HashMap<usize, usize> = assemblies
        .iter()
        .enumerate()
        .flat_map(|(at, assembly)| assembly.iter().map(move |&part| (part, at)))
        .collect();
    let mut skins = Vec::new();
    let mut skinned_parts: Vec<usize> = skinned.keys().copied().collect();
    skinned_parts.sort_unstable();
    for part in skinned_parts {
        if !is_skin_held(part) {
            continue;
        }
        let file = &skinned[&part];
        let Some(skin) = &file.skin else {
            continue;
        };
        let (Some(armature), Some(&assembly)) = (armature_of[part], assembly_of.get(&part)) else {
            continue;
        };
        let parts = &assemblies[assembly];
        let root_bone = bone_of[parts[0]];
        let space = file_space(file, size(database, instance(part)));
        let records: Vec<Frame> = skin
            .bones
            .iter()
            .map(|bone| record_frame(&bone.cframe, &space))
            .collect();
        let named = |name: &str| -> Option<(usize, bool)> {
            let in_assembly = |node: usize| bone_part[node].is_some_and(|p| parts.contains(&p));
            if let Some(node) = (0..count).find(|&node| {
                matches!(nodes[node].kind, Kind::Bone)
                    && bone_part[node].is_some()
                    && in_assembly(node)
                    && instance(node).name == name
            }) {
                return Some((node, true));
            }
            parts
                .iter()
                .find(|&&part| instance(part).name == name)
                .and_then(|&part| bone_of[part])
                .map(|node| (node, false))
        };
        let mut bones: Vec<Option<usize>> = vec![None; skin.bones.len()];
        let mut is_linked = vec![false; skin.bones.len()];
        for (at, bone) in skin.bones.iter().enumerate() {
            if let Some((node, is_bone)) = named(&bone.name) {
                bones[at] = Some(node);
                is_linked[at] = is_bone;
            }
        }
        // A bone of the skin's own, under its parent's bone, parents first.
        let mut is_changed = true;
        while is_changed {
            is_changed = false;
            for at in 0..skin.bones.len() {
                if bones[at].is_some() {
                    continue;
                }
                let parent = match skin.bones[at].parent {
                    Some(parent) => match bones[usize::from(parent)] {
                        Some(node) => Some(node),
                        None if usize::from(parent) != at => continue,
                        None => root_bone,
                    },
                    None => root_bone,
                };
                // One of an earlier record of the name.
                if let Some(earlier) = (0..at).find(|&earlier| {
                    skin.bones[earlier].name == skin.bones[at].name && bones[earlier].is_some()
                }) {
                    bones[at] = bones[earlier];
                    is_linked[at] = is_linked[earlier];
                    is_changed = true;
                    continue;
                }
                nodes.push(Node {
                    kind: Kind::Bone,
                    parent,
                    world: place[part].unwrap().mul(&records[at]),
                    carries: None,
                    name: Some(skin.bones[at].name.clone()),
                });
                bones[at] = Some(nodes.len() - 1);
                is_linked[at] = true;
                is_changed = true;
            }
        }
        // A circle of parents is left under the root bone.
        for at in 0..skin.bones.len() {
            if bones[at].is_none() {
                nodes.push(Node {
                    kind: Kind::Bone,
                    parent: root_bone,
                    world: place[part].unwrap().mul(&records[at]),
                    carries: None,
                    name: Some(skin.bones[at].name.clone()),
                });
                bones[at] = Some(nodes.len() - 1);
                is_linked[at] = true;
            }
        }
        skins.push(SkinLayout {
            part,
            armature,
            bones: bones.into_iter().map(Option::unwrap).collect(),
            records,
            is_linked,
        });
    }

    Layout {
        nodes,
        instance_count: count,
        bone_of,
        skins,
    }
}

/// How a mesh file's vertices are put in its part's space: less `centre`,
/// the centre of their bounds, and times `scale` on each axis, to fill the
/// part's `Size`.
#[derive(Debug, Clone, Copy)]
pub struct Space {
    pub centre: Vec3,
    pub scale: Vec3,
}

/// The vertices a mesh file's first level uses, in the order its faces
/// first do, and those faces, a face that uses a vertex twice, or the
/// vertices of a face before it, left out, as Blender's importer leaves it
/// out.
fn used_vertices(file: &mesh_file::Mesh) -> (Vec<u32>, Vec<[u32; 3]>) {
    let mut seen = HashSet::new();
    let faces: Vec<[u32; 3]> = file
        .faces
        .iter()
        .copied()
        .filter(|&[a, b, c]| a != b && b != c && a != c)
        .filter(|face| {
            let mut sorted = *face;
            sorted.sort_unstable();
            seen.insert(sorted)
        })
        .collect();
    let mut is_used = HashSet::new();
    let mut used: Vec<u32> = Vec::new();
    for &vertex in faces.iter().flatten() {
        if is_used.insert(vertex) {
            used.push(vertex);
        }
    }
    (used, faces)
}

/// The space of a mesh file's vertices in a part of `size`.
pub fn file_space(file: &mesh_file::Mesh, size: [f32; 3]) -> Space {
    let (used, _) = used_vertices(file);
    space_of(file, &used, size)
}

fn space_of(file: &mesh_file::Mesh, used: &[u32], size: [f32; 3]) -> Space {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for &vertex in used {
        for axis in 0..3 {
            let value = f64::from(file.positions[vertex as usize][axis]);
            low[axis] = low[axis].min(value);
            high[axis] = high[axis].max(value);
        }
    }
    Space {
        centre: [0, 1, 2].map(|axis| (low[axis] + high[axis]) / 2.0),
        scale: [0, 1, 2].map(|axis| {
            let extent = high[axis] - low[axis];
            if extent > 0.0 {
                f64::from(size[axis]) / extent
            } else {
                1.0
            }
        }),
    }
}

/// A skin's bone's frame at bind, its `CFrame`'s components, in its part's
/// space: its position put there as a vertex is, its rotation as it is.
pub fn record_frame(cframe: &[f32; 12], space: &Space) -> Frame {
    let value = |at: usize| f64::from(cframe[at]);
    let rotation = [0, 1, 2].map(|row| [0, 1, 2].map(|column| value(row * 3 + column)));
    let is_finite = cframe.iter().all(|value| value.is_finite());
    Frame {
        rotation: if is_finite && math::determinant(&rotation) > 0.0 {
            math::rotation_of(&rotation).unwrap_or(math::IDENTITY)
        } else {
            math::IDENTITY
        },
        position: [0, 1, 2].map(|axis| {
            let position = if is_finite { value(9 + axis) } else { 0.0 };
            shapes::exact((position - space.centre[axis]) * space.scale[axis])
        }),
    }
}

/// A frame as a skin's bone's `CFrame` components.
pub fn record_values(frame: &Frame) -> [f32; 12] {
    let mut values = [0.0f32; 12];
    for row in 0..3 {
        for column in 0..3 {
            values[row * 3 + column] = frame.rotation[row][column] as f32;
        }
        values[9 + row] = frame.position[row] as f32;
    }
    values
}

/// A node's place, a part's being where its joint puts it.
fn world_of(nodes: &[Node], place: &[Option<Frame>], index: usize) -> Frame {
    place
        .get(index)
        .copied()
        .flatten()
        .unwrap_or(nodes[index].world)
}

/// A node's FBX geometry, the mesh in its node's space: Blender's object
/// axes, Roblox's `(x, y, z)` its `(-x, z, y)`.
pub fn geometry(made: Made, size: [f32; 3]) -> shapes::Mesh {
    shapes::make(made.shape, size).turned(&math::transpose(&BLENDER_TO_ROBLOX))
}

/// The `Size` of a part, or its class's default where it has none, each
/// axis at least the smallest Roblox allows.
pub fn size(database: &ReflectionDatabase, instance: &Instance) -> [f32; 3] {
    let size = match instance.properties.get(&"Size".into()) {
        Some(Variant::Vector3(size)) => Some(*size),
        _ => match default_of(database, &instance.class, "Size") {
            Some(Variant::Vector3(size)) => Some(size),
            _ => None,
        },
    };
    size.map_or([4.0, 1.2, 2.0], |size| [size.x, size.y, size.z])
        .map(|value| {
            if value.is_finite() {
                value.max(0.001)
            } else {
                1.0
            }
        })
}

/// The hash of a mesh node's geometry, as the reader takes it of the FBX's.
pub fn hash(mesh: &shapes::Mesh) -> String {
    shapes::hash(&mesh.triangles_with_uvs())
}

/// The extent of a mesh file's first level, the vertices its faces use.
pub fn file_extent(file: &mesh_file::Mesh) -> Vec3 {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for &vertex in file.faces.iter().flatten() {
        let Some(position) = file.positions.get(vertex as usize) else {
            continue;
        };
        for axis in 0..3 {
            low[axis] = low[axis].min(f64::from(position[axis]));
            high[axis] = high[axis].max(f64::from(position[axis]));
        }
    }
    [0, 1, 2].map(|axis| (high[axis] - low[axis]).max(0.0))
}

/// A `MeshPart`'s FBX geometry from its mesh file, in its node's space as
/// [`geometry`] gives a made one: the first level's faces, scaled on each
/// axis to fill `size` and centred on its bounds (`docs/mapping.md`,
/// Parts). A face that uses a vertex twice, or the vertices of a face
/// before it, is left out, as Blender's importer leaves it out.
pub fn file_geometry(file: &mesh_file::Mesh, size: [f32; 3]) -> shapes::Mesh {
    file_geometry_with_points(file, size).0
}

/// [`file_geometry`], and the file's vertex of each of its points.
pub fn file_geometry_with_points(
    file: &mesh_file::Mesh,
    size: [f32; 3],
) -> (shapes::Mesh, Vec<u32>) {
    let (used, faces) = used_vertices(file);
    let space = space_of(file, &used, size);
    geometry_in_space(file, &used, &faces, space)
}

/// A mesh file's FBX geometry as its file has it, neither centred nor
/// scaled, in its node's space as [`file_geometry`] gives one: a cage's.
pub fn file_geometry_as_it_is(file: &mesh_file::Mesh) -> shapes::Mesh {
    let (used, faces) = used_vertices(file);
    let space = Space {
        centre: [0.0; 3],
        scale: [1.0; 3],
    };
    geometry_in_space(file, &used, &faces, space).0
}

/// The geometry of a mesh file's faces `faces`, of the vertices `used`, put
/// in a part's space by `space`.
fn geometry_in_space(
    file: &mesh_file::Mesh,
    used: &[u32],
    faces: &[[u32; 3]],
    space: Space,
) -> (shapes::Mesh, Vec<u32>) {
    let index_of: HashMap<u32, usize> = used
        .iter()
        .enumerate()
        .map(|(at, &vertex)| (vertex, at))
        .collect();
    let Space { centre, scale } = space;
    let positions: Vec<Vec3> = used
        .iter()
        .map(|&vertex| {
            let position = file.positions[vertex as usize];
            [0, 1, 2]
                .map(|axis| shapes::exact((f64::from(position[axis]) - centre[axis]) * scale[axis]))
        })
        .collect();
    let has_colours = file.colours.iter().any(|colour| colour != &[255; 4]);
    let mut mesh = shapes::Mesh {
        positions,
        ..shapes::Mesh::default()
    };
    for face in faces {
        let corners = face.map(|vertex| index_of[&vertex]);
        let [a, b, c] = corners.map(|at| mesh.positions[at]);
        let face_normal = math::normalize3(&math::cross(&math::sub(&b, &a), &math::sub(&c, &a)))
            .unwrap_or([0.0, 1.0, 0.0]);
        mesh.normals.push(
            face.iter()
                .map(|&vertex| {
                    let normal = file
                        .normals
                        .get(vertex as usize)
                        .map_or([0.0; 3], |normal| normal.map(f64::from));
                    // A normal is scaled by the inverse of the scale.
                    let scaled = [0, 1, 2].map(|axis| normal[axis] / scale[axis]);
                    math::normalize3(&scaled)
                        .unwrap_or(face_normal)
                        .map(shapes::exact)
                })
                .collect(),
        );
        mesh.uvs.push(
            face.iter()
                .map(|&vertex| {
                    let [u, v] = file.uvs.get(vertex as usize).copied().unwrap_or_default();
                    // The file's v runs down from the top of the texture.
                    [f64::from(u), shapes::exact(1.0 - f64::from(v))]
                })
                .collect(),
        );
        if has_colours {
            mesh.colours.push(
                face.iter()
                    .map(|&vertex| {
                        file.colours
                            .get(vertex as usize)
                            .copied()
                            .unwrap_or([255; 4])
                            .map(|channel| f64::from(channel) / 255.0)
                    })
                    .collect(),
            );
        }
        mesh.polygons.push(corners.to_vec());
    }
    (
        mesh.turned(&math::transpose(&BLENDER_TO_ROBLOX)),
        used.to_vec(),
    )
}

/// Whether a bone of the class is a joint's.
pub fn is_joint_class(database: &ReflectionDatabase, class: &str) -> bool {
    schema::is_a(database, class, "Motor") || schema::is_a(database, class, "AnimationConstraint")
}

/// How the reader sees the nodes of a file of the tree: each one's kind,
/// name and FBX parent, which are parts with meshes and which are joints'
/// bones.
pub struct Hierarchy {
    pub kinds: Vec<scene::Kind>,
    pub names: Vec<String>,
    pub parents: Vec<Option<usize>>,
    /// Each node's children, by name.
    pub children: Vec<Vec<usize>>,
    pub is_part_mesh: Vec<bool>,
    pub is_joint_bone: Vec<bool>,
    /// The skinned part each joint's bone carries, whose mesh hangs from the
    /// armature and not from it, and back.
    pub skinned: HashMap<usize, usize>,
    pub skin_bone: HashMap<usize, usize>,
}

impl Hierarchy {
    /// The part a bone carries: of the parts' meshes hanging from it, the
    /// one named after it, or else the first by name, as `to-model` reads
    /// one.
    pub fn carried(&self, bone: usize) -> Option<usize> {
        if self.kinds[bone] != scene::Kind::Bone {
            return None;
        }
        if let Some(&part) = self.skinned.get(&bone) {
            return Some(part);
        }
        let mut parts = self.children[bone]
            .iter()
            .copied()
            .filter(|&child| self.is_part_mesh[child]);
        let first = parts.clone().next();
        let name = names::without_number(&self.names[bone]);
        parts
            .find(|&child| names::without_number(&self.names[child]) == name)
            .or(first)
    }

    /// The part a bone hangs from: the one the nearest bone above it carries.
    fn part_above(&self, bone: usize) -> Option<usize> {
        let mut at = self.parents[bone];
        let mut depth = 0;
        while let Some(above) = at {
            if self.kinds[above] != scene::Kind::Bone || depth > self.kinds.len() {
                return None;
            }
            if let Some(part) = self.carried(above) {
                return Some(part);
            }
            depth += 1;
            at = self.parents[above];
        }
        None
    }

    /// What a part's mesh hangs from.
    fn link(&self, part: usize) -> Link {
        if let Some(&bone) = self.skin_bone.get(&part) {
            return Link::Joint {
                bone,
                from: self.part_above(bone),
            };
        }
        let Some(parent) = self.parents[part] else {
            return Link::Root;
        };
        if self.is_part_mesh[parent] {
            return Link::Weld { from: parent };
        }
        if self.is_joint_bone[parent] && self.carried(parent) == Some(part) {
            return Link::Joint {
                bone: parent,
                from: self.part_above(parent),
            };
        }
        Link::Root
    }
}

/// What a part's mesh hangs from in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    /// Nothing that joins it: an assembly's root, or a part of none.
    Root,
    /// Another part's mesh, which a weld holds it to.
    Weld { from: usize },
    /// A joint's bone, under the bone of the part `from`.
    Joint { bone: usize, from: Option<usize> },
}

/// A part's mesh as the file has it: its place and size from its frame and
/// bounds, its triangles in its part's space and its hash.
pub struct PartMesh {
    pub frame: Frame,
    pub size: Vec3,
    pub mesh: Vec<u8>,
    /// The triangles `mesh` was written from, in the part's space.
    pub triangles: Vec<[mesh::Corner; 3]>,
    pub hash: String,
    /// Whether the mesh file is a skinned one.
    pub is_skinned: bool,
    /// Whether its skin is the one the FBX was written with, which a mesh
    /// with no skin always is.
    pub is_skin_unchanged: bool,
}

/// What the reader knows of the file for the native pass.
pub struct ReadScene<'a> {
    pub hierarchy: &'a Hierarchy,
    pub classes: &'a [Option<String>],
    /// The nodes made instances, by the instance's Ref.
    pub referents: &'a HashMap<usize, Ref>,
    /// Each node's place in Roblox's world, a part's mesh's from its bounds.
    pub worlds: &'a [Frame],
    pub meshes: &'a HashMap<usize, PartMesh>,
    /// The largest coordinate of each node's place and its FBX ancestors',
    /// the scale of its float32 noise.
    pub scales: &'a [generic::Noise],
    /// The nodes whose place, read from the file, isn't their generic one,
    /// as an `Attachment`'s empty moved on its part is, with the generic
    /// value the file stored.
    pub moved: &'a HashMap<usize, rbx_dom_weak::types::CFrame>,
    /// `roblox_mesh_hash` and `roblox_placeholder` of each node with one.
    pub stored_hashes: &'a HashMap<usize, String>,
    pub placeholders: &'a HashSet<usize>,
    pub ids: &'a HashMap<usize, i64>,
    /// `roblox_ids` of each node with one: the URI each property held as a
    /// file had, by property.
    pub held: &'a HashMap<usize, BTreeMap<String, String>>,
}

/// A mesh file the reader writes for a part.
pub struct MeshFile {
    pub name: String,
    /// The node of the file that holds it, by index: the part's or the
    /// card's mesh, a cage's mesh, the node whose material holds an image.
    pub node: usize,
    pub bytes: Vec<u8>,
    pub instance: Ref,
    pub property: String,
    pub previous: Option<String>,
    /// Whether the mesh is the one the FBX was written with, by its hash.
    pub is_unchanged: bool,
}

/// A part's triangles as a mesh file at `initial`, each position taken
/// from the part's `size` to it on each axis and each normal by the inverse.
fn at_size(
    triangles: &[[mesh::Corner; 3]],
    size: rbx_dom_weak::types::Vector3,
    initial: rbx_dom_weak::types::Vector3,
) -> Vec<u8> {
    let scale: Vec3 = [initial.x / size.x, initial.y / size.y, initial.z / size.z].map(f64::from);
    let scaled: Vec<[mesh::Corner; 3]> = triangles
        .iter()
        .map(|triangle| {
            triangle.map(|corner| mesh::Corner {
                position: [0, 1, 2].map(|axis| corner.position[axis] * scale[axis]),
                normal: corner.normal.and_then(|normal| {
                    math::normalize3(&[0, 1, 2].map(|axis| normal[axis] / scale[axis]))
                }),
                ..corner
            })
        })
        .collect();
    mesh::write(&scaled)
}

/// The physics data Roblox works out from a mesh, left at its default once
/// the mesh is a new one (`docs/mapping.md`, Parts, Physics data).
pub const PHYSICS: [&str; 8] = [
    "PhysicsData",
    "PhysicalConfigData",
    "AeroMeshData",
    "UnscaledCofm",
    "UnscaledVolume",
    "UnscaledVolInertiaDiags",
    "UnscaledVolInertiaOffDiags",
    "VertexCount",
];

/// Whether two numbers are one within float32 noise: four float32 steps of
/// the larger, and at least `generic::NOISE_FLOOR` (`docs/mapping.md`,
/// Conflicts).
pub fn agree_number(a: f64, b: f64) -> bool {
    let larger = a.abs().max(b.abs()) as f32;
    (a - b).abs() <= (4.0 * f64::from(larger.next_up() - larger)).max(generic::NOISE_FLOOR)
}

fn default_of(database: &ReflectionDatabase, class: &str, property: &str) -> Option<Variant> {
    let descriptor = schema::class(database, class)?;
    database
        .find_default_property(descriptor, property)
        .cloned()
}

/// Every property the database serialises for `class`, at its default.
fn defaults(database: &ReflectionDatabase, class: &str) -> Vec<(String, Variant)> {
    schema::serialised(database, class)
        .into_keys()
        .filter_map(|property| {
            let value = default_of(database, class, &property)?;
            Some((property, value))
        })
        .collect()
}

/// The native forms of a file of the tree, read into the instances the
/// generic layer made: each part's place and size from its mesh, each
/// joint's parts and frames from its bone or the meshes a weld holds, and a
/// mesh file for each `MeshPart` whose mesh is new. Where a native value
/// agrees with the generic one the generic one is kept (`docs/mapping.md`,
/// Conflicts).
pub fn read(scene: &ReadScene, dom: &mut WeakDom, database: &ReflectionDatabase) -> Vec<MeshFile> {
    let hierarchy = scene.hierarchy;
    let node_of: HashMap<Ref, usize> = scene
        .referents
        .iter()
        .map(|(&node, &referent)| (referent, node))
        .collect();
    let class = |node: usize| scene.classes[node].as_deref().unwrap_or_default();
    let is_a = |node: usize, ancestor: &str| schema::is_a(database, class(node), ancestor);
    let name_of = |dom: &WeakDom, node: usize| {
        scene
            .referents
            .get(&node)
            .and_then(|&referent| dom.get_by_ref(referent))
            .map_or_else(String::new, |instance| instance.name.clone())
    };
    let value = |dom: &WeakDom, node: usize, property: &str| -> Option<Variant> {
        dom.get_by_ref(*scene.referents.get(&node)?)?
            .properties
            .get(&property.into())
            .cloned()
    };
    let generic_frame =
        |dom: &WeakDom, node: usize, property: &str| match value(dom, node, property) {
            Some(Variant::CFrame(cframe)) => generic::sanitised(&cframe),
            _ => Frame::IDENTITY,
        };
    let node_named = |dom: &WeakDom, node: usize, property: &str| match value(dom, node, property) {
        Some(Variant::Ref(referent)) => node_of.get(&referent).copied(),
        _ => None,
    };
    // The part an attachment named by `property` is in.
    let attached = |dom: &WeakDom, node: usize, property: &str| {
        let attachment = node_named(dom, node, property)?;
        let parent = dom.get_by_ref(scene.referents[&attachment])?.parent();
        node_of.get(&parent).map(|&part| (part, attachment))
    };
    let world = |node: usize| scene.worlds[node];
    let scale = |nodes: &[usize]| {
        nodes
            .iter()
            .fold(generic::Noise::default(), |noise, &node| {
                noise.and(scene.scales[node])
            })
    };
    // The part at the top of the welds that hold a part.
    let group = |part: usize| {
        let mut at = part;
        for _ in 0..hierarchy.kinds.len() {
            match hierarchy.link(at) {
                Link::Weld { from } => at = from,
                _ => break,
            }
        }
        at
    };
    let is_same_pair = |pair: (usize, usize), native: (usize, usize)| {
        let pair = (group(pair.0), group(pair.1));
        let native = (group(native.0), group(native.1));
        pair == native || (pair.1, pair.0) == native
    };

    // The generic values, before any is replaced.
    let generic_cframes: HashMap<usize, Frame> = scene
        .meshes
        .keys()
        .map(|&part| (part, generic_frame(dom, part, "CFrame")))
        .collect();
    let weld_class = |node: usize| {
        is_weld_class(database, class(node))
            || is_a(node, "WeldConstraint")
            || is_a(node, "RigidConstraint")
    };
    // A weld's parts, and `Part1`'s place on `Part0`'s.
    let weld_pair = |dom: &WeakDom, weld: usize| -> Option<((usize, usize), Frame)> {
        if is_a(weld, "RigidConstraint") {
            let (part0, a0) = attached(dom, weld, "Attachment0")?;
            let (part1, a1) = attached(dom, weld, "Attachment1")?;
            let offset =
                generic_frame(dom, a0, "CFrame").mul(&generic_frame(dom, a1, "CFrame").inverse());
            return Some(((part0, part1), offset));
        }
        let part0 = node_named(dom, weld, "Part0")?;
        let part1 = node_named(dom, weld, "Part1")?;
        let offset = if is_a(weld, "WeldConstraint") {
            let place = |part| {
                generic_cframes
                    .get(&part)
                    .copied()
                    .unwrap_or_else(|| generic_frame(dom, part, "CFrame"))
            };
            place(part0).inverse().mul(&place(part1))
        } else {
            generic_frame(dom, weld, "C0").mul(&generic_frame(dom, weld, "C1").inverse())
        };
        Some(((part0, part1), offset))
    };
    // A disabled weld holds nothing, and is only ever generic.
    let is_enabled = |dom: &WeakDom, node: usize| {
        !matches!(value(dom, node, "Enabled"), Some(Variant::Bool(false)))
    };
    // The weld whose empty is under a part's mesh and holds it to `from`.
    let native_weld = |dom: &WeakDom, part: usize, from: usize| {
        hierarchy.children[part].iter().copied().find(|&child| {
            weld_class(child)
                && is_enabled(dom, child)
                && weld_pair(dom, child).is_some_and(|((part0, part1), _)| {
                    (part0, part1) == (from, part) || (part0, part1) == (part, from)
                })
        })
    };
    // A joint's bone's parts, and `Part1`'s place on `Part0`'s.
    let joint_pair = |dom: &WeakDom, bone: usize| -> Option<((usize, usize), Frame)> {
        if is_a(bone, "AnimationConstraint") {
            let (part0, a0) = attached(dom, bone, "Attachment0")?;
            let (part1, a1) = attached(dom, bone, "Attachment1")?;
            let offset =
                generic_frame(dom, a0, "CFrame").mul(&generic_frame(dom, a1, "CFrame").inverse());
            return Some(((part0, part1), offset));
        }
        let part0 = node_named(dom, bone, "Part0")?;
        let part1 = node_named(dom, bone, "Part1")?;
        let offset = generic_frame(dom, bone, "C0").mul(&generic_frame(dom, bone, "C1").inverse());
        Some(((part0, part1), offset))
    };
    // Where the generic values put a part, on another part's mesh: the part
    // and the place on it.
    let predicted = |dom: &WeakDom, part: usize| -> Option<(usize, Frame)> {
        let ((part0, part1), offset) = match hierarchy.link(part) {
            Link::Root => return None,
            Link::Weld { from } => weld_pair(dom, native_weld(dom, part, from)?)?,
            Link::Joint { bone, .. } => joint_pair(dom, bone)?,
        };
        let (base, offset) = if part1 == part {
            (part0, offset)
        } else if part0 == part {
            (part1, offset.inverse())
        } else {
            return None;
        };
        scene.meshes.contains_key(&base).then_some((base, offset))
    };

    // Each part's CFrame: the generic one while its mesh is where the
    // generic values put it, moved with the part it hangs from where that
    // moved, and the mesh's where it was moved on its own.
    struct Resolved {
        frame: Frame,
        is_generic: bool,
    }
    let mut resolved: HashMap<usize, Resolved> = HashMap::new();
    let mut parts: Vec<usize> = scene.meshes.keys().copied().collect();
    parts.sort_unstable();
    // A union whose mesh was edited comes back as it was, its place too.
    let edited_unions: HashSet<usize> = parts
        .iter()
        .copied()
        .filter(|&part| {
            unions::is_union(database, class(part))
                && scene.stored_hashes.get(&part) != Some(&scene.meshes[&part].hash)
        })
        .collect();
    for &start in &parts {
        // The chain of parts each placed on the next, resolved from its end.
        let mut chain = vec![start];
        while let Some((base, _)) = predicted(dom, *chain.last().unwrap())
            && !resolved.contains_key(&base)
            && !chain.contains(&base)
        {
            chain.push(base);
        }
        for &part in chain.iter().rev() {
            if resolved.contains_key(&part) {
                continue;
            }
            let generic = generic_cframes[&part];
            let native = if edited_unions.contains(&part) {
                generic
            } else {
                world(part)
            };
            let on_base = predicted(dom, part).and_then(|(base, offset)| {
                let base_resolved = resolved.get(&base)?;
                generic::agree_at(&world(base).mul(&offset), &native, scale(&[part, base]))
                    .then_some((base, base_resolved))
            });
            let result = match on_base {
                Some((_, base)) if base.is_generic => Resolved {
                    frame: generic,
                    is_generic: true,
                },
                Some((base_part, base)) => Resolved {
                    frame: base
                        .frame
                        .mul(&generic_cframes[&base_part].inverse())
                        .mul(&generic),
                    is_generic: false,
                },
                None if generic::agree_at(&generic, &native, scale(&[part])) => Resolved {
                    frame: generic,
                    is_generic: true,
                },
                None => Resolved {
                    frame: native,
                    is_generic: false,
                },
            };
            resolved.insert(part, result);
        }
    }

    let mut files = Vec::new();
    for &part in &parts {
        let mesh = &scene.meshes[&part];
        let Some(&referent) = scene.referents.get(&part) else {
            continue;
        };
        let name = name_of(dom, part);
        if edited_unions.contains(&part) {
            log::warn!(
                "{name}'s mesh was edited in Blender, and a {}'s can't be: it comes back as it \
                 was; export with unions as MeshParts to edit its shape",
                class(part)
            );
            continue;
        }
        // Each axis that agrees with the box the generic size makes the mesh
        // fill keeps the generic size: a ball's and a cylinder's are round,
        // so the mesh is smaller than the part on the sides it is round
        // across.
        let size = {
            let generic = match value(dom, part, "Size") {
                Some(Variant::Vector3(size)) => Some([size.x, size.y, size.z]),
                _ => None,
            };
            let filled = generic.map(|generic| {
                match dom
                    .get_by_ref(scene.referents[&part])
                    .and_then(|instance| shapes::of(database, instance))
                {
                    Some(made) => shapes::bounds(made.shape, generic),
                    None => generic,
                }
            });
            let round: &[usize] = dom
                .get_by_ref(scene.referents[&part])
                .and_then(|instance| shapes::of(database, instance))
                .map_or(&[], |made| shapes::round_axes(made.shape));
            // The axes a shape is round across are one: where any of them
            // was edited, each is the bounds', so the diameter drawn is the
            // smaller side Blender showed.
            let is_round_edited = round.iter().any(|&axis| match filled {
                Some(filled) => !agree_number(f64::from(filled[axis]), mesh.size[axis]),
                None => true,
            });
            if is_round_edited {
                let sides = round.iter().map(|&axis| mesh.size[axis]);
                let smallest = sides.clone().fold(f64::INFINITY, f64::min);
                if sides.clone().any(|side| !agree_number(side, smallest)) {
                    log::warn!(
                        "{}'s sides it is round across were edited to different sizes, and it is \
                         drawn round at the smaller",
                        name
                    );
                }
            }
            let [x, y, z] = std::array::from_fn(|axis| match (generic, filled) {
                (Some(generic), Some(filled))
                    if agree_number(f64::from(filled[axis]), mesh.size[axis])
                        && (!round.contains(&axis)
                            || !is_round_edited
                            || filled[axis] == generic[axis]) =>
                {
                    generic[axis]
                }
                _ => mesh.size[axis] as f32,
            });
            rbx_dom_weak::types::Vector3::new(x, y, z)
        };
        let stored_cframe = match value(dom, part, "CFrame") {
            Some(Variant::CFrame(cframe)) => Some(cframe),
            _ => None,
        };
        let is_unchanged =
            scene.stored_hashes.get(&part) == Some(&mesh.hash) && mesh.is_skin_unchanged;
        let is_mesh_part = is_a(part, "MeshPart");
        let instance = dom.get_by_ref_mut(referent).unwrap();
        let resolved = &resolved[&part];
        if !resolved.is_generic {
            instance.properties.insert(
                "CFrame".into(),
                Variant::CFrame(generic::merged_cframe(
                    stored_cframe.as_ref(),
                    &resolved.frame,
                    scale(&[part]),
                )),
            );
        }
        instance
            .properties
            .insert("Size".into(), Variant::Vector3(size));
        if !is_mesh_part {
            if !is_unchanged {
                log::warn!(
                    "{name}'s mesh was edited in Blender, and the geometry of a {} is Roblox's, so \
                     the edit is left out; delete its roblox_class to make it a MeshPart of the \
                     edited mesh",
                    instance.class
                );
            }
            continue;
        }
        let held = scene
            .held
            .get(&part)
            .and_then(|held| held.get("MeshContent"));
        if scene.placeholders.contains(&part) && is_unchanged && held.is_none() {
            continue;
        }
        // Its mesh file: the one the FBX was written with, by its hash, or a
        // new mesh, a mesh file's edited, a placeholder modelled over or a
        // mesh made a MeshPart in Blender.
        let is_kept = held.is_some() && is_unchanged;
        // A mesh the FBX was written with that no URI named, as a union made
        // a MeshPart has: its file is at the part's `InitialSize`, as it was
        // written, where the part has one.
        let initial = match instance.properties.get(&"InitialSize".into()) {
            Some(Variant::Vector3(initial))
                if is_unchanged
                    && held.is_none()
                    && !mesh.is_skinned
                    && [initial.x, initial.y, initial.z]
                        .iter()
                        .all(|value| value.is_finite() && *value > 0.0) =>
            {
                Some(*initial)
            }
            _ => None,
        };
        let previous = match held {
            Some(uri) => Some(uri.clone()),
            None => match instance.properties.get(&"MeshContent".into()) {
                Some(Variant::Content(content)) => content.as_uri().map(str::to_owned),
                _ => None,
            },
        }
        .filter(|uri| !uri.is_empty());
        if is_kept {
            instance
                .properties
                .insert("MeshContent".into(), Variant::Content(Content::none()));
            let id = scene.ids.get(&part).copied().unwrap_or_default();
            files.push(MeshFile {
                name: format!("{id}.MeshContent.mesh"),
                node: part,
                bytes: mesh.mesh.clone(),
                instance: referent,
                property: "MeshContent".to_owned(),
                previous,
                is_unchanged: true,
            });
            continue;
        }
        if scene.placeholders.contains(&part) {
            log::warn!(
                "{name}'s placeholder box was edited in Blender, so its mesh is a new one in place \
                 of the one its MeshContent ({}) names, which the FBX never held",
                previous.as_deref().unwrap_or("none")
            );
        }
        instance
            .properties
            .insert("MeshContent".into(), Variant::Content(Content::none()));
        let bytes = match initial {
            Some(initial) => at_size(&mesh.triangles, size, initial),
            None => {
                instance.properties.insert(
                    "InitialSize".into(),
                    Variant::Vector3(rbx_dom_weak::types::Vector3::new(
                        mesh.size[0] as f32,
                        mesh.size[1] as f32,
                        mesh.size[2] as f32,
                    )),
                );
                mesh.mesh.clone()
            }
        };
        for property in PHYSICS {
            match default_of(database, "MeshPart", property) {
                Some(default) => {
                    instance.properties.insert(property.into(), default);
                }
                None => {
                    instance.properties.remove(&property.into());
                }
            }
        }
        instance
            .properties
            .insert("HasSkinnedMesh".into(), Variant::Bool(mesh.is_skinned));
        let id = scene.ids.get(&part).copied().unwrap_or_default();
        files.push(MeshFile {
            name: format!("{id}.MeshContent.mesh"),
            node: part,
            bytes,
            instance: referent,
            property: "MeshContent".to_owned(),
            previous,
            is_unchanged: false,
        });
    }

    // Joints' bones.
    let mut moved_joints = Vec::new();
    let mut moved_constraints = Vec::new();
    for bone in 0..hierarchy.kinds.len() {
        if !hierarchy.is_joint_bone[bone] {
            continue;
        }
        let Some(&referent) = scene.referents.get(&bone) else {
            continue;
        };
        let Some(part1) = hierarchy.carried(bone) else {
            continue;
        };
        let name = name_of(dom, bone);
        let part_name = name_of(dom, part1);
        if names::without_number(&hierarchy.names[bone]) != part_name {
            log::warn!(
                "The bone {} of {name} carries {part_name}, and an animation poses it by the name \
                 {}",
                hierarchy.names[bone],
                hierarchy.names[bone]
            );
        }
        let joint = world(bone);
        let part0 = match hierarchy.link(part1) {
            Link::Joint { from, .. } => from,
            _ => None,
        };
        // A skinned part's mesh doesn't hang from its joint's bone, so the
        // bone moved in edit mode leaves both parts where they were: the
        // bone has to be where the generic joint puts it too.
        let is_skinned = hierarchy.skin_bone.contains_key(&part1);
        if is_a(bone, "AnimationConstraint") {
            let ends = attached(dom, bone, "Attachment0").zip(attached(dom, bone, "Attachment1"));
            let Some(((attached0, a0), (attached1, a1))) = ends else {
                continue;
            };
            // Its parts are its attachments' parents, which a bone hung
            // elsewhere doesn't change; a welded group counts as one part.
            if part0.is_none_or(|part0| group(part0) != group(attached0))
                || attached1 != part1
                || !scene.meshes.contains_key(&attached0)
            {
                log::warn!(
                    "{name}'s bone was moved in Blender to join other parts than its attachments \
                     are in, and an AnimationConstraint joins the parts of its attachments, so it \
                     is kept as they say"
                );
                continue;
            }
            let ends = [(attached0, a0), (part1, a1)];
            let attachment = |dom: &WeakDom, end: (usize, usize)| {
                world(end.0).mul(&generic_frame(dom, end.1, "CFrame"))
            };
            let is_kept = generic::agree_at(
                &attachment(dom, ends[0]).mul(&generic_frame(dom, a1, "CFrame").inverse()),
                &world(part1),
                scale(&[attached0, part1, a0, a1]),
            ) && (!is_skinned
                || generic::agree_at(&attachment(dom, ends[1]), &joint, scale(&[part1, a1, bone])));
            if is_kept {
                continue;
            }
            // The bone's rest on each part is its attachment's CFrame; one
            // already there keeps its value.
            let mut is_moved = false;
            for (part, end) in ends {
                let noise = scale(&[part, end, bone]);
                if generic::agree_at(&attachment(dom, (part, end)), &joint, noise) {
                    continue;
                }
                let stored = match scene.moved.get(&end) {
                    Some(stored) => Some(*stored),
                    None => match value(dom, end, "CFrame") {
                        Some(Variant::CFrame(cframe)) => Some(cframe),
                        _ => None,
                    },
                };
                if scene.moved.contains_key(&end) {
                    log::warn!(
                        "{}'s empty was moved off {name}'s bone in Blender, and the bone is the \
                         joint, so the attachment is where the bone puts it: move the bone in \
                         edit mode to move the joint",
                        name_of(dom, end)
                    );
                }
                let native = world(part).inverse().mul(&joint);
                let cframe = generic::merged_cframe(stored.as_ref(), &native, noise);
                dom.get_by_ref_mut(scene.referents[&end])
                    .unwrap()
                    .properties
                    .insert("CFrame".into(), Variant::CFrame(cframe));
                is_moved = true;
            }
            if is_moved {
                moved_constraints.push(name.clone());
            }
            continue;
        }
        let is_kept = part0.is_some_and(|part0| {
            joint_pair(dom, bone).is_some_and(|((generic0, generic1), offset)| {
                is_same_pair((generic0, generic1), (part0, part1))
                    && generic::agree_at(
                        &world(generic0).mul(&offset),
                        &world(generic1),
                        scale(&[generic0, generic1]),
                    )
                    && (!is_skinned
                        || generic::agree_at(
                            &world(generic1).mul(&generic_frame(dom, bone, "C1")),
                            &joint,
                            scale(&[generic1, bone]),
                        ))
            })
        });
        if is_kept {
            continue;
        }
        // The bone's rest on each part; a side whose part and frame are
        // still the generic ones keeps its generic value.
        let generic_parts = (
            node_named(dom, bone, "Part0"),
            node_named(dom, bone, "Part1"),
        );
        let side = |dom: &WeakDom, part: usize, generic_part: Option<usize>, property: &str| {
            let native = world(part).inverse().mul(&joint);
            let generic = generic_frame(dom, bone, property);
            let is_generic = generic_part == Some(part)
                && generic::agree_at(&world(part).mul(&generic), &joint, scale(&[part, bone]));
            if is_generic {
                return None;
            }
            let stored = match value(dom, bone, property) {
                Some(Variant::CFrame(cframe)) if generic_part == Some(part) => Some(cframe),
                _ => None,
            };
            Some(generic::merged_cframe(
                stored.as_ref(),
                &native,
                scale(&[part, bone]),
            ))
        };
        let c1 = side(dom, part1, generic_parts.1, "C1");
        let c0 = part0.and_then(|part0| side(dom, part0, generic_parts.0, "C0"));
        moved_joints.push(name.clone());
        let instance = dom.get_by_ref_mut(referent).unwrap();
        instance
            .properties
            .insert("Part1".into(), Variant::Ref(scene.referents[&part1]));
        if let Some(c1) = c1 {
            instance.properties.insert("C1".into(), Variant::CFrame(c1));
        }
        if let Some(part0) = part0 {
            instance
                .properties
                .insert("Part0".into(), Variant::Ref(scene.referents[&part0]));
            if let Some(c0) = c0 {
                instance.properties.insert("C0".into(), Variant::CFrame(c0));
            }
        }
    }
    if !moved_joints.is_empty() {
        log::warn!(
            "The joints {} aren't at their rest: their bones were moved in Blender, or the file was \
             exported posed, which Blender writes as the bones' rest. Their C0 and C1 are taken \
             from the bones, so a pose is kept as the joints' rest",
            moved_joints.join(", ")
        );
    }
    if !moved_constraints.is_empty() {
        log::warn!(
            "The AnimationConstraints {} aren't at their rest: their bones were moved in Blender, or \
             the file was exported posed, which Blender writes as the bones' rest. Their \
             attachments' CFrames are taken from the bones, so a pose is kept as the joints' rest",
            moved_constraints.join(", ")
        );
    }

    // Welds: a mesh under a mesh, its weld's empty under it.
    let mut has_native_weld = HashSet::new();
    let mut used = HashSet::new();
    for &part in &parts {
        let Link::Weld { from } = hierarchy.link(part) else {
            continue;
        };
        let (Some(&part_referent), Some(&from_referent)) =
            (scene.referents.get(&part), scene.referents.get(&from))
        else {
            continue;
        };
        if let Some(weld) = native_weld(dom, part, from) {
            used.insert(weld);
            has_native_weld.insert(part);
            if !is_weld_class(database, class(weld)) {
                continue;
            }
            let Some(((part0, part1), offset)) = weld_pair(dom, weld) else {
                continue;
            };
            if generic::agree_at(
                &world(part0).mul(&offset),
                &world(part1),
                scale(&[part0, part1]),
            ) {
                continue;
            }
            let c1 = generic_frame(dom, weld, "C1");
            let c0 = world(part0).inverse().mul(&world(part1)).mul(&c1);
            let stored = match value(dom, weld, "C0") {
                Some(Variant::CFrame(cframe)) => Some(cframe),
                _ => None,
            };
            let c0 = generic::merged_cframe(stored.as_ref(), &c0, scale(&[part0, part1]));
            let instance = dom.get_by_ref_mut(scene.referents[&weld]).unwrap();
            instance.properties.insert("C0".into(), Variant::CFrame(c0));
            continue;
        }
        let name = name_of(dom, part);
        let mut builder = rbx_dom_weak::InstanceBuilder::new("Weld").with_name(name.as_str());
        for (property, value) in defaults(database, "Weld") {
            builder = builder.with_property(property.as_str(), value);
        }
        builder = builder
            .with_property("Part0", Variant::Ref(from_referent))
            .with_property("Part1", Variant::Ref(part_referent))
            .with_property(
                "C0",
                Variant::CFrame(to_model::cframe(&world(from).inverse().mul(&world(part)))),
            )
            .with_property("C1", Variant::CFrame(to_model::cframe(&Frame::IDENTITY)));
        dom.insert(part_referent, builder);
    }
    for weld in 0..hierarchy.kinds.len() {
        if used.contains(&weld)
            || !weld_class(weld)
            || !scene.referents.contains_key(&weld)
            || !is_enabled(dom, weld)
        {
            continue;
        }
        let Some(((part0, part1), _)) = weld_pair(dom, weld) else {
            continue;
        };
        if let Some(under) = hierarchy.parents[weld]
            && (under == part0 || under == part1)
            && scene.meshes.contains_key(&under)
            && !has_native_weld.contains(&under)
        {
            log::warn!(
                "{}'s meshes are no longer one under the other in Blender, so it holds them as its \
                 own properties say, and Roblox will pull the parts back together",
                name_of(dom, weld)
            );
        }
    }
    files
}
