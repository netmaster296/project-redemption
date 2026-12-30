<#
.SYNOPSIS
    Packages a clean-room, ready-to-run Windows x64 release archive of Project Redemption
    (`ProjectRedemption-windows-x64.zip` + `SHA256SUMS.txt`) functionally identical to
    compiling from source.

.DESCRIPTION
    Collects `redemption.exe`, `redemption-cli.exe`, `redemption-lobby.exe`, the clean-room
    `pack/` overlay directory, license/legal docs, and a quickstart guide into a portable ZIP.
    Explicitly verifies that ZERO retail KOTOR II files (`.bif`, `.rim`, `.erf`, `.key`,
    `.tlk`, `.bik`, `.tpc`) enter the archive.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\package_release.ps1 -ReleaseDir engine\target\release -OutDir dist
#>
[CmdletBinding()]
param(
    [string]$ReleaseDir = "",
    [string]$PackDir = "",
    [string]$SpaceShipsDir = "",
    [switch]$SkipSpaceShips,
    [string]$OutDir = "",
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
if ([string]::IsNullOrWhiteSpace($Version)) {
    $VersionFile = Join-Path $RepoRoot "VERSION"
    if (Test-Path $VersionFile) {
        $Version = (Get-Content -LiteralPath $VersionFile -Raw -Encoding UTF8).Trim()
    }
    if ([string]::IsNullOrWhiteSpace($Version)) {
        $Version = "0.9.0-preview.1"
    }
}
$Version = $Version.Trim().TrimStart('v', 'V')
$TagName = "v$Version"
if ([string]::IsNullOrWhiteSpace($ReleaseDir)) {
    $ReleaseDir = Join-Path $RepoRoot "engine\target\release"
}
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $RepoRoot "dist"
}

$ReleaseDir = (Resolve-Path $ReleaseDir).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path

$RequiredBins = @("redemption.exe", "redemption-cli.exe", "redemption-lobby.exe")
foreach ($b in $RequiredBins) {
    $p = Join-Path $ReleaseDir $b
    if (-not (Test-Path $p)) {
        throw "Missing compiled binary: $p (run cargo build --release first)"
    }
}

if ([string]::IsNullOrWhiteSpace($PackDir)) {
    $CanonicalPack = Join-Path $RepoRoot "pack"
    if (Test-Path (Join-Path $CanonicalPack "redeemed_anim.toml")) {
        $PackDir = $CanonicalPack
    } else {
        $PackDir = Join-Path $ReleaseDir "pack"
    }
}
$PackSrc = (Resolve-Path $PackDir).Path
if (-not (Test-Path (Join-Path $PackSrc "redeemed_anim.toml"))) {
    throw "Missing clean-room pack manifest at: $PackSrc\redeemed_anim.toml"
}

# Clean-room guard: reject any retail KOTOR II archive/asset/binary extensions inside pack/
$ForbiddenExts = @(
    ".key", ".bif", ".rim", ".erf", ".mod", ".tlk", ".bik", ".tpc",
    ".tga", ".dds", ".txi", ".2da", ".ssf",
    ".utc", ".utp", ".utd", ".uti", ".utm", ".uts", ".utt", ".utw",
    ".are", ".git", ".ifo", ".pth", ".vis", ".lyt", ".wok", ".pwk", ".dwk",
    ".dlg", ".ncs", ".exe", ".dll"
)
$BadFiles = Get-ChildItem -Path $PackSrc -Recurse -File | Where-Object {
    $ForbiddenExts -contains $_.Extension.ToLowerInvariant()
}
if ($BadFiles) {
    $list = ($BadFiles | Select-Object -ExpandProperty FullName) -join "`n  "
    throw "Clean-room audit FAILED -- forbidden retail file extensions found in pack/:`n  $list"
}

$StageRoot = Join-Path $OutDir "stage_win_x64"
$BundleDir = Join-Path $StageRoot "ProjectRedemption"
if (Test-Path $StageRoot) { Remove-Item -Recurse -Force $StageRoot }
New-Item -ItemType Directory -Force -Path $BundleDir | Out-Null

# 1. Copy compiled release executables
foreach ($b in $RequiredBins) {
    Copy-Item -Path (Join-Path $ReleaseDir $b) -Destination (Join-Path $BundleDir $b) -Force
}

