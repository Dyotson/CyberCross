#!/usr/bin/env bash
# Compile-checks the mod's scripts against a game script bundle, without touching the game.
#
#   tools/check-scripts.sh [extra script dir ...]
#
# Environment:
#   REDSCRIPT_CLI   path to redscript-cli (default: redscript-cli on PATH)
#   CP2077_BUNDLE   path to r6/cache/final.redscripts of an installed game
#
# Extra directories (for example a checkout of Codeware's scripts) are compiled together
# with the mod, which is how the optional integrations are checked.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cli="${REDSCRIPT_CLI:-redscript-cli}"
bundle="${CP2077_BUNDLE:?set CP2077_BUNDLE to the path of r6/cache/final.redscripts}"

out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT

args=(-s "$root/mod/scripts")
for extra in "$@"; do
    args+=(-s "$extra")
done

"$cli" compile "${args[@]}" -b "$bundle" -o "$out/check.redscripts"
