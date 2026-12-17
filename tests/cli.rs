use std::{fs, path::Path};

use assert_cmd::Command;
use tempfile::TempDir;

fn fixture(name: &str) -> &'static Path {
    match name {
        "prime" => Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/prime.fbx"
        )),
        "held" => Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/held.fbx"
        )),
        "rigged_watch" => Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/rigged_watch.fbx"
        )),
        "rigged_watch_posed" => Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/rigged_watch_posed.fbx"
        )),
        _ => panic!("No fixture named {name}"),
    }
}

fn rbx_fbx() -> Command {
    Command::cargo_bin("rbx-fbx").unwrap()
}

fn copy_fixture(name: &str, to: &Path) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::copy(fixture(name), to).unwrap();
}

#[test]
fn to_keyframes_writes_a_keyframe_sequence_beside_the_input() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("prime.fbx");
    copy_fixture("prime", &input);

    rbx_fbx().arg("to-keyframes").arg(&input).assert().success();

    let rbxm = fs::read(dir.path().join("prime.rbxm")).unwrap();
    let dom = rbx_binary::from_reader(rbxm.as_slice()).unwrap();
    let sequence = dom.get_by_ref(dom.root().children()[0]).unwrap();
    assert_eq!(sequence.class, "KeyframeSequence");
    assert_eq!(sequence.name, "prime");
}

#[test]
fn to_keyframes_converts_the_same_every_run() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("prime.fbx");
    copy_fixture("prime", &input);

    let mut outputs = Vec::new();
    for run in ["first.rbxm", "second.rbxm"] {
        let output = dir.path().join(run);
        rbx_fbx()
            .arg("to-keyframes")
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .assert()
            .success();
        outputs.push(fs::read(output).unwrap());
    }
    assert!(
        outputs[0] == outputs[1],
        "Two runs converted the FBX differently"
    );
}

#[test]
fn to_keyframes_writes_xml_for_an_rbxmx_output() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("held.fbx");
    copy_fixture("held", &input);
    let output = dir.path().join("held.rbxmx");

    rbx_fbx()
        .arg("to-keyframes")
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .assert()
        .success();

    let xml = fs::read_to_string(output).unwrap();
    assert!(xml.starts_with("<roblox"), "{}", &xml[..40.min(xml.len())]);
    assert!(xml.contains("KeyframeSequence"));
}

#[test]
fn to_keyframes_mirrors_a_folder() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("in");
    copy_fixture("prime", &input.join("a/prime.fbx"));
    copy_fixture("held", &input.join("b/c/held.FBX"));
    fs::write(input.join("notes.txt"), "not an animation").unwrap();
    let output = dir.path().join("out");

    rbx_fbx()
        .arg("to-keyframes")
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .args(["--format", "rbxmx"])
        .assert()
        .success();

    assert!(output.join("a/prime.rbxmx").is_file());
    assert!(output.join("b/c/held.rbxmx").is_file());
    assert!(!output.join("notes.rbxmx").exists());
}

#[test]
fn to_keyframes_without_an_output_writes_beside_each_input() {
    let dir = TempDir::new().unwrap();
    copy_fixture("prime", &dir.path().join("a/prime.fbx"));

    rbx_fbx()
        .arg("to-keyframes")
        .arg(dir.path())
        .assert()
        .success();

    assert!(dir.path().join("a/prime.rbxm").is_file());
}

#[test]
fn to_keyframes_names_the_file_that_failed() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("broken.fbx");
    fs::write(&input, "not an fbx").unwrap();

    let assert = rbx_fbx().arg("to-keyframes").arg(&input).assert().failure();
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
    assert!(stderr.contains("broken.fbx"), "{stderr}");
    assert!(!dir.path().join("broken.rbxm").exists());
}

#[test]
fn to_keyframes_keeps_going_after_a_failed_file() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("a_broken.fbx"), "not an fbx").unwrap();
    copy_fixture("prime", &dir.path().join("prime.fbx"));

    let assert = rbx_fbx()
        .arg("to-keyframes")
        .arg(dir.path())
        .assert()
        .failure();
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
    assert!(stderr.contains("a_broken.fbx"), "{stderr}");
    assert!(dir.path().join("prime.rbxm").is_file());
}

