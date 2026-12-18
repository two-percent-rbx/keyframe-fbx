use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use anyhow::{Context, bail};
use clap::{Parser, Subcommand, ValueEnum};
use walkdir::WalkDir;

mod delivery;
mod tree_commands;

#[derive(Parser)]
#[command(
    version,
    about = "Converts between FBX files and Roblox instances: animations to KeyframeSequences, and back"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
#[allow(clippy::enum_variant_names)]
enum Command {
    /// Convert FBX animations into KeyframeSequences
    ///
    /// The input is an .fbx file or a folder, which is searched for .fbx
    /// files, and each becomes one KeyframeSequence named after the file.
    ToKeyframes {
        /// An .fbx file, or a folder of them
        input: PathBuf,

        /// The file to write, or the folder to write into
        ///
        /// A file ending in .rbxm or .rbxmx is written as that format. A
        /// folder gets each converted file at its path under the input.
        /// Without it each file is written beside its input.
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// The format of files whose name doesn't say it
        #[arg(short, long, value_enum, default_value_t = Format::Rbxm)]
        format: Format,
    },
    /// Export KeyframeSequences as FBX animations
    ///
    /// The input is an .rbxm or .rbxmx file holding a KeyframeSequence, or a
    /// folder, which is searched for them, and each becomes one .fbx of the
    /// skeleton the rigs make.
    ToFbx {
        /// An .rbxm or .rbxmx file, or a folder of them
        input: PathBuf,

        /// A rigged model, .rbxm or .rbxmx, whose joints are the skeleton's
        ///
        /// Give the first rig, such as the R15, then any others, each joined
        /// by its root: a root named after a part the skeleton has is that
        /// part, and any other is joined to a part by an attachment of one
        /// name on both. `watch.rbxm@LeftLowerArm` joins on the part named
        /// after the @, where more than one part has such an attachment.
        #[arg(long = "rig", required = true, value_name = "MODEL[@PART]")]
        rigs: Vec<String>,

        /// The file to write, or the folder to write into
        ///
        /// A folder gets each .fbx at its path under the input. Without it
        /// each file is written beside its input.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Build a Roblox model from an FBX of meshes, an armature and empties
    ///
    /// Each mesh becomes a MeshPart, each bone that carries a mesh a Motor6D,
    /// each mesh hanging from another a Weld and each empty an Attachment,
    /// in one Model named after the file. Each part's mesh is written as
    /// <PART>.mesh into the meshes folder.
    ToModel {
        /// An .fbx file
        input: PathBuf,

        /// The .rbxm to write; beside the input without it
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// The folder to write each part's .mesh into
        #[arg(long, value_name = "DIR")]
        meshes: PathBuf,

        /// What each part's MeshId starts with, its mesh file's name after
        /// it, such as rbxasset://models/watch/; the MeshIds are left empty
        /// without it
        #[arg(long, value_name = "PREFIX")]
        mesh_prefix: Option<String>,
    },
    /// Export a Roblox model's tree as an FBX that Blender opens
    ///
    /// Every instance becomes a node with its class and every property as
    /// custom properties; parts are meshes and joints bones, as
    /// docs/mapping.md says. A MeshPart's or file mesh's mesh and each
    /// image a material holds are read from the assets folder by asset id,
    /// <ID>.mesh and <ID>.png (or .jpg, .tga, .bmp), or downloaded with your
    /// Open Cloud API key and saved there, and so is each layered clothing
    /// cage's mesh; a part's mesh neither gives is a placeholder box, and a
    /// cage or an image keeps its URI.
    Export {
        /// An .rbxm or .rbxmx file
        input: PathBuf,

        /// The .fbx to write; beside the input without it
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// The folder of assets by asset id, <ID>.mesh and <ID>.png (or
        /// .jpg, .tga, .bmp), which an asset downloaded is saved into; a
        /// download that is no image is kept as <ID>.bin
        #[arg(long, value_name = "DIR")]
        assets: Option<PathBuf>,

        /// The Open Cloud API key to download meshes and images with, which
        /// needs legacy-asset manage; RBX_FBX_API_KEY without it, which keeps
        /// the key out of the command line. Without either, nothing is
        /// downloaded.
        #[arg(long, value_name = "KEY")]
        api_key: Option<String>,

        /// Print the URI of each asset the tree asks for, one a line, and
        /// write nothing
        #[arg(long)]
        list_assets: bool,

        /// Write each union (UnionOperation, IntersectOperation) as a
        /// MeshPart of its solved shape, in its place with its properties
        /// that a MeshPart has, whose mesh import writes as a new file;
        /// without it a union is a mesh of its shape that comes back a union
        #[arg(long = "unions-as-meshparts")]
        unions_as_mesh_parts: bool,
    },
    /// Build a Roblox model from an FBX that export wrote, or any FBX
    ///
    /// Writes the .rbxm and, for each mesh and image the FBX holds, a file
    /// named after its instance's id and property (12.MeshContent.mesh,
    /// 40.ColorMapContent.png), the property left empty, with files.json: each file's instance, property,
    /// previous URI and whether it is unchanged, for a tool to fill the ids
    /// from.
    Import {
        /// An .fbx file
        input: PathBuf,

        /// The .rbxm to write; beside the input without it
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// The folder to write the files and files.json into; the output's
        /// name with .files without it
        #[arg(long, value_name = "DIR")]
        files: Option<PathBuf>,
    },
    /// Compare a built model with the one it replaces
    ///
    /// Both are .rbxm or .rbxmx files holding one model. Prints each
    /// instance, property, attribute or tag of the built model that isn't the
    /// expected model's, within 0.001 studs, 0.1 degrees and 0.000001 for any
    /// other number, and exits with 1 if there is any. The meshes' shapes
    /// aren't compared, and neither are the properties of a mesh's upload.
    Compare {
        /// The model that is right
        expected: PathBuf,

        /// The model to check, such as one `to-model` wrote
        built: PathBuf,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// A binary model, .rbxm
    Rbxm,
    /// An XML model, .rbxmx
    Rbxmx,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Rbxm => "rbxm",
            Self::Rbxmx => "rbxmx",
        }
    }

