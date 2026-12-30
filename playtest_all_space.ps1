<#
.SYNOPSIS
    Playtest launcher for Project Redemption 3D Space Combat missions, the Pirate Cargo Freighter
    Boarding Module (`--space-board`), and Post-Sortie Questgiver Ending scenes (`--space-quest`).
    By default (`.\playtest_all_space.ps1`), launches all 9 space combat missions back-to-back in
    a single seamless window (`--starfighter all`), carrying credits & upgrades across sorties and
    transitioning automatically into Boarding & Questgiver Debrief scenes on victory!
.EXAMPLE
    .\playtest_all_space.ps1
    .\playtest_all_space.ps1 -Mode menu
    .\playtest_all_space.ps1 -Mode mission -Mission dxun -Cockpit
    .\playtest_all_space.ps1 -Mode board -Mission telos
    .\playtest_all_space.ps1 -Mode quest -Mission unknown
    .\playtest_all_space.ps1 -Size 2560x1440
#>
param(
    [ValidateSet("gauntlet", "menu", "mission", "board", "quest")]
    [string]$Mode = "gauntlet",
    [ValidateSet("telos", "onderon", "peragus", "republic", "dxun", "nar", "hutt", "exchange", "unknown")]
    [string]$Mission = "telos",
    [string]$Size = "1920x1080",
    [switch]$Cockpit
)

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$Exe = Join-Path $Root "redemption.exe"
$ReleaseExe = Join-Path $Root "engine\target\release\redemption.exe"
if (Test-Path $ReleaseExe) {
    if (-not (Test-Path $Exe) -or ((Get-Item $ReleaseExe).LastWriteTime -gt (Get-Item $Exe).LastWriteTime)) {
        try {
            Copy-Item -Force $ReleaseExe $Exe -ErrorAction Stop
        } catch {
            # If root redemption.exe is locked by an open game window, launch release binary directly.
            $Exe = $ReleaseExe
        }
    }
}
$LogDir = Join-Path $Root "logs"
$StartTime = Get-Date
Push-Location $Root

$MissionTable = @(
    @{ Key = "1";  Slug = "telos";    Label = "Telos Exchange Ambush      [Flexible Umbilical -> Iron Ledger Boarding]" },
    @{ Key = "2";  Slug = "onderon";  Label = "Onderon Orbital Blockade   [Orbital Chaos + Capt. Tarkan Vex IFF Jammer]" },
    @{ Key = "3";  Slug = "peragus";  Label = "Peragus Asteroid Debris    [Volatile Fuel Pockets + 3 Salvage Barges]" },
    @{ Key = "4";  Slug = "republic"; Label = "Republic Convoy Escort     [3 Gravity-Well Pylons + Heavy Torpedoes]" },
    @{ Key = "5";  Slug = "dxun";     Label = "Dxun Mandalorian Raid      [Basilisk Drop Floor + Kandosii Ventral Vents]" },
    @{ Key = "6";  Slug = "nar";      Label = "Nar Shaddaa Convoy         [Transponder Scan + IGBC Ledger + Optional Board]" },
    @{ Key = "7";  Slug = "hutt";     Label = "Nal Hutta Yacht Heist      [Sensor Buoys + Belly Vault Clamps + Extraction]" },
    @{ Key = "8";  Slug = "exchange"; Label = "Exchange Shadow Fleet      [3 EMP Cloak Relays + Stygium Stealth + Stasis]" },
    @{ Key = "9";  Slug = "unknown";  Label = "Unknown Regions Vanguard   [4-Phase Centurion: Obelisks/Beam/Drones/Core]" }
)