# 2. Copy clean-room pack/ directory beside redemption.exe
Copy-Item -Path $PackSrc -Destination (Join-Path $BundleDir "pack") -Recurse -Force

# 2b. Copy clean-room procedural starship GLBs (assets/space_ships/) if present and not skipped
if (-not $SkipSpaceShips) {
    if ([string]::IsNullOrWhiteSpace($SpaceShipsDir)) {
        $SpaceShipsDir = Join-Path $RepoRoot "assets\space_ships"
    }
    if (Test-Path $SpaceShipsDir) {
        $ShipDest = Join-Path $BundleDir "assets\space_ships"
        New-Item -ItemType Directory -Force -Path $ShipDest | Out-Null
        Get-ChildItem -Path $SpaceShipsDir -File -Filter "*.glb" | ForEach-Object {
            Copy-Item -Path $_.FullName -Destination (Join-Path $ShipDest $_.Name) -Force
        }
    }
}

# 3. Copy repository legal & license files
foreach ($doc in @("LICENSE", "LEGAL.md", "CREDITS.md")) {
    $dp = Join-Path $RepoRoot $doc
    if (Test-Path $dp) {
        Copy-Item -Path $dp -Destination (Join-Path $BundleDir $doc) -Force
    }
}

# 4. Write Quickstart instructions (single-quoted here-string so backticks are preserved verbatim!)
$GitRev = "unknown"
try { $GitRev = (git -C $RepoRoot rev-parse --short HEAD).Trim() } catch {}

$Quickstart = @'
====================================================================
  Project Redemption (__VERSION__ | commit __GITREV__) -- Windows x64
====================================================================

This portable bundle is compiled directly from the source-available,
strong-copyleft Project Redemption repository (`PR-SCL v1.0`) and is
functionally identical to compiling from source.

NO COPYRIGHTED GAME ASSETS ARE INCLUDED.
You must own a lawful copy of Star Wars: Knights of the Old Republic II
-- The Sith Lords (Steam, GOG, or retail disc).

