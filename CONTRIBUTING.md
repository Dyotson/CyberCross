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

## The wire protocol

[docs/PROTOCOL.md](docs/PROTOCOL.md) is the specification. A change to what goes on the
wire starts there, and the code follows; a mismatch between the two is a bug in one of them.
The C interface in `crates/cc-ffi/include/cybercross_core.h` and the native declarations in
`mod/scripts/Native.reds` are contracts between layers; change them together with
everything that uses them.
