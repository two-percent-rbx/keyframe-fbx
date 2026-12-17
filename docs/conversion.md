# FBX conversion

What `rbx-fbx to-keyframes` does to an `.fbx`: a skeleton and its motion in, a binary `.rbxm` (or an XML `.rbxmx`)
holding one KeyframeSequence out. It knows nothing about the rig. Bone names are the poses' names, the bones' hierarchy
is the poses' hierarchy, and each pose is the bone's motion against its own rest. The other way, `rbx-fbx to-fbx`,
is under KeyframeSequence to FBX, and `rbx-fbx to-model`, which builds a Roblox model from an FBX of meshes, is under
Models.

These rules are the parts that exist of a wider design, any Roblox instance tree to an FBX scene and back, which is
[`mapping.md`](mapping.md). For an FBX that uses it, it changes some of the rules under Models and adds to Clip
settings (see its Changes to the rules today).

`tests/fixtures/prime.fbx` is a real input, `tests/fixtures/prime.expected.json` the frames its conversion must play
(see Fixture). Every number below was checked against them (see Proof).

`prime.expected.json` is the prototype's result for this FBX (see Proof). It is not a stand-in for the game's own
`humanoid/watch/prime.rbxmx`: that clip is baked another way and also carries the watch's dial. The Proof section says
how the two compare.

## Where the numbers come from

The figures here were measured on the 52 production clips of the game this tool was made for (`walk`, `watch/prime` and
the other clip names are that game's), with scripts used during development that are not in this repository:
`rbxmx_to_fbx.py` (a KeyframeSequence to an FBX, run in Blender),
`keyframe_sequence.py` (a model of how Roblox plays a sequence, measured in Studio), `verify_round_trip.py` and
`check_edge_cases.py` (the round-trip verifier) and `fbx_reader.py` (an FBX reader written from this spec). The
converter was `fbx-thinning` at the commit named under Parity, in the asphalt fork it was written in, and is this
crate's code moved over without a change to its output. `rbx-fbx to-fbx` is `rbxmx_to_fbx.py` and
`keyframe_sequence.py` ported to Rust, and the rules below that name the script hold for it the same (see
KeyframeSequence to FBX).

## The convention the FBX follows

The one the Roblox Blender rig plugin builds a rig to: bones are named after the Roblox parts their joint moves
(`LowerTorso`, `LeftUpperArm`), and each bone's rest frame is its joint's frame: its origin is the joint and its axes are
the Motor6D's axes. Then a bone's motion against its rest is the Motor6D's `Transform`, and a KeyframeSequence pose's
CFrame is that. Nothing here checks it. A bone that isn't built to the convention converts without a complaint and plays
wrong.

Three more rules of the file, which a Blender add-on for this format would enforce:

- **Frame 0 is rest.** Every bone is at rest on frame 0, the scene is on frame 0 when the FBX is exported, and the
  animation is frames 1 and on. The export range is frames 0 to N, so that Blender, which drops a curve whose value never
  changes in the range it exports, keeps the curve of a bone held off rest for the whole clip: it changes between frame
  0 and frame 1. The FBX has no separate rest pose (no mesh, so no `BindPose` or clusters, and a mesh is
  model data that doesn't belong here): the static `Lcl` values Blender writes are the pose of the scene's current
  frame, which is rest, and everything is measured against them.
- **A bone that never leaves rest isn't in the clip, unless it's held.** A bone that never leaves rest has no curves, or
  curves of float noise that keep it there (see Skeleton and which bones are in the clip), so an upper-body clip simply
  doesn't animate the legs, the root or `LowerTorso`, and nothing flags that. (The waist's turn is keyed on the waist,
  `UpperTorso`, by the animator.) A bone held off rest for the whole clip has curves that leave it. A bone the clip
  holds at rest, so that a lower-priority animation can't move it, is named in `roblox_held` (see Clip settings) and
  needs no curves.
- **Every key is on a frame, at the clip's own frame rate.** A clip is authored on frames, so every key the
  KeyframeSequence gets is a frame the animator keyed. When an older `.rbxmx` clip becomes an FBX (`to-fbx`),
  it is exported at the lowest of 60, 120, 300, 600 and 1000 frames a second at which every one of its keys is on a
  frame of its own and every eased segment has the frames inside it that show its easing, and the scene's frame rate
  is set to it, so the FBX carries it in `TimeMode` (see Animation). A key is on a frame when its `Time` is within
  0.00005 seconds of it: old clips wrote `Time` to four places (`1.1667` is frame 70 at 60 a second), which was the old
  exporter's rounding, and the key is on the exact frame. So the clip is read with every keyframe's time put on its
  frame, and each frame holds what Roblox plays of that: a joint blends between its own keys' frames, whatever
  keyframes of other joints lie between them. The converted clip has each key at its frame's exact time, up to 0.00005
  seconds from the old file's `Time` (see The clock, under Parity). A `Time` further than that from every frame, at
  every one of those rates, is an error.

  An eased segment is one between two keys of a joint, the first of them Cubic, and the frames inside it are all the
  converter has to tell its easing by (see Thinning keys). A Cubic `In` or `Out` segment spans two frames or more, which
  puts one inside it. A Cubic `InOut` one spans three or more, which puts two inside it: at its middle `InOut` is where
  Linear is, so one frame inside it shows nothing. A clip keyed at 60 a second with a Cubic `In` or `Out` over one frame
  is therefore exported at 120, and so is one with a Cubic `InOut` over two frames; a Cubic `InOut` over one frame takes
  it to 300. Only a segment the joint moves over counts, its two keys further apart than the converter's float noise
  (0.000005 radians, 0.000002 studs), and only on a joint that leaves rest: a segment between two keys of one pose plays
  the same whatever its easing (but see Open questions), and a joint held at rest has no keys in the FBX. The frames
  show an `In` or `Out` only when the move is over about 2.7 times that noise, and an `InOut` over about 5.4, so the
  rate rule counts a segment from 3 times the noise for `In` and `Out` and from 6 for `InOut` (`EASED_MOVE_NOISE` and
  `EASED_IN_OUT_MOVE_NOISE`); a move under that is a near-hold (see Open questions). Where a segment is too short at
  every rate that has the keys on frames, the highest being 1000, the clip isn't exported, and the reason names the
  joint, the segment's two times and the span it needs (see Accepted limits). The fit's limits are counted in frames, so
  a clip raised past 300 meets them sooner: the 4096 frames from a key that a segment is looked for within are 6.8
  seconds at 600 and 4.1 at 1000, and the 1,250,000 poses a clip may have are, with all 16 of the R15's bones in it, 130
  and 78 seconds (see Animation, Limits, and Accepted limits).

  Of the 52 clips, 33 are at 60, 2 at 120 (the wall runs) and 17 at 300. Each is at the lowest rate that has its keys
  on frames: the shortest eased segment a joint moves over in them is six frames long (`wall/push_off`), so none is at
  a higher rate for its easing.

## Reading the FBX

Binary FBX, version 7100 to 7700 (7500 and up use 64-bit node offsets; arrays can be zlib-compressed). Blender writes
7400. ASCII FBX isn't needed. What it reads:

- `GlobalSettings`: `TimeMode` and `CustomFrameRate`. (`TimeSpanStart` and `TimeSpanStop` aren't used: Blender writes
  0 and one second whatever the scene's range.)
- `Objects`: the `Model` nodes whose third property is `LimbNode`, and the `AnimationCurveNode` and `AnimationCurve`
  nodes. A `Model`'s name is its second property up to the first `\x00`. Other models (the `Null` Blender writes for the
  armature object, meshes) are ignored.
- `Connections`: `OO child parent` joins a bone to its parent, `OP curve_node model "Lcl Translation"` (or
  `"Lcl Rotation"`, `"Lcl Scaling"`) joins a curve node to a bone's property, and `OP curve curve_node "d|X"` (`d|Y`,
  `d|Z`) joins a curve to an axis of a curve node.

A `Model`'s `Properties70` is a list of `P` nodes: `[name, type, label, flags, value...]`.

## Skeleton and which bones are in the clip

- A bone is a `LimbNode` model. Its parent is the `OO` connection's target when that is also a bone. A bone with none is
  a root. The `Null` above the skeleton is no bone, and its transform (Blender gives it a -90 degree turn and a scale of
  100) comes off every pose (see Pose).
- A bone is **animated** if a curve is connected to its `Lcl Translation` or `Lcl Rotation` (`Lcl Scaling` curves don't
  count) and its pose leaves rest at a frame of the clip: by more than the exact level (see Thinning keys; `AT_REST` in
  `fit.rs`), in its translation or in its rotation. Curves that keep a bone within that of its rest at every
  frame are float noise and count as none. Blender's export gives a bone at rest under a moving one such curves (up to
  0.0000006 studs in the probes), and a clip that leaves that bone to a lower-priority animation would otherwise come
  back driving it.
- A bone is **held** if its name is in `roblox_held`. A name there that is no bone is an error.
- The clip holds every animated or held bone and every ancestor of one. An animated bone's pose has weight 1. A held
  bone's pose has weight 1 and is the identity in every keyframe, whatever curves it has. An ancestor that is neither is
  there to keep the chain whole, with weight 0 and the identity pose in every keyframe that poses a bone below it. Every
  other bone, such as a leaf Blender adds with `add_leaf_bones`, is left out.
- A clip with nothing in it is an error. An FBX whose curves leave no bone animated, and that holds none, is refused
  with a message that names `roblox_held`: a clip that only keeps bones at rest has to list them. An FBX with no curve
  at all is refused whether it holds bones or not, as a clip's length is its curves' (see Animation).
- A skeleton more than 256 bones deep, a root being 1 deep, is an error: a keyframe's poses nest as the bones do.
- Order: roots sorted by name, and each bone's children sorted by name, comparing bytes. This makes the output the same
  whatever order the FBX lists its nodes in. Names are used as they are.

## Rest

A bone's rest is its model's static properties:

| Property | Default | Meaning |
|---|---|---|
| `Lcl Translation` | 0 0 0 | in the parent's space |
| `Lcl Rotation` | 0 0 0 | Euler angles in degrees |
| `Lcl Scaling` | 1 1 1 | ignored, see below |
| `RotationActive` | false | whether the next three apply |
| `RotationOrder` | 0 | 0 XYZ, 1 XZY, 2 YZX, 3 YXZ, 4 ZXY, 5 ZYX (6, spherical, as XYZ); used only when `RotationActive`, otherwise XYZ |
| `PreRotation`, `PostRotation` | 0 0 0 | degrees; used only when `RotationActive` |

Exporting with the scene on any other frame than 0, or with a bone off its rest there, makes every pose relative to that
frame instead, with nothing in the file to tell. Reading `BindPose` or the clusters' `TransformLink` is deliberately not
in the spec.

## Animation

A bone's `Lcl Translation` and `Lcl Rotation` are each animated by a curve node with three curves, `d|X`, `d|Y`,
`d|Z`. A curve has `KeyTime` (int64 ticks, 46186158000 to the second), `KeyValueFloat` (float32), and `KeyAttrFlags` and
`KeyAttrRefCount`. Values are absolute local values, in the same units as the static ones, not changes against rest. An
axis with no curve takes the `d|*` value of its curve node, which in Blender's files is always the
bone's static value. `Lcl Scaling` curves are ignored.

- **Frame rate:** from `TimeMode`: 1 120, 2 100, 3 60, 4 50, 5 48, 6 30, 7 30, 8 29.97 (30/1.001), 9 29.97, 10 25, 11 24,
  13 23.976 (24/1.001), 15 96, 16 72, 17 59.94 (60/1.001), 18 119.88 (120/1.001); 14, or any mode not listed, uses
  `CustomFrameRate`. These are Blender's own table. Blender 5.3 writes 60 as mode 3, 120 as mode 1, and 300 as mode 14
  with `CustomFrameRate` 300 (a double); the fixture is mode 3. A frame rate must be above 0 and at most 1000 a
  second; any other is an error.
