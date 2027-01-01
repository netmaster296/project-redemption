<#
.SYNOPSIS
    Safe live hot-reload deployer for Project Redemption (Windows PowerShell 5.1 compatible).

.DESCRIPTION
    Deploys a newly built `redemption.exe` onto `-TargetExe` with ZERO force-kills and ZERO
    save corruption:
    - If `redemption.exe` is NOT running at `-TargetExe`: copies `-BuiltExe` -> `-TargetExe`
      and exits 0 without unexpectedly opening a game window.
    - If `redemption.exe` IS running at `-TargetExe`:
      1. Deletes any stale `.pr_hot_reload_ready` and drops `.pr_hot_reload_request` next to
         `-TargetExe`.
      2. Waits up to `-TimeoutSeconds` (default 30 s) for `.pr_hot_reload_ready` AND for every
         matching `redemption.exe` process to exit cleanly (NEVER calls Stop-Process -Force).
      3. If the engine defers (e.g. active dialogue/cutscene/arcade/chargen) or times out,
         removes `.pr_hot_reload_request` and aborts cleanly without touching `-TargetExe` or saves.
      4. Copies `-BuiltExe` -> `-TargetExe` (verified by byte length).
      5. Removes `.pr_hot_reload_ready` and relaunches `$TargetExe` with exact saved-state resume
         arguments (`--save "<save_dir>" --saves "<saves_dir>" ...`) or Main Menu arguments.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\hot_reload_deploy.ps1
    powershell -ExecutionPolicy Bypass -File tools\hot_reload_deploy.ps1 -BuiltExe engine\target\release\redemption.exe -TargetExe C:\Users\Jack\project-redemption\redemption.exe
#>
[CmdletBinding()]
param(
    [string]$BuiltExe = "",
    [string]$TargetExe = "C:\Users\Jack\project-redemption\redemption.exe",
    [int]$TimeoutSeconds = 30
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
if ([string]::IsNullOrWhiteSpace($BuiltExe)) {
    $BuiltExe = Join-Path $RepoRoot "engine\target\release\redemption.exe"
}
if (-not (Test-Path -LiteralPath $BuiltExe -PathType Leaf)) {
    throw "Built executable not found: $BuiltExe"
}
$BuiltExeFull = (Resolve-Path -LiteralPath $BuiltExe).Path

if ([string]::IsNullOrWhiteSpace($TargetExe)) {
    throw "TargetExe must not be empty."
}
$TargetExeFull = [System.IO.Path]::GetFullPath($TargetExe)
$TargetDir = Split-Path -Parent $TargetExeFull
if ([string]::IsNullOrWhiteSpace($TargetDir)) {
    throw "Could not determine target directory for: $TargetExeFull"
}
if (-not (Test-Path -LiteralPath $TargetDir -PathType Container)) {
    New-Item -ItemType Directory -Force -Path $TargetDir | Out-Null
}
if ($TimeoutSeconds -lt 1) {
    $TimeoutSeconds = 1
}

$RequestFile = Join-Path $TargetDir ".pr_hot_reload_request"
$ReadyFile = Join-Path $TargetDir ".pr_hot_reload_ready"
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

function Get-TargetRedemptionProcesses {
    param([string]$ExePath)

    $matched = @()
    $usedCim = $false
    try {
        $procs = Get-CimInstance -ClassName Win32_Process -Filter "Name='redemption.exe'" -ErrorAction Stop
        $usedCim = $true
        foreach ($p in $procs) {
            if ([string]::IsNullOrWhiteSpace($p.ExecutablePath)) {
                $matched += $p
            } elseif ([string]::Equals($p.ExecutablePath, $ExePath, [System.StringComparison]::OrdinalIgnoreCase)) {
                $matched += $p
            }
        }
    } catch {
        $usedCim = $false
    }

    if (-not $usedCim) {
        $fallback = Get-Process -Name "redemption" -ErrorAction SilentlyContinue
        foreach ($p in $fallback) {
            $pPath = $null
            try { $pPath = $p.Path } catch { $pPath = $null }
            if ([string]::IsNullOrWhiteSpace($pPath)) {
                $matched += $p
            } elseif ([string]::Equals($pPath, $ExePath, [System.StringComparison]::OrdinalIgnoreCase)) {
                $matched += $p
            }
        }
    }

    return ,$matched
}

function Read-ReadyReceipt {
    param([string]$Path)

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        return $null
    }
    try {
        $raw = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
        if ([string]::IsNullOrWhiteSpace($raw)) {
            return $null
        }
        return ($raw | ConvertFrom-Json)
    } catch {
        return $null
    }
}

