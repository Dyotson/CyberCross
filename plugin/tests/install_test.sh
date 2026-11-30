#!/usr/bin/env bash
# Checks tools/install.sh against a throwaway game folder: it must not write through a
# symbolic link inside the plugin folder, and it must pick the game it sits in.
set -euo pipefail
script="$1"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home"

# The game folder and the file names differ between the two systems the script serves.
game="$tmp/game"
if [ "$(uname -s)" = Darwin ]; then
    plugin_file="CyberCross.dylib"
    core_file="lib/libcybercross_core.dylib"
    mkdir -p "$game/Cyberpunk2077.app"
else
    plugin_file="CyberCross.dll"
    core_file="lib/cybercross_core.dll"
    mkdir -p "$game/bin/x64"
    : > "$game/bin/x64/Cyberpunk2077.exe"
fi

plug="$game/red4ext/plugins/CyberCross"
mkdir -p "$plug/lib" "$plug/Scripts" "$tmp/src/lib" "$tmp/src/Scripts" "$tmp/outside"
echo new > "$tmp/src/$plugin_file"
echo core > "$tmp/src/$core_file"
echo script > "$tmp/src/Scripts/a.reds"
echo keep > "$tmp/outside/target"
ln -s "$tmp/outside/target" "$plug/$plugin_file"
cp "$script" "$plug/install.sh"

# No game argument: the folder the script sits in decides. The exit status is not checked,
# because the script also reports missing prerequisites, which this folder does not have.
bash "$plug/install.sh" --source "$tmp/src" > "$tmp/out.txt" 2>&1 || true
grep -q "^Installed: " "$tmp/out.txt" || { cat "$tmp/out.txt"; echo "not installed"; exit 1; }
[ "$(cat "$tmp/outside/target")" = keep ] || { echo "wrote through a symbolic link"; exit 1; }
[ ! -L "$plug/$plugin_file" ] && [ "$(cat "$plug/$plugin_file")" = new ] || { echo "plugin not replaced"; exit 1; }
echo ok