- **Frames:** frame `n` is at tick `round(n * 46186158000 / fps)`. The clip is frames 1, 2, ... up to the latest last key
  of any curve of any bone, and keys before frame 1 are ignored. Time zero of the KeyframeSequence is frame 1.
  Every animated bone is sampled at every frame. The curves of an FBX made as above also have a key on frame 0, which
  only the sampling of frame 1 onward ever sees.
  Blender works a key's tick out in floating point and writes some keys one tick under `round(n * 46186158000 / fps)`
  (frames 23, 46, 55 and 79 of `vault` at 300 a second). That is 2e-11 seconds, and sampling at the exact tick reads
  the next segment that far in, which changes no pose.
- **Limits:** a clip that runs past an hour is an error, and so is one of more than 1,250,000 poses, its frames times
  its bones that have curves or are held. A bone with more than one animation on a property is an error too: export a
  single action.
- **Sampling a curve at a tick:** before the first key or after the last it holds that key's value. Between two keys,
  by the first key's interpolation: constant (`0x02`) holds the first value, linear (`0x04`) blends the two straight,
  and cubic (`0x08`) isn't implemented, so read it as linear and warn. `KeyAttrFlags` is run-length coded: entry `i`
  is the flag of the next `KeyAttrRefCount[i]` keys, so key `j`'s flag is that of the run it falls in. Blender writes
  one run of `24836` (linear). Euler angles are blended per component, not as rotations.

## Pose

For a bone at a tick, with `loc` and `rot` the sampled `Lcl Translation` and `Lcl Rotation`:

```
R   = rotation(order, rot)            -- 3x3; order is XYZ unless RotationActive
Rn  = Rpre * R * Rpost^-1             -- when RotationActive; otherwise R
N   = translate(loc) * Rn             -- 4x4, column vectors
```

`rotation(order, angles)` applies the axes in the order's letters, first letter first, so XYZ is `Rz * Ry * Rx` with
`Rx(a)` the right-handed turn of `a` degrees about X. `Rpre` and `Rpost` are XYZ-order. The bone's local matrix `N`
leaves out FBX's pivots, offsets and scale: a skeleton from Blender has none, and a scale a few parts in a million
off 1 (Blender writes that noise) would otherwise show in the poses.

```
pose(t) = N_rest^-1 * N(t)
```

where `N_rest` is `N` built from the static values. The pose is a rigid transform: its translation is `pose[0..2][3]`,
and its rotation the upper 3x3 (which is a rotation, scale left out). The CFrame is its twelve numbers, translation
first and the rotation matrix by rows: `x y z r00 r01 r02 r10 r11 r12 r20 r21 r22`.

Why that is the Motor6D's Transform, and why no axis or unit conversion is needed: the bone's world matrix is its
parent's times `N`, so with `W` for a bone animated and `R` for the same at rest, `R^-1 * Rparent * Wparent^-1 * W`
reduces to `N_rest^-1 * N(t)` and every ancestor, including the armature's `Null` with its turn and scale, cancels. With
the joint's frame the bone's rest frame, the Motor6D's `C0^-1 * Part0^-1 * Part1 * C1` is that same product. The pose is
in the bone's own axes and in the units of its `Lcl Translation`, which a rig made at a stud to the unit has in studs.
In the fixture every bone's rest rotation against its parent bone is the identity (the R15 rig's parts are
axis-aligned), which is what the convention asks for; only the root, against the `Null`, turns 90 degrees, and that
comes off in the pose.

**Units.** `UnitScaleFactor` is ignored, and the pose's translation is whatever the `Lcl` values hold. In Blender 5.3
that is the same under every setting of `apply_scale_options` (`FBX_SCALE_NONE`, `_UNITS`, `_ALL`, `_CUSTOM`), of
`global_scale` and of `apply_unit_scale`: they changed only the `Null` and `UnitScaleFactor`, never a bone's numbers (all
compared against the fixture, to the last digit). An exporter that does put its unit scale into the bones'
translations, as Unity's "Apply Scalings: All" is meant to, would give translations 100 times too big. That is not
covered, and nothing in the file says so; see Open questions.

A root bone gets a pose like any other.

## KeyframeSequence

One `KeyframeSequence`, named after the file without `.fbx`:

| Property | Value |
|---|---|
| `Loop` | false unless the clip says so (a new instance's is true, so it is set) |
| `Priority` | `Action` unless the clip says so (`Idle` 0, `Movement` 1, `Action` 2, `Action2` 3, `Action3` 4, `Action4` 5, `Core` 1000) |
| `AuthoredHipHeight` | not set: it stays Roblox's default (2 in the reflection database) |

A frame is kept when it is the first or the last, or when a bone has a key on it (see Thinning keys). Each kept frame
is a `Keyframe` child named `Keyframe`, `Time` the frame's tick minus frame 1's, over 46186158000, in seconds, not
rounded: the float32 nearest the exact value (frame 4 at 60 a second is `0.05`, frame 2 is `1/60`). Rounding to four
places moved a key by up to 1/30000 of a second, which in the fastest moves came to 0.2 degrees.

A bone is posed only in its own keyframes, so the tree of poses under a `Keyframe` is not the same in each. Under it
are the poses of the bones keyed on that frame, nested as the bones are. A bone with no key there that is above one
with a key is in the chain as a pose of weight 0 with the identity `CFrame`, Linear (0) and `In` (0), which Roblox
skips: it blends that bone straight from its key before to its key after. A bone with no key there and none below it
has no pose. A keyed `Pose`: `Name` the bone's, `CFrame` as above, `Weight` 1, and the `EasingStyle` and
`EasingDirection` fitted to the run its key starts (see Thinning keys). A held bone is keyed in every keyframe, with
weight 1 and the identity `CFrame`. Instances are created and serialised parent first, a keyframe's poses depth first
in the order above, keyframes by time.

### The tuned write

A key's rotation is written for the way Roblox reads it, and its two paths read a key differently (see How Roblox plays
a KeyframeSequence), so a clip's keys are written for the path the clip is keyed for (see Thinning keys; `written` in
`fit.rs`).

The normal path reads a key's angle from the trace of its matrix, in single precision, which is coarse near no turn and
near half a turn: the angles it can read are 0, 0.028 and 0.040 degrees, then 0.004 degrees apart at 0.1 degrees and
0.0004 apart at 1 degree. A rotation's own entries, rounded to float32, can read as the angle a step along from the
nearest one. Towards half a turn it reads the axis coarsely as well, from the differences across the diagonal, which
shrink with the angle's sine, and differently for a rotation float noise away: a key there would be read somewhere else
each time it was written again, and a hold's two keys apart. So a key is written in one of two ways.

**With the diagonal stepped.** The matrix is the rotation's own, rounded to float32. If Roblox reads that within
0.0000005 radians of the rotation, it is written as it is. Otherwise each of the three entries on the diagonal is
stepped by up to two float32 values either way, none past 1 or -1. The angle read depends on the trace alone, so one
matrix is tried for each trace the steps give, the fewest steps first, and the one Roblox reads nearest the rotation is
written; on a tie, the earlier one, the rounded matrix first. The entries off the diagonal stay the rotation's own.
Three kinds of key are written this way: every key of a clip keyed for the nlerp path, which reads the matrix's
quaternion and would read a grid's angle as coarsely as the normal path does; a key that turns a quarter turn or less (a
trace of 1 or more); and a key past that which Roblox then reads within the gate below.

**On a grid.** Any other key, which is one for the normal path, past a quarter turn, that the stepped diagonal leaves
read further off than the gate, is written as the one Roblox reads nearest it of a few matrices that are read the same
when they are written again. Up to three have every entry on a grid, one for each of the three cosines nearest the
rotation's that the normal path can read, which are 2^-24 apart. Their diagonal is on multiples of 2^-23, which float32
adds without rounding, with the entry nearest 0 moved to give that cosine's trace. Their entries off the diagonal are on
multiples of 2^-24, each pair keeping its mean, with the three differences across the diagonal the whole numbers of
steps most nearly along the rotation's axis. The last is the exact half turn about the rotation's axis, its diagonal
stepped.

**The gate** is 0.0000005 radians, a tenth of the exact level's rotation (`FINE_READ` in `fit.rs`): the
level within which the rounded matrix is written as it is, above.

The matrix written is then a few parts in ten million off the rotation, and Roblox plays a key's matrix as it is
written. What it buys is the way back: a key that Roblox read from one sequence, baked into an FBX and converted again,
is written so that it is read the same, and KeyframeSequence 2 has KeyframeSequence 1's keys. A key is read off its
rotation, in degrees, by at most:

| Rotation | As first written | Read again after another trip |
|---|---|---|
| under 0.006 degrees | 0.006 | the same |
| 0.006 to 0.022 | 0.014 | the same |
| 0.022 to 0.1 | 0.006 | the same |
| 0.1 to 1 | 0.0019 | the same |
| 1 to 179.5 | 0.0003 | within 0.00005 |
| 179.5 to 179.9 | 0.0010 | within 0.00008 |
| 179.9 to 179.98 | 0.0047 | within 0.00003, but for one key in five million, which moves 0.0004, once |
| 179.98 to under 180 | 0.0099 | within 0.00003 |
| exactly 180 | 0.00001 | the same |

The rows under 1 degree and the last are `keyframe_sequence.py`'s read worked through 20000 scattered rotations a range;
a key there is written with its diagonal stepped whatever the gate. The rows from 1 degree to under half a turn are the
the converter's own figures for the commit named under Parity, and weren't worked through again here. With nothing tuned, a
rounded matrix is read up to 0.028 degrees off near no turn, 0.041 from 179.95 degrees, and as half a turn about any
axis in the last hundredth of a degree.

The converter itself, at the same commit, was run twice over a probe: `dash/air`'s three keyframes with four joints each
held at one rotation about a tilted axis. The keys held at 179.892, 179.948, 179.990 and 179.9925 degrees were read
0.0000, 0.0001, 0.0097 and 0.0075 degrees from the original's the first time and within 0.00001 of that the second, and
each joint had its three keys both times.

The tests hold a key read the same when it is written again, over a thousand scattered rotations a band: to
0.000001 radians from 0.01 to 0.2 degrees, from 0.2 to 5 and at exactly half a turn, where the rounded matrix alone can
read as half a turn about any axis, and to 0.0000025 radians, half the exact level's rotation, from 170 degrees up to
half a turn, on that trip and on the one after it, with no key excepted. The fit (see Thinning keys) takes each frame as
it will be read back once written, not as it is.

### Clip settings

The clip's settings are custom properties on a root bone or the `Null` above it (Blender's armature object, which
writes them into the FBX with `use_custom_props`, each a `P` node in the `Model`'s `Properties70`, the value last):

| Property | FBX type | Value | Missing |
|---|---|---|---|
| `roblox_looped` | an int, 0 or 1, or a `KString` `"true"`/`"false"` | `Loop` | false |
| `roblox_priority` | `KString` name (`"Action3"`) or an int value | `Priority` | `Action` |
| `roblox_held` | `KString`, bone names joined by commas, no spaces (`"LowerTorso,LeftHand"`) | the held bones | none |
| `roblox_nlerp` | as `roblox_looped` | whether the clip is keyed for Roblox's nlerp path | the path that takes fewer poses |

Blender 5.3 writes a bool custom property as type `int` with the value 0 or 1, and reads it back as an integer. Any
other value of `roblox_looped` or `roblox_nlerp`, an int other than 0 or 1 included, is an error that names the
property.

A held bone is one the clip drives at rest for its whole length, so that a lower-priority animation can't move it: in
a KeyframeSequence, a pose with weight 1 and the identity `CFrame` in every keyframe. A bone that never moves has no
curves, so without the list it would leave the clip and let lower priorities through. A string is used because
Blender writes no list property into an FBX.

