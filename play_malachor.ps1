<#
.SYNOPSIS
    Launches Project Redemption onto the Force Sight-enabled Galaxy Map focused on Malachor V
    (planet 5) using a save that legitimately satisfies the campaign unlock gates
    (Level 20+ Exile + Kreia's 2nd Ebon Hawk sensing meditation `000_Kreia_Sight >= 2` +
    Force Sight `spells.2da` row 176).

    Click Malachor V -> ENTER FORCE ECHO (or REPLAY FORCE ECHO) to relive:
      1. Part 1 cinematic (Battle of Malachor V, 40.0 s / 1200 frames @ 30 fps)
      2. Walkable 154har Command Ship Bridge (real-time photoreal space battle outside the windows;
         speak with the Republic Tactical Relay Officer to relay the activation order down to Bao-Dur)
      3. Part 2 cinematic (Mass Shadow Generator collapse, 1:1 Ravager, & Trayus Core,
         19.0 s / 570 frames @ 30 fps) -> live in-engine Silent Dark-Deck Exile Force Severance
         -> Ebon Hawk (003ebo) aftermath
.EXAMPLE
    .\play_malachor.ps1
    .\play_malachor.ps1 -Size 1920x1080
    .\play_malachor.ps1 -Save "D:\SteamLibrary\steamapps\common\Knights of the Old Republic II\saves\000101 - Game100"
    .\play_malachor.ps1 -Save "C:\path\to\early_save" -ForceUnlock
#>
param(
    [string]$Save = "D:\SteamLibrary\steamapps\common\Knights of the Old Republic II\saves\000101 - Game100",
    [string]$MediaDir = "",
    [string]$Size = "",
    [switch]$ForceUnlock
)

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$Exe = Join-Path $Root "redemption.exe"
$ReleaseExe = Join-Path $Root "engine\target\release\redemption.exe"
if (Test-Path $ReleaseExe) {
    if (-not (Test-Path $Exe) -or ((Get-Item $ReleaseExe).LastWriteTime -gt (Get-Item $Exe).LastWriteTime)) {
        try {
            Copy-Item -Force $ReleaseExe $Exe -ErrorAction Stop
        } catch {
            $Exe = $ReleaseExe
        }
    }
} elseif (-not (Test-Path $Exe)) {
    throw "redemption.exe not found; build with: cargo build --manifest-path engine/Cargo.toml --release -p tsl-render --bin redemption"
}

if (-not (Test-Path $Save)) {
    $fallbackSaves = "D:\SteamLibrary\steamapps\common\Knights of the Old Republic II\saves"
    if (Test-Path $fallbackSaves) {
        $latest = Get-ChildItem $fallbackSaves -Directory | Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if ($latest) {
            $Save = $latest.FullName
        }
    }
}

if ($ForceUnlock) {
    $env:PR_MAL_UNLOCK = "1"
} else {
    Remove-Item Env:PR_MAL_UNLOCK -ErrorAction SilentlyContinue
}

if ($MediaDir -and (Test-Path $MediaDir)) {
    $env:PR_MALACHOR_MEDIA_DIR = $MediaDir
} else {
    $permanentMedia = Join-Path $Root "assets\malachor"
    if (Test-Path $permanentMedia) {
        $env:PR_MALACHOR_MEDIA_DIR = $permanentMedia
    }
}

$launchArgs = @("--save", $Save, "--play", "--scripts", "--sound", "--drive", "grant_force_sight,ebon_galaxy")
if ($Size) {
    $launchArgs += @("--size", $Size)
}

Push-Location $Root
try {
    & $Exe @launchArgs
} finally {
    Pop-Location
}