#[test]
fn to_keyframes_rejects_a_missing_input() {
    let dir = TempDir::new().unwrap();
    let assert = rbx_fbx()
        .arg("to-keyframes")
        .arg(dir.path().join("missing.fbx"))
        .assert()
        .failure();
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
    assert!(stderr.contains("missing.fbx"), "{stderr}");
}

const R15: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/rigs/R15.rbxmx");

/// Converts the prime fixture into a KeyframeSequence at `to`, an .rbxm or
/// .rbxmx, to export.
fn prime_sequence(to: &Path) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    rbx_fbx()
        .arg("to-keyframes")
        .arg(fixture("prime"))
        .arg("-o")
        .arg(to)
        .assert()
        .success();
}

fn is_fbx(path: &Path) -> bool {
    fs::read(path).is_ok_and(|bytes| bytes.starts_with(b"Kaydara FBX Binary  \0"))
}

/// A watch: a part with the wrist's rig attachment, which the R15 has on
/// both the forearm and the hand, and a dial jointed to it.
fn write_watch(to: &Path) {
    use rbx_dom_weak::{
        InstanceBuilder, WeakDom,
        types::{CFrame, Matrix3, Vector3},
    };
    let at = |y: f32| CFrame::new(Vector3::new(0.0, y, 0.0), Matrix3::identity());
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let model = dom.insert(
        dom.root_ref(),
        InstanceBuilder::new("Model").with_name("Watch"),
    );
    let device = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("WristDevice")
            .with_property("CFrame", at(0.0))
            .with_child(InstanceBuilder::new("Attachment").with_name("LeftWristRigAttachment")),
    );
    let dial = dom.insert(
        model,
        InstanceBuilder::new("Part")
            .with_name("WristDial")
            .with_property("CFrame", at(0.25)),
    );
    dom.insert(
        dial,
        InstanceBuilder::new("Motor6D")
            .with_property("Part0", device)
            .with_property("Part1", dial)
            .with_property("C0", at(0.25)),
    );
    let mut bytes = Vec::new();
    rbx_binary::to_writer(&mut bytes, &dom, &[model]).unwrap();
    fs::write(to, bytes).unwrap();
}

#[test]
fn to_fbx_writes_an_fbx_beside_the_input() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("prime.rbxm");
    prime_sequence(&input);

    rbx_fbx()
        .arg("to-fbx")
        .arg(&input)
        .args(["--rig", R15])
        .assert()
        .success();

    assert!(is_fbx(&dir.path().join("prime.fbx")));
}

#[test]
fn to_fbx_mirrors_a_folder_and_keeps_going_after_a_failed_file() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("in");
    prime_sequence(&input.join("a/prime.rbxm"));
    prime_sequence(&input.join("b/c/prime.rbxmx"));
    fs::write(input.join("a/broken.rbxm"), "not a model").unwrap();
    fs::write(input.join("notes.txt"), "not an animation").unwrap();
    let output = dir.path().join("out");

    let assert = rbx_fbx()
        .arg("to-fbx")
        .arg(&input)
        .args(["--rig", R15])
        .arg("-o")
        .arg(&output)
        .assert()
        .failure();

    let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
    assert!(stderr.contains("broken.rbxm"), "{stderr}");
    assert!(is_fbx(&output.join("a/prime.fbx")));
    assert!(is_fbx(&output.join("b/c/prime.fbx")));
    assert!(!output.join("a/broken.fbx").exists());
    assert!(!output.join("notes.fbx").exists());
}

#[test]
fn to_fbx_needs_a_rig() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("prime.rbxm");
    prime_sequence(&input);

    rbx_fbx().arg("to-fbx").arg(&input).assert().failure();
    assert!(!dir.path().join("prime.fbx").exists());
}