`to-fbx` lists every joint of an `.rbxmx` clip whose weighted poses are all at rest (127 joints across the 52
clips, such as the hands in most combat clips and `LowerTorso` in `dash/air`), keeps their bones in the FBX and keys
them not at all. At rest is within 0.00001 radians and 0.000004 studs of the identity: `REST_RADIANS` and `REST_STUDS`
in `keyframe_sequence.py`, twice the converter's float noise (`CONVERTER_NOISE_RADIANS` and `CONVERTER_NOISE_STUDS`
there, the exact level under Thinning keys), within which the converter leaves a bone unkeyed (its `AT_REST`; see
Skeleton and which bones are in the clip). The noise itself is not enough. Blender's bake puts a frame up to about that
noise from the pose keyed: a bone left at rest under moving ones came out up to 0.0000006 studs off it, and joints keyed
1.01 to 1.04 times the noise from rest reached the converter within the noise and came back unkeyed, where the original
drove them. The exporter keys only the joints that leave rest, so at twice the noise none that it keys can. The root's
pose moves no joint, so a root at rest is neither keyed nor held, and comes back with weight 0. Every driven joint of
the 52 clips either has all its keys at the identity or leaves it by more than 0.0001 radians or 0.00005 studs, so the
level holds none that moved.

`roblox_nlerp` says which of Roblox's two paths the clip's original plays on (see How Roblox plays a
KeyframeSequence), and the converter keys the clip for that path (see Which path a clip is keyed for, under Thinning
keys). The frames can't say it: the two paths play alike at keys and apart between them, and an FBX holds frames, so a
clip keyed at every frame is the same file whichever path played it. `to-fbx` writes the property on every
FBX it makes, from the rule `keyframe_sequence.py` plays the sequence by (`Sequence.is_nlerp`): true when every pose is
Linear, every joint has a weighted pose in every keyframe or in none, and every gap between keyframes is within 5% of
the mean gap. Of the 52 clips only `run` is true. An FBX with no KeyframeSequence behind it, as one authored in
Blender and as `tests/fixtures/prime.fbx`, has none.

**Editing one of these FBX files in Blender.** Blender's importer puts the clip's properties on the armature object
(Object Properties, Custom Properties) and its exporter writes them back with `use_custom_props`, so a clip that is
imported, edited and exported again still says what the original was: `roblox_nlerp` came through an import and an
export as 1 and as 0. With it true the edited clip is still keyed for the nlerp path, which has no easing and one
spacing of keys for every bone, and curves edited by hand seldom play within the exact level between Linear keys any
wider apart, so the clip comes back keyed at every frame. With the property there, 0 or 1, the clip is fitted as one
baked from keys. To have an edited clip fitted as curves, thinned to eased keys, delete the property. False fits it as
baked from keys on the normal path, and true keys it at every frame.

**Not converted here.** The game this was made for keeps `has_watch`, `dial_pop` and `extra_arms` in its own clip table,
and they are not the converter's. The watch's bones and a form's second pair of arms are in a clip's FBX when its poses
drive them, joined to the body's bones (see Rigs, under KeyframeSequence to FBX), and convert like any other bones.

## Thinning keys

Thinning fits Roblox's own easing to each bone's frames, so that a clip keyed with easing comes back as the same keys
with the same easing. Every frame is a candidate key. A run of a bone's frames between two of its keys is dropped when
one of the easings Roblox plays (see How Roblox plays a KeyframeSequence) between the two keys' poses passes near enough
every frame inside the run. The easings fitted are Linear and Cubic `In`, `Out` and `InOut`, and the one that fits is
the `EasingStyle` and `EasingDirection` of the bone's pose at the run's first key. Constant is never written.

A run with too few frames inside it fits more than one easing. With none inside, every easing fits, and one frame in the
middle of a run fits Linear and Cubic `InOut` alike. The converter then gives the key the easing most of the other keys
at its frame have, and in the clips tried a Cubic segment that short, with a joint moving over it, came back Linear and
played up to 7.5 degrees off between frames, over a 20 degree step. So `to-fbx` exports a clip at a frame rate
that puts those frames inside every eased segment (see The convention the FBX follows).

Three differences in a KeyframeSequence's keys can't be carried through an FBX, as none changes the motion, and the
round trip treats each as equal:

- **Linear's direction.** A Linear segment plays the same whatever its `EasingDirection` (checked in Studio: In, Out
  and InOut match to the last digit, on both paths), so Linear's direction isn't kept to the original's.
- **A key on a still span.** Where the original leaves a bone unkeyed (weight 0) in a keyframe between two keys of the
  same pose, so that it can't move either way, the converter can key it in that keyframe with that pose. `roll/forward`
  comes back with 16 such keys: ten joints at 0.15 seconds (the torso, the head and the upper and lower part of each
  arm and leg), between equal poses at 0.1 and 0.2, and six of them at 0.25 (all but the legs, which move there),
  between equal poses at 0.2 and 0.3. The two count as equal only when the poses on both sides, and the converted key,
  are within the exact level below.
- **A redundant key.** A key the joint plays the same without leaves nothing in the baked frames to find it by, and
  the converter drops it: the middle keyframe of each of the four `skid` clips, whose three keyframes hold one pose,
  so they come back as two. A key is redundant only when the joint, played with it and without it, stays within the
  exact level below at every sample between the keys on either side of it. Any other key of the original must come
  back.

"Near enough" has two levels, in radians (the angle of `blend^-1 * actual`, `2 * acos(min(1, |dot|))` with unit
quaternions) and in the units of the bones' translation (studs):

| | Rotation | Translation | Checked at |
|---|---|---|---|
| Exact (`NOISE`) | 0.000005 | 0.000002 | every frame |
| Approximate (`ROTATION_TOLERANCE`, `TRANSLATION_TOLERANCE`) | 0.0001 (0.0057 degrees) | 0.00005 | every frame, and a quarter, half and three quarters of the way between each two |

