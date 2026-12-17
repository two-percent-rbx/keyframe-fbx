# rbx-fbx

[![CI](https://github.com/two-percent-rbx/rbx-fbx/actions/workflows/ci.yml/badge.svg)](https://github.com/two-percent-rbx/rbx-fbx/actions/workflows/ci.yml)

rbx-fbx converts between FBX files and Roblox instances, so that what is authored in Blender or another 3D tool comes
into Roblox as the instances a Roblox creator would have made, and goes back out to be edited. It is a command line tool
and a Rust library with no FBX SDK or Blender behind it: the FBX reader and writer are written for this job.

It converts animations: an FBX animation into a KeyframeSequence, with the keys an animator would have set, and a
KeyframeSequence back into an FBX animation of the rig it plays on. It also builds rigged models: the meshes, armature and
empties of one FBX become a Roblox model of MeshParts, Motor6Ds, Welds and Attachments, with each mesh written as a
Roblox `.mesh` file.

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
- Compares two Roblox models, instance by instance and property by property, within 0.001 studs, 0.1 degrees and
  0.000001 for any other number, to prove that a model built here is the one it replaces.
- Builds a Roblox model from an FBX of meshes, an armature and empties: a MeshPart for each mesh, at its place and sized
  to its bounds, a Motor6D for each bone that carries one, a Weld for each mesh hanging from another, an Attachment for
  each empty, and custom properties as attributes. Each mesh is written as a version 2.00 `.mesh` file, and the caller
  gives each part its MeshId: a local `rbxasset://` path, or an uploaded asset.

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

Build a model. The `.rbxm` goes beside the input, or to `-o`, and each part's mesh into `--meshes` as `<part>.mesh`:

```sh
rbx-fbx to-model watch.fbx -o watch.rbxm --meshes meshes
rbx-fbx to-model watch.fbx -o watch.rbxm --meshes meshes --mesh-prefix rbxasset://models/watch
```

Without `--mesh-prefix` the parts' MeshIds are left empty. With it, each part's MeshId is the prefix, a `/` and its mesh
file's name, such as `rbxasset://models/watch/WristDial.mesh`, which Studio reads from the `models/watch` folder of its
`content` folder. The model is named after the file. See Models below.

Compare a built model with the one it replaces. It prints each instance and property that differs, with both values, and
exits with 1 if any does:

```sh
rbx-fbx compare expected.rbxm built.rbxm
```

Both are `.rbxm` or `.rbxmx` files of one model. The properties of a mesh's upload (`MeshId`, `InitialSize` and the
physics data Roblox makes from it) aren't compared, and the command lists them. See Comparing models in
[`docs/conversion.md`](docs/conversion.md).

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

```rust
let mut model = rbx_fbx::fbx_to_model(&std::fs::read("watch.fbx")?, "watch")?;
for index in 0..model.parts().len() {
    let part = &model.parts()[index];
    std::fs::write(format!("meshes/{}.mesh", part.name), &part.mesh)?;
    model.set_mesh_id(index, &format!("rbxasset://models/watch/{}.mesh", part.name));
}
std::fs::write("watch.rbxm", model.to_rbxm()?)?;
```

`fbx_to_model(data, name)` returns a `Model`: the instance tree (`dom()`, with the `Model` at `root()`) and its parts,
each a `MeshPart` with its name, its referent in the tree, its `.mesh` file and its size. `set_mesh_id(index, id)` gives
a part its MeshId, an `rbxasset://` path to its file or an uploaded mesh's `rbxassetid://`. `set_initial_size(index,
size)` sets its `InitialSize` where that mesh's bounds aren't the part's, as the meshes of Roblox's own import of the
FBX are in the file's units. `dom_mut()` hands over the tree for anything else, and `to_rbxm()` writes the model.

```rust
let comparison = rbx_fbx::compare_model_files(&std::fs::read("expected.rbxm")?, &model.to_rbxm()?)?;
for difference in &comparison.differences {
    println!("{difference}");
}
```

`compare_model_files(expected, built)` returns a `Comparison`: its `differences` (each with the instance's `path`, the
`property` and both values), the count of instances and values compared, and the `furthest` a matching value was off.
`compare_models(expected, expected_root, built, built_root)` compares two trees, such as a `Model`'s `dom()` and
`root()`. The tolerances are the constants `POSITION_TOLERANCE`, `ANGLE_TOLERANCE` and `VALUE_TOLERANCE`, and the
properties left out are `SKIPPED` and `SKIPPED_PREFIXES`.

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

## Models

`to-model` reads every object in the FBX, as Blender's exporter writes them with `use_custom_props`:

| Object | Becomes |
|---|---|
| a mesh | a `MeshPart` named after it, at its place, its `Size` and `InitialSize` its bounds, its `Color` its first material's |
| a bone carrying a mesh (the mesh parented to the bone) | a `Motor6D` named after that mesh, from the part of the nearest bone above to it, at the bone's rest |
| a mesh parented to another mesh | a `Weld` named after it, from the other mesh, holding it where it is |
| an empty parented to a mesh, or to a bone carrying one | an `Attachment` named after it under that part |
| a custom property named after a Roblox property | that property of what the object becomes, such as `CanCollide` or `Material = "Neon"`; on the armature object, one only a part has is every part's, and one a `Model` has (such as `Archivable`) the `Model`'s |
| any other custom property | an attribute of what the object becomes; the armature object's are the `Model`'s |

The model is a `Model` named after the file, with the parts under it and each joint under the part it moves, and its
`PrimaryPart` is its one part that nothing joins, where it has one. Export the armature at rest (Pose Position: Rest
Position): Blender writes the bones as they're posed, and the joints are built where the file puts them. Parent each
mesh to its bone; a mesh skinned by weights is refused. A Blender unit is a stud, and Blender's front (-Y) is
Roblox's front (-Z), as Roblox's own FBX import has it; an object Blender doesn't turn is a part Roblox doesn't turn.

A custom property becomes the attribute its FBX type says: a number, a string, a `Vector3` for three numbers, a bool
for `bool` and a `Color3` for `ColorRGB`. Blender's exporter writes a bool as an integer and a colour as three numbers, so
the name decides those: an integer named `is_`, `has_`, `can_`, `should_` or `was_` is a bool (and must be 0 or 1), and
three numbers named `_color` or `_colour` are a `Color3`. For any other name, a string property `roblox_types` on the
object names their types, and it wins over the name: `roblox_types = "green: Color3, grey: Color3"`.
Properties named `roblox_` aren't attributes. [`docs/conversion.md`](docs/conversion.md) (Models) has the rules.

## Roblox and FBX, both ways

The aim is wider than clips and models: any Roblox instance tree to an FBX scene and back, with nothing an instance
carries left behind. Every instance becomes an FBX node, an empty where its class has no form Blender can show, holding
its class, its name and every property as custom properties; the classes Blender can show or edit (parts, joints,
attachments, animations, materials and their images) get that form as well. [`docs/mapping.md`](docs/mapping.md) is the
design, with what survives a trip through Blender and what can't. Most of it isn't built yet; the last column says what
is.

| Roblox | FBX | Back in Roblox | Today |
|---|---|---|---|
| any instance | a node; an empty (`Null`) when its class has no native form; `roblox_class`, `roblox_name` and every property as custom properties | the same instance | no |
| `Model`, `Folder` | an empty; a `Model` at its pivot | the same | `to-model` makes the `Model` |
| `MeshPart` | a mesh, from the mesh file the caller supplies for its `MeshContent` | `MeshPart`, a new `.mesh` file, no `MeshId` | `to-model` |
| `Part` (`Block`, `Ball`, `Cylinder`, `Wedge`, `CornerWedge`), `WedgePart`, `CornerWedgePart`, `TrussPart` | a generated mesh, `roblox_class` and `Shape` | the class, sized from the mesh's bounds, its geometry ignored; a `MeshPart` once `roblox_class` is deleted | no |
| `UnionOperation`, `NegateOperation` | a mesh, from the mesh file the caller supplies | a `MeshPart`, with a warning: Roblox can't rebuild a union | no |
| `Motor6D`, `AnimationConstraint` | a bone, its part's mesh parented to it | the joint, `C0` and `C1` from the bone's rest | `to-model` (Motor6D), `to-fbx` |
| `Weld`, `WeldConstraint` | the welded part's mesh parented to the other's, and an empty for the weld | the joint | `to-model` (Weld) |
| `Attachment` | an empty under its part's mesh | `Attachment` | `to-model` |
| `Bone` | a bone | `Bone` | no |
| skinned `MeshPart` | refused | | refused |
| `KeyframeSequence` | an animation take on the bones, named after it, and an empty for its settings | `KeyframeSequence` | `to-fbx`, `to-keyframes` |
| `SurfaceAppearance` | the part's FBX material: an image for each of `ColorMap`, `NormalMap`, `RoughnessMap`, `MetalnessMap`; alpha by `AlphaMode` | `SurfaceAppearance`, image files, no ids | no |
| part `Color`, `Transparency`, `TextureContent` | the part's material: its colour, alpha and base colour image | the same | `to-model` (`Color`) |
| `Material`, `MaterialVariant` | custom properties (a name) | the same | `to-model` (`Material`) |
| `Decal`, `Texture` | an empty with custom properties | the same | no |
| `Humanoid`, scripts, values, lights, sounds, and every other class | an empty with custom properties | the same | no |
| attributes | a custom property each | attributes | `to-model` |
| tags | `roblox_tags` | tags | no |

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
- Using this crate from [asphalt](https://github.com/jacktabscode/asphalt) to convert FBX animations and models when it
  syncs. The code started in a fork of asphalt.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for how to build, test and add a fixture.

## License

MIT. See [LICENSE](LICENSE).