#[test]
fn to_fbx_joins_a_rig_on_the_part_after_the_at() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("prime.rbxm");
    prime_sequence(&input);
    let watch = dir.path().join("watch.rbxm");
    write_watch(&watch);

    let assert = rbx_fbx()
        .arg("to-fbx")
        .arg(&input)
        .args(["--rig", R15, "--rig"])
        .arg(&watch)
        .assert()
        .failure();
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
    assert!(
        stderr.contains("can join LeftHand, LeftLowerArm"),
        "{stderr}"
    );

    rbx_fbx()
        .arg("to-fbx")
        .arg(&input)
        .args(["--rig", R15, "--rig"])
        .arg(format!("{}@LeftLowerArm", watch.display()))
        .assert()
        .success();
    assert!(is_fbx(&dir.path().join("prime.fbx")));
}

/// Each MeshPart's name and the URI of its mesh, empty without one.
fn mesh_ids(rbxm: &Path) -> Vec<(String, String)> {
    let dom = rbx_binary::from_reader(fs::read(rbxm).unwrap().as_slice()).unwrap();
    let mut ids: Vec<(String, String)> = dom
        .descendants()
        .filter(|instance| instance.class == "MeshPart")
        .map(|part| {
            let uri = match part.properties.get(&rbx_dom_weak::ustr("MeshContent")) {
                Some(rbx_dom_weak::types::Variant::Content(content)) => {
                    content.as_uri().unwrap_or_default().to_owned()
                }
                _ => String::new(),
            };
            (part.name.clone(), uri)
        })
        .collect();
    ids.sort();
    ids
}

#[test]
fn to_model_writes_the_model_and_a_mesh_for_each_part() {
    let dir = TempDir::new().unwrap();
    let output = dir.path().join("out").join("watch.rbxm");
    let meshes = dir.path().join("meshes");
    rbx_fbx()
        .arg("to-model")
        .arg(fixture("rigged_watch"))
        .arg("-o")
        .arg(&output)
        .arg("--meshes")
        .arg(&meshes)
        .args(["--mesh-prefix", "rbxasset://models/watch"])
        .assert()
        .success();

    let ids = mesh_ids(&output);
    assert_eq!(ids.len(), 12);
    for (name, uri) in &ids {
        assert_eq!(uri, &format!("rbxasset://models/watch/{name}.mesh"));
        let mesh = fs::read(meshes.join(format!("{name}.mesh"))).unwrap();
        assert!(mesh.starts_with(b"version 2.00\n"), "{name}");
    }
    let dom = rbx_binary::from_reader(fs::read(&output).unwrap().as_slice()).unwrap();
    let model = dom.get_by_ref(dom.root().children()[0]).unwrap();
    assert_eq!(model.name, "rigged_watch");
}

#[test]
fn to_model_pivots_on_the_origin() {
    let dir = TempDir::new().unwrap();
    let output = dir.path().join("watch.rbxm");
    rbx_fbx()
        .arg("to-model")
        .arg(fixture("rigged_watch"))
        .arg("-o")
        .arg(&output)
        .arg("--meshes")
        .arg(dir.path().join("meshes"))
        .assert()
        .success();

    let dom = rbx_binary::from_reader(fs::read(&output).unwrap().as_slice()).unwrap();
    let model = dom.get_by_ref(dom.root().children()[0]).unwrap();
    assert!(
        model
            .properties
            .contains_key(&rbx_dom_weak::ustr("PrimaryPart"))
    );
    assert_eq!(
        model.properties.get(&rbx_dom_weak::ustr("WorldPivotData")),
        Some(&rbx_dom_weak::types::Variant::OptionalCFrame(Some(
            rbx_dom_weak::types::CFrame::new(
                rbx_dom_weak::types::Vector3::new(0.0, 0.0, 0.0),
                rbx_dom_weak::types::Matrix3::identity(),
            )
        )))
    );
}