    fn of_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        if extension.eq_ignore_ascii_case("rbxm") {
            Some(Self::Rbxm)
        } else if extension.eq_ignore_ascii_case("rbxmx") {
            Some(Self::Rbxmx)
        } else {
            None
        }
    }
}

fn main() -> ExitCode {
    let logger = env_logger::Builder::new()
        .filter_level(log::LevelFilter::Warn)
        .parse_default_env()
        .format_timestamp(None)
        .build();
    log::set_max_level(logger.filter());
    log::set_boxed_logger(Box::new(delivery::KeyOut(logger))).expect("no logger is set before");

    let Cli { command } = Cli::parse();
    let result = match command {
        Command::ToKeyframes {
            input,
            output,
            format,
        } => to_keyframes(&input, output.as_deref(), format),
        Command::ToFbx {
            input,
            rigs,
            output,
        } => to_fbx(&input, &rigs, output.as_deref()),
        Command::ToModel {
            input,
            output,
            meshes,
            mesh_prefix,
        } => to_model(&input, output.as_deref(), &meshes, mesh_prefix.as_deref()),
        Command::Export {
            input,
            output,
            assets,
            api_key,
            list_assets,
            unions_as_mesh_parts,
        } => {
            if list_assets {
                tree_commands::list_assets(&input).map(|uris| {
                    for uri in uris {
                        println!("{uri}");
                    }
                })
            } else {
                let key = tree_commands::api_key(api_key);
                tree_commands::export(
                    &tree_commands::Export {
                        input: &input,
                        output: output.as_deref(),
                        assets: assets.as_deref(),
                        key: key.as_deref(),
                        unions_as_mesh_parts,
                    },
                    &delivery::Delivery::new(),
                )
                .map(|_| ())
            }
        }
        Command::Import {
            input,
            output,
            files,
        } => tree_commands::import(&tree_commands::Import {
            input: &input,
            output: output.as_deref(),
            files: files.as_deref(),
        })
        .map(|_| ()),
        Command::Compare { expected, built } => compare(&expected, &built),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn is_fbx(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("fbx"))
}

fn to_keyframes(input: &Path, output: Option<&Path>, format: Format) -> anyhow::Result<()> {
    if input.is_dir() {
        return folder_to_keyframes(input, output, format);
    }
    if !input.is_file() {
        bail!("{} does not exist", input.display());
    }

    let (path, format) = match output {
        Some(output) => match Format::of_path(output) {
            Some(format) => (output.to_path_buf(), format),
            None if output.is_dir() || output.extension().is_none() => {
                let name = input.with_extension(format.extension());
                (output.join(name.file_name().unwrap_or_default()), format)
            }
            None => bail!(
                "{}: an output file ends in .rbxm or .rbxmx",
                output.display()
            ),
        },
        None => (input.with_extension(format.extension()), format),
    };
    convert(input, &path, format)
}

fn folder_to_keyframes(input: &Path, output: Option<&Path>, format: Format) -> anyhow::Result<()> {
    if let Some(output) = output
        && (output.is_file() || Format::of_path(output).is_some())
    {
        bail!(
            "{} is a folder, so the output is a folder too",
            input.display()
        );
    }
    convert_folder(input, output, ".fbx", is_fbx, |file, out| {
        convert(file, &out.with_extension(format.extension()), format)
    })
}

/// Converts every file under `input` that `is_input` takes, each to its path
/// under `output`, or beside it. A file that fails is named, and the rest are
/// still converted.
fn convert_folder(
    input: &Path,
    output: Option<&Path>,
    kind: &str,
    is_input: fn(&Path) -> bool,
    convert: impl Fn(&Path, &Path) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut converted = 0;
    let mut failures = Vec::new();
    for entry in WalkDir::new(input).sort_by_file_name() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                eprintln!("error: {error}");
                failures.push(error.path().unwrap_or(input).to_path_buf());
                continue;
            }
        };
        if !entry.file_type().is_file() || !is_input(entry.path()) {
            continue;
        }

        let relative = entry
            .path()
            .strip_prefix(input)
            .context("A file was found outside the input folder")?;
        match convert(entry.path(), &output.unwrap_or(input).join(relative)) {
            Ok(()) => converted += 1,
            Err(error) => {
                eprintln!("error: {error:#}");
                failures.push(entry.path().to_path_buf());
            }
        }
    }

    if converted == 0 && failures.is_empty() {
        bail!("No {kind} files in {}", input.display());
    }
    if !failures.is_empty() {
        bail!("{} failed and {converted} converted", failures.len());
    }
    println!("Converted {converted} files");
    Ok(())
}

