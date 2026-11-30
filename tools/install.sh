#!/usr/bin/env bash
# Installs CyberCross into a Cyberpunk 2077 game folder on Linux (the Windows build
# under Proton) or macOS, and checks what it depends on. It downloads nothing, never
# uses sudo and only ever writes inside <game>/red4ext/plugins/CyberCross.
#
#   install.sh [--game DIR] [--source DIR] [--dry-run] [--uninstall] [GAME_DIR]
#
# Run it from the extracted archive (it copies the folder it sits in), or from a source
# checkout after a local build (see docs/BUILDING.md), which it finds under
# dist/stage/red4ext/plugins/CyberCross.
set -euo pipefail

PLUGIN_NAME="CyberCross"
APP_ID="1091500"

dry=0
uninstall=0
game=""
source_dir=""
problems=0

say() { printf '%s\n' "$*"; }
warn() { printf '%s\n' "$*" >&2; }
die() { warn "error: $*"; exit 1; }

usage() {
    cat <<'USAGE'
Usage: install.sh [options] [GAME_DIR]

  --game DIR     the game folder (the one that contains bin/x64 on Linux and
                 Cyberpunk2077.app on macOS); same as the positional argument
  --source DIR   the CyberCross folder to copy (default: the folder this script
                 is in, or dist/stage/red4ext/plugins/CyberCross in a checkout)
  --dry-run      print what would happen and change nothing
  --uninstall    remove the CyberCross plugin folder and nothing else
  -h, --help     show this text

Without a game folder it looks in the Steam libraries. If it finds more than one
installation it stops and asks you to name one.
USAGE
}

while [ $# -gt 0 ]; do
    case "$1" in
        --game) [ $# -ge 2 ] || die "--game needs a folder"; game="$2"; shift 2 ;;
        --source) [ $# -ge 2 ] || die "--source needs a folder"; source_dir="$2"; shift 2 ;;
        --dry-run) dry=1; shift ;;
        --uninstall) uninstall=1; shift ;;
        -h|--help) usage; exit 0 ;;
        --) shift; break ;;
        -*) usage >&2; die "unknown option: $1" ;;
        *) [ -z "$game" ] || die "more than one game folder given"; game="$1"; shift ;;
    esac
done
if [ $# -gt 0 ]; then
    [ -z "$game" ] || die "more than one game folder given"
    game="$1"
fi

if [ "$(id -u)" -eq 0 ]; then
    die "do not run this as root; the game folder belongs to your user"
fi

case "$(uname -s)" in
    Linux) os=linux ;;
    Darwin) os=macos ;;
    *) die "this script is for Linux and macOS; use install.ps1 on Windows" ;;
esac

if [ "$os" = linux ]; then
    plugin_file="CyberCross.dll"
    core_file="lib/cybercross_core.dll"
else
    plugin_file="CyberCross.dylib"
    core_file="lib/libcybercross_core.dylib"
fi

physical() { (cd -P -- "$1" 2>/dev/null && pwd -P); }

is_game() {
    if [ "$os" = linux ]; then
        [ -f "$1/bin/x64/Cyberpunk2077.exe" ]
    else
        [ -d "$1/Cyberpunk2077.app" ]
    fi
}

# Steam roots worth looking at, one per line.
steam_roots() {
    if [ "$os" = linux ]; then
        printf '%s\n' \
            "$HOME/.steam/steam" \
            "$HOME/.steam/root" \
            "$HOME/.local/share/Steam" \
            "$HOME/.var/app/com.valvesoftware.Steam/.local/share/Steam" \
            "$HOME/.var/app/com.valvesoftware.Steam/.steam/steam"
    else
        printf '%s\n' "$HOME/Library/Application Support/Steam"
    fi
}

# Every Steam library (the roots and the extra ones from libraryfolders.vdf), one
# physical path per line, no repeats.
steam_libraries() {
    local seen="" root real vdf lib
    while IFS= read -r root; do
        real="$(physical "$root")" || continue
        printf '%s\n' "$real"
        for vdf in "$real/steamapps/libraryfolders.vdf" "$real/config/libraryfolders.vdf"; do
            [ -f "$vdf" ] || continue
            sed -n 's/^[[:space:]]*"path"[[:space:]]*"\(.*\)"[[:space:]]*$/\1/p' "$vdf"
        done
    done < <(steam_roots) | while IFS= read -r lib; do
        [ -n "$lib" ] || continue
        real="$(physical "$lib")" || continue
        case "
$seen
" in
            *"
$real
"*) ;;
            *) seen="$seen
$real"; printf '%s\n' "$real" ;;
        esac
    done
}

find_game() {
    local lib cand found="" count=0
    while IFS= read -r lib; do
        cand="$lib/steamapps/common/Cyberpunk 2077"
        if is_game "$cand"; then
            found="$found$cand
"
            count=$((count + 1))
        fi
    done < <(steam_libraries)
    if [ "$count" -eq 0 ]; then
        warn "error: no Cyberpunk 2077 installation found in the Steam libraries."
        warn "Pass the game folder explicitly, for example:"
        warn "  $0 \"<steam library>/steamapps/common/Cyberpunk 2077\""
        exit 2
    fi
    if [ "$count" -gt 1 ]; then
        warn "error: found $count installations; not guessing. Pass one of these:"
        printf '%s' "$found" | sed 's/^/  /' >&2
        exit 2
    fi
    game="${found%
}"
}

