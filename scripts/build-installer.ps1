<#
Builds the release binary, the portable exe and the Inno Setup installer into dist\.
  scripts\build-installer.ps1 [-Version 0.1.0]
#>
param(
    [string]$Version = ''
)

$ErrorActionPreference = 'Stop'
$Repo = (Resolve-Path "$PSScriptRoot\..").Path
Set-Location $Repo

if (-not $Version) {
    $match = Select-String -Path (Join-Path $Repo 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $match) { throw 'Version not found in Cargo.toml' }
    $Version = $match.Matches[0].Groups[1].Value
}

& cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }

$dist = Join-Path $Repo 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$portable = Join-Path $dist 'airplay-receiver-portable.exe'
Copy-Item (Join-Path $Repo 'target\release\airplay-receiver.exe') $portable -Force

$iscc = Get-Command ISCC.exe -ErrorAction SilentlyContinue | ForEach-Object { $_.Source }
if (-not $iscc) {
    foreach ($dir in @(${env:ProgramFiles(x86)}, $env:ProgramFiles, "$env:LOCALAPPDATA\Programs")) {
        if (-not $dir) { continue }
        $candidate = Join-Path $dir 'Inno Setup 6\ISCC.exe'
        if (Test-Path $candidate) { $iscc = $candidate; break }
    }
}
if (-not $iscc) {
    throw 'ISCC.exe not found (install Inno Setup 6: winget install JRSoftware.InnoSetup)'
}

$outputName = 'airplay-receiver-setup'
& $iscc "/DAppVersion=$Version" "/DOutputName=$outputName" "/O$dist" (Join-Path $Repo 'installer\airplay-receiver.iss')
if ($LASTEXITCODE -ne 0) { throw "ISCC failed (exit $LASTEXITCODE)" }

$setup = Join-Path $dist "$outputName.exe"
if (-not (Test-Path $setup)) { throw "Setup not produced: $setup" }
"{0}  ({1:N1} MB)" -f $setup, ((Get-Item $setup).Length / 1MB)
"{0}  ({1:N1} MB)" -f $portable, ((Get-Item $portable).Length / 1MB)