fn convert(input: &Path, output: &Path, format: Format) -> anyhow::Result<()> {
    let name = input
        .file_stem()
        .and_then(OsStr::to_str)
        .with_context(|| format!("{} has no file name", input.display()))?;
    let data = fs::read(input).with_context(|| format!("Failed to read {}", input.display()))?;

    let bytes = match format {
        Format::Rbxm => rbx_fbx::fbx_to_keyframe_sequence(&data, name),
        Format::Rbxmx => rbx_fbx::fbx_to_keyframe_sequence_xml(&data, name),
    }
    .with_context(|| format!("Failed to convert {}", input.display()))?;

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    fs::write(output, bytes).with_context(|| format!("Failed to write {}", output.display()))?;
    println!("{} -> {}", input.display(), output.display());
    Ok(())
}

fn is_model(path: &Path) -> bool {
    Format::of_path(path).is_some()
}

/// A `--rig`: a model file, and after an `@` the part to mount it on.
fn read_rig(rig: &str) -> anyhow::Result<(Vec<u8>, Option<&str>)> {
    let (path, mount) = match rig.rsplit_once('@') {
        Some((path, mount)) if !Path::new(rig).is_file() => (path, Some(mount)),
        _ => (rig, None),
    };
    let data = fs::read(path).with_context(|| format!("Failed to read the rig {path}"))?;
    Ok((data, mount))
}

fn to_fbx(input: &Path, rigs: &[String], output: Option<&Path>) -> anyhow::Result<()> {
    let mut skeleton = rbx_fbx::Skeleton::new();
    for rig in rigs {
        let (data, mount) = read_rig(rig)?;
        skeleton
            .add_rig(&data, mount)
            .with_context(|| format!("Failed to add the rig {rig}"))?;
    }

    if input.is_dir() {
        if let Some(output) = output
            && (output.is_file() || is_fbx(output))
        {
            bail!(
                "{} is a folder, so the output is a folder too",
                input.display()
            );
        }
        return convert_folder(input, output, ".rbxm or .rbxmx", is_model, |file, out| {
            export(file, &out.with_extension("fbx"), &skeleton)
        });
    }
    if !input.is_file() {
        bail!("{} does not exist", input.display());
    }
    let path = match output {
        Some(output) if is_fbx(output) => output.to_path_buf(),
        Some(output) if output.is_dir() || output.extension().is_none() => {
            let name = input.with_extension("fbx");
            output.join(name.file_name().unwrap_or_default())
        }
        Some(output) => bail!("{}: an output file ends in .fbx", output.display()),
        None => input.with_extension("fbx"),
    };
    export(input, &path, &skeleton)
}

