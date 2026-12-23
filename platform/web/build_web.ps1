#!/usr/bin/env pwsh
<#
.SYNOPSIS
  Build Project Redemption's WebAssembly (`wasm32-unknown-unknown`) clean-room core
  and stage `tsl_web.wasm` alongside `platform/web/index.html` for local WebGPU serving.
#>
$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$EngineDir = Join-Path $RepoRoot "engine"

Write-Host "Building tsl-web for wasm32-unknown-unknown..."
Push-Location $EngineDir
try {
    cargo build --release --target wasm32-unknown-unknown -p tsl-web
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}

$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $EngineDir "target" }
$WasmSrc = Join-Path $TargetDir "wasm32-unknown-unknown\release\tsl_web.wasm"
$WasmDst = Join-Path $PSScriptRoot "tsl_web.wasm"
Copy-Item -Force $WasmSrc $WasmDst
$kb = [math]::Round((Get-Item $WasmDst).Length / 1KB, 1)
Write-Host "Staged $WasmDst ($kb KB). Serve platform/web via any local HTTP server (e.g. python -m http.server 8080)."
