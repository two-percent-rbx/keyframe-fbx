Each FBX animation here is beside the poses its conversion must give, as `<name>.fbx` and `<name>.expected.json`. To
update a fixture, copy both files over.

- `prime.fbx`: a real Blender bake of an upper-body clip.
- `held.fbx`: a held bone and a bone that never moves.
- `partial_axis.fbx`: a bone with curves for two of its three axes.

`docs/conversion.md` (Fixture) says how each was made.

Roblox's own face clip, `MoodNeutral.rbxm`, isn't kept here, as it is Roblox's asset: the ignored tests in
`src/face_tests.rs` read it from the file `RBX_FBX_MOOD` names, and a clip built in code in its layout (a `Core`
`KeyframeSequence` of weight-0 body poses, a `FaceControls` folder of `NumberPose`s under the head pose and an
`AnimationRigData` child) stands in for it in the others.

The model fixtures are beside what made them, as `<name>.fbx` and `<name>.expected.json`, both written by
`rigged_watch.py` in Blender:

```
blender --background --factory-startup --python-exit-code 1 --python tests/fixtures/rigged_watch.py -- tests/fixtures
```

- `rigged_watch.fbx`: the game's watch built from boxes and cylinders, with its bones, empties and custom properties.
- `rigged_watch_posed.fbx`: the same, exported with WristDialRing posed; it has no `.expected.json`, as the tests check
  it against `rigged_watch`'s.
- `unrigged.fbx`: three loose meshes, one turned and one scaled.

Blender writes new object ids each run, so a rerun changes the FBX's bytes but not what it holds.

The generic layer's fixtures:

- `mixed.rbxm`: a tree of every kind of instance the generic layer carries (parts of each shape, a `MeshPart`, bones,
  scripts, a `Humanoid`, value objects, lights, GUI, attributes of every type, tags, names Blender would change (two empty ones among them), a class
  and a property the database doesn't know, and a Ref out of the `Mixed` model), each instance with every property its
  class serialises. Written by `cargo run --example make_mixed_tree`; a rerun gives other bytes (`rbx_binary` orders by
  referents, which are random) but the same tree.
- `database-741.msgpack`: Roblox 741's reflection database, the `database.msgpack` of `rbx_reflection_database`
  3.0.1+roblox-741 (MIT, from rbx-dom), for reading a file with another version's database than the bundled 728 one.
