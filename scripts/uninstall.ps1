$ErrorActionPreference = 'Stop'
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Unfold'
$uninstaller = Join-Path $installDir 'unins000.exe'
if (Test-Path -LiteralPath $uninstaller) {
    Start-Process -FilePath $uninstaller -Wait
    return
}
$exe = Join-Path $installDir 'unfold.exe'
if (Test-Path -LiteralPath $exe) {
    $unregister = Start-Process -FilePath $exe -ArgumentList '--unregister' -WindowStyle Hidden -Wait -PassThru
    if ($unregister.ExitCode -ne 0) { throw 'Could not remove Unfold registrations.' }
    Remove-Item -LiteralPath $exe
}
Write-Output 'Developer installation removed. Saved preferences are kept.'
