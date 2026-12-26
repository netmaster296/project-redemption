<#
.SYNOPSIS
    Launches all 9 Project Redemption 3D Space Combat missions back-to-back in a single seamless
    window (`--starfighter all`), carrying credits & ship upgrades forward across sorties and
    printing a telemetry summary table when finished.
.EXAMPLE
    .\playtest_all_space.ps1
    .\playtest_all_space.ps1 -Size 2560x1440
#>
param(
    [string]$Size = "1920x1080"
)

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$Exe = Join-Path $Root "redemption.exe"
$LogDir = Join-Path $Root "logs"
$StartTime = Get-Date

Write-Host "==================================================================" -ForegroundColor Cyan
Write-Host "  PROJECT REDEMPTION — ALL 9 SPACE COMBAT MISSIONS GAUNTLET" -ForegroundColor Cyan
Write-Host "==================================================================" -ForegroundColor Cyan
Write-Host "Order: Telos Ambush -> Republic Convoy -> Onderon -> Dxun ->"
Write-Host "       Nar Shaddaa -> Nal Hutta -> Exchange -> Peragus -> Unknown Regions"
Write-Host ""
Write-Host "Controls between sorties:" -ForegroundColor Yellow
Write-Host "  - Debrief [1-6 / D-Pad+Bumpers]: Spend earned credits on upgrades (carried forward!)"
Write-Host "  - Debrief [Enter / A]:           Advance straight to the next mission"
Write-Host "  - Pause   [Q / B]:               Skip ahead to the next mission"
Write-Host "  - Window  [X / Alt+F4]:          Exit gauntlet early (logs flush automatically)"
Write-Host ""

& $Exe --starfighter all --size $Size

Write-Host ""
Write-Host "==================================================================" -ForegroundColor Cyan
Write-Host "  PLAYTEST TELEMETRY LOGS RECORDED THIS SESSION" -ForegroundColor Cyan
Write-Host "==================================================================" -ForegroundColor Cyan
if (Test-Path $LogDir) {
    $logs = Get-ChildItem (Join-Path $LogDir "space_*.log") | Where-Object { $_.LastWriteTime -ge $StartTime } | Sort-Object LastWriteTime
    if (-not $logs) {
        Write-Host "No new logs found in $LogDir."
    } else {
        foreach ($l in $logs) {
            $fin = Select-String -Path $l.FullName -Pattern "\[(FINISH|EXIT)\]" | Select-Object -Last 1
            $summary = if ($fin) { $fin.Line } else { "(no exit line)" }
            Write-Host ("{0,-44} {1}" -f $l.Name, $summary) -ForegroundColor Green
        }
    }
}
