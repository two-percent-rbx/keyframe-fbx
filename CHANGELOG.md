# Changelog

All notable changes to this project are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- A dynamic head's face rig. Its mesh file's FACS data (a 5.00 file's or a
  `FACS` chunk) is decoded, strictly, and written back byte for byte; the head
  has its face bones on its armature, a take named for it with frame 0
  neutral and one FACS pose a frame after it, and `Frame<N>` and
  `RootFaceJoint` on its mesh node, as Roblox's head importer reads them. An
  unedited rig gives the FACS data back as it was; an edited pose is read,
  component by component, into a new 5.00 mesh file's FACS data, correctives
  taking up an edit their frames don't show, and what a mesh file can't hold
  is left out with a warning. The take is kept out of the takes matched to
  `KeyframeSequence`s.

### Changed

- Clips the Animation Editor saves are takes: a `RotationCurve` key's byte is
  read as its interpolation and two tangent flags (`0x04` left set, `0x08`
  right set), as Studio checks found, in place of refusing every byte but
  `0x0c` to `0x0e`, and the `AnimationRigData` every editor clip holds is
  kept in its stored clip in place of keeping the clip generic. A tangent
  that isn't set plays as 0 whatever its bytes, on a `RotationCurve` too; a
  fitted `RotationCurve`'s keys are `Linear` with no tangent set (`0x01`),
  and a fitted `FloatCurve` stores a tangent not set as Studio does.
- A face rig's head has `Frame0` `Neutral`, which Studio's 3D Importer asks
  for, and an edit of it is warned of as the rest of the face map is.
- Every take's `AnimationLayer` ends in an empty child block, as Blender
  writes it: without it Studio's 3D Importer finds no animation timeline.
- A standard frame rate is written as its own FBX `TimeMode` (30 as 6, 24 as
  11, 25 as 10, 48 as 5, 50 as 4, 100 as 2, 96 as 15, 72 as 16, as well as 60
  and 120), in place of 14, custom, which Studio's 3D Importer misreads; any
  other rate is still 14 with its `CustomFrameRate`.
- A take beside a face rig far from the origin isn't warned of as moving the
  face bones for Blender's float32 noise there: the level is the take's own
  for each bone, which grows with its distance.
- Of several takes named as a head's rig, the edited one is the rig (a posed
  head's edit keyed into a new action named for the rig, beside Blender's
  own), and each left out is named in the warning, as edited or not.
- A skinned mesh coming back as a new file keeps its FACS data, in place of
  dropping it, when the data decodes.
- A skin's bone named as Blender renames a second of a name (`Eyelid.001`)
  keeps that name coming back, so the skin isn't read as changed.
- A skinned mesh's record whose bone came back from Blender turned by its
  float32 rebuild (a short bone far from the origin: a head's eyelids 6,000
  studs out, about 0.002 radians) is the record stored, as the bone's own
  rest is, so the skin isn't read as changed, and warns that an edit up to
  that turn can't be told from Blender's float32 noise.
- The face rig refuses FACS data with two correctives of the same controls,
  keeping its bytes, and the export warns of a head whose FACS data doesn't
  read. A move of a face bone past the level along any axis of a pose is read
  along all three. A turn kept within the gimbal noise for a bone edited
  elsewhere warns. A second rig take on a head's armature is left out with a
  warning, the rig being the take named for the head, else the first by
  name. A head with no rig keeps its FACS data, scaled to the part, in a new
  mesh file too, but for the rows of bones its skin hasn't. A head whose FACS
  data is at rest, whose rig's take moves no bone (and which Blender's export
  leaves out), comes back quietly as it was, in place of two warnings.
- A take that is no face rig's and moves a FACS head's face bones warns that
  it is read as a sequence and the FACS data is as it was, naming the action
  to key it into. A take of an action named for the rig (`<rig>`, as well as
  `<armature>|<rig>`) is read as the rig: no sequence's take can be named so,
  as a take's name escapes `|`.
- A take's bone whose `Lcl Rotation` is plain XYZ Euler angles plays its
  stored sequence or clip within Blender's float32 noise near their gimbal
  lock too, as a model's turn agrees, up to 0.001 radians over the unedited
  level, and the take warns of the edit that size could hide.
- An `AnimationConstraint` joint, as Roblox's Avatar Joint Upgrade builds an
  R15, comes back from Blender as a `Motor6D` does: a bone moved in edit
  mode, a part moved off its bone or an export made posed is read into its
  attachments' `CFrame`s, decided per component, and an attachment's empty
  moved off the bone is put back with a warning, in place of the attachments
  winning over the bone. One that moves a skinned part is found by its
  `Attachment1`. Mixed rigs and omni-forge's forms are tested.
