# rbx-fbx

[![CI](https://github.com/two-percent-rbx/rbx-fbx/actions/workflows/ci.yml/badge.svg)](https://github.com/two-percent-rbx/rbx-fbx/actions/workflows/ci.yml)

rbx-fbx converts between FBX files and Roblox instances, so that what is authored in Blender or another 3D tool comes
into Roblox as the instances a Roblox creator would have made, and goes back out to be edited. It is a command line tool
and a Rust library with no FBX SDK or Blender behind it: the FBX reader and writer are written for this job.

Today it converts animations: an FBX animation into a KeyframeSequence, with the keys an animator would have set, and a
KeyframeSequence back into an FBX animation of the rig it plays on. Rigged models (meshes, armature and attachments read
from one FBX into a Roblox model) are planned next.

## Features

- Reads binary FBX files (versions 7100 to 7700, with or without compressed arrays), as Blender writes them, and writes
  a KeyframeSequence as a binary `.rbxm` or an XML `.rbxmx`.
- Knows nothing about the rig: each bone becomes a `Pose` named after it, nested as the bones are, holding the bone's
  motion against its own rest.
- Fits Roblox's own easing (`Linear`, and `Cubic` with `In`, `Out` and `InOut`) to a baked animation's frames, so a clip
  keyed with easing comes back as the same few keys and not one key per frame.
- Reads the clip's settings (looping, priority, held bones, which of Roblox's two blending paths the clip plays on) from
  custom properties on the armature.
- Gives the same bytes for the same input, so a tool that keys its uploads by what a file holds sees no change between
  runs.
- Exports a KeyframeSequence as a binary FBX of the rig it plays on, as Blender's exporter writes one, which Blender
  imports and the converter turns back into the same keys. The rig is one or more Roblox models, joined as a game joins
  them; an R15 rig comes with the tool.
- Converts a file or a whole folder, mirroring paths.

## Installation

With [mise](https://mise.jdx.dev/), from this repository's GitHub Releases:

```sh
mise use github:two-percent-rbx/rbx-fbx
```

With [Rokit](https://github.com/rojo-rbx/rokit):

```sh
rokit add two-percent-rbx/rbx-fbx
```

With Cargo, from source:

```sh
cargo install --git https://github.com/two-percent-rbx/rbx-fbx
```

Each release has a zip per platform, named `rbx-fbx-<version>-<os>-<arch>.zip`, for Windows (x86_64), macOS (x86_64
and aarch64) and Linux (x86_64).

## Usage

Convert one file. The output goes beside the input, as `walk.rbxm`:

```sh
rbx-fbx to-keyframes walk.fbx
```

Choose the output. A name ending in `.rbxm` or `.rbxmx` is written as that format:

```sh
rbx-fbx to-keyframes walk.fbx -o out/walk.rbxmx
```

Convert a folder. Every `.fbx` under it is converted, and the output folder gets each file at its path under the input:

```sh
rbx-fbx to-keyframes animations -o converted
rbx-fbx to-keyframes animations -o converted --format rbxmx
```

Without `-o`, each file is written beside its input. The KeyframeSequence is named after the file. A file that fails is
named in the error, and the rest of a folder is still converted; the command exits with 1 if any failed. A warning, such
as one about cubic keys that are read as linear, goes to stderr, and `RUST_LOG` sets how much is logged.

Export a KeyframeSequence as an FBX of the R15. The output goes beside the input, as `walk.fbx`:

```sh
rbx-fbx to-fbx walk.rbxmx --rig rigs/R15.rbxmx
rbx-fbx to-fbx animations --rig rigs/R15.rbxmx -o fbx
```

`to-fbx` takes an `.rbxm` or `.rbxmx` holding a KeyframeSequence, or a folder searched for them, and `-o` and failures
work as for `to-keyframes`.

## Rigs

`--rig` is a rigged Roblox model, `.rbxm` or `.rbxmx`, and is given once for each rig the clip's poses drive. Its joints
are `Motor6D`s, `AnimationConstraint`s or `Bone`s, each bone named after the part its joint moves, and welded parts move
with the part they are welded to. Welded parts that nothing hangs from may share a name, as an avatar's accessories'
`Handle`s do, but no rig can then join one of them. [`rigs/R15.rbxmx`](rigs/R15.rbxmx) is the R15.

The first rig is the skeleton's root. Each later one joins by its root part, as a game joins it:

- a root named after a part the skeleton has is that part, as a second pair of arms whose root is `UpperTorso`;
- any other root joins a part by an attachment of one name on both, as an accessory or a watch does. Where more than
  one part has the attachment, name the part after an `@`:

```sh
rbx-fbx to-fbx watch/prime.rbxmx --rig rigs/R15.rbxmx --rig watch.rbxm@LeftLowerArm
```

The FBX holds every bone of each rig the clip drives, keyed at every frame, at the lowest frame rate (60, 120, 300, 600
or 1000) that puts every key on a frame, with the clip's settings as the custom properties below.
[`docs/conversion.md`](docs/conversion.md) (KeyframeSequence to FBX) has the rules and what the export refuses.

## Library

```rust
let fbx = std::fs::read("walk.fbx")?;
let rbxm = rbx_fbx::fbx_to_keyframe_sequence(&fbx, "walk")?;
std::fs::write("walk.rbxm", rbxm)?;
```

`fbx_to_keyframe_sequence(data, name)` returns the bytes of an `.rbxm` holding one KeyframeSequence named `name`, and
`fbx_to_keyframe_sequence_xml` the same as an `.rbxmx`.

```rust
let mut skeleton = rbx_fbx::Skeleton::new();
skeleton.add_rig(&std::fs::read("rigs/R15.rbxmx")?, None)?;
skeleton.add_rig(&std::fs::read("watch.rbxm")?, Some("LeftLowerArm"))?;
let fbx = rbx_fbx::keyframe_sequence_to_fbx(&std::fs::read("prime.rbxmx")?, &skeleton)?;
```

`keyframe_sequence_to_fbx(data, skeleton)` returns the bytes of a binary FBX of the KeyframeSequence in an `.rbxm` or
`.rbxmx`, and `Skeleton::add_rig(model, mount)` joins a rig as `--rig` does. Each returns `rbx_fbx::Error`, which
says what failed, and with `{:#}` why. Depend on it with `default-features = false` to leave out the command line and its
dependencies.

## FBX conventions

The converter reads the convention the Roblox Blender rig plugin builds a rig to. [`docs/conversion.md`](docs/conversion.md)
is the full specification; the rules in short:

- **Bone names.** A bone is named after the Roblox part its joint moves (`LowerTorso`, `LeftUpperArm`), and its rest frame
  is its joint's frame, so a bone's motion against its rest is the `Motor6D`'s `Transform`. The converter does not check
  that a rig follows this.
- **Frame 0 is rest.** Every bone is at rest on frame 0, and the clip is frames 1 and on.
- **A bone that never leaves rest isn't in the clip**, unless it is held.
- **Every key is on a frame** of the scene's frame rate.

The clip's settings are custom properties on a root bone or on the armature object, which Blender's exporter writes with
`use_custom_props`:

| Property | Value | Missing |
|---|---|---|
| `roblox_looped` | bool: the sequence's `Loop` | false |
| `roblox_priority` | an `AnimationPriority` name such as `Action2`, or its value | `Action` |
| `roblox_held` | bone names, comma-separated, that the clip holds at rest over lower-priority animations | none |
| `roblox_nlerp` | bool: whether the clip plays on Roblox's fast path, which blends keys by nlerp | the path that needs fewer poses |

Frame 0 is never converted, and an FBX with cubic keys has them read as linear, so bake the animation before exporting.

## Accuracy

KeyframeSequence to FBX to KeyframeSequence was checked on 52 production clips, and so was FBX to KeyframeSequence to FBX.
All 52 round trip both ways within 0.01 degrees and 0.0001 studs at every frame and three points between each two, and
the worst error is about 0.00012 degrees. Every clip comes back with the original's keys and easings, apart from keys
that play nothing. Every FBX `to-fbx` made imports into Blender, and what Blender exports again converts back within the
same limits. The figures, the cases at the format's edges and the limits accepted are in the Parity section of
[`docs/conversion.md`](docs/conversion.md).

## Roadmap

- Roblox Archive (`.rbx`) output, once rbx-dom supports it and Roblox enables model archives. Roblox has announced them
  for January to February 2027; today an archive holds places only. The format is described at
  <https://create.roblox.com/docs/format/rbx>.
- A Blender add-on built on the command line.
- Using this crate from [asphalt](https://github.com/jacktabscode/asphalt) to convert FBX animations when it syncs. The
  code started in a fork of asphalt.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for how to build, test and add a fixture.

## License

MIT. See [LICENSE](LICENSE).
