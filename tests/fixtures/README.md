Each FBX animation here is beside the poses its conversion must give, as `<name>.fbx` and `<name>.expected.json`. To
update a fixture, copy both files over.

- `prime.fbx`: a real Blender bake of an upper-body clip.
- `held.fbx`: a held bone and a bone that never moves.
- `partial_axis.fbx`: a bone with curves for two of its three axes.

`docs/conversion.md` (Fixture) says how each was made.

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