function Copy-BinarySafely {
    param(
        [string]$SourcePath,
        [string]$DestPath
    )

    if ([string]::Equals($SourcePath, $DestPath, [System.StringComparison]::OrdinalIgnoreCase)) {
        Write-Host "hot-reload: BuiltExe and TargetExe are the same path; skipping copy."
        return
    }

    $srcLen = (Get-Item -LiteralPath $SourcePath).Length
    $maxAttempts = 20
    $lastErr = $null
    for ($attempt = 1; $attempt -le $maxAttempts; $attempt++) {
        try {
            Copy-Item -LiteralPath $SourcePath -Destination $DestPath -Force -ErrorAction Stop
            $dstLen = (Get-Item -LiteralPath $DestPath).Length
            if ($dstLen -ne $srcLen) {
                throw "Copied size mismatch: expected $srcLen bytes, got $dstLen bytes"
            }
            return
        } catch {
            $lastErr = $_
            Start-Sleep -Milliseconds 150
        }
    }
    throw "Failed to copy '$SourcePath' -> '$DestPath' after $maxAttempts attempts: $lastErr"
}

function Format-Win32Arg {
    param([string]$Arg)

    if ($null -eq $Arg -or $Arg.Length -eq 0) {
        return '""'
    }
    if ($Arg -notmatch '[\s"]') {
        return $Arg
    }

    $sb = New-Object System.Text.StringBuilder
    [void]$sb.Append('"')
    $bsCount = 0
    for ($i = 0; $i -lt $Arg.Length; $i++) {
        $ch = $Arg[$i]
        if ($ch -eq '\') {
            $bsCount++
        } elseif ($ch -eq '"') {
            [void]$sb.Append('\', ($bsCount * 2 + 1))
            [void]$sb.Append('"')
            $bsCount = 0
        } else {
            if ($bsCount -gt 0) {
                [void]$sb.Append('\', $bsCount)
                $bsCount = 0
            }
            [void]$sb.Append($ch)
        }
    }
    if ($bsCount -gt 0) {
        [void]$sb.Append('\', ($bsCount * 2))
    }
    [void]$sb.Append('"')
    return $sb.ToString()
}

function Remove-IfExists {
    param([string]$Path)

    if (Test-Path -LiteralPath $Path) {
        try {
            Remove-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
        } catch {
        }
    }
}

$running = Get-TargetRedemptionProcesses -ExePath $TargetExeFull

# Case 1: No live redemption.exe running -> copy binary cleanly and do NOT auto-launch.
if ($running.Count -eq 0) {
    Remove-IfExists -Path $RequestFile
    Remove-IfExists -Path $ReadyFile
    Copy-BinarySafely -SourcePath $BuiltExeFull -DestPath $TargetExeFull
    Write-Host "hot-reload: deployed $TargetExeFull (no running instance; not auto-launching)."
    exit 0
}

Write-Host "hot-reload: detected $($running.Count) running redemption.exe process(es) at $TargetExeFull; requesting graceful save and exit..."

# Step 1: Clear any stale ready receipt, then create sentinel request file atomically.
Remove-IfExists -Path $ReadyFile
$reqTmp = "$RequestFile.tmp"
$reqBody = "requested_utc=$([DateTime]::UtcNow.ToString('o'))`npid=$PID`n"
[System.IO.File]::WriteAllText($reqTmp, $reqBody, $Utf8NoBom)
if (Test-Path -LiteralPath $RequestFile) {
    Remove-IfExists -Path $RequestFile
}
Move-Item -LiteralPath $reqTmp -Destination $RequestFile -Force

# Step 2: Wait cleanly up to TimeoutSeconds for ready receipt AND full clean exit (ZERO force kills).
# Once a save/menu ready receipt is observed, grant an extra +15 s teardown grace so slow GPU/audio
# shutdown right near the initial deadline never aborts without relaunching.
$deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
$ready = $null
$readyGraceExtended = $false
$exitedWithoutReady = $false

while ([DateTime]::UtcNow -lt $deadline) {
    if ($null -eq $ready) {
        $parsed = Read-ReadyReceipt -Path $ReadyFile
        if ($null -ne $parsed) {
            if ($parsed.mode -eq "deferred") {
                $reason = "$($parsed.reason)"
                Remove-IfExists -Path $RequestFile
                Remove-IfExists -Path $ReadyFile
                Write-Warning "hot-reload: deferred by running engine ($reason). Binary and saves left untouched."
                exit 2
            }
            if ($parsed.mode -eq "save" -or $parsed.mode -eq "menu") {
                $ready = $parsed
                if (-not $readyGraceExtended) {
                    $readyGraceExtended = $true
                    $graceDeadline = [DateTime]::UtcNow.AddSeconds(15)
                    if ($graceDeadline -gt $deadline) {
                        $deadline = $graceDeadline
                    }
                }
            }
        }
    }

    $stillRunning = Get-TargetRedemptionProcesses -ExePath $TargetExeFull
    if ($stillRunning.Count -eq 0) {
        if ($null -eq $ready) {
            # Brief grace check in case the ready receipt finished renaming right as the process exited.
            Start-Sleep -Milliseconds 300
            $parsed = Read-ReadyReceipt -Path $ReadyFile
            if ($null -ne $parsed -and ($parsed.mode -eq "save" -or $parsed.mode -eq "menu")) {
                $ready = $parsed
            } else {
                $exitedWithoutReady = $true
            }
        }
        break
    }

    Start-Sleep -Milliseconds 200
}

$stillRunning = Get-TargetRedemptionProcesses -ExePath $TargetExeFull
if ($stillRunning.Count -gt 0) {
    # Timeout: NEVER force-kill! Clean up request sentinel and leave binary/saves untouched.
    Remove-IfExists -Path $RequestFile
    Remove-IfExists -Path $ReadyFile
    Write-Warning "hot-reload: timed out after ${TimeoutSeconds}s waiting for redemption.exe to exit cleanly. Aborted without touching binary or saves."
    exit 1
}

# Clean up sentinel files before replacing binary.
Remove-IfExists -Path $RequestFile
Remove-IfExists -Path $ReadyFile

# If the user closed the game manually before the engine emitted a ready receipt, copy without relaunching.
if ($exitedWithoutReady -or $null -eq $ready) {
    Copy-BinarySafely -SourcePath $BuiltExeFull -DestPath $TargetExeFull
    Write-Host "hot-reload: game closed without hot-reload receipt; deployed $TargetExeFull without auto-launching."
    exit 0
}

# Step 3: Deploy the freshly built executable.
Copy-BinarySafely -SourcePath $BuiltExeFull -DestPath $TargetExeFull

# Step 4: Relaunch seamlessly in the exact saved state (or Main Menu state).
$launchArgs = @()
if ($ready.mode -eq "save") {
    $saveDir = "$($ready.save_dir)"
    $savesDir = "$($ready.saves_dir)"
    if ([string]::IsNullOrWhiteSpace($saveDir) -or -not (Test-Path -LiteralPath $saveDir -PathType Container)) {
        throw "hot-reload: saved slot directory missing after save: $saveDir"
    }
    if (-not (Test-Path -LiteralPath (Join-Path $saveDir "SAVEGAME.sav") -PathType Leaf)) {
        throw "hot-reload: SAVEGAME.sav missing in saved slot: $saveDir"
    }
    $launchArgs += "--save"
    $launchArgs += $saveDir
    if (-not [string]::IsNullOrWhiteSpace($savesDir)) {
        $launchArgs += "--saves"
        $launchArgs += $savesDir
    }
    if ($null -ne $ready.extra_args) {
        foreach ($a in @($ready.extra_args)) {
            $launchArgs += "$a"
        }
    }
} elseif ($ready.mode -eq "menu") {
    if ($null -ne $ready.args) {
        foreach ($a in @($ready.args)) {
            $launchArgs += "$a"
        }
    }
} else {
    throw "hot-reload: unexpected ready mode '$($ready.mode)'"
}

if ($launchArgs.Count -gt 0) {
    $quoted = @()
    foreach ($arg in $launchArgs) {
        $quoted += (Format-Win32Arg -Arg $arg)
    }
    $argLine = $quoted -join " "
    $proc = Start-Process -FilePath $TargetExeFull -WorkingDirectory $TargetDir -ArgumentList $argLine -PassThru
    Write-Host "hot-reload: deployed $TargetExeFull and relaunched mode=$($ready.mode) (PID $($proc.Id))."
} else {
    $proc = Start-Process -FilePath $TargetExeFull -WorkingDirectory $TargetDir -PassThru
    Write-Host "hot-reload: deployed $TargetExeFull and relaunched mode=$($ready.mode) (PID $($proc.Id))."
}

exit 0