- A `Ball` part is a sphere of its `Size`'s smallest side and a `Cylinder`
  part is round across the smaller of its Y and Z, never elliptical, as
  Studio draws them; a `SpecialMesh` `Cylinder` runs along X, a `Head` and a
  `CylinderMesh` along Y, each round the same way, and a `SpecialMesh`
  `Sphere` is an ellipsoid filling its box. Coming back, an axis whose
  bounds agree with the box the shape fills keeps the generic `Size` (or
  `Scale`), so an unedited part keeps the sides it isn't round across; the
  sides a shape is round across are read as one, so an edit across them comes
  back as the sides Blender showed, with a warning where they differ.
- A skinned part's bone records whose clusters bind at a joint's bone stay
  as stored when only the joint's pivot moves: Roblox bends a part-named bone
  by its part's `CFrame`, so no new mesh file is written, and the joint's
  move still comes back as its `C0` and `C1`. The warning of a record off its
  joint is dropped, as every real body's records are.
- The spec marks the face layout of a `NumberPose` as read from Roblox's own
  `MoodNeutral` clip, a `Core` sequence with an `AnimationRigData` child, which
  is a take and comes back whole, through Blender too (tests on a clip built
  in that layout, and ignored ones on the real clip from `RBX_FBX_MOOD`; the
  clip is Roblox's and isn't in the repo). It records what Studio showed of a
  union-made `MeshPart`'s collision, cages scaling with `Size` and
  `CageOriginWorld`.
- `fbx_to_tree` takes a bone's rest from a take that moves it before one
  that holds it still, as Blender gives a bone an action doesn't key the
  scene's current pose at every frame, and a take that holds a bone still
  no longer has it at a different rest from another; a take whose other
  bones are still is Blender's copy of a take on another rig as before. A
  take's bone far from the origin plays its stored sequence within sixteen
  float32 steps of its distance where that is more than the unedited
  level.
- `to-fbx` refuses a sequence that moves only its face, and warns that a
  sequence's face values aren't written.
- The minimum Rust version is 1.94, which `rbx_mesh` needs.
- `to-fbx` turns a rig half a turn about Y, as `to-model` and `tree_to_fbx`
  do, so a clip and its model face the same way in Blender: only a root
  bone's rest changes, and a clip converts back to the same sequence.
- A model is read and written with the reflection database the library
  bundles, handed to `rbx_binary` and `rbx_xml`, never a local one from
  `RBX_DATABASE` or `~/.rbxreflection`.
- The crate, its library and its command are renamed from `keyframe-fbx` to
  `rbx-fbx` (`keyframe_fbx` to `rbx_fbx`), as they will convert more than
  keyframes: rigged models are next. An exported FBX names `rbx-fbx` as its
  creator.
- `tree_to_fbx` treats a `Motor`, `Motor6D`'s base class, as a bone, and a
  `Glue`, `ManualGlue`, `Rotate`, `RotateP`, `RotateV` or `VelocityMotor` as a
  weld, as it did `Weld`, `ManualWeld` and `Snap`: any `JointInstance` that is
  no `Motor` holds its parts at `C0` and `C1`. `rig.rs` reads them so too.
- A `VehicleSeat`, a `BasePart` with no `Shape`, is a generated box of its
  `Size` in `tree_to_fbx`, not an empty, and a `Camera`'s node is at its
  `CFrame`, not at its parent's place.
- `tree_to_fbx` writes a `Bone` under a part of an assembly as a bone of the
  armature, not an empty, and `fbx_to_tree` places a tree's nodes by their
  `Lcl` values, not their bind pose, so a skinned armature's posed bones come
  back at their pose.
- `docs/mapping.md` takes unions out of the slices: they are shown and can
  be made `MeshPart`s (see Added), and the operand design stays not built.
- A `MeshPart` whose mesh came back with only its size changed in Blender
  keeps its `InitialSize`: its new mesh file is written at that size.
- `docs/mapping.md` moves `CharacterMesh` from slice 4's cards to slice 7,
  where it goes on the R6 part its `BodyPart` names, and takes a
  `SurfaceAppearance` as a material only on a `MeshPart`, its first.
- `fbx_files_needed` leaves out a file another `Video` of the FBX embeds,
  and lists each file by its name alone, as Blender can write the path
  absolute.
- A `Beam` or `Trail` whose two attachments are in the tree is a ribbon or a
  quad between them, not a one-stud quad, and a `SpecialMesh` is a card by
  its `MeshType`, the database's default where it has none stored.

