# Changelog

All notable changes to this project are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- The FBX to KeyframeSequence converter, moved from the asphalt fork it was
  written in with its output unchanged, as the `keyframe_fbx` library:
  `fbx_to_keyframe_sequence` and `fbx_to_keyframe_sequence_xml`.
- The `keyframe-fbx to-keyframes` command, which converts an `.fbx` file or a
  folder of them to `.rbxm` or `.rbxmx`.
- The `fbx_to_rbxm` example, for tools that call a converter with an input and
  an output path.
- The format's specification, in `docs/conversion.md`.
- KeyframeSequence to FBX: the `keyframe-fbx to-fbx` command, which exports an
  `.rbxm` or `.rbxmx` file or a folder of them as binary FBX files of the rigs
  given with `--rig`, and `keyframe_sequence_to_fbx` and `Skeleton` in the
  library. Rigs are Roblox models, joined by a root's name or by an
  attachment, as a game joins them.
- `rigs/R15.rbxmx`, an R15 rig to export onto, and the `make_r15_rig` example
  that writes it.