HOW TO PLAY (2 STEPS)
---------------------
1. Keep `redemption.exe` and the `pack\` folder together in the same
   extracted directory.
2. Double-click `redemption.exe`.
   - It automatically finds your Steam, GOG, or retail KOTOR II install
     across all local drives in < 1 ms and boots straight to the Main
     Menu in under 2 seconds (reads data files IN PLACE without
     modifying your game folder).
   - If your KOTOR II copy is in a custom folder, a native Windows
     folder picker automatically opens once so you can pick your KOTOR II
     folder (containing `chitin.key`), and remembers it for future runs!
   - Saves and settings are stored separately in:
       %LOCALAPPDATA%\ProjectRedemption\
   - Want to replay the LucasArts/Obsidian intro videos? Run with
     `redemption.exe --gui mainmenu --sound --intro` or click Movies!

CONTROLS & FEATURES
-------------------
- Classic vs. Redeemed Combat:
    Press F7 anytime during play (or open Options -> Mods -> Redeemed Combat).
- Automatic Updates:
    Checks GitHub Releases in the background on startup (toggleable in
    Options -> Mods -> Auto-Updates) and prompts to download, verify
    (SHA-256), install, and restart whenever a new version is published.
    CLI shortcuts: `redemption.exe --check-update` / `redemption.exe --update`.
- Co-op Multiplayer:
    Select Co-op from the Main Menu to host a session (optional password +
    public/LAN server browser with hot-join) or join a friend.
- Swoop Racing (1-Lap Timed Podracer Circuit):
    Visit any planetary swoop track (Telos 211tel, Nar Shaddaa 371nar,
    Onderon 510ond) on foot to talk to the alien pit crew and mechanics,
    upgrade your Ebon Hawk swoop bike, and launch into the track:
      W / RT         Throttle       | A/D / Stick   Steer
      E / RB / LMB   Shift Up (1-5) | Space / A     Repulsor Jump
      Shift / LT     Banked Drift   | F / X / RMB   Plasma Boost
- Included Companion Tools:
    redemption-cli.exe    -- Verify KOTOR II data files, saves & archives
    redemption-lobby.exe  -- Optional self-hostable co-op lobby directory

WINDOWS SMARTSCREEN NOTE
------------------------
Because `redemption.exe` is an independent solo-developer build without a
paid Windows EV/OV code-signing certificate yet, Windows Defender
SmartScreen may display "Windows protected your PC" on first run.
Verify the download hash against `SHA256SUMS.txt` using:
  Get-FileHash .\ProjectRedemption-windows-x64.zip -Algorithm SHA256
then click "More info" -> "Run anyway" (or build directly from source).

FOUND A BUG? / PLAYTESTING
--------------------------
Report bugs, crashes, or mod compatibility notes (include your OS, GPU,
KOTOR II storefront, and any log file in logs\):
  Discord:     https://discord.gg/hET7ZSBZgY
  Issues:      https://github.com/netmaster296/project-redemption/issues
  Discussions: https://github.com/netmaster296/project-redemption/discussions

SOURCE CODE & LICENSE
---------------------
https://github.com/netmaster296/project-redemption
Licensed under PR-SCL v1.0 or later (see LICENSE and LEGAL.md).
'@.Replace('__VERSION__', $Version).Replace('__GITREV__', $GitRev)

# Guard against stray control characters or corrupted executable name in README_QUICKSTART.txt
if ($Quickstart -notmatch 'redemption\.exe' -or $Quickstart -match "[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]" -or $Quickstart -match "\r(?!\n)") {
    throw "Generated README_QUICKSTART.txt failed text integrity validation"
}

$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText((Join-Path $BundleDir "README_QUICKSTART.txt"), $Quickstart, $Utf8NoBom)

function Get-Sha256Hex([string]$FilePath) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $stream = [System.IO.File]::OpenRead($FilePath)
    try {
        $bytes = $sha.ComputeHash($stream)
        return ([System.BitConverter]::ToString($bytes).Replace("-", "").ToLowerInvariant())
    } finally {
        $stream.Dispose()
        $sha.Dispose()
    }
}

# 4b. Write release_info.json receipt inside the portable bundle for the built-in auto-updater
$ExeHash = Get-Sha256Hex (Join-Path $BundleDir "redemption.exe")
$ReleaseInfo = [ordered]@{
    version    = $Version
    tag        = $TagName
    commit     = $GitRev
    exe_sha256 = $ExeHash
}
[System.IO.File]::WriteAllText(
    (Join-Path $BundleDir "release_info.json"),
    (($ReleaseInfo | ConvertTo-Json -Depth 4) + "`n"),
    $Utf8NoBom
)

# 5. Create ZIP archive using .NET ZipFile (files right at the ZIP root so Windows "Extract All"
#    places redemption.exe immediately in the extracted folder without double-nesting!)
$ZipPath = Join-Path $OutDir "ProjectRedemption-windows-x64.zip"
if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $BundleDir,
    $ZipPath,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $false
)

# Clean up staging directory after zipping
if (Test-Path $StageRoot) { Remove-Item -Recurse -Force $StageRoot }

# 6. Generate SHA256SUMS.txt (exact standard single-line format for zip verification)
$Hash = Get-Sha256Hex $ZipPath
$SumsLine = "$Hash  ProjectRedemption-windows-x64.zip`n"
$SumsPath = Join-Path $OutDir "SHA256SUMS.txt"
[System.IO.File]::WriteAllText($SumsPath, $SumsLine, $Utf8NoBom)

# 7. Generate release_manifest.json alongside the ZIP for same-tag hotfix & integrity verification
$ZipBytes = (Get-Item $ZipPath).Length
$ManifestObj = [ordered]@{
    version    = $Version
    tag        = $TagName
    commit     = $GitRev
    asset      = "ProjectRedemption-windows-x64.zip"
    zip_sha256 = $Hash
    exe_sha256 = $ExeHash
    zip_size   = $ZipBytes
}
$ManifestPath = Join-Path $OutDir "release_manifest.json"
[System.IO.File]::WriteAllText(
    $ManifestPath,
    (($ManifestObj | ConvertTo-Json -Depth 4) + "`n"),
    $Utf8NoBom
)

$ZipSizeMB = [math]::Round($ZipBytes / 1MB, 2)
Write-Host "Packaged:  $ZipPath ($ZipSizeMB MB)"
Write-Host "Version:   $Version ($TagName | $GitRev)"
Write-Host "SHA-256:   $Hash"
Write-Host "Checksums: $SumsPath"
Write-Host "Manifest:  $ManifestPath"
