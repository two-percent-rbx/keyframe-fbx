//! Writes `rigs/R15.rbxmx`, a Roblox R15 rig for `keyframe-fbx to-fbx`, from
//! the numbers below:
//!
//! ```text
//! cargo run --example make_r15_rig
//! ```
//!
//! Each joint is a Motor6D in the part it moves, named as Roblox names the
//! R15's, with a pair of rig attachments at its C0 and C1, as Roblox builds a
//! joint from the attachments of one name on its two parts. The parts' places
//! and the joints' offsets are the R15's as the Roblox rig plugin for Blender
//! gives them, to four places, and no part is turned.

use rbx_dom_weak::{
    InstanceBuilder, WeakDom,
    types::{CFrame, Matrix3, Ref, Vector3},
};
use std::collections::HashMap;

/// The part a joint moves, the part it hangs from, the joint's name, the
/// moved part's position, and C0 and C1's positions.
type Joint = (
    &'static str,
    &'static str,
    &'static str,
    [f32; 3],
    [f32; 3],
    [f32; 3],
);

#[rustfmt::skip]
const JOINTS: [Joint; 15] = [
    ("LowerTorso", "HumanoidRootPart", "Root", [0.0, 2.2, 0.0], [0.0, -1.0, 0.0], [0.0, -0.2, 0.0]),
    ("RightUpperLeg", "LowerTorso", "RightHip", [0.5, 1.5792, 0.0], [0.5, -0.2, 0.0], [0.0, 0.4208, -0.0001]),
    ("RightLowerLeg", "RightUpperLeg", "RightKnee", [0.5, 0.7991, 0.0], [0.0, -0.4009, 0.0], [0.0, 0.3792, 0.0]),
    ("RightFoot", "RightLowerLeg", "RightAnkle", [0.5, 0.15, 0.0], [0.0, -0.5472, 0.0001], [0.0, 0.1019, 0.0001]),
    ("LeftUpperLeg", "LowerTorso", "LeftHip", [-0.5, 1.5792, 0.0], [-0.5, -0.2, 0.0], [0.0, 0.4208, 0.0]),
    ("LeftLowerLeg", "LeftUpperLeg", "LeftKnee", [-0.5, 0.7991, 0.0], [0.0, -0.4011, 0.0], [0.0, 0.379, 0.0]),
    ("LeftFoot", "LeftLowerLeg", "LeftAnkle", [-0.5, 0.15, 0.0], [0.0, -0.5472, 0.0], [0.0, 0.1019, 0.0]),
    ("UpperTorso", "LowerTorso", "Waist", [0.0, 3.2, 0.0], [0.0, 0.2, 0.0], [0.0, -0.8, 0.0]),
    ("RightUpperArm", "UpperTorso", "RightShoulder", [1.5, 3.3687, 0.0], [1.0, 0.563, 0.0], [-0.5, 0.3943, 0.0]),
    ("RightLowerArm", "RightUpperArm", "RightElbow", [1.5, 2.7759, 0.0], [0.0, -0.3342, 0.0], [0.0, 0.2586, 0.0]),
    ("RightHand", "RightLowerArm", "RightWrist", [1.5, 2.15, 0.0], [0.0, -0.5009, 0.0], [0.0, 0.125, 0.0]),
    ("LeftUpperArm", "UpperTorso", "LeftShoulder", [-1.5, 3.3687, 0.0], [-1.0, 0.563, 0.0], [0.5, 0.3943, 0.0]),
    ("LeftLowerArm", "LeftUpperArm", "LeftElbow", [-1.5, 2.7759, 0.0], [0.0005, -0.3341, 0.0], [0.0005, 0.2587, 0.0]),
    ("LeftHand", "LeftLowerArm", "LeftWrist", [-1.5, 2.15, 0.0], [0.0005, -0.5009, 0.0], [0.0005, 0.125, 0.0]),
    ("Head", "UpperTorso", "Neck", [0.0, 4.5, 0.0], [0.0, 0.8, 0.0], [0.0, -0.5, 0.0]),
];
const ROOT: (&str, [f32; 3]) = ("HumanoidRootPart", [0.0, 3.0, 0.0]);

fn at([x, y, z]: [f32; 3]) -> CFrame {
    CFrame::new(Vector3::new(x, y, z), Matrix3::identity())
}

fn attachment(name: &str, position: [f32; 3]) -> InstanceBuilder {
    InstanceBuilder::new("Attachment")
        .with_name(name)
        .with_property("CFrame", at(position))
}

fn main() {
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("R15"),
    );
    let mut parts: HashMap<&str, Ref> = HashMap::new();
    let part = |name: &str, position| {
        InstanceBuilder::new("Part")
            .with_name(name)
            .with_property("CFrame", at(position))
    };
    parts.insert(ROOT.0, dom.insert(model, part(ROOT.0, ROOT.1)));
    for (name, _, _, position, _, _) in JOINTS {
        parts.insert(name, dom.insert(model, part(name, position)));
    }
    for (name, parent, joint, _, c0, c1) in JOINTS {
        let rig_attachment = format!("{joint}RigAttachment");
        dom.insert(parts[parent], attachment(&rig_attachment, c0));
        dom.insert(parts[name], attachment(&rig_attachment, c1));
        dom.insert(
            parts[name],
            InstanceBuilder::new("Motor6D")
                .with_name(joint)
                .with_property("Part0", parts[parent])
                .with_property("Part1", parts[name])
                .with_property("C0", at(c0))
                .with_property("C1", at(c1)),
        );
    }
    dom.get_by_ref_mut(model)
        .unwrap()
        .properties
        .insert("PrimaryPart".into(), parts[ROOT.0].into());

    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/rigs/R15.rbxmx");
    let file = std::fs::File::create(path).expect("rigs/R15.rbxmx can be written");
    rbx_xml::to_writer_default(std::io::BufWriter::new(file), &dom, &[model])
        .expect("the rig can be written as XML");
    println!("wrote {path}");
}
