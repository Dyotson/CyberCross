# Contributing

CyberCross is MIT licensed. Small, verified changes are easiest to review.

## Ground rules

- No game code, assets or decompiled scripts in the repository, in any form, including
  pasted fragments in tests, comments or issues. The tools that read a game's script
  bundle take its path and never copy it.
- Third-party code only under MIT-compatible licences, with credit in
  [docs/CREDITS.md](docs/CREDITS.md). Do not copy from projects without a licence or with an
  incompatible one; read them for ideas and write the code yourself.
- Every change says how it was verified: the command that was run, or "not verified" and
  why. A claim about behaviour in the game names the platform and the game patch; without
  that it is not a claim.
- Dependencies in the Rust crates stay few, pure Rust and permissive. Code that reads
  network bytes never panics and is covered by tests with hostile input.
- Comments explain why, not what.

## Layout

| Path | Contents |
| --- | --- |
| `crates/` | The Rust core: wire formats, transport, hub, session, runtime, C interface, test bot |
| `plugin/` | The RED4ext plugin (C++, CMake) |
| `mod/scripts/` | The redscript game scripts |
| `tools/` | Installers and the script check |
| `docs/` | Architecture, protocol, security, install, building, testing |

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cmake -S plugin -B build/plugin-tests -DCYBERCROSS_BUILD_PLUGIN=OFF -DCYBERCROSS_PLUGIN_TESTS=ON
cmake --build build/plugin-tests && ctest --test-dir build/plugin-tests --output-on-failure
```

CI runs the format check and the lints with the Rust version named in
`.github/workflows/ci.yml`; a newer compiler may report lints that CI does not.

Scripts: `tools/check-scripts.sh` (needs a game install; see
[docs/BUILDING.md](docs/BUILDING.md)). Installers: run `tools/install.sh --dry-run`
against a throwaway folder tree before changing it.

## Script rules

These come from the first runs in the game; `mod/README.md` has the details.

- No script class of the mod extends another script class of the mod that is defined in a
  different file. redscript 1.0.2 sometimes writes a class into the compiled scripts twice,
  the first copy without method bodies, and the game runs the empty copy, so a part of the
  mod silently does nothing
  ([redscript issue 230](https://github.com/jac3km4/redscript/issues/230)). The parts the session system drives are plain classes that it
  calls one by one.
- Run `tools/check-scripts.sh` after every change to the scripts. It compiles several times
  (`CHECK_ROUNDS`, default 8) and fails if any class of the mod is defined twice. One clean
  compilation proves nothing.
- Every change must compile with redscript 1.0.2 and with 0.5.32, and with Codeware under
  0.5.32 (`tools/check-scripts.sh <Codeware Scripts folder>`); Codeware 1.21.6 does not
  compile under 1.0.2. redscript 0.5.32 has no `!=` for `Bool` (use `!Equals(a, b)`) and no
  `continue`.
- Nothing the game saves: no `persistent` field, no fact, and no map pin placed at a
  position (the game writes those into its saves). Markers ride on the stand-in characters,
  which are not saved.
- Do not ask for `DelaySystem.DelayCallbackNextFrame` from inside another next-frame
  callback; it never fires in game 2.5. The delay system also stands still while the pause
  menu is open.

## The wire protocol

[docs/PROTOCOL.md](docs/PROTOCOL.md) is the specification. A change to what goes on the
wire starts there, and the code follows; a mismatch between the two is a bug in one of them.
The C interface in `crates/cc-ffi/include/cybercross_core.h` and the native declarations in
`mod/scripts/Native.reds` are contracts between layers; change them together with
everything that uses them.
