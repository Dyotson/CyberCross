<#
.SYNOPSIS
Installs CyberCross into a Cyberpunk 2077 game folder on Windows and checks what it needs.

.DESCRIPTION
Copies the CyberCross folder it sits in (or, from a source checkout, the one under
dist\stage\red4ext\plugins\CyberCross) to <game>\red4ext\plugins\CyberCross. It downloads
nothing and writes nothing outside that folder. Use -Uninstall to remove the folder,
-DryRun to see what would happen.

Run it with:
    powershell -ExecutionPolicy Bypass -File install.ps1 [-GamePath <folder>] [-DryRun] [-Uninstall]

.PARAMETER GamePath
The game folder (the one that contains bin and red4ext). Without it the Steam libraries
are searched; GOG and Epic installs have to be named here.
#>
[CmdletBinding()]
param(
    [string]$GamePath = "",
    [string]$Source = "",
    [switch]$DryRun,
    [switch]$Uninstall
)

Set-StrictMode -Version 2
$ErrorActionPreference = "Stop"

$pluginName = "CyberCross"
$problems = 0

function Fail([string]$message) {
    [Console]::Error.WriteLine("error: $message")
    exit 1
}

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if (([Security.Principal.WindowsPrincipal]$identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Fail "do not run this as administrator; the game folder belongs to your user"
}

function Test-Game([string]$dir) {
    Test-Path -LiteralPath (Join-Path $dir "bin\x64\Cyberpunk2077.exe") -PathType Leaf
}

function Get-SteamLibraries {
    $roots = @()
    foreach ($key in @("HKCU:\Software\Valve\Steam", "HKLM:\SOFTWARE\WOW6432Node\Valve\Steam", "HKLM:\SOFTWARE\Valve\Steam")) {
        $item = Get-ItemProperty -LiteralPath $key -ErrorAction SilentlyContinue
        if ($null -ne $item) {
            foreach ($name in @("SteamPath", "InstallPath")) {
                if ($item.PSObject.Properties.Name -contains $name) {
                    $roots += ([string]$item.$name) -replace "/", "\"
                }
            }
        }
    }
    $libraries = @($roots)
    foreach ($root in $roots) {
        $vdf = Join-Path $root "steamapps\libraryfolders.vdf"
        if (Test-Path -LiteralPath $vdf -PathType Leaf) {
            foreach ($line in Get-Content -LiteralPath $vdf) {
                if ($line -match '^\s*"path"\s*"(.*)"\s*$') {
                    $libraries += ($Matches[1] -replace "\\\\", "\")
                }
            }
        }
    }
    $libraries | Where-Object { $_ } | Select-Object -Unique
}

# Run from the extracted archive, the script sits in <game>\red4ext\plugins\CyberCross:
# that game is the one meant, whatever Steam says (GOG and Epic installs work too).
if (-not $GamePath) {
    $ownDir = (Get-Item -LiteralPath (Split-Path -Parent $MyInvocation.MyCommand.Path)).FullName.TrimEnd("\")
    if ($ownDir -match ('^(.+)\\red4ext\\plugins\\' + [regex]::Escape($pluginName) + '$')) {
        if (Test-Game $Matches[1]) { $GamePath = $Matches[1] }
    }
}

if (-not $GamePath) {
    $found = @()
    # The same library shows up in different spellings (case, slashes); compare the
    # full path without regard to case, as Windows does.
    $seen = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    foreach ($lib in Get-SteamLibraries) {
        $candidate = Join-Path $lib "steamapps\common\Cyberpunk 2077"
        if (-not (Test-Game $candidate)) { continue }
        $key = [IO.Path]::GetFullPath($candidate).TrimEnd("\")
        if ($seen.Add($key)) { $found += $candidate }
    }
    if ($found.Count -eq 0) {
        [Console]::Error.WriteLine("error: no Cyberpunk 2077 installation found in the Steam libraries.")
        [Console]::Error.WriteLine("Pass the game folder: install.ps1 -GamePath 'C:\...\Cyberpunk 2077'")
        exit 2
    }
    if ($found.Count -gt 1) {
        [Console]::Error.WriteLine("error: found $($found.Count) installations; not guessing. Pass one with -GamePath:")
        $found | ForEach-Object { [Console]::Error.WriteLine("  $_") }
        exit 2
    }
    $GamePath = $found[0]
}

if (-not (Test-Path -LiteralPath $GamePath -PathType Container)) { Fail "not a folder: $GamePath" }
$game = (Resolve-Path -LiteralPath $GamePath).ProviderPath.TrimEnd("\")
if (-not (Test-Game $game)) { Fail "this does not look like the game folder (no bin\x64\Cyberpunk2077.exe): $game" }

$plugins = Join-Path $game "red4ext\plugins"
$dest = Join-Path $plugins $pluginName
Write-Output "Game folder: $game"

if ($Uninstall) {
    if (-not (Test-Path -LiteralPath $dest)) {
        Write-Output "CyberCross is not installed; nothing to do."
        exit 0
    }
    $item = Get-Item -LiteralPath $dest -Force
    if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Fail "$dest is not a plain folder; not touching it"
    }
    $ours = (Test-Path -LiteralPath (Join-Path $dest "CyberCross.dll")) -or
        (Test-Path -LiteralPath (Join-Path $dest "cybercross.cfg")) -or
        (Test-Path -LiteralPath (Join-Path $dest "cybercross.log"))
    if (-not $ours) { Fail "$dest does not look like a CyberCross install; not touching it" }
    if ($DryRun) {
        Write-Output "Would remove: $dest (including cybercross.cfg and cybercross.log)"
    } else {
        Remove-Item -LiteralPath $dest -Recurse -Force
        Write-Output "Removed: $dest"
    }
    exit 0
}

if (-not $Source) {
    $here = Split-Path -Parent $MyInvocation.MyCommand.Path
    $staged = Join-Path $here "..\dist\stage\red4ext\plugins\$pluginName"
    if (Test-Path -LiteralPath (Join-Path $here "CyberCross.dll")) {
        $Source = $here
    } elseif (Test-Path -LiteralPath (Join-Path $staged "CyberCross.dll")) {
        $Source = $staged
    } else {
        Fail "no CyberCross.dll next to this script or under dist\stage; pass -Source (see docs\BUILDING.md)"
    }
}
if (-not (Test-Path -LiteralPath $Source -PathType Container)) { Fail "not a folder: $Source" }
$Source = (Resolve-Path -LiteralPath $Source).ProviderPath.TrimEnd("\")
foreach ($f in @("CyberCross.dll", "lib\cybercross_core.dll", "Scripts")) {
    if (-not (Test-Path -LiteralPath (Join-Path $Source $f))) { Fail "the source folder lacks ${f}: $Source" }
}

# The loader's own folder is the sign that RED4ext is installed. Its plugins folder may
# not exist before the first start of the game, so it is created when needed.
$loaderDir = Join-Path $game "red4ext"
if (Test-Path -LiteralPath $loaderDir -PathType Container) {
    $sameFolder = (Test-Path -LiteralPath $dest) -and
        ((Resolve-Path -LiteralPath $dest).ProviderPath.TrimEnd("\") -ieq $Source)
    if ($sameFolder) {
        Write-Output "The source is the installed folder itself; nothing to copy."
    } elseif ($DryRun) {
        Write-Output "Would copy: $Source"
        Write-Output "      into: $dest"
        Write-Output "(replaces lib and Scripts, keeps cybercross.cfg and cybercross.log)"
    } else {
        # A link at any of these would send the delete and the copy outside the game folder.
        foreach ($p in @($dest, (Join-Path $dest "lib"), (Join-Path $dest "Scripts"))) {
            if (Test-Path -LiteralPath $p) {
                $linked = Get-Item -LiteralPath $p -Force
                if ($linked.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                    Fail "$p is a link; not touching it"
                }
            }
        }
        New-Item -ItemType Directory -Force -Path $dest | Out-Null
        foreach ($sub in @("lib", "Scripts")) {
            $old = Join-Path $dest $sub
            if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old -Recurse -Force }
        }
        Get-ChildItem -LiteralPath $Source -Force | Copy-Item -Destination $dest -Recurse -Force
        foreach ($f in @("CyberCross.dll", "lib\cybercross_core.dll", "Scripts")) {
            if (-not (Test-Path -LiteralPath (Join-Path $dest $f))) { Fail "copy failed: $f is missing in $dest" }
        }
        Write-Output "Installed: $dest"
    }
} else {
    [Console]::Error.WriteLine("error: $loaderDir does not exist, so RED4ext is not installed; nothing was copied.")
    $problems++
}

Write-Output ""
Write-Output "Prerequisites"

function Report-Missing([string]$what, [string]$where) {
    Write-Output "  MISSING  $what"
    Write-Output "           $where"
    $script:problems++
}

if ((Test-Path -LiteralPath (Join-Path $game "bin\x64\winmm.dll")) -and
    (Test-Path -LiteralPath (Join-Path $game "red4ext\RED4ext.dll"))) {
    Write-Output "  ok       RED4ext (bin\x64\winmm.dll and red4ext\RED4ext.dll)"
} else {
    Report-Missing "RED4ext 1.31 or newer (bin\x64\winmm.dll, red4ext\RED4ext.dll)" "https://github.com/wopss/RED4ext/releases"
}
if (Test-Path -LiteralPath (Join-Path $game "engine\tools\scc.exe")) {
    Write-Output "  ok       redscript (engine\tools\scc.exe)"
} else {
    Report-Missing "redscript (engine\tools\scc.exe)" "https://github.com/jac3km4/redscript/releases"
}
if (Test-Path -LiteralPath (Join-Path $game "red4ext\plugins\Codeware\Codeware.dll")) {
    Write-Output "  ok       Codeware"
} else {
    Write-Output "  absent   Codeware (recommended; without it other players may appear late"
    Write-Output "           and stay behind after they leave)"
    Write-Output "           https://github.com/psiberx/cp2077-codeware/releases"
}

$exe = Join-Path $game "bin\x64\Cyberpunk2077.exe"
$version = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
if ($version) {
    if ($version -match '^2\.5') {
        Write-Output "  ok       game version $version"
    } else {
        Write-Output "  WARNING  game version $version; CyberCross is written for patch 2.5"
        $problems++
    }
} else {
    Write-Output "  unknown  game version (could not read it from the executable)"
}

Write-Output ""
if ($problems -gt 0) {
    Write-Output "$problems item(s) need attention (listed above)."
} else {
    Write-Output "Nothing is missing."
}
if ($DryRun) { Write-Output "Dry run: nothing was changed." }
