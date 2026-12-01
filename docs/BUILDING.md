# Building

The core builds and tests on Linux, macOS and Windows with stable Rust. The plugin needs
Windows or macOS and CMake. Nothing here needs the game, except the script check.

## The core and the tools

```sh
cargo build --release -p cc-ffi -p cc-hub -p cc-bot
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

`cc-ffi` produces the core library (`libcybercross_core.so`, `libcybercross_core.dylib` or
`cybercross_core.dll`) in `target/release/`. On Windows the repository's
`.cargo/config.toml` links the C runtime statically, so no Visual C++ redistributable is
needed; do not remove it. `cc-hub` is the hub server and `cc-bot` the headless player.

## The plugin

CMake fetches the pinned RED4ext SDK for the platform. See `plugin/README.md` for the
details; the commands are:

Windows (Visual Studio 2022 with the C++ workload, CMake 3.24 or newer):

```powershell
cmake -S plugin -B build/plugin -G "Visual Studio 17 2022" -A x64
cmake --build build/plugin --config Release
```

macOS (Xcode command line tools, CMake 3.24 or newer, Apple silicon):

```sh
cmake -S plugin -B build/plugin -DCMAKE_BUILD_TYPE=Release
cmake --build build/plugin
```

Linux has no plugin build (Proton runs the Windows one). The part that does not touch the
SDK is tested on Linux and macOS against a stub core:

```sh
cmake -S plugin -B build/plugin-tests -DCYBERCROSS_BUILD_PLUGIN=OFF -DCYBERCROSS_PLUGIN_TESTS=ON
cmake --build build/plugin-tests
ctest --test-dir build/plugin-tests --output-on-failure
```

## An installable folder

Build the core first, give its path to CMake when configuring, then install into a staging
folder. This produces exactly what the archives contain.

Windows:

```powershell
cargo build --release -p cc-ffi
cmake -S plugin -B build/plugin -G "Visual Studio 17 2022" -A x64 `
  -DCYBERCROSS_CORE_LIBRARY="$PWD/target/release/cybercross_core.dll"
cmake --build build/plugin --config Release
cmake --install build/plugin --config Release --prefix dist/stage/red4ext/plugins
powershell -ExecutionPolicy Bypass -File tools/install.ps1 -DryRun
```

macOS:

```sh
cargo build --release -p cc-ffi
cmake -S plugin -B build/plugin -DCMAKE_BUILD_TYPE=Release \
  -DCYBERCROSS_CORE_LIBRARY="$PWD/target/release/libcybercross_core.dylib"
cmake --build build/plugin
cmake --install build/plugin --prefix dist/stage/red4ext/plugins
tools/install.sh --dry-run
```

The result is `dist/stage/red4ext/plugins/CyberCross` with the plugin, `lib/` (the core)
and `Scripts/`. `tools/install.sh` and `tools/install.ps1` copy it into a game folder when
run from the checkout (drop `--dry-run` / `-DryRun`; pass the game folder if it cannot
find one, and `--uninstall` to remove it). To install straight into a game instead, use
`--prefix "<game>/red4ext/plugins"`. On macOS, `cmake --install` signs both libraries ad
hoc; the loader refuses unsigned code.

For a Linux test, build on Windows (or take the CI artifact) and install the Windows
folder with `tools/install.sh --source <folder>`.

## Checking the scripts

`tools/check-scripts.sh` compiles `mod/scripts` against an installed game's script bundle
with `redscript-cli`, without starting the game:

```sh
REDSCRIPT_CLI=/path/to/redscript-cli \
CP2077_BUNDLE="<game>/r6/cache/final.redscripts" \
tools/check-scripts.sh [path/to/codeware/scripts]
```

Pass Codeware's script folder to check the Codeware-backed code too; that only works with
redscript 0.5.32, because Codeware 1.21 does not compile under redscript 1.0.2. Run the
check with both compiler versions before a change goes in. After compiling, the script
compiles several more times (`CHECK_ROUNDS`, 8 by default) and fails if a class of the mod
is defined twice in the result, which redscript 1.0.2 does to some class hierarchies (see
`mod/README.md`). The game's scripts
and bundle belong to CD PROJEKT RED: never copy, decompile into, or commit them.

## Packages

The `Package` workflow (`.github/workflows/package.yml`) builds the Windows and macOS
archives and the `cc-hub` / `cc-bot` archives on every push to `main` and every `v*` tag,
and keeps them as workflow artifacts. It publishes nothing.

## Releases

The `Package` workflow builds the archives on every push to `main` and keeps them as
artifacts. Pushing a tag `v*` also publishes them, with `SHA256SUMS`, as a GitHub release;
a tag with a hyphen (`v0.1.0-alpha.1`) becomes a pre-release. Write the notes first, as
`docs/releases/<tag>.md`: the workflow uses that file as the release text.
