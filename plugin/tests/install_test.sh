#!/usr/bin/env bash
# Checks tools/install.sh against a throwaway game folder: it must not write through a
# symbolic link inside the plugin folder, and it must pick the game it sits in.
set -euo pipefail
script="$1"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home"

game="$tmp/game"
plug="$game/red4ext/plugins/CyberCross"
mkdir -p "$game/bin/x64" "$plug/lib" "$plug/Scripts" "$tmp/src/lib" "$tmp/src/Scripts" "$tmp/outside"
: > "$game/bin/x64/Cyberpunk2077.exe"
echo new > "$tmp/src/CyberCross.dll"
echo core > "$tmp/src/lib/cybercross_core.dll"
echo script > "$tmp/src/Scripts/a.reds"
echo keep > "$tmp/outside/target"
ln -s "$tmp/outside/target" "$plug/CyberCross.dll"
cp "$script" "$plug/install.sh"

# No game argument: the folder the script sits in decides.
bash "$plug/install.sh" --source "$tmp/src" > "$tmp/out.txt" 2>&1 || true
grep -q "^Installed: " "$tmp/out.txt" || { cat "$tmp/out.txt"; echo "not installed"; exit 1; }
[ "$(cat "$tmp/outside/target")" = keep ] || { echo "wrote through a symbolic link"; exit 1; }
[ ! -L "$plug/CyberCross.dll" ] && [ "$(cat "$plug/CyberCross.dll")" = new ] || { echo "dll not replaced"; exit 1; }
echo ok