fn export(input: &Path, output: &Path, skeleton: &rbx_fbx::Skeleton) -> anyhow::Result<()> {
    let data = fs::read(input).with_context(|| format!("Failed to read {}", input.display()))?;
    let bytes = rbx_fbx::keyframe_sequence_to_fbx(&data, skeleton)
        .with_context(|| format!("Failed to export {}", input.display()))?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    fs::write(output, bytes).with_context(|| format!("Failed to write {}", output.display()))?;
    println!("{} -> {}", input.display(), output.display());
    Ok(())
}

/// Whether a part's name can be a file's name in any system.
fn is_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|char| char.is_control() || r#"/\:*?"<>|"#.contains(char))
}

fn to_model(
    input: &Path,
    output: Option<&Path>,
    meshes: &Path,
    mesh_prefix: Option<&str>,
) -> anyhow::Result<()> {
    let name = input
        .file_stem()
        .and_then(OsStr::to_str)
        .with_context(|| format!("{} has no file name", input.display()))?;
    let output = match output {
        Some(output) if Format::of_path(output) == Some(Format::Rbxm) => output.to_path_buf(),
        Some(output) => bail!("{}: the output file ends in .rbxm", output.display()),
        None => input.with_extension("rbxm"),
    };
    let data = fs::read(input).with_context(|| format!("Failed to read {}", input.display()))?;
    let mut model = rbx_fbx::fbx_to_model(&data, name)
        .with_context(|| format!("Failed to convert {}", input.display()))?;

    fs::create_dir_all(meshes).with_context(|| format!("Failed to create {}", meshes.display()))?;
    for index in 0..model.parts().len() {
        let part = &model.parts()[index];
        if !is_file_name(&part.name) {
            bail!("The part {:?} can't name a mesh file", part.name);
        }
        let file = format!("{}.mesh", part.name);
        let path = meshes.join(&file);
        fs::write(&path, &part.mesh)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        if let Some(prefix) = mesh_prefix {
            let separator = if prefix.ends_with('/') { "" } else { "/" };
            model.set_mesh_id(index, &format!("{prefix}{separator}{file}"));
        }
    }

    let bytes = model
        .to_rbxm()
        .with_context(|| format!("Failed to convert {}", input.display()))?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    fs::write(&output, bytes).with_context(|| format!("Failed to write {}", output.display()))?;
    println!(
        "{} -> {} and {} meshes in {}",
        input.display(),
        output.display(),
        model.parts().len(),
        meshes.display()
    );
    Ok(())
}

fn compare(expected: &Path, built: &Path) -> anyhow::Result<()> {
    let read =
        |path: &Path| fs::read(path).with_context(|| format!("Failed to read {}", path.display()));
    let comparison =
        rbx_fbx::compare_model_files(&read(expected)?, &read(built)?).with_context(|| {
            format!(
                "Failed to compare {} with {}",
                expected.display(),
                built.display()
            )
        })?;

    println!(
        "compared {} instances of {} with {}: {} properties, attributes and tags",
        comparison.instances,
        expected.display(),
        built.display(),
        comparison.values
    );
    println!("not compared: the meshes' shapes, and the properties");
    let mut skipped: Vec<String> = rbx_fbx::SKIPPED
        .iter()
        .map(|(name, reason)| format!("{name} ({reason})"))
        .chain(
            rbx_fbx::SKIPPED_PREFIXES
                .iter()
                .map(|(prefix, reason)| format!("{prefix}* ({reason})")),
        )
        .collect();
    skipped.sort();
    for line in skipped {
        println!("  {line}");
    }
    let furthest = comparison.furthest;
    println!(
        "furthest off: {:.6} studs, {:.4} degrees, {:.7} in a number or colour",
        furthest.position, furthest.angle, furthest.value
    );
    if comparison.is_match() {
        println!("no differences past the tolerances");
        return Ok(());
    }
    println!("{} differences:", comparison.differences.len());
    for difference in &comparison.differences {
        println!("  {difference}");
    }
    bail!(
        "{} differences past the tolerances",
        comparison.differences.len()
    )
}
