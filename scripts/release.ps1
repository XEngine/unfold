param([Parameter(Mandatory=$true)][string]$Version)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Use a stable major.minor.patch version, for example 0.6.1.' }
$project = Split-Path $PSScriptRoot -Parent
Push-Location $project
try {
    $changes = git status --porcelain
    if ($LASTEXITCODE -ne 0 -or $changes) { throw 'Commit or stash existing changes before preparing a release.' }
    $oldVersion = [regex]::Match([IO.File]::ReadAllText((Join-Path $project 'Cargo.toml')), '(?m)^version = "([^"]+)"').Groups[1].Value
    if ([version]$Version -le [version]$oldVersion) { throw "The new version must be higher than $oldVersion." }
    $existingTag = git tag --list "v$Version"
    if ($existingTag) { throw "Tag v$Version already exists." }
    $utf8 = [Text.UTF8Encoding]::new($false)
    foreach ($file in @('Cargo.toml','shell-extension/Cargo.toml','shell-extension/AppxManifest.xml','installer/unfold.iss','README.md')) {
        $path = Join-Path $project $file
        $text = [IO.File]::ReadAllText($path)
        switch ($file) {
            { $_ -in 'Cargo.toml','shell-extension/Cargo.toml' } {
                $text = [regex]::Replace($text, '(?m)^version = "[^"]+"', ('version = "' + $Version + '"'))
            }
            'shell-extension/AppxManifest.xml' { $text = $text.Replace(('Version="' + $oldVersion + '.0"'), ('Version="' + $Version + '.0"')) }
            'installer/unfold.iss' { $text = $text.Replace(('#define AppVersion "' + $oldVersion + '"'), ('#define AppVersion "' + $Version + '"')) }
            'README.md' {
                $text = $text.Replace("Unfold-Setup-$oldVersion-x64", "Unfold-Setup-$Version-x64")
                $parsedVersion = [version]$Version
                $nextExample = '{0}.{1}.{2}' -f $parsedVersion.Major, $parsedVersion.Minor, ($parsedVersion.Build + 1)
                $text = [regex]::Replace($text, '(release\.ps1 -Version )\d+\.\d+\.\d+', ('${1}' + $nextExample))
            }
        }
        [IO.File]::WriteAllText($path,$text,$utf8)
    }
    cargo check --workspace
    if ($LASTEXITCODE -ne 0) { throw 'Version update failed validation; no commit or tag was created.' }
    git add -- Cargo.toml Cargo.lock shell-extension/Cargo.toml shell-extension/AppxManifest.xml installer/unfold.iss README.md
    if ($LASTEXITCODE -ne 0) { throw 'Could not stage version changes.' }
    git commit -m "Release Unfold $Version"
    if ($LASTEXITCODE -ne 0) { throw 'Release commit failed.' }
    git tag -a "v$Version" -m "Unfold $Version"
    if ($LASTEXITCODE -ne 0) { throw 'Release tag failed.' }
    git push origin HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Commit push failed.' }
    git push origin "v$Version"
    if ($LASTEXITCODE -ne 0) { throw 'Release tag push failed.' }
    Write-Output "Pushed v$Version. Windows build compiles once; the publisher waits for and reuses its installer."
} finally { Pop-Location }