# Run from the extracted archive, the script sits in <game>/red4ext/plugins/CyberCross:
# that game is the one meant, whatever Steam says (and GOG or Epic installs work too).
if [ -z "$game" ]; then
    own_dir="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
    case "$own_dir" in
        */red4ext/plugins/"$PLUGIN_NAME")
            own_game="${own_dir%/red4ext/plugins/"$PLUGIN_NAME"}"
            if [ -n "$own_game" ] && is_game "$own_game"; then game="$own_game"; fi ;;
    esac
fi
if [ -z "$game" ]; then
    find_game
fi
[ -d "$game" ] || die "not a folder: $game"
game="$(physical "$game")"
if ! is_game "$game"; then
    if [ "$os" = linux ]; then
        die "this does not look like the game folder (no bin/x64/Cyberpunk2077.exe): $game"
    else
        die "this does not look like the game folder (no Cyberpunk2077.app): $game"
    fi
fi

plugins="$game/red4ext/plugins"
dest="$plugins/$PLUGIN_NAME"
say "Game folder: $game"

if [ "$uninstall" -eq 1 ]; then
    if [ ! -e "$dest" ] && [ ! -L "$dest" ]; then
        say "CyberCross is not installed; nothing to do."
        exit 0
    fi
    [ ! -L "$dest" ] || die "$dest is a symbolic link; not touching it"
    [ -d "$dest" ] || die "$dest is not a folder; not touching it"
    if [ ! -e "$dest/$plugin_file" ] && [ ! -e "$dest/cybercross.cfg" ] && [ ! -e "$dest/cybercross.log" ]; then
        die "$dest does not look like a CyberCross install; not touching it"
    fi
    if [ "$dry" -eq 1 ]; then
        say "Would remove: $dest (including cybercross.cfg and cybercross.log)"
    else
        rm -rf -- "${dest:?}"
        say "Removed: $dest"
    fi
    exit 0
fi

# ---- Source folder ---------------------------------------------------------------

if [ -z "$source_dir" ]; then
    here="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
    if [ -f "$here/$plugin_file" ]; then
        source_dir="$here"
    elif [ -f "$here/../dist/stage/red4ext/plugins/$PLUGIN_NAME/$plugin_file" ]; then
        source_dir="$here/../dist/stage/red4ext/plugins/$PLUGIN_NAME"
    else
        die "no $plugin_file next to this script or under dist/stage; pass --source (see docs/BUILDING.md)"
    fi
fi
[ -d "$source_dir" ] || die "not a folder: $source_dir"
source_dir="$(physical "$source_dir")"
for f in "$plugin_file" "$core_file"; do
    [ -f "$source_dir/$f" ] || die "the source folder lacks $f: $source_dir"
done
[ -d "$source_dir/Scripts" ] || die "the source folder lacks Scripts: $source_dir"

# ---- Copy ------------------------------------------------------------------------

