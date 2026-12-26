<#
.SYNOPSIS
    One-command release builder & GitHub publisher for Project Redemption.
    Bumps VERSION, compiles release binaries with embedded version metadata, packages the clean-room
    Windows x64 bundle (ZIP + SHA256SUMS.txt + release_manifest.json), and publishes to GitHub
    Releases so all existing players auto-update on their next launch.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\publish_release.ps1 -Version 0.9.0-preview.2 -Notes "Telos TSF Exchange Ambush & Auto-Updater"

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\publish_release.ps1 -Version 0.9.0-preview.2 -DryRun
#>
[CmdletBinding()]
param(
    [string]$Version = "",
    [string]$Notes = "",
    [string]$NotesFile = "",
    [switch]$SkipBuild,
    [switch]$DryRun,
    [switch]$NoPush
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

$VersionFile = Join-Path $RepoRoot "VERSION"
if ([string]::IsNullOrWhiteSpace($Version)) {
    if (Test-Path $VersionFile) {
        $Version = (Get-Content -LiteralPath $VersionFile -Raw -Encoding UTF8).Trim()
    } else {
        throw "Specify -Version (e.g. -Version 0.9.0-preview.2)"
    }
}
$Version = $Version.Trim().TrimStart('v', 'V')
if ($Version -notmatch '^\d+\.\d+\.\d+([-.][0-9A-Za-z.]+)?$') {
    throw "Invalid SemVer version string: '$Version' (expected e.g. 0.9.0-preview.2 or 0.9.1)"
}
$Tag = "v$Version"
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

Write-Host "====================================================================" -ForegroundColor Cyan
Write-Host "  Project Redemption Release Publisher ($Tag)" -ForegroundColor Cyan
Write-Host "====================================================================" -ForegroundColor Cyan

# 1. Sync repo-root VERSION so engine/render/build.rs embeds the exact release version
$OldVersion = if (Test-Path $VersionFile) { (Get-Content -LiteralPath $VersionFile -Raw -Encoding UTF8).Trim() } else { "" }
if ($OldVersion -ne $Version) {
    Write-Host "Updating VERSION: $OldVersion -> $Version"
    [System.IO.File]::WriteAllText($VersionFile, "$Version`n", $Utf8NoBom)
}

# 2. Build all 3 release binaries (must run from repo root to pick up rust-toolchain.toml)
if (-not $SkipBuild) {
    Write-Host "Building release binaries (redemption, redemption-cli, redemption-lobby)..."
    $env:REDEMPTION_RELEASE_VERSION = $Version
    cargo build --manifest-path engine\Cargo.toml --release -p tsl-render --bin redemption -p tsl-cli --bin redemption-cli -p tsl-lobby --bin redemption-lobby
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with exit code $LASTEXITCODE"
    }
    foreach ($bin in @("redemption.exe", "redemption-cli.exe", "redemption-lobby.exe")) {
        Copy-Item -Force (Join-Path $RepoRoot "engine\target\release\$bin") (Join-Path $RepoRoot $bin)
    }
}

# 3. Package clean-room portable Windows x64 ZIP + SHA256SUMS.txt + release_manifest.json
Write-Host "Packaging clean-room release archive..."
& (Join-Path $PSScriptRoot "package_release.ps1") -Version $Version
if ($LASTEXITCODE -ne 0) {
    throw "package_release.ps1 failed"
}

$DistDir = Join-Path $RepoRoot "dist"
$ZipPath = Join-Path $DistDir "ProjectRedemption-windows-x64.zip"
$SumsPath = Join-Path $DistDir "SHA256SUMS.txt"
$ManifestPath = Join-Path $DistDir "release_manifest.json"

if ($DryRun) {
    Write-Host ""
    Write-Host "[DryRun] Built and packaged $Tag cleanly in $DistDir. Skipping git tag and GitHub upload." -ForegroundColor Yellow
    exit 0
}

# 4. Publish tag + GitHub Release via gh CLI
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
    throw "GitHub CLI (gh) is required to publish releases. Install from https://cli.github.com"
}

$Branch = (git rev-parse --abbrev-ref HEAD).Trim()
if (-not $NoPush) {
    $DirtyVersion = git status --porcelain VERSION
    if ($DirtyVersion) {
        git add VERSION
        git commit -m "chore(release): bump VERSION to $Version"
    }
    Write-Host "Pushing $Branch and tag $Tag..."
    git tag -f $Tag HEAD
    git push origin $Branch
    git push origin -f "refs/tags/$Tag"
}

$Title = "Project Redemption $Tag (Windows x64)"
$ReleaseExists = $false
$prevEap = $ErrorActionPreference
$ErrorActionPreference = "Continue"
try {
    & gh release view $Tag 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0) { $ReleaseExists = $true }
} finally {
    $ErrorActionPreference = $prevEap
}

if ($ReleaseExists) {
    Write-Host "Updating existing GitHub Release $Tag..."
    gh release upload $Tag $ZipPath $SumsPath $ManifestPath --clobber
    if ($LASTEXITCODE -ne 0) { throw "gh release upload failed" }
    $editArgs = @("release", "edit", $Tag, "--title", $Title, "--latest")
    if (-not [string]::IsNullOrWhiteSpace($NotesFile)) {
        $editArgs += @("--notes-file", $NotesFile)
    } elseif (-not [string]::IsNullOrWhiteSpace($Notes)) {
        $editArgs += @("--notes", $Notes)
    }
    gh @editArgs
    if ($LASTEXITCODE -ne 0) { throw "gh release edit failed" }
} else {
    Write-Host "Creating new GitHub Release $Tag (Latest)..."
    $createArgs = @("release", "create", $Tag, $ZipPath, $SumsPath, $ManifestPath, "--title", $Title, "--latest")
    if (-not [string]::IsNullOrWhiteSpace($NotesFile)) {
        $createArgs += @("--notes-file", $NotesFile)
    } elseif (-not [string]::IsNullOrWhiteSpace($Notes)) {
        $createArgs += @("--notes", $Notes)
    } else {
        $createArgs += @("--generate-notes")
    }
    gh @createArgs
    if ($LASTEXITCODE -ne 0) { throw "gh release create failed" }
}

Write-Host ""
Write-Host "Published $Tag! Existing Project Redemption installs will auto-detect this update on launch." -ForegroundColor Green
