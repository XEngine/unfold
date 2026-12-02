param(
    [Parameter(Mandatory=$true)][string]$Repository,
    [Parameter(Mandatory=$true)][string]$Tag,
    [string]$OutputFile = $env:GITHUB_OUTPUT,
    [int]$TimeoutMinutes = 30
)
$ErrorActionPreference = 'Stop'
if ($Repository -notmatch '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$' -or $Tag -notmatch '^v\d+\.\d+\.\d+$') { throw 'Use owner/repository and a stable v<version> tag.' }
function Read-GitHub([string]$Endpoint) {
    $json = gh api $Endpoint
    if ($LASTEXITCODE -ne 0) { throw "GitHub API request failed: $Endpoint" }
    return ($json | ConvertFrom-Json)
}
# Resolve annotated/lightweight tags to their actual commit, not a branch head.
$commit = (Read-GitHub "repos/$Repository/commits/$Tag").sha
$cargo = Read-GitHub "repos/$Repository/contents/Cargo.toml?ref=$commit"
$text = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($cargo.content))
$version = [regex]::Match($text, '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
if (-not $version -or $Tag -ne "v$version") { throw "Tag $Tag does not match the tagged Cargo version $version." }
$artifactName = "Unfold-$version-windows-x64"
$started = [DateTime]::UtcNow
$deadline = $started.AddMinutes($TimeoutMinutes)
do {
    $response = Read-GitHub "repos/$Repository/actions/workflows/windows.yml/runs?head_sha=$commit&per_page=100"
    # Never promote a PR build. Only a push/manual build in this repository may
    # supply the installer, and its SHA must exactly match the release's tag.
    $source = $response.workflow_runs | Where-Object {
        $_.head_sha -eq $commit -and $_.event -in @('push','workflow_dispatch') -and
        $_.head_repository.full_name -eq $Repository
    } | Sort-Object id -Descending | Select-Object -First 1
    if ($source -and $source.status -eq 'completed') {
        if ($source.conclusion -ne 'success') { throw "The build for $commit ended with $($source.conclusion). Fix/rerun that build before releasing." }
        $artifacts = Read-GitHub "repos/$Repository/actions/runs/$($source.id)/artifacts?per_page=100"
        $artifact = $artifacts.artifacts | Where-Object { $_.name -eq $artifactName -and -not $_.expired } | Select-Object -First 1
        if (-not $artifact) { throw "Installer artifact missing or expired. Run Windows build manually at $Tag, then retry publishing." }
        $values = @("run_id=$($source.id)", "artifact_id=$($artifact.id)", "version=$version", "commit=$commit")
        if ($OutputFile) { $values | Add-Content -LiteralPath $OutputFile -Encoding utf8 }
        Write-Output "Reusing installer built for $commit by $($source.html_url)"
        return
    }
    if (-not $source -and [DateTime]::UtcNow -gt $started.AddMinutes(2)) {
        throw "No branch build exists for $commit. Push the commit to a branch or run Windows build manually at $Tag, then retry publishing."
    }
    Write-Output "Waiting for the existing Windows build for $commit..."
    Start-Sleep -Seconds 15
} while ([DateTime]::UtcNow -lt $deadline)
throw 'Timed out waiting for the existing build. No duplicate build was started.'
