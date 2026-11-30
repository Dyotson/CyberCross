# CyberCross plugin

A RED4ext plugin that loads the CyberCross core library and registers the native functions
declared in `mod/scripts/Native.reds`. It does nothing else: it reads and writes no game
objects, hooks nothing, defines no native classes and uses no thread-local storage. All of
that lives in the scripts and the core.

One source tree builds for two targets:

| Target | Compiler | SDK (pinned) |
| --- | --- | --- |
| Windows x64 (also used under Proton) | MSVC, Visual Studio 2022, static runtime (`/MT`) | [wopss/RED4ext.SDK](https://github.com/wopss/RED4ext.SDK) at `a34f0ad0a9e4f37cbe1fe001e4ff68c2949d0665` |
| macOS arm64 | Apple clang | [codeman101/RED4ext.SDK-macos](https://github.com/codeman101/RED4ext.SDK-macos), branch `loader-2.5`, at `f10e2041b7660600a1d41ba24f95328e3028df01` |

CMake fetches the right one with `FetchContent`, in header-only mode. To use a checkout you
already have, pass `-DCYBERCROSS_SDK_DIR=<path>`.

## Build on Windows

Requirements: Visual Studio 2022 with the C++ desktop workload, CMake 3.24 or newer, git.

```bat
cmake -S plugin -B build\plugin -G "Visual Studio 17 2022" -A x64
cmake --build build\plugin --config Release
```

The plugin is `build\plugin\Release\CyberCross.dll`. The static C runtime means it adds no
Visual C++ redistributable requirement of its own, which matters under Proton.

## Build on macOS

Requirements: Xcode command line tools (`xcode-select --install`), CMake 3.24 or newer, git.
Apple silicon only; the deployment target defaults to macOS 15.5, the minimum for the game.

```sh
cmake -S plugin -B build/plugin -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build/plugin
```

The plugin is `build/plugin/CyberCross.dylib`. The build signs it ad hoc
(`codesign -f -s -`); the loader refuses unsigned code on Apple silicon.

## Install layout

Build the core first (`cargo build --release -p cc-ffi`), configure with
`-DCYBERCROSS_CORE_LIBRARY=<path to the built core library>`, then install. Point the prefix
at the game's `red4ext/plugins` folder to install in place:

```sh
cmake --install build/plugin --prefix "<game>/red4ext/plugins"
```

`CYBERCROSS_SCRIPTS_DIR` defaults to `mod/scripts`. The result:

```
<game>/red4ext/plugins/CyberCross/
    CyberCross.dll | CyberCross.dylib
    lib/cybercross_core.dll | libcybercross_core.dylib
    Scripts/*.reds
    cybercross.cfg, cybercross.log        created on first run
```

The core sits in `lib/` because both loaders treat every library next to a plugin as a
plugin, and look no deeper than one folder below `plugins/`.

### Why the folder is called `Scripts`

The two loaders find a plugin's scripts differently, and both are covered by the one folder:

* **Windows (RED4ext).** The plugin passes `<plugin folder>\Scripts` to the loader's
  `Scripts::Add`, so the scripts are compiled only when the plugin is loaded. The loader
  accepts any folder. The name is spelled exactly as on macOS so both trees are identical.
* **macOS (RED4ext-macos).** `launch_red4ext.sh` stages `<plugin folder>/Scripts` into
  `r6/scripts/zz_red4ext_plugins/<plugin folder name>` and runs the game's script compiler
  itself, before the game starts. It tests `[[ -d "$dir/Scripts" ]]`, so the capital `S`
  matters on a case-sensitive volume. The plugin does not call `Scripts::Add` on macOS, so
  the scripts cannot be defined twice. The game must be started with the launcher; the Steam
  button starts it without mods.

## Behaviour at load

1. `Query` declares the runtime as `RED4EXT_V1_RUNTIME_VERSION_INDEPENDENT` (the macOS
   loader refuses anything else). The real game-build gate is the core's handshake.
2. `Main(Load)` registers the natives, loads the core from `lib/`, checks
   `cc_abi_version()`, and calls `cc_init` with the plugin folder as data directory, the
   platform (Windows, Linux when `ntdll` exports `wine_get_version`, or macOS), the game
   patch derived from the version the loader reports (2.5.0 becomes 2500) and a build
   string. It may be called twice on macOS and is guarded.
3. If anything in step 2 fails, one line goes to the loader's log and the natives stay
   registered but inert: `CC_IsReady()` returns false, every other function returns zero or
   an empty string, and the game starts normally.
4. `Main(Unload)` calls `cc_shutdown` and unloads the core.

## Source layout

| File | Role |
| --- | --- |
| `src/plugin.cpp` | The RED4ext entry points (`Supports`, `Query`, `Main`) |
| `src/natives.cpp` | Table-driven registration; one line per native |
| `src/bridge.*` | Owns the loaded core; every call is a no-op when it is not running |
| `src/core_api.*` | The core's C interface as a table of function pointers |
| `src/platform*.cpp` | The few OS differences: module folder, dynamic loading, Wine detection |
| `src/text.*` | UTF-8 and wide conversion, the "full length" string convention |

Adding a native means adding a method to `Bridge` (or a free function), one `Add<...>` line in
`natives.cpp` and the declaration in `Native.reds`. Parameter and return types are limited to
`Bool`, `Int32`, `Uint32`, `Uint64`, `Float`, `String` and a `TweakDBID` return; anything
else does not compile.

## Tests

Everything that does not touch the game SDK builds on Linux and macOS and is tested against
a stub core library written in C:

```sh
cmake -S plugin -B build/plugin-tests -G Ninja -DCYBERCROSS_PLUGIN_TESTS=ON
cmake --build build/plugin-tests
ctest --test-dir build/plugin-tests --output-on-failure
```

On Linux the plugin itself is not built (there is no Linux game build; Proton runs the
Windows one). `natives_match_scripts` checks that the registered names equal the ones in
`Native.reds`.

Add `-DCYBERCROSS_CORE_LIBRARY=<path to the built core library>` to also run the bridge
against the real core (`bridge_real_core`): it resolves every function of the interface in
the library, then hosts and closes a session through the calls the natives make.
