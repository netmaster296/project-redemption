#!/usr/bin/env pwsh
<#
.SYNOPSIS
  Package Project Redemption for Xbox Series X|S Dev Mode (DirectX 12 + Controller Support).
.DESCRIPTION
  Builds release `redemption.exe` (wgpu DX12 + gilrs gamepad), stages the MSIX layout with
  `AppxManifest.xml`, clean-room `pack/` overrides, and Sacred Heart tile icons (zero
  copyrighted KOTOR II / SWG data!), and runs `MakeAppx.exe` when the Windows 10/11 SDK is present.
#>
param(
    [string]$OutDir = (Join-Path $PSScriptRoot "dist")
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$EngineDir = Join-Path $RepoRoot "engine"
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $EngineDir "target" }

Write-Host "1/3 Building release redemption.exe (wgpu DX12 + Xbox Gamepad)..."
Push-Location $EngineDir
try {
    cargo build --release -p tsl-render --bin redemption
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}

$StageDir = Join-Path $OutDir "msix_stage"
$AssetsDir = Join-Path $StageDir "Assets"
New-Item -ItemType Directory -Force -Path $StageDir, $AssetsDir | Out-Null

Write-Host "2/3 Staging clean-room Xbox Dev Mode MSIX payload..."
Copy-Item -Force (Join-Path $TargetDir "release\redemption.exe") (Join-Path $StageDir "redemption.exe")
Copy-Item -Force (Join-Path $PSScriptRoot "AppxManifest.xml") (Join-Path $StageDir "AppxManifest.xml")

# Copy clean-room expansion pack if present (never includes retail KOTOR II files!)
$PackSrc = Join-Path $TargetDir "release\pack"
if (Test-Path $PackSrc) {
    Copy-Item -Recurse -Force $PackSrc (Join-Path $StageDir "pack")
}

# Stage Sacred Heart PNG tiles if icon asset exists in repo
$IconCandidates = @(
    (Join-Path $RepoRoot "engine\render\assets\sacred_heart_icon.png"),
    (Join-Path $RepoRoot "docs\assets\sacred_heart_icon.png")
)
$FoundIcon = $IconCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($FoundIcon) {
    foreach ($tile in @("StoreLogo.png","Square44x44Logo.png","Square150x150Logo.png","Wide310x150Logo.png","SplashScreen.png")) {
        Copy-Item -Force $FoundIcon (Join-Path $AssetsDir $tile)
    }
}

Write-Host "3/3 Locating Windows SDK MakeAppx.exe..."
$MakeAppx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Recurse -Filter "MakeAppx.exe" -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match "\\x64\\" } |
    Sort-Object FullName -Descending |
    Select-Object -First 1

if ($MakeAppx) {
    $MsixOut = Join-Path $OutDir "ProjectRedemption_XboxDevMode_x64.msix"
    & $MakeAppx.FullName pack /d $StageDir /p $MsixOut /o
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Write-Host "Packaged MSIX ready for Xbox Device Portal (https://<xbox-ip>:11443): $MsixOut"
} else {
    Write-Host "Staged cleanly at $StageDir."
    Write-Host "Install Windows 10/11 SDK to build the .msix container via MakeAppx.exe, then upload via Xbox Device Portal."
}