A segment within the exact level is the one the frames were baked from, and is preferred to one only within the
approximate level, so that a clip baked from a KeyframeSequence (`to-fbx`, whose frames between two keys are
exactly that segment's easing as Roblox plays it) comes back with its keys and their easings. Keys or curves, below, has
the one case that goes the other way.

An approximate segment has to stay near between frames too, since Roblox plays it there. An FBX holds only its frames,
so what the clip does between two of them is taken as either of the blends Roblox plays between keys at those two
frames, the rotation vectors' or the nlerp: the segment has to be near one of the two a quarter, half and three quarters
of the way between that pair, the same one at all three. The two blends are within the exact level of each other where a
joint turns slowly, and further apart than the approximate level where it turns 17 degrees in a frame, or less about an
axis that tilts.

Both levels are measured against what Roblox plays, and that starts from each key as Roblox reads it back (see The tuned
write). A key is read up to 0.014 degrees off the frame it was written from near no turn, and up to 0.0099 just short of
half a turn, more than the approximate level allows, so two rules cover the frames no key can play that near:

- **The hold rule.** A joint held at such an angle has no key that plays its frames within either level, and would be
  keyed at every frame. Instead a joint is still from a key for as long as its frames stay within half the level being
  fitted of the key as it is read, or within half the exact level of the key's own frame. Up to there, a second key
  read the same as the first (their translations and their rotation vectors within 0.4 of the exact level) ends a
  segment that takes every easing, with no frame between looked at: whichever easing, the segment plays the first key
  as read, and no other key plays those frames nearer. So a joint held where a key is read coarsely is keyed at the two
  ends of the hold: one held at 0.015 degrees for 100 frames, read as 0 or 0.028, gets keys at the first and the last.
  So does one held just short of half a turn at what Roblox read of a key, as a clip baked from a KeyframeSequence holds
  it: written on the grid (see The tuned write), its frames, float noise apart, are read as that key again. A hold there
  at a rotation no key was read as, in the first conversion of a file keyed by hand, can still get keys inside it, where
  the frames' own float noise changes how a key is read.
- **The read allowance.** Where no segment from a key is within the approximate level, as when a joint eases out of
  rest through angles no key reads exactly, the approximate level is tried once more with each frame's rotation
  allowed to be further off by what a key at that frame would be read off it (between two frames, by the two frames'
  read errors, blended by how far between). That is no further than a key at every frame would play it. It applies to
  the normal path only: the nlerp path reads a key's quaternion, which float32 keeps finely.

**Where the next key is.** From a joint's key, the next is looked for among the frames that some easing reaches from it
within the exact level: the farthest 64 of them (`LOOKAHEAD`), none more than 4096 frames on (see Accepted limits). The
one taken is the one from which the segment after it reaches farthest in its turn; of those alike in that, one that is
that far itself, with no segment after it, as it gets there with a key less; then the one where the most other joints
have keys; then the one whose two segments play nearest the frames; then the nearest. A joint still before a key that
eases slowly out of it fits a frame or two past the key within the exact level, and the segment after that doesn't reach
as far, so the key comes back where it was.

**A joint that hardly moves** between a key and the end taken, within a thousand times the exact level (0.29 degrees and
0.002 studs), fits past its own keys, as float noise hides a key that the joint plays nearly the same without: one bake
shows it and the next doesn't. Such a joint stops instead at the first frame before that end where other joints have
keys that they move into or out of, if a segment to that frame fits within the exact level, and only when the joint is
still up to the end (the two within the exact level of each other) or the segment to the end bends at that frame,
playing half the exact level or more off it. So it keys where the rest do, and comes back from both bakes with the same
keys. Where the segment passes straight through such a frame, the joint keeps its own end.

**Keys or curves.** What a clip was baked from decides where a key goes when no easing reaches any frame from the last
one within the exact level, and whether a longer approximate segment is taken over an exact one. A file that has
`roblox_nlerp` was exported from a KeyframeSequence, and its clip is fitted as one baked from keys (below) whatever its
frames look like, with nothing counted. A file without it has only its frames to show which it was, and its clip is
first fitted without knowing. Each joint counts the frames it spans on segments within the exact level that it moves
along and that no approximate segment outreaches, as a KeyframeSequence's keys leave them, and the frames it spans from
keys where an approximate segment does outreach the exact one, reaching twice as far or more (`OUTREACH`), as curves
keyed by hand leave them: a slow curve has short exact segments all along it. When the joints together count more
frames of keys than of curves, the clip is taken as baked from keys: the exact segment is always taken, and from a key
with none the next frame is the next key, as only the segment a joint was baked from stands for it. Otherwise it is
taken as curves and fitted again as that: from each key the next is the end of the farthest approximate segment where
that outreaches the exact one, the exact one's end where it doesn't, and the next frame where there is neither. In
every case the joints are then fitted once more, each preferring the frames where the fit before put the keys the
other joints move into or out of.

The blend is the one Roblox plays (see How Roblox plays a KeyframeSequence): the translation lerped and the rotation
blended as a rotation vector, each key's vector turning half a turn at most and the one that turns further taken the
other way round when that brings the two nearer, or, on Roblox's nlerp path, the quaternions lerped and normalised.
Neither is a slerp, which is up to two degrees off over a 68 degree turn about a tilted axis. A sequence takes the nlerp
path when every pose is Linear, every bone has a key in every keyframe or in none, and the keyframes are about evenly
spaced (see How Roblox plays a KeyframeSequence).

**Which path a clip is keyed for.** There are two fits: for the normal path, each bone to its own keys as above, and
for the nlerp path, Linear keys on every bone at the widest even spacing at which they play every frame of every bone
within the exact level by nlerp, and at every frame where no wider spacing does. `roblox_nlerp` (see Clip settings)
says which is used:

- **true**: the nlerp path's.
- **false**: the normal path's, however many poses it takes.
- **missing**: whichever takes fewer poses, and the normal path's on a tie, as that keeps easings.

The clip's keys are then written for that path (see The tuned write), and the sequence has to come out on it as Roblox
decides a sequence's path (see How Roblox plays a KeyframeSequence). Keyed for the nlerp path it does: every key is
Linear, every bone that has keys has one in every keyframe, a held bone included, and the keyframes are evenly spaced.
Keyed for the normal path it may not (see Keys kept off the nlerp path).

The frames alone don't settle it, which is why the exporter says. A clip keyed at every frame is the same frames
whichever path played it, and a count of poses takes a bake on the nlerp path that holds for longer than it swings for
hand keys, since the normal path thins the hold: from its frames alone, the case of it in `check_edge_cases.py` came
back on the normal path, 0.085 degrees off between frames. With the property it comes back on the nlerp path, within
0.00003 degrees.

**Keys kept off the nlerp path.** Keys fitted for the normal path that come out all Linear, on every bone alike, and
with every gap within 6% of the mean gap may be played on the nlerp path: Roblox takes a gap 5% off the mean as even and
one 6% off as uneven, and between the two nothing is measured. Where `roblox_nlerp` is false the original is off that
path, and such keys have to be taken off it for the clip to come back as it was, however near nlerp plays them:
`check_edge_cases.py` has a clip that is off the path by its last key's easing alone. Where the property is missing they
are left as they are only when they are spaced exactly evenly, every frame of every bone is written the same for both
paths (one on the grid is written for the normal path alone, see The tuned write), and they play every bone within the
approximate level by nlerp. To take them off it, the last key of the first bone is made Cubic `InOut`: a bone's last key
starts no segment, so its easing plays nothing, and it takes the sequence off the nlerp path. Checked in Studio: an
evenly spaced all-Linear clip with that one Cubic last key plays as the normal path plays the same keys, to Studio's own
0.007 degrees, and the clip without it plays the nlerp path, up to 8 degrees away in the probe used.

A held bone (see Skeleton and which bones are in the clip) is not fitted: its pose is weight 1 and the identity in every
keyframe, whatever its curves. Nor is a bone whose curves keep it at rest, which has no pose of its own.

## KeyframeSequence to FBX

What `rbx-fbx to-fbx` does, and `keyframe_sequence_to_fbx` in the library: a KeyframeSequence and the rigs whose
joints its poses drive in, a binary FBX out, laid out as Blender's exporter writes one, that the converter turns back
into the same clip (see Parity). It is `rbxmx_to_fbx.py`, which ran inside Blender, ported to Rust with
`keyframe_sequence.py`'s model of how Roblox plays a sequence, and needs no Blender.

### Reading the sequence

The KeyframeSequence is the first instance in an `.rbxm` or `.rbxmx`. The file is loaded as Roblox loads a model: a
property it lacks has its class's default, so a `Keyframe` without `Time` is at 0 and a `Pose` without `Name` is named
`Pose` (the script stopped on both instead). The sequence is played as How Roblox plays a KeyframeSequence says, the
nlerp path included. An `EasingStyle` other than `Linear`, `Constant` and `Cubic` is an error, as how Roblox plays the
others isn't measured. Where a clip has more than one fault, the first named is the first of: a pose that isn't its
bone, or is under another pose; no frame rate; a late jump; a weight; no joint off rest. The script checked the frame
rate, the late jump and the weights before the poses.

### Rigs

The skeleton is one or more rigged models, each an `.rbxm` or `.rbxmx`, given as `--rig MODEL[@PART]`, as many times as
needed, or to `Skeleton::add_rig(model, mount)`. A joint is a `Motor6D`, an `AnimationConstraint` (C0 and C1 its
attachments' CFrames) or a `Bone` (C0 its CFrame). A bone is named after the part its joint moves, as a pose is. Parts
held together by a `Weld`, `ManualWeld`, `Snap`, `WeldConstraint` or `RigidConstraint` move as one, so a welded part
gets no bone, and a joint that hangs from it hangs from the bone of the part it's welded to, the welds' offsets
between. A joint's frame is the frame of the part it hangs from times C0, and the part it moves is at that times the
inverse of C1, so the skeleton is at the rest Roblox poses the rig at, whatever the parts' saved CFrames; only the
first rig's roots are at their saved CFrames. A joint's frame is its bone's rest.

The first rig's roots are the skeleton's roots. Each later rig joins by its root:

- a root named after a part the skeleton has is that part, and the rig's joints hang from it, as a second pair of arms
  on `UpperTorso`;
- any other root is joined as the game joins an accessory or a watch, by an attachment of one name on a part of the
  skeleton and on the root: a joint whose C0 is the part's attachment and whose C1 is the root's. The part is the one
  after the `@`, or else the one part with an attachment named after one of the root's. The R15 has each rig
  attachment on both parts of its joint, so a watch held by `LeftWristRigAttachment` is joined with
  `watch.rbxm@LeftLowerArm`; without the `@` the error names both parts.

A bone name the skeleton has already is an error, and a rig that fails to join leaves the skeleton as it was. Welded
parts that nothing hangs from move no bone and may share a name, as an avatar's accessories' `Handle`s do; a rig can
join such a part by its name or an attachment only while no other part has that name, and otherwise the error says how
many parts have it.

`rigs/R15.rbxmx` is a Roblox R15 rig, written by `examples/make_r15_rig.rs`: sixteen unturned parts and fifteen
`Motor6D`s named as Roblox names the R15's, with a pair of rig attachments at each joint's C0 and C1. Its numbers are
the R15's offsets as the Roblox rig plugin for Blender gives them, to four places. The script's rests were the
plugin's bones, up to 0.0005 studs from the joints that C0 and C1 chain to; a pose is a bone's motion against its own
rest, so that changes no pose.

### What the FBX holds

FBX 7400, binary, as Blender 5.3 writes it: its header, `FileId` and `CreationTime` fixed (so the same input gives the
same bytes), the creator `rbx-fbx` with no version (so that a release changes no file), and the footer.

- **The armature** is a `Null` named `Skeleton` with `Lcl Rotation` (-90, 0, 0) and `Lcl Scaling` 100, Blender's
  armature object at its default axes and unit scale, which its importer undoes. It carries the clip's settings as
  custom properties (see Clip settings): `roblox_looped`, `roblox_priority`, `roblox_nlerp`, and `roblox_held` when a
  joint is held.
- **The bones** are a `LimbNode` model each, its static `Lcl` values its rest: a root's is its joint's frame turned
  into Blender's space, half a turn about Y and a quarter turn about X, so that Blender's `(x, y, z)` is Roblox's
  `(-x, z, y)` as under Units and axes, and any other's is its parent's joint frame inverted times its own. Every bone of each rig a pose with weight drives is in the FBX, and every bone of the rigs that rig joins on:
  Blender's importer connects a bone to its parent where it is the parent's only child and lies along it, and a
  connected bone loses its moves. With only the driven bones and those above them, as the script exported, an
  upper-body clip has `UpperTorso` as `LowerTorso`'s only child, and Blender's round trip of five of the watch clips
  failed by up to 0.1 studs; with the whole rig, the legs are `LowerTorso`'s children too.
- **The animation** is one stack named after the sequence, with one layer, at the frame rate chosen as The convention
  the FBX follows says. Frame 0 is the rest and frame 1 the sequence's time 0; each keyframe is on its exact frame (see
  The clock), and the last frame is the last keyframe's. Each joint that leaves rest has its bone keyed at every frame
  as Roblox plays the sequence there: translation and rotation curves, the rotation in XYZ Euler degrees, each frame's
  angles the solution nearest the frame before's, as Blender's exporter picks them. An axis that never changes has no
  curve, and keys inside a run of one value are left out, as Blender writes with `bake_anim_simplify_factor` above 0.
  `TimeMode` is 60 or 120 frames a second where it can be, and otherwise custom with `CustomFrameRate`.
- **A held joint** (see Clip settings) is in the FBX with no curves and is named in `roblox_held`.

The export stops, and says why, on what the round trip can't carry: a pose named after no bone, or under a pose that
isn't its bone's parent's; a weight other than 0 and 1; a joint that rests until a key after the start and jumps to it;
a clip in which no joint leaves rest; and a clip no frame rate fits (see Accepted limits).

### The writer

The FBX writer is written for this job (`writer.rs`), as the reader is. No maintained crate writes binary FBX:
`fbxcel`, last released in 2022, has a low-level writer behind a feature, and `fbx_direct` was last released in 2019.
The format is small, nested node records, and the reader reads it already; its test reads back what the writer writes.
Arrays over 128 bytes are zlib-compressed, as Blender's are.

### `to-fbx` measured

`verify_round_trip.py` was run with `to-fbx` making every FBX, rigs `R15.rbxmx`, the game's watch on
`LeftLowerArm` and its second arms:

- **Against the script's FBX files**, made by Blender: all 52 have the same frame rate, last frame, custom properties
  and animated bones, and every bone's local transform and pose at every frame within 0.00007 degrees and 0.0000014
  studs. Rests differ by up to 0.00051 studs, the R15's rests above. The Rust FBX files also hold the unkeyed bones of
  the whole rig, 0 to 15 a clip. This was measured before `to-fbx` turned its rigs half a turn (see Units and axes):
  the root bone's rest, `HumanoidRootPart`'s, is in the file's world and now differs from the script's by that turn,
  and no other bone's rest or curve, nor any pose, changed. That was checked on the game's 53 clips `to-fbx` takes
  (the four `speed` clips pose bones no rig here has), by comparing the files the two versions write node by node:
  only `HumanoidRootPart`'s `Lcl Rotation` differs, in each (no clip keys the root), and the 53 files each version
  writes convert back to byte-identical sequences.
- **Round trips**: all 52 clips pass both ways, and so does the fixture, at the limits above. The worst is 0.00012
  degrees and 0.0000013 studs (`dash/air`); on the way back the two sequences' poses are within 0.00003 degrees and
  the two FBX files within 0.00012 degrees and 0.0000002 studs.
- **Through Blender**: each FBX imported into Blender 5.3 (`anim_offset` 0, custom properties on) as an armature with
  every bone, the keyed range and the settings, then exported again with the settings under Fixture, and that file
  converted. There, all 52 pass, within 0.00012 degrees and 0.0000018 studs. The way back imports and exports a second
  time, and there 50 pass: `ledge/hang` and `watch/idle` come back with a few keys fewer on one joint (`RightHand`,
  `WristDial`), and the fixture the same on `RightHand`. Blender's float32 re-bake moves the frames by its noise and
  the fit keys them otherwise; each still plays within the limits, and only the keys differ.

The cases of `check_edge_cases.py` are tests in `src/to_fbx_tests.rs`, each with the outcome it must have, and all are
as expected. A `Keyframe` without `Time` and a `Pose` without `Name` fail as the defaults above make them: two
keyframes on one frame, and a pose of no bone.

## Models

What `rbx-fbx to-model` does, and `fbx_to_model` in the library: an FBX of meshes, an armature and empties in, a Roblox
model out, as a tree of instances with a Roblox `.mesh` file for each part. It reads what Blender 5.3's exporter writes
with `use_custom_props` on, its axes, scale and bone axes at their defaults, and the armature at rest (see Rest below).
`tests/fixtures/rigged_watch.py` makes the fixtures that way, with `add_leaf_bones` and `bake_anim` off as well; a leaf
bone carries no mesh, so it changes nothing, and an animation in the file is ignored.

### What it reads

Every `Model` in `Objects`, by its third property: `Mesh` (with a `Geometry` joined to it by an `OO` connection),
`LimbNode` (a bone), `Null` (an empty, or the armature object above the bones) and anything else, which is no instance.
`OO child parent` between two models is the child hanging from the parent; a `Geometry` or `Material` joined to a model
is its mesh or its material, the first of each where there are more.

An object's world transform is its parents' times its own, each `Lcl Translation` times its rotation as under Pose
(`PreRotation` and `PostRotation` with `RotationActive`) times `Lcl Scaling`. An object in a `BindPose` (a `Pose` whose
third property is `BindPose`, its `PoseNode`s each a `Node` id and a world `Matrix` by columns) is at its matrix there
instead, and the objects below it from there. `RotationOffset`, `RotationPivot`, `ScalingOffset`, `ScalingPivot` and
the `Geometric` transforms, which Blender never writes, are ignored with a warning. So is an `InheritType` other than
1, which Blender writes, an ordinary product; the transform is that product whatever its value.

**Rest.** A model is built at its rest, and the file holds the rest only in a `BindPose`. Blender writes a `BindPose`
only for a mesh skinned to the armature, which a model refuses (see Parts), so a file of bone-parented meshes has none,
and its bones' `Lcl` values are the pose the armature was in when it was exported (Blender's exporter reads the pose
bones). Export the armature at rest: its Pose Position set to Rest Position (`armature.data.pose_position = "REST"`),
or the pose cleared. A file exported posed builds the joints and the parts at that pose, with nothing to tell; the
fixture `rigged_watch_posed.fbx` is that. Where a file has a `BindPose`, its matrices are the bones' rest, and an object
whose `Lcl` values put it elsewhere is named in a warning.