#[test]
fn to_model_leaves_the_mesh_ids_empty_without_a_prefix() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("watch.fbx");
    fs::copy(fixture("rigged_watch"), &input).unwrap();
    rbx_fbx()
        .arg("to-model")
        .arg(&input)
        .arg("--meshes")
        .arg(dir.path().join("meshes"))
        .assert()
        .success();
    let ids = mesh_ids(&dir.path().join("watch.rbxm"));
    assert_eq!(ids.len(), 12);
    assert!(ids.iter().all(|(_, uri)| uri.is_empty()));
}

#[test]
fn to_model_writes_only_an_rbxm() {
    let dir = TempDir::new().unwrap();
    rbx_fbx()
        .arg("to-model")
        .arg(fixture("rigged_watch"))
        .arg("-o")
        .arg(dir.path().join("watch.rbxmx"))
        .arg("--meshes")
        .arg(dir.path())
        .assert()
        .failure();
}

fn build_model(fixture_name: &str, to: &Path) {
    let dir = to.parent().unwrap();
    rbx_fbx()
        .arg("to-model")
        .arg(fixture(fixture_name))
        .arg("-o")
        .arg(to)
        .arg("--meshes")
        .arg(dir.join("meshes"))
        .assert()
        .success();
}

#[test]
fn compare_passes_the_same_model_and_leaves_out_what_an_upload_makes() {
    let dir = TempDir::new().unwrap();
    let expected = dir.path().join("expected.rbxm");
    let built = dir.path().join("built.rbxm");
    build_model("rigged_watch", &expected);
    rbx_fbx()
        .arg("to-model")
        .arg(fixture("rigged_watch"))
        .arg("-o")
        .arg(&built)
        .arg("--meshes")
        .arg(dir.path().join("meshes"))
        .arg("--mesh-prefix")
        .arg("rbxasset://models/watch")
        .assert()
        .success();

    let output = rbx_fbx()
        .arg("compare")
        .arg(&expected)
        .arg(&built)
        .assert()
        .success();
    let stdout = String::from_utf8(output.get_output().stdout.clone()).unwrap();
    assert!(stdout.contains("compared 26 instances"), "{stdout}");
    assert!(
        stdout.contains("MeshId (names where the mesh lives"),
        "{stdout}"
    );
    assert!(
        stdout.contains("no differences past the tolerances"),
        "{stdout}"
    );
}

#[test]
fn compare_names_each_difference_and_exits_with_1() {
    let dir = TempDir::new().unwrap();
    let expected = dir.path().join("rest.rbxm");
    let built = dir.path().join("posed.rbxm");
    build_model("rigged_watch", &expected);
    build_model("rigged_watch_posed", &built);

    let output = rbx_fbx()
        .arg("compare")
        .arg(&expected)
        .arg(&built)
        .assert()
        .code(1);
    let stdout = String::from_utf8(output.get_output().stdout.clone()).unwrap();
    assert!(stdout.contains("5 differences:"), "{stdout}");
    assert!(
        stdout.contains("  WristDialRing.WristDialRing: C0 is CFrame at"),
        "{stdout}"
    );
    // Each model is named after its file.
    assert!(
        stdout.contains(r#"  model: Name is "rigged_watch_posed", not "rigged_watch""#),
        "{stdout}"
    );
    let stderr = String::from_utf8(output.get_output().stderr.clone()).unwrap();
    assert!(
        stderr.contains("error: 5 differences past the tolerances"),
        "{stderr}"
    );
}

#[test]
fn compare_rejects_a_missing_file_and_a_file_that_is_no_model() {
    let dir = TempDir::new().unwrap();
    let model = dir.path().join("watch.rbxm");
    build_model("rigged_watch", &model);
    let compare = |built: &Path| {
        let assert = rbx_fbx()
            .arg("compare")
            .arg(&model)
            .arg(built)
            .assert()
            .code(1);
        String::from_utf8(assert.get_output().stderr.clone()).unwrap()
    };
    assert!(compare(&dir.path().join("nothing.rbxm")).contains("Failed to read"));
    let text = dir.path().join("text.rbxm");
    fs::write(&text, "not a model").unwrap();
    assert!(compare(&text).contains("Failed to compare"));
}