if ($Mode -eq "menu") {
    Write-Host "========================================================================" -ForegroundColor Cyan
    Write-Host "  PROJECT REDEMPTION -- SPACE COMBAT / BOARDING / QUEST PLAYTEST MENU" -ForegroundColor Cyan
    Write-Host "========================================================================" -ForegroundColor Cyan
    Write-Host "  [0] Full 9-Mission Gauntlet (with Boarding & Questgiver Endings)" -ForegroundColor Green
    Write-Host ""
    Write-Host "  -- Individual Space Combat Missions --" -ForegroundColor Yellow
    foreach ($m in $MissionTable) {
        Write-Host ("  [{0}] {1}" -f $m.Key, $m.Label)
    }
    Write-Host ""
    Write-Host "  -- Jump Directly to Pirate Cargo Freighter Boarding Interior --" -ForegroundColor Magenta
    Write-Host "  [B1] Board IRON LEDGER  (Telos Exchange Ambush -- Capt. Skarrk Vess)"
    Write-Host "  [B2] Board LEDGER-1     (Nar Shaddaa Convoy -- Capt. Vorko Drell)"
    Write-Host "  [B3] Board GILDED TITHE (Nal Hutta Yacht Heist -- Capt. Sssk-Mor)"
    Write-Host ""
    Write-Host "  -- Jump Directly to Post-Sortie Questgiver Ending Scene --" -ForegroundColor Cyan
    Write-Host "  [Q1..Q9] Ending dialogue for Mission 1..9 (e.g. Q1=Telos, Q9=Unknown)"
    Write-Host ""
    $pick = (Read-Host "Select playtest target (default 0)").Trim().ToLowerInvariant()
    if ([string]::IsNullOrWhiteSpace($pick) -or $pick -eq "0") {
        $Mode = "gauntlet"
    } elseif ($pick -eq "b1") {
        $Mode = "board"; $Mission = "telos"
    } elseif ($pick -eq "b2") {
        $Mode = "board"; $Mission = "nar"
    } elseif ($pick -eq "b3") {
        $Mode = "board"; $Mission = "hutt"
    } elseif ($pick -match "^q([1-9])$") {
        $idx = [int]$Matches[1] - 1
        $Mode = "quest"
        $Mission = $MissionTable[$idx].Slug
    } elseif ($pick -match "^([1-9])$") {
        $idx = [int]$Matches[1] - 1
        $Mode = "mission"
        $Mission = $MissionTable[$idx].Slug
    } else {
        Write-Host "Unrecognized choice '$pick' -- defaulting to full 9-mission gauntlet." -ForegroundColor Yellow
        $Mode = "gauntlet"
    }
}

$CliArgs = @("--size", $Size)
if ($Cockpit) {
    $CliArgs += "--cockpit"
}

switch ($Mode) {
    "gauntlet" {
        Write-Host "========================================================================" -ForegroundColor Cyan
        Write-Host "  PROJECT REDEMPTION -- ALL 9 SPACE COMBAT MISSIONS GAUNTLET" -ForegroundColor Cyan
        Write-Host "========================================================================" -ForegroundColor Cyan
        Write-Host "Order: Telos Ambush -> Republic Convoy -> Onderon -> Dxun ->"
        Write-Host "       Nar Shaddaa -> Nal Hutta -> Exchange -> Peragus -> Unknown Regions"
        Write-Host ""
        Write-Host "Post-sortie handoffs:" -ForegroundColor Yellow
        Write-Host "  - Telos/Nar/Hutt Umbilical Dock -> Pirate Cargo Freighter Boarding -> Quest Debrief"
        Write-Host "  - Victory on any mission        -> Mission Questgiver Ending Scene"
        Write-Host "  - Debrief [1-6 / D-Pad+Bumpers] -> Spend earned credits on upgrades (carried!)"
        Write-Host "  - Debrief [Enter / A]           -> Breach / Debrief / Next mission"
        Write-Host "  - Pause   [Q / B]               -> Skip ahead to the next mission"
        Write-Host "  - Tip: Run '.\playtest_all_space.ps1 -Mode menu' for direct jumps!" -ForegroundColor DarkGray
        Write-Host ""
        $CliArgs = @("--starfighter", "all") + $CliArgs
    }
    "mission" {
        Write-Host "Launching Space Combat Mission: $Mission ($Size)..." -ForegroundColor Cyan
        $CliArgs = @("--starfighter", $Mission) + $CliArgs
    }
    "board" {
        Write-Host "Launching Pirate Cargo Freighter Boarding Module ($Mission, $Size)..." -ForegroundColor Magenta
        Write-Host "  [1-0 / SPACE] Pick 2 companions | [WASD] Walk Cockpit | [R] Slice Log | [E] Breach Cargo Bay | [F] Force Sight" -ForegroundColor Yellow
        $CliArgs = @("--space-board", $Mission) + $CliArgs
    }
    "quest" {
        Write-Host "Launching Post-Sortie Questgiver Ending Scene ($Mission, $Size)..." -ForegroundColor Cyan
        Write-Host "  [1-3 / UP-DOWN + ENTER] Choose ending | G0-T0 economy report & epilogue" -ForegroundColor Yellow
        $CliArgs = @("--space-quest", $Mission) + $CliArgs
    }
}

& $Exe @CliArgs
Pop-Location

Write-Host ""
Write-Host "========================================================================" -ForegroundColor Cyan
Write-Host "  PLAYTEST TELEMETRY LOGS RECORDED THIS SESSION" -ForegroundColor Cyan
Write-Host "========================================================================" -ForegroundColor Cyan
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