# The loader's own folder is the sign that RED4ext is installed. Its plugins folder may
# not exist before the first start of the game, so it is created when needed.
if [ -d "$game/red4ext" ]; then
    if [ -e "$dest" ] && [ "$(physical "$dest")" = "$source_dir" ]; then
        say "The source is the installed folder itself; nothing to copy."
    elif [ "$dry" -eq 1 ]; then
        say "Would copy: $source_dir"
        say "      into: $dest"
        say "(replaces lib/ and Scripts/, keeps cybercross.cfg and cybercross.log)"
    else
        [ ! -L "$dest" ] || die "$dest is a symbolic link; not touching it"
        mkdir -p -- "$dest"
        rm -rf -- "${dest:?}/lib" "${dest:?}/Scripts"
        # cp writes through a symbolic link at the destination; drop such links first so
        # nothing outside the plugin folder is overwritten.
        for entry in "$source_dir"/* "$source_dir"/.[!.]*; do
            [ -e "$entry" ] || [ -L "$entry" ] || continue
            [ ! -L "$dest/${entry##*/}" ] || rm -f -- "$dest/${entry##*/}"
        done
        cp -R -- "$source_dir/." "$dest/"
        if [ "$os" = macos ]; then
            xattr -dr com.apple.quarantine "$dest" 2>/dev/null || true
            for f in "$plugin_file" "$core_file"; do
                if ! codesign --verify "$dest/$f" 2>/dev/null; then
                    warn "warning: $dest/$f has no valid signature; the loader refuses unsigned code"
                    problems=$((problems + 1))
                fi
            done
        fi
        for f in "$plugin_file" "$core_file" Scripts; do
            [ -e "$dest/$f" ] || die "copy failed: $dest/$f is missing"
        done
        say "Installed: $dest"
    fi
else
    warn "error: $game/red4ext does not exist, so RED4ext is not installed; nothing was copied."
    warn "Install RED4ext first (see below), then run this again."
    problems=$((problems + 1))
fi

# ---- Prerequisites ---------------------------------------------------------------

say ""
say "Prerequisites"

missing() {
    say "  MISSING  $1"
    say "           $2"
    problems=$((problems + 1))
}

if [ "$os" = linux ]; then
    if [ -f "$game/bin/x64/winmm.dll" ] && [ -f "$game/red4ext/RED4ext.dll" ]; then
        say "  ok       RED4ext (bin/x64/winmm.dll and red4ext/RED4ext.dll)"
    else
        missing "RED4ext 1.31 or newer (bin/x64/winmm.dll, red4ext/RED4ext.dll)" \
            "https://github.com/wopss/RED4ext/releases"
    fi
    if [ -f "$game/engine/tools/scc.exe" ]; then
        say "  ok       redscript (engine/tools/scc.exe)"
    else
        missing "redscript (engine/tools/scc.exe)" "https://github.com/jac3km4/redscript/releases"
    fi
    codeware_file="Codeware.dll"
else
    if [ -f "$game/red4ext/RED4ext.dylib" ]; then
        say "  ok       RED4ext port (red4ext/RED4ext.dylib)"
    else
        missing "the macOS RED4ext port (red4ext/RED4ext.dylib)" \
            "https://github.com/codeman101/RED4ext-macos"
    fi
    if [ -x "$game/launch_red4ext.sh" ]; then
        say "  ok       launcher (launch_red4ext.sh)"
    else
        missing "the launcher script launch_red4ext.sh in the game folder" \
            "https://github.com/codeman101/RED4ext-macos"
    fi
    if [ -f "$game/engine/tools/scc" ]; then
        say "  ok       redscript (engine/tools/scc)"
    else
        missing "redscript 0.5.32 or newer (engine/tools/scc)" \
            "https://github.com/jac3km4/redscript/releases (the -macos zip, unzipped into the game folder)"
    fi
    codeware_file="Codeware.dylib"
fi

if [ -f "$game/red4ext/plugins/Codeware/$codeware_file" ]; then
    say "  ok       Codeware"
else
    say "  absent   Codeware (recommended; without it other players may appear late"
    say "           and stay behind after they leave)"
    say "           https://github.com/psiberx/cp2077-codeware/releases"
fi

if [ "$os" = macos ]; then
    plist="$game/Cyberpunk2077.app/Contents/Info.plist"
    version=""
    if [ -f "$plist" ] && [ -x /usr/libexec/PlistBuddy ]; then
        version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist" 2>/dev/null || true)"
    fi
    if [ -z "$version" ]; then
        say "  unknown  game version (could not read Info.plist)"
    else
        case "$version" in
            2.5|2.5.*) say "  ok       game version $version" ;;
            *) say "  WARNING  game version $version; CyberCross is written for patch 2.5"
               problems=$((problems + 1)) ;;
        esac
    fi
else
    manifest="$game/../../appmanifest_${APP_ID}.acf"
    build=""
    if [ -f "$manifest" ]; then
        build="$(sed -n 's/^[[:space:]]*"buildid"[[:space:]]*"\([0-9]*\)".*/\1/p' "$manifest" | head -n 1)"
    fi
    if [ -n "$build" ]; then
        say "  info     Steam build id $build (the patch number cannot be read from here; it must be 2.5)"
    else
        say "  unknown  game version (the patch number cannot be read from here; it must be 2.5)"
    fi
    if [ -d "$game/../../compatdata/$APP_ID/pfx" ]; then
        say "  ok       Proton prefix exists"
    else
        say "  MISSING  Proton prefix; start the game once from Steam so it is created"
        problems=$((problems + 1))
    fi
fi

# ---- What the player still has to do ---------------------------------------------

say ""
if [ "$os" = linux ]; then
    cat <<'NOTES'
Steam launch option (Properties > General > Launch Options), required so Wine
loads the RED4ext proxy instead of its own winmm:

    WINEDLLOVERRIDES="winmm=n,b" %command%

Visual C++ runtime: Steam installs an old one (14.29) into the game's Proton
prefix, and RED4ext then fails to start ("error 998", empty log) until a current
Visual C++ 2015-2022 x64 runtime (14.40 or newer) is installed in that prefix.
Download vc_redist.x64.exe from https://aka.ms/vc14/vc_redist.x64.exe and run it
inside the prefix, for example:

    protontricks-launch --appid 1091500 vc_redist.x64.exe

See docs/INSTALL.md.
NOTES
else
    say "Start the game with launch_red4ext.sh in the game folder. The Steam Play button"
    say "starts it without mods."
fi

say ""
if [ "$problems" -gt 0 ]; then
    say "$problems item(s) need attention (listed above)."
else
    say "Nothing is missing."
fi
if [ "$dry" -eq 1 ]; then
    say "Dry run: nothing was changed."
fi