### Added

- Curve animations (slice 10): a `CurveAnimation` laid out as its rig's
  joints, a `Folder` per joint with a `Vector3Curve` `Position` and an
  `EulerRotationCurve` or `RotationCurve` `Rotation` (from Roblox's
  documentation, since confirmed on clips the Animation Editor saved), and a
  `FaceControls` Folder of `FloatCurve`s for a face, is a take on its
  assembly's bones as a `KeyframeSequence` is, played as Roblox documents its
  `Constant`, `Linear` and `Cubic` keys, plus an empty holding the whole clip
  with its ids. `FloatCurve`'s and `RotationCurve`'s `ValuesAndTimes` are
  decoded and written again byte for byte (read on curves saved in Studio);
  bytes the decoder doesn't know keep the clip generic with a warning. An
  unedited take gives back its stored clip byte for byte; an edited one is
  decided curve by curve, each position axis and Euler angle the take still
  plays kept, the others fitted again into their own instances as `Linear`
  and `Cubic` keys (a `RotationCurve` whole, as slerped keys), and an edit
  dropped is warned of.

- Face animation (slice 9): a `KeyframeSequence`'s `NumberPose`s, in a
  `FaceControls` Folder under a pose, are its take's moves of face control
  bones that `tree_to_fbx` adds under that pose's bone: a `FaceControls`
  bone, marked `roblox_face_control`, with a bone for each FACS control the
  sequences key, its value the bone's move along its X. Each take keeps its
  own face through Blender, as shape keys can't. An unedited take still
  gives back its stored sequence byte for byte; an edited one is fitted
  again with its face as `NumberPose`s, each value held between 0 and 1. A
  `NumberPose` anywhere else, or of a name that is no FACS control, keeps
  its sequence generic.
- `TreeFile::node`, the name of the FBX node that holds a file as the file
  has it, after Blender's `.001` numbering and its cut at 63 bytes, which
  `files.json` lists as `node`; and `fbx_mesh_nodes`, every mesh node of an
  FBX by name, each with whether Roblox's 3D importer takes it as a cage
  (`_InnerCage`, `_OuterCage`) rather than a `MeshPart`, so a caller can
  check the `MeshPart`s' names are unique before an upload.
- Unions: `tree_to_fbx` reads a union's solved shape from its
  `SolidMeshHolder` (the format is in `docs/mapping.md`, Unions) and shows
  the union as a mesh of it, which comes back as the union it was, edited
  or not; a shape off its union's origin is kept so with
  `roblox_shape_centre`. One whose shape can't be read is an empty, with a
  warning.
- `tree_to_fbx_with` and `ExportOptions { unions_as_mesh_parts }`, and
  `rbx-fbx export --unions-as-meshparts`: each union is written as a
  `MeshPart` of its shape at the union's referent, so Refs and joints hold
  it, its mesh given by the instance (`AssetKey::Instance`) and coming back
  as a new mesh file. What a `MeshPart` hasn't is left out, in one warning.
- Layered clothing's cages, slice 8 of `docs/mapping.md`: in `tree_to_fbx` a
  `WrapLayer`, `WrapTarget` or `WrapDeformer` on a part is an empty under the
  part's mesh, scaled along the part's axes by its `Size` against
  `InitialSize`, with each cage it has a file for as a mesh at its origin,
  named as Roblox's importer names cages (`<part>_InnerCage`,
  `<part>_OuterCage`, `<part>_Cage`); `assets_needed` asks for the cages'
  files. `fbx_to_tree` gives each cage back as a file for its property,
  `is_unchanged` where its triangles are as written, and otherwise a new
  version 2.00 file, warning where its points or UVs changed and of a skin
  or FACS data the given file had; a cage moved or turned changes its
  `CageOrigin` or `ReferenceOrigin` component by component. The wrap's world
  scale is divided out coming back, so a part scaled in Blender is no edit
  of its cages, only of its `Size`; a `Part`, which has no `InitialSize`,
  warns that the scale won't carry to its cages, and a scale of the wrap's
  own empty is dropped with a warning. A cage whose file wasn't
  given keeps its URI, as `rbx-fbx export`'s warning says.
