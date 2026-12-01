#!/usr/bin/env bash
# Compile-checks the mod's scripts against a game script bundle, without touching the game.
#
#   tools/check-scripts.sh [extra script dir ...]
#
# Environment:
#   REDSCRIPT_CLI   path to redscript-cli (default: redscript-cli on PATH)
#   CP2077_BUNDLE   path to r6/cache/final.redscripts of an installed game
#
#   CHECK_ROUNDS    how many times to compile and look for doubled classes (default 8,
#                   0 to skip)
#
# Extra directories (for example a checkout of Codeware's scripts) are compiled together
# with the mod, which is how the optional integrations are checked.
#
# Doubled classes: redscript 1.0.2 sometimes writes a class into its output twice, the
# first copy without method bodies, and the game then runs that empty copy: the part of
# the mod it belongs to silently does nothing. It happens to a subclass whose base class
# refers to it, and to a different class from one compilation to the next, so one clean
# compilation proves nothing (https://github.com/jac3km4/redscript/issues/230). The check compiles several times, decompiles each result and
# fails if any of the mod's classes is defined more than once.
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

# Older compilers (0.5.x) report a failed build in their output but still exit with 0, so
# the output is checked as well as the status.
status=0
"$cli" compile "${args[@]}" -b "$bundle" -o "$out/check.redscripts" 2>&1 | tee "$out/log" || status=$?
if [[ $status -ne 0 ]]; then
    echo "check-scripts: the compiler exited with status $status" >&2
    exit "$status"
fi
if grep -qE '(^|[^[:alpha:]])ERROR([^[:alpha:]]|$)|Build failed' "$out/log"; then
    echo "check-scripts: the compiler reported errors" >&2
    exit 1
fi
if [[ ! -s "$out/check.redscripts" ]]; then
    echo "check-scripts: the compiler produced no output file" >&2
    exit 1
fi

rounds="${CHECK_ROUNDS:-8}"
doubles=0
checked=0
round=1
while [[ $round -le $rounds ]]; do
    if [[ $round -gt 1 ]]; then
        "$cli" compile "${args[@]}" -b "$bundle" -o "$out/check.redscripts" > "$out/log" 2>&1 || true
    fi
    rm -f "$out/check.reds"
    # The option that names the input changed between compiler versions.
    "$cli" decompile -b "$out/check.redscripts" -o "$out/check.reds" > /dev/null 2>&1 ||
        "$cli" decompile -i "$out/check.redscripts" -o "$out/check.reds" > /dev/null 2>&1 || true
    if [[ ! -s "$out/check.reds" ]]; then
        echo "check-scripts: this compiler cannot decompile its output; doubled classes were not looked for" >&2
        break
    fi
    checked=$((checked + 1))
    found="$(grep -E '^([a-z]+ )*class CyberCross' "$out/check.reds" | sed -E 's/ extends.*//; s/[ {]*$//; s/.*class //' | sort | uniq -d | tr '\n' ' ')"
    if [[ -n "$found" ]]; then
        echo "check-scripts: round $round: defined twice in the compiled scripts: $found" >&2
        doubles=$((doubles + 1))
    fi
    round=$((round + 1))
done
if [[ $doubles -ne 0 ]]; then
    echo "check-scripts: $doubles of $checked compilations doubled a class (see the note at the top of this script)" >&2
    exit 1
fi
if [[ $checked -ne 0 ]]; then
    echo "check-scripts: no doubled class in $checked compilations"
fi
