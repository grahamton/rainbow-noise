# Builds the release app and its installer: .\package.ps1
# Needs cargo-packager (cargo install cargo-packager --locked), which downloads
# NSIS the first time. The installer lands in target\installer.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

if (-not (Get-Command cargo-packager -ErrorAction SilentlyContinue)) {
    throw 'cargo-packager is not installed: cargo install cargo-packager --locked'
}

# A release build of gpui needs the Windows SDK's resource compiler.
if (-not $env:RC) {
    $env:RC = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\rc.exe" |
        Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName
}

cargo build --release -p rainbow-noise-app --bin rainbow-noise-app
if ($LASTEXITCODE) { throw 'the release build failed' }

cargo packager --release -p rainbow-noise-app
if ($LASTEXITCODE) { throw 'cargo-packager failed' }
