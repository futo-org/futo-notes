$ErrorActionPreference = "Stop"

Write-Host "=== Installing build dependencies ==="

# Refresh PATH helper
function Refresh-Path {
    $env:PATH = [System.Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [System.Environment]::GetEnvironmentVariable("Path", "User") + ";" + $env:USERPROFILE + "\.cargo\bin"
}

function Get-PythonExe {
    $pyLauncher = Get-Command py -ErrorAction SilentlyContinue
    if ($pyLauncher) {
        $resolved = (& py -3 -c "import sys; print(sys.executable)" 2>$null | Select-Object -First 1)
        if ($LASTEXITCODE -eq 0 -and $resolved -and (Test-Path $resolved.Trim())) {
            return $resolved.Trim()
        }
    }

    $pythonCommand = Get-Command python -ErrorAction SilentlyContinue
    $commandSource = $null
    if ($pythonCommand -and $pythonCommand.Source -notlike "*WindowsApps*") {
        $commandSource = $pythonCommand.Source
    }

    $candidates = @(
        $commandSource,
        (Join-Path $env:LOCALAPPDATA "Programs\Python\Python313\python.exe"),
        (Join-Path $env:LOCALAPPDATA "Programs\Python\Python312\python.exe"),
        (Join-Path $env:LOCALAPPDATA "Programs\Python\Python311\python.exe"),
        "C:\Program Files\Python313\python.exe",
        "C:\Program Files\Python312\python.exe",
        "C:\Program Files\Python311\python.exe"
    ) | Where-Object { $_ }

    foreach ($candidate in ($candidates | Select-Object -Unique)) {
        if (Test-Path $candidate) {
            return $candidate
        }
    }

    return $null
}

# A fresh VM can come up with a winget package index it cannot read: every
# install below then fails with "0x8a15000f : Data required by the source is
# missing" (v2.0.6-3). Rebuild the index first. Neither step may stop the
# script: on a healthy VM they are no-ops, and the installs report for
# themselves. The clock is printed because a wrong clock breaks the index
# download the same way.
Write-Host "VM clock (UTC): $((Get-Date).ToUniversalTime().ToString('o'))"
# v2.0.6-4: the VM came up exactly two hours ahead of real time and winget
# refused its own index. Set the clock from a web server's Date header, which
# needs no time service and works whatever the VM thinks its time zone is.
try {
    $head = Invoke-WebRequest -Uri "https://www.microsoft.com" -Method Head -UseBasicParsing -TimeoutSec 15
    $real = [DateTimeOffset]::Parse($head.Headers["Date"]).UtcDateTime
    $skew = ((Get-Date).ToUniversalTime() - $real).TotalSeconds
    Write-Host "Real time (UTC): $($real.ToString('o')), VM clock is off by $([int]$skew) s"
    if ([Math]::Abs($skew) -gt 900) {
        Set-Date -Date $real.ToLocalTime() | Out-Null
        Write-Host "VM clock set (UTC): $((Get-Date).ToUniversalTime().ToString('o'))"
    }
} catch {
    Write-Host "clock check failed: $_"
}
try {
    winget source reset --force
    winget source update
} catch {
    Write-Host "winget source repair failed: $_"
}

# Python (needed by node-gyp for native modules like better-sqlite3)
$pythonExe = Get-PythonExe
if (-not $pythonExe) {
    Write-Host "Installing Python..."
    winget install --id Python.Python.3.12 --accept-source-agreements --accept-package-agreements -e
    Refresh-Path
    $pythonExe = Get-PythonExe
}
if (-not $pythonExe) {
    throw "Python installation succeeded, but python.exe could not be located"
}
$pythonDir = Split-Path -Parent $pythonExe
Write-Host "Using Python at $pythonExe"
$env:PATH = $pythonDir + ";" + $env:PATH
$env:PYTHON = $pythonExe
$env:npm_config_python = $pythonExe
[System.Environment]::SetEnvironmentVariable("PYTHON", $pythonExe, "User")
[System.Environment]::SetEnvironmentVariable("npm_config_python", $pythonExe, "User")
& $pythonExe --version

# Git
if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    Write-Host "Installing Git..."
    winget install --id Git.Git --accept-source-agreements --accept-package-agreements -e
    Refresh-Path
}
git --version

# fnm, not a Node version: this script is scp'd to the VM alone and runs BEFORE
# the clone, so .nvmrc does not exist yet. win-build.ps1 activates the version
# (and pnpm, via corepack) after the clone.
if (-not (Get-Command fnm -ErrorAction SilentlyContinue)) {
    Write-Host "Installing fnm..."
    winget install --id Schniz.fnm --accept-source-agreements --accept-package-agreements -e
    Refresh-Path
}
if (-not (Get-Command fnm -ErrorAction SilentlyContinue)) {
    throw "fnm installation reported success but fnm is not on PATH. A native command that fails does not throw under PowerShell 5.1, so this check is what makes the install real."
}
fnm --version

# fnm activates by creating a directory symlink, which needs
# SeCreateSymbolicLinkPrivilege — an elevated token or Developer Mode. This SSH
# session is not elevated unless the account is Administrator. Prove it HERE, at
# provisioning, because the same failure inside build:windows is allow_failure on
# merge requests and would only surface at tag time, after windows:sign is skipped
# and release:gate is already blocked.
fnm env --shell powershell | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "fnm is installed but 'fnm env' failed (exit $LASTEXITCODE). fnm needs permission to create a directory symlink: enable Developer Mode on this VM, or grant the build account SeCreateSymbolicLinkPrivilege."
}

# NSIS
if (-not (Get-Command makensis -ErrorAction SilentlyContinue)) {
    Write-Host "Installing NSIS..."
    winget install --id NSIS.NSIS --accept-source-agreements --accept-package-agreements -e
    Refresh-Path
}

# cargo-binstall (for fast binary installs)
if (-not (Get-Command cargo-binstall -ErrorAction SilentlyContinue)) {
    Write-Host "Installing cargo-binstall..."
    # Use the official installer script
    Set-ExecutionPolicy Unrestricted -Scope Process -Force
    Invoke-WebRequest -Uri "https://raw.githubusercontent.com/cargo-bins/cargo-binstall/main/install-from-binstall-release.ps1" -OutFile install-binstall.ps1
    .\install-binstall.ps1
    Remove-Item install-binstall.ps1
    Refresh-Path
}

# tauri-cli, pinned to match .setup-rust in .gitlab-ci.yml
$TauriCliVersion = "2.11.4"
$installed = if (Get-Command cargo-tauri -ErrorAction SilentlyContinue) { (cargo tauri --version) } else { "" }
if ($installed -ne "tauri-cli $TauriCliVersion") {
    Write-Host "Installing tauri-cli $TauriCliVersion..."
    cargo binstall "tauri-cli@$TauriCliVersion" --no-confirm --locked --force
    Refresh-Path
}
# Fail red if the binary on PATH is not the pinned one (a template-baked or
# cached cargo-tauri that shadows the fresh install would otherwise build the
# release with an unpinned CLI).
$final = (cargo tauri --version)
Write-Host $final
if ($final -ne "tauri-cli $TauriCliVersion") {
    throw "tauri-cli on PATH is '$final', expected 'tauri-cli $TauriCliVersion'"
}

Write-Host "=== All dependencies installed ==="