- Lights, the camera, the mesh classes, ribbons and `CharacterMesh`, slice 7
  of `docs/mapping.md`: in `tree_to_fbx` a `PointLight`, `SpotLight` and
  `SurfaceLight` are FBX lights (a spot out of its `Face`, a surface light at
  the face's middle) and a `Camera` an FBX camera, with `FieldOfView` as the
  lens of a 24 mm sensor; a `SpecialMesh` of a generated `MeshType`, a
  `BlockMesh` and a `CylinderMesh` are a mesh of the part's `Size` times
  `Scale` at `Offset` with the part hidden; a `Beam` is a ribbon and a `Trail`
  a quad between their attachments; a `CharacterMesh` is its mesh file on the
  R6 part its `BodyPart` names. `fbx_to_tree` reads a light's colour,
  brightness, shadows, cone and face, a camera's field of view, a
  primitive's `Scale` and `Offset` and a ribbon's widths where Blender
  edited them, and the rest as the generic layer holds it.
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
- Materials and images, slice 4 of `docs/mapping.md`: in `tree_to_fbx` each
  part has a look, an FBX material of its `Color` and `Transparency` (and a
  `MeshPart`'s `TextureContent`); a `MeshPart`'s `SurfaceAppearance` is its
  material with each map on its channel; a `Shirt`, `Pants` or
  `ShirtGraphic` is a material in a slot of each body part of its character
  it covers, the top layer on the faces; and a `Decal`, `Texture`,
  `MaterialVariant`, `TerrainDetail`, `ParticleEmitter`, `Beam`, `Trail`, or a
  `FileMesh` or `SpecialMesh` of a mesh file, is a card with its images. Each
  image given is embedded once, its URI and SHA-256 moved into `roblox_ids`
  with any paired older id. `fbx_to_tree` reads colours back where they
  changed, channel by channel, so a `Decal`'s tint past 1 survives an edit to
  another channel in Blender, and gives each image the FBX holds as a file, `is_unchanged` by its
  SHA-256, an image removed in Blender leaving its property empty; it reads
  the files beside the FBX it is handed, by file name only. An image the
  FBX names without its bytes, as Blender's exports without Embed Textures
  write it, keeps the URI it had. Only clothing directly under its
  character is worn. `assets_needed` lists images and
  file meshes, and `check_image` tells an image by its header, with
  `imagesize`.
- `rbx-fbx export` reads and downloads images as it does meshes, cached as
  `<id>.png`, `.jpg`, `.tga` or `.bmp`, a download that is no image kept as
  `<id>.bin`.
  `rbx-fbx import` reads an image the FBX names beside it or in its `.fbm`
  folder.
- `docs/classes.md`, every creatable class (348 in `rbx_reflection_database`
  3.0.0, Roblox 728) by family as a native form, built or planned, or generic
  only, with a test that keeps it true to the database. `docs/mapping.md`
  gains Planned forms (lights, the camera, `SpecialMesh`'s primitive types,
  `BlockMesh`, `CylinderMesh`, `Beam` and `Trail` ribbons, `CharacterMesh`,
  layered clothing's cages, the face and curve animations) as slices 7 to 9,
  the Blender conflict measured between shape key animation and several takes
  as an open question, and corrections to its class counts (222 not creatable
  and no service, not 536), `Decal`'s and `Texture`'s properties,
  `CharacterMesh`'s, `MeshPart`'s `JointOffset` and the classes the code
  already takes by `is_a` (`Seat`, `Hat` and the rest).
- `tree_to_fbx` writes each `KeyframeSequence` it can as a take on its
  assembly's armature, several to a file, its empty storing the sequence
  whole (`roblox_sequence`) with `roblox_nlerp` and `roblox_held`.
  `fbx_to_tree` matches takes to their sequences by id, by replaying
  Blender's take naming, by the sequence a take plays, by name and as the one
  left; gives back the stored sequence where the take still plays it, and
  fits an edited take again, keeping its markers and named keyframes and
  warning of the attributes and tags of `Keyframe`s and `Pose`s it loses. A
  take with no sequence becomes a new one under its armature, unless it is
  Blender's copy of a matched take on another rig. Frames Blender's default
  bake leaves out of a curve are no edit. An animated rig's joints and parts
  are placed at its takes' rest, frame 0, so a rig exported from Blender with
  the timeline on another frame no longer has that frame's pose baked into
  its `C0`s and parts; a rest edited in edit mode still comes back. A pose
  on a bone no take keys is still read into its joint's `C0` as an edit.
- Skins, slice 6 of `docs/mapping.md`: in `tree_to_fbx` a `Bone` under a
  part of an assembly is a bone of its armature, and a `MeshPart` whose
  `.mesh` file is skinned hangs from the armature with an FBX skin, a
  cluster on the bone each of the file's bones names (a `Bone`, a part's
  joint, or a bone of the skin's own) and a bind pose, as Blender writes
  them; `roblox_skin` and `roblox_skin_hash` keep the file's bones and
  weights. `fbx_to_tree` gives such a part's file back `is_unchanged` where
  its geometry, weights and binds are as written, and otherwise a skinned
  version 4.00 file of the clusters' weights and binds, with
  `HasSkinnedMesh` set; a `Bone`'s `CFrame` is its bone's pose. A take can
  key `Bone`s. Mesh files' skins are read, 4.00 to 5.00 and 7.00's
  `SKINNING` chunk. A skinned part's joint's bone moved in edit mode comes
  back as the joint's `C0` and `C1`, its parts where they were, and each
  skin's record of that bone moves with it, in a new file; `roblox_skin`
  holds the bind of each bone whose cluster binds off its record.

### Fixed

- A take Blender's default export thinned comes back as its stored sequence
  from a second trip too, and far from the origin: the reader allows the
  straight line a first thinning leaves, which a second trip keys, the Euler
  angles Blender starts a bone's curves at a whole turn away, or in the other
  solution, where it exports on a frame whose pose (the armature's active
  take's) is more than half a turn from the bone's rest, and the float32 noise
  of a key far out, within the unedited level. Speed's tail sequences,
  refitted after a second trip or far out, come back exact, and so does a take
  turning on past half a turn from its rest, with a take beside it, exported
  on frame 10 and then on either frame; an edited key is still a new fit. A
  curve whose rest is within half a turn of every take's pose on the armature
  is thinned in its own branch only, however far it turns later, so a small
  sway flattened to a straight line is a new fit, not read as thinned and
  dropped. Where a take's pose is more than half a turn from the rest, an edit
  of the curve as small as Blender's threshold a turn away (0.72 degrees near
  0) can't be told from a trip's thinning, and is read as the stored sequence
  with a warning that names the take, the bone, the axis and how far the curve
  is off, wherever that thinning left out a frame the file's own branch would
  have kept, past the unedited level, and within 36 degrees of ±180 past 0.2
  degrees more, as a sway at 90 degrees flattened 0.30 degrees off, or at 45
  0.17 off, does, within two of the file's thresholds, and so does one at 185
  flattened 0.60 off and taken through Blender. Past ±180, where the turned
  threshold is the narrower, a trip there that keeps a frame the file's own
  threshold leaves out, and a trip after it in the file's branch that leaves
  that out with the frames beside it, leaves those out past the file's
  threshold. At a frame the file leaves out, a thinning in another branch
  holds only where it is the file's line there. Speed's `Tail01`, 0.105
  degrees past near half a turn, warns of none; a file whose trips each
  started its curves in one branch reads with none (see `docs/mapping.md`).
  Another take's poses start a turn only within Blender's float32 noise of
  half a turn from the rest, its stored sequence's where it plays that, so a
  sway flattened beside a take turning on to 179.9 degrees is a new fit.
  Still, at a frame the file leaves out, the file's own branch holds any value
  its thinning would leave out beside the key before, so a sway flattened and
  then taken through Blender is read as stored with no warning up to about two
  of the file's thresholds (0.36 degrees at 90), a known limit (see
  `docs/mapping.md`).
- A bone's rest far from the origin, rebuilt by Blender from its head and
  tail in float32, is no edit within the turn that noise allows over its
  length, so a rig exported on frame 10 comes back unposed from a second trip
  far out. A bone's subtree inherits its turn allowance: a near-zero-length
  bone far out (at the 0.01-stud floor) lets its whole subtree turn by up to
  0.35 degrees at 1000 studs, and up to the 0.01-radian cap further out.
- A part turned near Blender's gimbal lock (a quarter turn about one axis
  and a little about another) comes back with its stored `CFrame` through
  Blender: the reader allows the noise of Blender's float32 XYZ Euler
  angles there, up to 0.001 radians, before it takes a turn as an edit.
- The delivery test that checks the API key is never logged keeps only the
  records of its own thread, as the logger is global and the tests run in
  parallel.
- A part at the origin, or at -0.0, in an assembly with a bone came back with
  Blender's float noise in its `CFrame` (and its parts jointed to it), as four
  float32 steps of a value near zero are nothing. Places and sizes now agree
  within 0.00001 studs whatever their size; Conflicts says why that figure.
- A place or a size edited in Blender along one axis came back with
  Blender's float noise in its other coordinates, its turn or its other axes,
  as the whole value was taken from Blender once any part of it changed. Each
  coordinate, the turn and each axis that agrees now keeps its stored value:
  a part's `CFrame` and `Size`, an `Attachment`'s or `Bone`'s `CFrame`, a
  `Model`'s `WorldPivotData`, and a joint's `C0` and `C1`.
