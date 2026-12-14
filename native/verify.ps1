# Unattended audio checks. Usage: .\verify.ps1 [minutes of playback] [hours to render] [-NoLoad]
# -NoLoad leaves the processor alone, for a quiet overnight run.
param(
    [double]$Minutes = 10,
    [double]$Hours = 30,
    [switch]$NoLoad
)

if ($Minutes -gt 0 -and (Get-Process rainbow-noise-app -ErrorAction SilentlyContinue)) {
    Write-Host 'Quit Rainbow Noise first (tray icon, Quit): its sound would spoil the check.'
    exit 2
}

# Release builds need the Windows SDK resource compiler, which is not on the path.
if (-not $env:RC) {
    $rc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe" -ErrorAction SilentlyContinue |
        Sort-Object FullName | Select-Object -Last 1
    if ($rc) { $env:RC = $rc.FullName }
}

Push-Location $PSScriptRoot
try {
    cargo run --release --quiet -p rainbow-noise-app --example verify -- $Minutes $Hours ([int](-not $NoLoad))
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}
