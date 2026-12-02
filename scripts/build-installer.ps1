param(
    [string]$SevenZipDirectory = "$env:ProgramFiles\7-Zip",
    [string]$InnoCompiler = ''
)
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
if (-not $InnoCompiler) {
    $candidates = @(
        (Join-Path $project 'target\tools\inno\ISCC.exe'),
        "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 7\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    )
    $InnoCompiler = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $InnoCompiler) {
        $command = Get-Command ISCC -ErrorAction SilentlyContinue
        if ($command) { $InnoCompiler = $command.Source }
    }
}
if (-not $InnoCompiler -or -not (Test-Path -LiteralPath $InnoCompiler)) {
    throw 'Install Inno Setup from https://jrsoftware.org/ or pass -InnoCompiler with the path to ISCC.exe.'
}
$engine = Join-Path $project 'target\package\engine'
New-Item -ItemType Directory -Path $engine -Force | Out-Null
foreach ($file in @('7z.exe', '7z.dll', 'License.txt')) {
    $source = Join-Path $SevenZipDirectory $file
    if (-not (Test-Path -LiteralPath $source)) { throw "Missing 7-Zip package file: $source" }
    Copy-Item -LiteralPath $source -Destination (Join-Path $engine $file) -Force
}
Push-Location $project
try {
    cargo build --release --workspace --locked
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    $versionLine = Get-Content Cargo.toml | Where-Object { $_ -match '^version = "([^"]+)"' } | Select-Object -First 1
    $version = [regex]::Match($versionLine, '"([^"]+)"').Groups[1].Value
    $identity = Join-Path $project 'target\package\shell-identity'
    New-Item -ItemType Directory -Path (Join-Path $identity 'Assets') -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $project 'shell-extension\AppxManifest.xml') -Destination (Join-Path $identity 'AppxManifest.xml') -Force
    $manifest = [xml](Get-Content -LiteralPath (Join-Path $identity 'AppxManifest.xml') -Raw)
    $manifest.Package.Identity.Version = "$version.0"
    $manifest.Save((Join-Path $identity 'AppxManifest.xml'))
    Copy-Item -LiteralPath (Join-Path $project 'assets\unfold.png') -Destination (Join-Path $identity 'Assets\logo.png') -Force
    & $InnoCompiler ("/DAppVersion=$version") (Join-Path $project 'installer\unfold.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Installer build failed.' }
    Write-Output (Join-Path $project "dist\Unfold-Setup-$version-x64.exe")
} finally { Pop-Location }
