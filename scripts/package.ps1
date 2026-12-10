# Builds the release DLL and packs it with the player README and license into
# target\package\er-key-tracker-<version>.zip. Used by CI and for local builds.
#   powershell -File scripts\package.ps1 [-NoBuild]
param([switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $version) { throw 'version not found in Cargo.toml' }

if (-not $NoBuild) {
    cargo build --release -p er-key-tracker
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
}

$name = "er-key-tracker-$version"
$stage = Join-Path $root "target\package\$name"
$zip = Join-Path $root "target\package\$name.zip"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
if (Test-Path $zip) { Remove-Item -Force $zip }
New-Item -ItemType Directory -Force $stage | Out-Null

Copy-Item target\release\er_key_tracker.dll $stage
Copy-Item dist\README.txt $stage
Copy-Item LICENSE (Join-Path $stage 'LICENSE.txt')

Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
Write-Output "version=$version"
Write-Output "zip=$zip"
# In GitHub Actions, hand both to later steps.
if ($env:GITHUB_OUTPUT) {
    "version=$version" | Out-File -Append -Encoding utf8 $env:GITHUB_OUTPUT
    "zip=$zip" | Out-File -Append -Encoding utf8 $env:GITHUB_OUTPUT
}
