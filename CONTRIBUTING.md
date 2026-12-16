# Contributing

Thanks for helping. Bug reports and pull requests are welcome. For a larger change, open an issue first so the approach
can be agreed before the work is done.

## Building

You need Rust 1.88 or newer.

```sh
cargo build --release
```

This builds the `keyframe-fbx` binary in `target/release`. Without the command line, `cargo build --no-default-features`
builds the library alone.

## Checks

A pull request has to pass what CI runs:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Run `cargo fmt` to fix formatting.

## Tests

The converter's tests are in `src/tests.rs` and beside the code they test (`src/fit.rs`, `src/math.rs`,
`src/reader.rs`, `src/rig.rs`, `src/writer.rs`). `src/to_fbx_tests.rs` has the export's: small KeyframeSequences on the
R15, each with the outcome its round trip must have. `tests/cli.rs` runs the binary.

`rigs/R15.rbxmx` is written by `cargo run --example make_r15_rig`; change the numbers there, not the file.

The output has to stay the same for the same input: asphalt and other tools key their uploads by what a file holds, and
a change that moves a byte of a converted clip is a change to every clip a user has uploaded. When a change should not
alter the output, convert a set of clips with the old build and the new one and compare the bytes.

### Adding a fixture

A fixture is an FBX animation beside the poses its conversion must give, in `tests/fixtures`:

1. Export the animation from Blender as a binary FBX, with the settings in `docs/conversion.md` (Fixture), and save it as
   `tests/fixtures/<name>.fbx`. Keep the file small, and check that it holds no path or name of yours: Blender writes the
   `.blend`'s path into the FBX.
2. Write `tests/fixtures/<name>.expected.json` in the format `docs/conversion.md` describes: the clip's bones and, for
   frames of the clip, each bone's pose.
3. Add a test in `src/tests.rs` that calls `check_fixture("<name>")`, as `prime`, `held` and `partial_axis` do.

## The format

`docs/conversion.md` is the specification. A change to how an FBX is read or how keys are fitted changes it too, in the
same pull request.

## Commits

Keep commits small, with a message that says what changed and why. Add a line to the Unreleased section of
`CHANGELOG.md` for a change a user can see.