A `Geometry` is its `Vertices`, its polygons in `PolygonVertexIndex` (each polygon's last corner stored as its bitwise
not), and the layer elements `LayerElementNormal` (`Normals`), `LayerElementUV` (`UV`) and `LayerElementColor`
(`Colors`), each `ByPolygonVertex`, `ByVertice`, `ByPolygon` or `AllSame`, `Direct` or `IndexToDirect`. A polygon is
cut into triangles that keep its winding, by clipping ears, so that one that isn't convex is cut inside itself; one that
crosses itself is cut as a fan.

### Units and axes

The file's world is Y up already: Blender's exporter turns its objects -90 degrees about X and scales them by 100 into
the file, whose unit is a centimetre times `UnitScaleFactor`. A stud is a Blender unit, a metre, so the file's world in
studs is its world times `UnitScaleFactor / 100`. Roblox's world is that turned half a turn about Y, so that what faces
Blender's front view (Blender's -Y, the file's +Z) faces Roblox's front (-Z): Blender's `(x, y, z)` is Roblox's
`(-x, z, y)`. That is how Roblox's own FBX import places the game's watch and its forms, and `to-fbx` turns its rigs
the same way, so a clip's rig and a model face the same way in Blender. Only a root bone's rest and curves change with
the turn, as they are in the file's world; a pose is a bone's motion against its own rest, so the clip is the same.

Each object's frame in Roblox's world leaves its scale out: its rotation is its world matrix with its columns made unit
and square, by Gram-Schmidt. A bone's axes are its own, as Pose has them, so a joint's frame is its bone's rest frame
with the bone's Y along it. Any other object's axes are Blender's object axes taken across as the world is, so that an
object or empty Blender doesn't turn is a part or attachment Roblox doesn't turn.

### Parts

Each mesh with a face is a `MeshPart` named after it; one with no face is left out with a warning. Its triangles are
moved into its frame, scale included, and centred on their bounds, and the part's `CFrame` is its frame moved to the
middle of the bounds. `Size` and `InitialSize` are the bounds in studs, at least 0.001 on each axis. A mesh whose
transform mirrors it has its triangles' corners turned the other way, so they still face out. `Color` is the
`DiffuseColor` of its first material, which Blender writes linear, as sRGB; a mesh without a material keeps
`MeshPart`'s default. Two meshes whose names differ only in case are an error, as a part is known by its name and its
mesh file is named after it, in folders that may not tell case apart. A mesh with a `Skin` deformer, bent by weights,
is an error: a model is rigid parts, each mesh parented to its bone.

The `.mesh` file is version 2.00: the line `version 2.00`, a header of 12 bytes (its size, the vertex size 40, the face
size 12, the vertex count and the face count), 40-byte vertices (position, normal, UV, tangent and RGBA) and 12-byte
faces of three vertex indices, counter-clockwise seen from the front, as Roblox draws a face. A vertex is written once
for each distinct position, normal, UV and colour. Normals are the file's, moved as the triangles are, or each face's
own where it has none. UV's `v` is turned over, `1 - v`, as Roblox's runs down the texture. The tangent runs along `u`
square to the normal, as signed bytes, its fourth the sign of `v`'s direction against `normal x tangent`. Colours are the
file's vertex colours, or white.

### Joints and attachments

- **A bone that carries a mesh**, a mesh parented to it (Blender's bone parent), is a `Motor6D` named after that mesh
  under it, from the part of the nearest bone above that carries one, at the bone's frame as the file has it, its rest
  when exported at rest (see Rest): `C0` is Part0's frame inverted times the bone's, and `C1` Part1's. That is the convention under The convention the FBX follows, so the
  bone's motion against its rest is the Motor6D's `Transform` and an animation of the armature plays on the model. Of
  several meshes parented to one bone, the one named after it, or else the first by name, is the one it carries; the
  others are welded to it. A bone whose mesh has another name is warned of: an animation poses the Motor6D by its
  part's name, not the bone's. A bone with no bone above that carries a mesh carries a root part.
- **A mesh parented to another mesh**, or to an empty or other object below one, is a `Weld` named after it under it,
  `Part0` the part above, `C0` the part above's frame inverted times its own and `C1` the identity.
- **An empty** parented to a mesh, a bone that carries one, or an object below either, is an `Attachment` named after
  it under that part, its `CFrame` the part's frame inverted times its own. An empty above every part, such as the
  armature object, is no instance.

The `Model` is named after the file, its parts under it by name, and each joint and attachment under its part. Its
`PrimaryPart` is the part that nothing joins, where only one is; a file of loose meshes has none.

### Properties and attributes

A custom property is a `Properties70` entry whose flags hold `U`. Each goes to the instance its object becomes: a
mesh's to its part, a bone's to its `Motor6D`, an empty's to its `Attachment`, and an empty at the top's, such as the
armature object's, to the `Model`.

A custom property named after a Roblox property of that instance's class, as `rbx_reflection`'s database has it
(`CanCollide`, `Massless`, `Material`, `CastShadow`, `Transparency`, `Color`, a Motor6D's `MaxVelocity`), sets it, with
the property's type: a bool from 0 or 1, or `"false"` or `"true"`; a number, an integer type's whole and in its range; a
string; a `Color3` from three numbers; a `Vector3` from three numbers turned into Roblox's axes as the objects are,
Blender's `(x, y, z)` to `(-x, z, y)`, as a direction is (a place would also need scaling to studs, which isn't done; no
`Vector3` property of the classes made here can be set today, so nothing reaches this); an enum from its item's name,
such as `Material = "Neon"`, or its value. A value the property can't take is an error, and so is a property the
conversion sets itself (`Name`, `CFrame`, `Size`, `InitialSize`, `MeshId`, `Part0`, `C0` and the like), one that scripts
can't write, or one reflection marks deprecated, such as `Velocity`. On an empty at the top, a property a `Model` has is
the `Model`'s, including those every instance has, such as `Archivable` (a part that isn't archivable would be left out
when the game clones the model); a property only a `MeshPart` has is every part's, under each part's own: the game's
watch sets `CanCollide`, `CanQuery`, `CanTouch`, `Massless`, `CastShadow` and `Material` once on its armature, and
`Material = "Neon"` on each glow. A `Color` set so is taken as it is, over the material's.

[`mapping.md`](mapping.md) changes these rules for an FBX whose nodes have `roblox_class` (Changes to the rules today,
there).

Every other custom property is an attribute. A bone with no `Motor6D`, or an empty with no part, has its properties left
out with a warning. Blender writes a bone's pose-bone properties on its model, and those are read; its edit-bone
properties are on its `NodeAttribute`, and aren't.

The attribute's type is the FBX type's: `bool` is a bool, `ColorRGB` and `Color` a `Color3`, and otherwise three numbers
are a `Vector3`, one a number and a string a string. Blender's exporter writes a bool as an `int` and every array of
three as a `Vector`, so the name types those, as a game names them: an integer whose name starts with `is_`, `has_`,
`can_`, `should_` or `was_` is a bool, and any integer there but 0 or 1 is an error; three numbers whose name ends in
`_color` or `_colour` are a `Color3`. A float under a bool's name stays a number. For other names, a string property
`roblox_types` lists the types they are to be, `name: Type` split by commas, the types `bool`, `number`, `string`,
`Vector3` and `Color3`: a bool from 0 or 1, or `"false"` or `"true"`, and a `Color3` or `Vector3` from three numbers. A
type `roblox_types` gives wins over the name's, so `is_level: number` keeps a level of 2. A type a value can't be, a
name that is no property of the object, or another type is an error. A `Color3` and a `Vector3` attribute are the
numbers as written: a colour isn't taken from linear to sRGB, as a material's is, and a vector isn't turned into
Roblox's axes, as a property's is. An attribute is data a game reads, so it holds the values the game expects; Blender's
colour picker shows a property of subtype Color Gamma as the values it stores. A property whose name starts with
`roblox_` is a setting and no attribute; one whose name Roblox doesn't allow (letters, digits and `_`, up to 100, not
starting with `RBX`) or whose value is none of these, such as Blender's string of an array of four, is left out with a
warning.

### MeshIds

The parts are written without a `MeshId`. `Model::dom_mut` hands the caller the tree for anything else. The caller
gives each part its `MeshId`: `set_mesh_id` sets `MeshContent`, which is what
Roblox writes for `MeshId`, and `to-model --mesh-prefix` gives each part its file under a prefix such as
`rbxasset://models/watch`. Roblox scales a mesh by its part's `Size` over `InitialSize`, so `InitialSize` has to be the
bounds of the mesh the `MeshId` names. The `.mesh` files are centred on the part with the part's size, so a local file
needs nothing more; a mesh Roblox made from an upload of the FBX is in the file's units, centimetres from Blender (the
game's watch has its `InitialSize` 100 times its `Size`), and `set_initial_size` takes that from Roblox's model.

### Checked

`tests/fixtures/rigged_watch.fbx` is built as the game's `watch.rbxm` is, from boxes and 16-sided cylinders, its
custom properties the watch's. The tests build its model and check the tree, the joints and attachments against the
transforms the script set, the attributes, the colours, each mesh's counts, bounds and centring, and that every face
winds outward, and the parts' Roblox properties against the watch's. `rigged_watch_posed.fbx` is the same exported
with WristDialRing posed 30 degrees, which builds its Motor6D turned by that; a `BindPose` written by the tests puts a
posed bone back at its rest. `unrigged.fbx` is three loose meshes. Three of the game's forms (`shard`, `bulwark` and `badge`, 20, 63
and 5 meshes) convert with every part's centre and size within 0.00001 studs of the game's own measurements of them, and
the game's `watch.fbx`, its meshes without the armature, gives the twelve parts of `watch.rbxm` at their sizes and
places, to the 0.0001 studs that file is rounded to.

### Comparing models

`rbx-fbx compare <expected> <built>`, and `compare_model_files` and `compare_models` in the library, say whether a model
rbx-fbx built is the one it replaces: Roblox's own import of the same FBX, or a model made by hand. The two are `.rbxm`
or `.rbxmx` files of one model each, or trees `compare_models` is given the root of. The command prints what differs,
the instance and the property with both values, and exits with 1 if anything does; the library returns the list, with
how many instances and values it compared and the furthest any value that matched was off, which shows how much of its
tolerance a passing build used (a value that differs is listed, not counted there).

**Pairing.** An instance is its names from the model down, `WristDevice.WristDial` (the model itself is `model`), and
two models hold the same instances where their paths are the same. Of instances that share a path, the first is that
path and the next are `path#2`, `path#3`, in the order they are children. An instance in one model only is reported as
missing or extra, and one of another class as a difference of its class, and its properties aren't compared.

**What is compared.** For each pair, every property its class serializes in `rbx_reflection`'s database (the value in
the file, or else the class's default, so a file that leaves out a default equals one that writes it), the instance's
attributes one by one as `Attributes.<name>`, and its tags as a set. A `Ref` is the path of the instance it points at, so
`PrimaryPart`, `Part0` and `Part1` match when they join the same parts. `WorldPivotData` is compared: rbx-fbx writes the
model's pivot at its origin, as Roblox's import does. A model's `Name` is a property too, and rbx-fbx names
a model after its file, so a built model is named as the one it replaces.

