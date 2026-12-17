# Changelog

All notable changes to this project are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- The minimum Rust version is 1.94, which `rbx_mesh` needs.
- A model is read and written with the reflection database the library
  bundles, handed to `rbx_binary` and `rbx_xml`, never a local one from
  `RBX_DATABASE` or `~/.rbxreflection`.
- The crate, its library and its command are renamed from `keyframe-fbx` to
  `rbx-fbx` (`keyframe_fbx` to `rbx_fbx`), as they will convert more than
  keyframes: rigged models are next. An exported FBX names `rbx-fbx` as its
  creator.

### Added

- The FBX to KeyframeSequence converter, moved from the asphalt fork it was
  written in with its output unchanged, as the `rbx_fbx` library:
  `fbx_to_keyframe_sequence` and `fbx_to_keyframe_sequence_xml`.
- The `rbx-fbx to-keyframes` command, which converts an `.fbx` file or a
  folder of them to `.rbxm` or `.rbxmx`.
- The `fbx_to_rbxm` example, for tools that call a converter with an input and
  an output path.
- The format's specification, in `docs/conversion.md`.
- KeyframeSequence to FBX: the `rbx-fbx to-fbx` command, which exports an
  `.rbxm` or `.rbxmx` file or a folder of them as binary FBX files of the rigs
  given with `--rig`, and `keyframe_sequence_to_fbx` and `Skeleton` in the
  library. Rigs are Roblox models, joined by a root's name or by an
  attachment, as a game joins them.
- `rigs/R15.rbxmx`, an R15 rig to export onto, and the `make_r15_rig` example
  that writes it.
- Comparing models: the `rbx-fbx compare` command, and `compare_model_files`
  and `compare_models` in the library, which list every instance, property,
  attribute and tag of a built model that isn't the expected model's, within
  0.001 studs, 0.1 degrees and 0.000001 for any other number. `MeshId`,
  `InitialSize` and the physics data of a mesh's upload are left out, and
  `WorldPivotData` is compared.
- `docs/mapping.md`, the design for converting any Roblox instance tree to an
  FBX scene and back, which the converter is to be built to in slices.
- The generic layer, slice 1 of `docs/mapping.md`: `tree_to_fbx` writes any
  Roblox instance tree as an FBX Blender reads, every instance an empty at its
  place with its class, id, name, order, every property, its attributes and
  its tags as custom properties, and `fbx_to_tree` reads it back, through a
  Blender import and export too. Each root carries the reflection database's
  version and the properties it serialises, so a reader with another
  database migrates or keeps them as `rbx_binary` would. A file without
  `roblox_class`, such as a clip or today's models, converts as before. With
  it `assets_needed`, `fbx_files_needed`, `Assets`, `Tree`, `TreeFile` and
  `UnresolvedRef`.
- Parts and joints, slice 2 of `docs/mapping.md`: in `tree_to_fbx` a
  `Part`, `WedgePart`, `CornerWedgePart` or `TrussPart` is a mesh the library
  generates for its shape, a `MeshPart` a placeholder box, a `Motor6D` or
  `AnimationConstraint` a bone of its assembly's armature carrying the part it
  moves, and a weld the moved part's mesh hung from the other's with an empty
  for the weld; `fbx_to_tree` reads each back, keeping the generic values
  where Blender left them, and gives a `.mesh` file for a part made a
  `MeshPart` in Blender. Each mesh carries `roblox_mesh_hash`. A file without
  `roblox_class` converts as before.
- `compare_models` takes an infinity or a NaN as the same as itself.
- Assets, slice 3 of `docs/mapping.md`: `assets_needed` lists each
  `MeshPart`'s mesh, and `tree_to_fbx` makes a `MeshPart` a mesh of the
  `.mesh` file it is handed, its URI moved into `roblox_ids`; `fbx_to_tree`
  gives each such part's `.mesh` back, `is_unchanged` where its hash is the
  one written, with the URI it had. Mesh files of every version Roblox has
  written are read, 1.00 to 5.00 with `rbx_mesh` and 6.00 and 7.00's chunks
  by the library, 7.00's Draco bitstream with `draco-core`. With them
  `check_mesh`, `read_model_file` and `Tree::path`.
- The `rbx-fbx export` and `rbx-fbx import` commands: a model's tree to an
  FBX, each mesh read from `--assets` by its asset id or downloaded with the
  user's Open Cloud API key (`--api-key` or `RBX_FBX_API_KEY`) through
  Roblox's asset delivery API, and back to a model with its files and a
  `files.json`.
