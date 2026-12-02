# Developer installation; use build-installer.ps1 for the wizard and uninstaller.
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
Push-Location $project
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'Build failed.' }
} finally { Pop-Location }
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Unfold'
New-Item -ItemType Directory -Path $installDir -Force | Out-Null
$exe = Join-Path $installDir 'unfold.exe'
Copy-Item -LiteralPath (Join-Path $project 'target\release\unfold.exe') -Destination $exe -Force
$register = Start-Process -FilePath $exe -ArgumentList '--register' -WindowStyle Hidden -Wait -PassThru
if ($register.ExitCode -ne 0) { throw 'Could not register Unfold.' }
Write-Output "Installed: $exe"
Write-Output 'Open Unfold to manage preferences and file types. This developer install uses your installed 7-Zip.'