**Tolerances.** A position or a vector (a `CFrame`'s position, a `Size`) is the same within `POSITION_TOLERANCE`, 0.001
studs apart. An orientation is the same within `ANGLE_TOLERANCE`, 0.1 degrees of turn between the two, measured by the
turn's sine and its cosine both, as a stored rotation is a little off square, and its cosine alone, near 1 for a small
turn, reads that as a turn of its own. Any other float, and each channel of a colour from 0 to 1 (a `Color3uint8` is
its byte over 255, so one compares with a `Color3`), is the same within `VALUE_TOLERANCE`, 0.000001, so a colour of 0.5 in memory doesn't
match a file's byte 128, which is 0.50196: compare the model as written. Everything else is exact.

**Left out.** `SKIPPED` and `SKIPPED_PREFIXES` list each with why; the command prints them. The meshes' shapes aren't
compared either, only the properties above.

| Property | Why it is left out |
|---|---|
| `MeshId`, `MeshContent` | the id names where the mesh lives, an upload's `rbxassetid` or a local `rbxasset` path, so it never matches between two models; the caller gives each part its own (see MeshIds) |
| `InitialSize` | the size of the mesh `MeshId` names, which Roblox's upload set; the caller sets it from that model (`set_initial_size`) |
| `PhysicalConfigData`, `PhysicsData`, `InertiaMigrated`, `Unscaled*` | physics data and its migration flag, which Roblox makes from the mesh it uploads |
| `UniqueId`, `HistoryId` | each instance's own id, never the same in two files |
| `SerializedOverrides` | Studio's record of an instance's overrides, an empty one on every instance it saves, which a built model has none of; the database `rbx_reflection_database` 3.0.1 declares it, 3.0.0 doesn't |

`WorldPivotData` was on this list while rbx-fbx wrote no pivot; it is compared now. Roblox's import writes the other
properties of a mesh upload, such as `AeroMeshData`, `VertexCount` and `SlimHash`, at their class's default (checked on
the game's badge model), so they compare equal and need no entry. A property rbx-fbx will one day write from its own
data moves off this list the way the pivot did.

The tests use it where a model should match: the model written and read back in each format, with and without the
mesh ids and initial sizes a caller sets, and the posed watch against the watch at rest, which differs at the one
joint and the three parts it moves. `RBX_FBX_REPLACED` set to an FBX makes an ignored test compare its model with the
`.rbxm` beside it.

## Parity

A KeyframeSequence turned into an FBX and back by the converter plays the same as the original, and so does an FBX
turned into a KeyframeSequence and back. `verify_round_trip.py` checks both on every one of the 52 clips, with the
fork's offline `fbx_to_rbxm`, whose output this crate's example matches byte for byte. The figures below were measured
with `rbxmx_to_fbx.py` making the FBX files; `to-fbx` was measured the same way afterwards (see `to-fbx` measured):

- **There**: original, FBX 1, KeyframeSequence 1. Both sequences are played as Roblox plays them
  (`keyframe_sequence.py`, measured in Studio) on the frame clock, the original with each key on its exact frame (see
  The clock), at four times the clip's frame rate, so at every frame and three times between each two. Every joint a
  pose drives is within 0.01 degrees and 0.0001 studs. Every converted keyframe is at an original key's frame, and every
  converted pose (but a bone's last key, whose easing plays nothing) has the original's easing there. Every key of the
  original has a converted key at its frame, unless it is redundant (see Thinning keys). Held joints come back held, the
  same joints move, every pose is under the pose it was under, and `Loop`, `Priority` and the length are the same. The
  converted sequence is on the path the original is on, by `keyframe_sequence.py`'s rule for both, and FBX 1's
  `roblox_nlerp` says that path. A pose of the original that weighs neither 0 nor 1 fails the clip, and
  `to-fbx` doesn't export it: a bone is in an FBX's clip or it isn't, so the weight would come back as 1. Every
  pose of the 52 clips weighs 0 or 1.
- **The skeleton**: every bone of FBX 1 rests at its joint's frame (see The convention the FBX follows). A pose is a
  bone's motion against its own rest, so the round trip is the same wherever a bone rests, and only this check sees a
  bone off its joint. A joint's frame is the part it hangs from times C0, and that part is its own joint's frame
  times the inverse of C1, so a bone's rest against the bone above it must be C0 on the inverse of the C1 above, to
  0.001 studs and 0.01 degrees. Where the part it hangs from is welded to the part the bone above moves, the welds'
  offsets come between the two. C0 and C1 are the rigs' own, joined as the game joins them: the R15's, the watch's
  model on the forearm by the joint the watch's `attach` makes (C0 the forearm's attachment, C1 the root's of the same
  name), and the second arms' as `add_extra_arms` makes them. The script's R15 rests are up to 0.0005 studs from its C0
  and C1, as they were read from the base rig's bones; the others are exact, and so are all of `to-fbx`'s, which come
  from the joints themselves (see Rigs).
- **Back**: KeyframeSequence 1, FBX 2, KeyframeSequence 2. The two sequences have the same `Loop`, `Priority`, path, key
  times, tree of poses, weights and easings, and poses within float32 noise (0.001 degrees, 0.00001 studs), and play
  within 0.01 degrees and 0.0001 studs, each keyframe at its `Time`: the converter writes a key's exact frame, so here
  the two clocks are one. FBX 1 and FBX 2 have the same frame rate, `roblox_looped`, `roblox_priority`, `roblox_nlerp`
  and animated and held bones, a bone being animated as the converter counts it (see Skeleton and which bones are in the
  clip), and their poses, read as this spec reads them (`fbx_reader.py`), are within 0.01 degrees and 0.0001 studs at
  every frame of either.
- **Back, from a real bake**: `tests/fixtures/prime.fbx`, KeyframeSequence, FBX, KeyframeSequence, compared as the way back
  is. The fixture has no `roblox_nlerp`, so the converter picks its path, the second FBX says which that was, and the
  second sequence has to be on it. Thinned on the normal path, the two FBX files are within the approximate level
  (0.0057 degrees, 0.00005 studs) of each other: the second is a bake of what the first conversion's keys play, and
  those were fitted to the fixture's frames to that level.

**The converter measured** is the asphalt fork's `fbx-thinning` branch at a5a6cf4. Every figure in this document that is
the converter's own is for that commit, and this is the one place that names it; the Studio measurements under The clock name the one they were
made with. All 52 clips pass both ways and so does the fixture. Every clip comes back with the original's keys and
easings, the four `skid` clips less their redundant middle keyframe, on the original's path, and plays within 0.00012
degrees and 0.000002 studs of the original (`dash/air` and `watch/idle` are the worst). On the way back the two
sequences' poses are within 0.00004 degrees and 0.000001 studs, and the two FBX files within 0.00014 degrees and
0.000002 studs.

The fixture, which has no `roblox_nlerp`, is thinned on the normal path, to 74 keyframes and 561 poses with weight: the
two sequences have the same keys, with poses within 0.000034 degrees and 0.000001 studs, and the two FBX files are
within 0.0056 degrees and 0.000048 studs. Every case of `check_edge_cases.py` is as it expects, and with them the rules
under Which path a clip is keyed for and Keys kept off the nlerp path hold for clips that have the property, which the
52 clips have nothing like. A bake on the nlerp path that holds for longer than it swings, and a clip of one keyframe,
all Linear, come back on that path. Clips off it come back off it with the original's keys: one off it by its last
key's easing alone; one keyed at every frame with a joint that keeps turning, 3 to 13 degrees a frame about an axis
that tilts, and off the path by its last key too, within 0.00023 degrees; and two joints that sway slowly, keyed at
every frame, within 0.00025 degrees, less ten keys that play the same without them.

### The clock

A key is on its exact frame. An old clip's `Time` is its frame's time written to four places, up to 0.00005 seconds
off the frame: that was a flaw of the old exporter, and the exact frame time is the truth. So parity is judged on the
frame clock. The original is read with each `Time` put back on its frame, within the same 0.00005 seconds the frame
rate is chosen by (see The convention the FBX follows), and compared with the converted sequence, whose keys the
converter writes at their frames' exact times. A `Time` further than that from every frame is not rounding, and is an
error.

Roblox plays a keyframe at its `Time` exactly as stored (see How Roblox plays a KeyframeSequence), so the game's play
of an old file is not quite its play of the converted clip: a key comes up to 0.00005 seconds before or after, and a
joint turning 1000 degrees a second is 0.05 degrees apart for that long. The verifier reports that beside each clip as
the old files' rounding: both sequences on the real clock, each keyframe at the `Time` its file holds, at four samples
a frame and at every time either plays a keyframe. It is information, and fails no clip. Five clips are past 0.01
degrees or 0.0001 studs there, by the rounding of their times and nothing else:

| Clip | Old files' rounding (real clock) | Frame clock |
|---|---|---|
| `run` | 0.0472 degrees, 0.000115 studs | 0.00003 degrees, 0.000001 studs |
| `watch/slam` | 0.0338 degrees, 0.000286 studs | 0.00004 degrees, 0.000001 studs |
| `watch/prime` | 0.0244 degrees, 0.000196 studs | 0.00003 degrees, 0.000001 studs |
| `walk` | 0.0155 degrees, 0.000032 studs | 0.00003 degrees, 0.000001 studs |
| `watch/idle` | 0.0094 degrees, 0.000106 studs | 0.00010 degrees, 0.000001 studs |

The next are `extra_arms/walk` at 0.0045 degrees and the two `watch/select` clips at 0.0026, and the other 44 are at
0.0003 or under.

Studio shows the same, measured with the clips `fbx-thinning` f339d7f converted. The original and the converted
sequence were registered and played on a rig, and each joint's `Transform` compared, at four samples a frame, at every
time either plays a keyframe and (but for `watch/idle`) at ten more times within 0.00005 seconds of each of those; and
again with the original at each sample's own key time, for the frame clock:

| Clip | Path | Studio, real clock | Studio, frame clock |
|---|---|---|---|
| `run` | nlerp | 0.0473 degrees, 0.000115 studs | 0.0001 degrees, 0.000011 studs |
| `watch/slam` | normal | 0.0338 degrees, 0.000286 studs | 0.0001 degrees, 0.0000008 studs |
| `watch/prime` | normal | 0.0244 degrees, 0.000196 studs | 0.0002 degrees, 0.0000007 studs |
| `walk` | normal | 0.0155 degrees, 0.000032 studs | 0.0003 degrees, 0.0000006 studs |
| `watch/idle` | normal | 0.0094 degrees, 0.000106 studs | 0.0003 degrees, 0.0000025 studs |
| `ledge/hang` | normal | 0.0003 degrees, 0.0000018 studs | 0.0001 degrees, 0.0000008 studs |
| `idle` | normal | 0.0001 degrees, 0.0000005 studs | 0.0000 degrees, 0.0000005 studs |
| `vault` | normal | 0.0001 degrees, 0.0000007 studs | 0.0001 degrees, 0.0000007 studs |
| `combat/attacks/straight/left` | normal | 0.0001 degrees, 0.0000005 studs | 0.0003 degrees, 0.0000005 studs |
| `roll/back` | normal | 0.0001 degrees, 0.0000003 studs | 0.0001 degrees, 0.0000003 studs |
| `dash/air` | normal | 0.0156 degrees, 0.0000002 studs | 0.0156 degrees, 0.0000002 studs |

`dash/air`'s 0.0156 degrees is Studio's own: its upper arms are keyed at exact half turns, where the angle a
`Transform` shows jumps by that much on float noise (see The output stage). The poses Roblox blends are 0.0001 degrees
apart. `run`'s 0.000011 studs on the frame clock is the nlerp path's coarse store of positions.

### Accepted limits

These cases are at the edge of what the round trip keeps, or past it. Each is known and accepted, and none is in the
52 clips.

- **A joint keyed by hand between 0.006 and 0.022 degrees from rest.** Roblox reads a key there as no turn or as 0.028
  degrees and nothing between (see The tuned write), so the key plays up to 0.014 degrees from where it was keyed:
  past the 0.0057 degrees the fit holds a frame to, and past the 0.01 a clip is checked to. No key does better. The
  hold rule and the read allowance (see Thinning keys) keep such a joint from being keyed at every frame. A clip baked
  from a KeyframeSequence has no such key: its keys are already what Roblox read from the original's.
- **A key within half a degree of half a turn, and not at it.** Roblox reads a key coarsely there (see The tuned write),
  so a key keyed in the last fiftieth of a degree plays up to 0.0099 degrees from where it was keyed: past the 0.0057
  degrees the fit holds a frame to, and only just inside the 0.01 a clip is checked to. From 179.9 degrees it is up to
  0.0047, from 179.5 up to 0.0010, and under that 0.0003. No key does better. Once written it keeps its place to the
  tuned write's table, and a hold of it comes back with its two keys (see The hold rule). The verifier passed the tuned
  write's probe both ways, 0.0097 degrees off at its worst. The only keys past 179 degrees in the 52 clips are
  `dash/air`'s upper arms, at exactly half a turn, which is read the same every time. The read rule was measured in
  Studio on keys up to 179.992 degrees. The trips were not: they are the converter's figures, and the converter run on the
  probe.
- **A hold or a straight move longer than 4096 frames.** A segment is looked for no further than 4096 frames from its
  first key (`MAX_SPAN` in `fit.rs`), so that the fit's time grows with a clip's length and not with its
  square. A joint that holds, or moves straight, for longer gets a key every 4096 frames that changes nothing, and an
  eased segment longer than that isn't found as one. The verifier reports such a key as one that isn't the
  original's. 4096 frames are 68 seconds at 60 a second, 13.7 at 300, 6.8 at 600 and 4.1 at 1000; the longest of the
  52 clips is `watch/idle` at 1557 frames, and the longest stretch between two keys of one joint is 180 frames
  (`combat/stagger`). A clip exported at 600 or 1000 for a short eased segment (see The convention the FBX follows)
  meets the limit that much sooner: one exported at 600 with a joint held for 8 seconds, 4800 frames, came back with a
  key 6.75 seconds in that isn't the original's, and on the way back that key was at another frame.
- **An eased segment too short for any frame rate.** A Cubic segment a joint moves over needs a frame inside it, two
  for `InOut`, at a rate of 1000 a second or less that has every key on a frame (see The convention the FBX follows).
  Where no rate gives it them, `to-fbx` doesn't export the clip and names the joint and the segment, and the
  verifier's row for the clip fails with the same words; the segment isn't left to come back Linear. A Cubic `In` a
  thousandth of a second long is one: it spans one frame at 1000. A Cubic `InOut` one frame long in a clip keyed at
  300 a second is another: it spans two frames at 600, and at 1000 the keys aren't on frames.
- **A clip in which no joint leaves rest.** A clip can drive joints at rest and move none, to keep lower-priority
  animations off them. Its FBX would have no curve at all, as Blender writes none for a bone whose value never
  changes, and the converter takes a clip's length from its curves and stops at a file with none (`FBX has a skeleton
  but no animation`). `to-fbx` doesn't export such a clip and says why: one keyframe at rest, every pose at
  the identity, only the root driven, or no pose with a weight. A clip of one keyframe that takes a joint off rest is
  exported, and comes back as one keyframe.
- **A joint first keyed after the first keyframe.** Roblox holds such a joint at rest until its first key, then jumps
  to it. The frames can't carry the jump: they are at rest up to the key's frame, and the converter draws a line from
  the last of them, which the verifier fails (96 degrees off in a probe of two keyframes). `to-fbx` doesn't
  export such a clip and names the joint and the time of its first key. Where the pose there is within the rest level
  (see Clip settings) the jump is float noise and the clip is exported: the converter keys the joint at rest from the
  start, which plays the same, and the verifier accepts that key and, on the way back, the easing it has to the
  original's first key. None of the 52 clips has either.

## How Roblox plays a KeyframeSequence

Measured in Studio by registering sequences with `KeyframeSequenceProvider:RegisterKeyframeSequence`, playing each on a
new rig from `Players:CreateHumanoidModelFromDescription` (AnimationConstraint joints), setting the track's
`TimePosition` and reading each joint's `Transform` after `Animator:StepAnimations(0)`. `keyframe_sequence.py` plays a
sequence by the rules below. With Studio's output stage (and, on the nlerp path, its store of the keys) applied to the
pose it gives, it is within 0.0001 degrees of every `Transform` read: on the eleven clips above and their converted
sequences, 29,000 sampled times in all, and on thirty-five probe sequences built to pull the rules apart. The
exceptions are ties that float noise settles: a pose at an exact half turn (see The output stage), and two keys
exactly half a turn apart.

- **Time.** A keyframe plays at its `Time`, a single-precision number, exactly as stored. Nothing moves it onto a
  frame or rounds it: keys written at 0.1667, 0.3333 and 0.55 play at those times (0.1667 is stored as 0.16670000553),
  and a key at 1.1667 in place of 70/60 moved a ramp of 170 degrees in 0.0667 seconds by 0.085 degrees. The nlerp path
  is the exception (below).
- **Keys.** A joint's keys are the keyframes where its pose has a weight above 0; 0.001, 0.5 and 2 are keys just as 1
  is. A weight-0 pose is skipped: the joint blends straight from the key before it to the key after it, as if that
  keyframe had no pose for it. After its last key the joint holds that key's pose. Before its first key it is at rest,
  the identity, and doesn't hold the first key. (Every joint of the 52 clips is keyed in its first keyframe, at 0.)
- **Easing.** The first key's `EasingStyle` and `EasingDirection` shape the segment to the next key, and the blend's
  alpha is eased before translation and rotation are blended. Linear is the alpha. `PoseEasingDirection` is the
  other way round from TweenService's `EasingDirection`: Pose Cubic `In` is `1 - (1 - t)^3` (TweenService's Out),
  Pose Cubic `Out` is `t^3` (TweenService's In), and `InOut` is TweenService's (`4t^3` to the middle, then
  `1 - (2 - 2t)^3 / 2`). Constant `In` is at the next key from just after the first, `Out` holds the first key until
  the next, and `InOut` changes halfway. Elastic and Bounce weren't fitted; no clip has them, and the tools refuse them.
- **Reading a key, normal path.** A pose's CFrame keeps its matrix as written, even one that is no exact rotation, as
  old clips' are with their entries at four places. The key's rotation is read from it in single precision the way
  G3D's `Matrix3::toAxisAngle` reads one. With `cos = 0.5 * (r00 + r11 + r22 - 1)`, each step rounded to single
  precision: at `cos >= 1` it is the identity; between, it is `acos(cos)` about the unit vector along
  `(r21 - r12, r02 - r20, r10 - r01)`; at `cos <= -1` it is half a turn about the axis taken from the largest diagonal
  entry (`x = 0.5 * sqrt(r00 - r11 - r22 + 1)`, `y = r01 / 2x`, `z = r02 / 2x` when that is `r00`), which is not made
  unit. So the angle comes from the trace alone. `watch/prime`'s `UpperTorso` at 0.8667 seconds, a four-place matrix
  with ones down the diagonal and up to 0.0077 off it, plays as the identity, where a quaternion taken from the same
  matrix turns 0.66 degrees. Single precision also makes the angle coarse where the cosine is flat: the smallest
  angles a key can have are 0, 0.028 and 0.040 degrees, the step is 0.004 degrees at 0.1 degrees and 0.0004 at 1
  degree, and it is 0.002 at 179.9.
- **Blending, normal path.** The translation is lerped. The rotation is blended as a rotation vector, the axis times
  the angle, each segment on its own. Of the two keys' vectors, the one with the larger angle is taken the other way
  round its axis (its angle less 360 degrees) when that brings the two vectors nearer. The two are then lerped by the
  eased alpha and the result turned back into a rotation. A roll keyed at 140 and 215 degrees keeps going through 180.
  Between keys that turn about one axis this is a slerp; about a tilted axis it isn't (two degrees off one in the
  middle of a 68 degree turn). Where the two ways are equally near, float noise picks one; no clip has a segment
  within 0.69 radians of that tie.
- **nlerp path.** A sequence whose poses are all Linear, whose every joint has a weighted pose in every keyframe or in
  none, and whose keyframes are about evenly spaced takes another path. Each key is read as the matrix's unit
  quaternion, and the quaternions, the second on the first's side, are lerped and normalised. That lags a slerp by up
  to a degree over a 90 degree turn. Uneven keyframes, a pose of another style, or one joint missing from one keyframe
  each switch it back to the normal path. Of the 52 clips only `run` takes it.
- **What "about evenly spaced" is.** Every gap between keyframes within 5% of the mean gap, which is
  `(last - first) / (count - 1)`, with `first` and `last` the first and the last keyframe's `Time`. Measured with
  three- and five-keyframe sequences at gaps of 0.05, 0.2 and 1 second: a gap 5% off the mean (0.21 and 0.19 with a
  mean of 0.2) takes the nlerp path, and 6% or more doesn't; five keyframes drifting 8% from their even places, with
  every gap within 4% of the mean, take it, and five within 4.5% of their places whose gaps are 9% off don't. A rule
  of gaps within 10% of the first gap fits the same probes; the mean is the simpler reading. A sequence of one
  keyframe has no gap; `keyframe_sequence.py` takes it as even, which is no measurement (see Open questions).
- **Where the nlerp path plays a keyframe.** At its place among even gaps, keyframe `i` at `first + i * mean`, whatever
  its `Time`. A keyframe at 0.21 in 0, 0.21, 0.4 plays at 0.2, keyframes at 0, 0.1667, 0.3333, 0.5 and 0.6667 play at
  0, 0.166675, 0.33335, 0.500025 and 0.6667, and `run`'s 41 play at `i * 0.0166675`. Every sequence measured has its
  first keyframe at 0, as do all 52 clips and every sequence the converter writes, so there the mean is the length
  over `count - 1` and keyframe `i` plays at `i` times it. A sequence that starts later isn't measured;
  `keyframe_sequence.py` counts from its first keyframe.
- **How the nlerp path stores a key.** On a grid: the quaternion's three smaller components are cut toward zero to
  multiples of `1 / (16383 * sqrt(2))` (0.0000432) and the largest is worked out from them, which moves a key by up to
  0.009 degrees. A position is kept to about one part in 32767 of the pose's largest component (0.00006 studs at 1.9
  studs). Two keys float noise apart can fall either side of a grid line, so on this path two sequences with the same
  keys can show up to that far apart.
- **Linear's direction** changes nothing, on either path.
- **The output stage.** A joint's `Transform` isn't the blended rotation exactly. Its axis is, and its angle is
  `2 * a(cos(angle / 2))` with `a` a polynomial arccosine,
  `a(x) = sqrt(1 - x) * (1.5707288 - 0.2121144x + 0.0742610x^2 - 0.0187293x^3)` (Abramowitz and Stegun 4.4.45). The
  error depends on the blended angle alone: 0.0032 degrees at 72 degrees, -0.0057 at 125, 0.0071 at 166 and -0.0077 at
  180, and never more than 0.0078. Any sequence that blends to the same pose shows the same `Transform`, so the stage
  takes nothing from parity, but for one case. Across an exact half turn the angle shown jumps by 0.0155 degrees, and
  two poses float noise apart at a half turn can land either side of it: `dash/air`'s upper arms, keyed at exact half
  turns and eased with Cubic, show the original and the converted clip 0.0156 degrees apart over the first frames.
  `keyframe_sequence.py` gives the blended pose and leaves this stage and the nlerp path's grid out: both act on a
  pose whatever sequence it came from, and modelling them would report that float noise as a difference.
- **A stopped track** stays among the Animator's playing tracks at its end and blends into the next one played, which
  is why each measurement used a new rig.

## The same bytes every time

A tool that keeps uploads by what a file holds (asphalt does) needs converting the same FBX twice to write the same
`.rbxm`:

- no timestamps, GUIDs or random referents: referents are numbered in the order instances are written
- the sorted order above, never a hash map's iteration order
- one thread, or an order that doesn't depend on which thread finishes first
- the same numbers: `Time` and the pose's numbers stored as float32, as the file format does
- no property the FBX's own time or tool put in (`CreationTime`, the creator string) reaches the output

The Lune prototype converted twice and compared the bytes, and they matched. The tests convert twice and compare the
bytes of the Rust serialiser (rbx_binary) the same way.

## Fixture

`tests/fixtures/prime.fbx` (106 KB) is `R15Prime.blend`'s Prime animation, frames 1 to 74 at 60 per second. It holds sixteen
bones, the R15 body (`HumanoidRootPart`, `LowerTorso`, `UpperTorso`, `Head`, both arms and legs of three parts each), and
curves for eight: `UpperTorso`, `Head`, and each arm's three. Prime is an upper-body clip, so the legs, `LowerTorso`
and the root have no curves, and the clip holds `LowerTorso` and the root only as weight-0 parents of `UpperTorso`.
`make_prime_fixture.py`, a development script, made it with Blender's own exporter, reading the file and never saving it:

```
blender -b --disable-autoexec R15Prime.blend --python-exit-code 1 --python tools/fbx/make_prime_fixture.py -- prime.fbx
```

The file's `__Rig` is a control rig (constraints, IK, a head bone that doesn't inherit rotation), and an FBX can't hold
that, so the script copies the part bones to a clean armature (same rest frames, standard parenting), keys the upper
body's bones from the control rig's final bone matrices frame by frame, and exports that armature. The old clip folded
the hips' turn into `UpperTorso`; here the bake gives `UpperTorso` its own world pose, which is the animator keying the
waist directly.

**Required export settings**, each one changing the poses or what the converter can read:

| Setting | Value | Why |
|---|---|---|
| `primary_bone_axis`, `secondary_bone_axis` | `Y`, `X` (the defaults) | the bone's axes are the pose's axes; `X`, `Y` gave poses up to 1.7 studs off |
| `object_types`, `use_selection` | the armature only | a mesh is model data and doesn't belong in the file |
| `bake_anim` | on | |
| `bake_anim_step` | 1.0 | a key's frame is a whole frame |
| `bake_anim_force_startend_keying` | on | every curve keys frame 0 and the last, so none holds a value into the range from a later key |
| `bake_anim_use_nla_strips`, `bake_anim_use_all_actions` | off | one action |
| `bake_anim_use_all_bones` | off | with `bake_anim_simplify_factor` above 0, Blender writes no curve for a bone, or for an axis of one, whose value is the same at every frame it exports, frame 0 included: a bone that never leaves rest has none, and one held off rest for the whole clip has one |
| `bake_anim_simplify_factor` | above 0, `0.000001` here | at 0, Blender writes curves for every bone (`use_all_bones` does nothing), so an upper-body clip would hold the legs. Changing it from 1e-6 to 1e-4 changed no pose by more than 1e-6. |
| scene | frame range 0 to N, current frame 0 on export, every bone at rest on frame 0 | the rest rule above, and a held bone's curve (see above) |

**Incidental** (left at Blender's defaults here; none changed a pose when varied): `axis_forward` `-Z` and `axis_up` `Y`
(only the `Null` changes), `global_scale`, `apply_unit_scale`, `apply_scale_options` (see Units), `add_leaf_bones` (a
leaf bone has no curves, so it is left out), and `use_armature_deform_only` (only the bones in the armature matter).

Two small FBXs built from nothing (no rig file, each made by a small script of Blender's Python) and an expected result in
the same format test what Prime doesn't:

- `held.fbx` (`held.py`): `Root`, with `Held` turned 45 degrees about X from frame 1 on and `Still` never moved. `Still`
  has no curves, so it is left out; `Root` is there with weight 0; `Held` has one curve (`d|X`, keys at frames 0, 1 and 10:
  Blender keeps the frame-0 key because the value changes there), and a pose of `Rx(45)` in every frame, so thinning keeps
  only the first and last frame (`held.expected.json`, times 0 and 0.15).
- `partial_axis.fbx` (`partial_axis.py`): `Slide` under `Root`, moving 0.05 a frame on X and held at -0.5 on Z from frame 1,
  its Y never changing. The FBX has curves for `d|X` and `d|Z` only, and Slide's static translation is `(0, 1, 0)`, so the
  Y axis has to come from the static value (the pose's Y is 0) and not from zero. Poses are `(0.05 * frame, 0, -0.5)`.

`tests/fixtures/prime.expected.json` holds 49 of the clip's 74 frames, the ones the prototype kept as keys (see Proof), with
every bone's pose at each:

```
{ "name", "fps", "is_looped", "priority",
  "bones": [ { "name", "parent": name or null, "weight" } ],       -- in the order of the poses' tree, depth first
  "keys": [ { "time": seconds, "poses": { bone: [x, y, z, r00 ... r22] } } ] }   -- 49 frames, six places
```

`is_looped` and `priority` are what the game's clip table gives `humanoid/watch/prime`. The FBX carries neither, so its conversion
has the defaults, and no `roblox_nlerp`, so the converter picks its path. The converted clip's own keys aren't those 49,
as the fit keys what Roblox plays within the levels under Thinning keys. The test converts the FBX and checks
that every key is on a frame, each pose's parent and weight, that the clip plays every expected frame within the
approximate level and what a key there would be read off it, and that a frame it kept as a keyframe has the expected
numbers to their rounding.

## Proof

A prototype outside the repo (an FBX reader and this maths in about 120 lines of Python, no Blender, then thinning, then
Lune writing the `.rbxm`) was checked three ways:

- Against Blender's own FBX importer reading the same file: the poses of the ten bones in the clip at all 74 frames agree
  to 1e-6 in every translation and matrix entry.
- Against the game's `humanoid/watch/prime.rbxmx`, the old exporter's result, both blended to each of the 74
  frame times (a bone the new clip leaves out counts as the identity, as the old file holds it):

  | Joint | worst angle | worst position |
  |---|---|---|
  | `Head` | 0.004 deg | 0.0000 studs |
  | `UpperTorso` | 0.033 deg | 0.0001 studs |
  | `LeftUpperArm`, `LeftLowerArm`, `LeftHand` | 0.020, 0.003, 0.000 deg | 0.0001, 0.0001, 0.0005 studs |
  | `RightUpperArm`, `RightLowerArm`, `RightHand` | 0.092, 0.142, 0.345 deg | 0.0022, 0.0003, 0.0000 studs |
  | `HumanoidRootPart`, `LowerTorso`, both legs | 0 deg | 0 studs |

  The worst, `RightHand`'s 0.345 degrees, equals the prototype's thinning tolerance (0.006 radians is 0.344 degrees),
  which is what two clips keeping different frames and blending between them would differ by. The old file's
  `WristDevice` and `WristDial` are the watch's and have no counterpart here (the dial's pose is 0.12 studs off the
  identity).
- Converted twice, the `.rbxm` was byte for byte the same.

The two small fixtures' expected poses are also the values their scripts key, worked out by hand (`Rx(45)` is
`1 0 0 / 0 0.7071 -0.7071 / 0 0.7071 0.7071`), and Blender's own importer agrees with both, read with `anim_offset=0`
(its default, 1.0, imports FBX time 0 at scene frame 1, a frame later than the spec's frame 0).

Both clips have `Loop` false and `Priority` `Action3`.

## Open questions

- **Rest.** It is the static `Lcl` values, so it relies on frame 0 being rest and the export being made on it. Nothing in
  the FBX can check that; the add-on is the enforcement.
- **Units.** If a tool bakes `UnitScaleFactor` into bone translations, poses come out wrong by that factor. Comparing
  `UnitScaleFactor` to an expected 1 (or 100 with a matching `Null` scale) and stopping on a mismatch would catch it;
  not decided.
- **PreRotation, PostRotation, pivots, offsets, scale, cubic curves, rotation orders other than XYZ.** Written from the
  FBX documentation and Blender's importer, but nothing in the fixture uses them: Blender's exporter writes none. Test
  them on an FBX from Maya or MotionBuilder before trusting them.
- **A model's meshes uploaded by Roblox.** `to-model`'s parts are turned as their Blender objects are, with each mesh
  in its part's axes. Whether a mesh Roblox makes from an upload of a turned object is in the object's axes or the
  world's isn't measured: the game's watch and forms turn none of theirs. Where it is in the world's, an uploaded mesh
  on a turned part shows turned twice.
- **An uploaded clip.** Every measurement here is of a sequence registered in Studio
  (`KeyframeSequenceProvider:RegisterKeyframeSequence`), which keeps each pose's matrix and each `Time` to the bit.
  Whether an uploaded animation asset does is not measured. The tuned write and the exact frame times rely on it.
- **The nlerp path between 5% and 6%.** Roblox takes keyframes as evenly spaced when every gap is within 5% of the mean
  gap and not when one is 6% off, and plays evenly spaced keyframes at their even places. Between the two nothing is
  measured, and the converter treats such keys as ones that may be on the nlerp path (see Thinning keys).
- **Frame rates other than 60, 120 and 300.** The 52 clips are at those three. Short probes round trip at 600 (a
  Cubic `In` over one frame and an `InOut` over two, keyed at 300) and at 1000 (an `In` and an `Out` over two frames and
  an `InOut` over three, keyed to the millisecond, and `check_edge_cases.py`'s keyframes 5.2% off even). Nothing was
  tried at a rate off the exporter's list, or with a sample count where `fps * duration` isn't whole. The fit's limits
  are counted in frames, so they come sooner at a high rate (see Accepted limits): 4096 frames between two keys was
  met by a probe at 600, and the converter's cap on a clip's poses (`MAX_POSES`, 1,250,000), 78 seconds of all 16 of the
  R15's bones at 1000, was not tried.
- **A sequence of one keyframe.** Which path Roblox plays it on isn't measured: the evenness rule has no gap to test.
  `keyframe_sequence.py` takes it as even, so an all-Linear one is exported with `roblox_nlerp` true. The path decides
  how its one key is read. The round trip keeps the sequence's shape, all Linear or not, so whichever way Roblox goes,
  it goes the same way for the original and the converted clip.
- **A gap exactly 5% off the mean.** The times are float32, which puts such a gap a few parts in a billion to one
  side of the line or the other. `keyframe_sequence.py` takes 0, 0.21, 0.4 as even, as measured, and 0, 0.19, 0.4 as
  uneven, 0.000000005 seconds over. Whether Roblox takes the second that way isn't known here. The gaps in
  `check_edge_cases.py` are 4.8% and 5.2% off, clear of it.
- **An eased hold, or a near-hold, of any span.** A Cubic segment between two keys of one pose plays the same whatever
  its easing, so no frame shows it and the frame rate isn't raised for it. A near-hold is the same: a move under 3 times
  the converter's noise for an `In` or `Out`, and under 6 times for an `InOut`, is one the frames can't show the easing
  of at any span, and raising the rate for it would only fail the clip on the way back (a clip raised to 120 for it
  stops on "FBX frame rate 120, then 60"), so the rate isn't raised. The converter gives such a segment the easing most
  of the other keys at its frame have, and a hold of two, three and six frames beside a joint that eased alike came
  back with its easing. Otherwise it comes back Linear, whatever its span: a hold of one frame there did, and so does
  a near-hold. The clip plays within float noise, 0.00001 degrees, and the verifier fails it on the easing.
  `check_edge_cases.py` has an `In` over two frames moving 4e-6 studs and an `InOut` over twelve moving 6e-6, both
  expected to fail on the easing, and an `In` over one frame moving 4e-6 that must not change the rate. A move within
  about one float32 step over the multiplier (3.01 to 3.03 times the noise for an `In` or `Out`, 6.01 for an `InOut`) is
  raised on the first export but rounds under it on the bake, so the way back fails on the rate. The shortest
  eased hold in the 52 clips is six frames long (`wall/push_off`). Whether the converter should give such a segment the
  easing it gives a longer one, or the verifier take a hold's easing as a fourth difference that can't be carried (see
  Thinning keys), isn't decided.
