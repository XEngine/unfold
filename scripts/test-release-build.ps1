$ErrorActionPreference = 'Stop'
$resolver = Join-Path $PSScriptRoot 'find-release-build.ps1'
$output = [IO.Path]::GetTempFileName()
$global:unfoldReleaseTestScenario = 'valid'
$global:unfoldReleaseTestPolls = 0
$commit = 'a' * 40
function gh([string]$Command, [string]$Endpoint) {
    $global:LASTEXITCODE = 0
    if ($Command -ne 'api') { throw 'The resolver tried a mutation command.' }
    if ($Endpoint -match '/commits/') { return (@{sha=$commit} | ConvertTo-Json) }
    if ($Endpoint -match '/contents/Cargo.toml') {
        return (@{content=[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes("[package]`nversion = `"1.2.3`"`n"))} | ConvertTo-Json)
    }
    if ($Endpoint -match '/workflows/windows.yml/runs') {
        $global:unfoldReleaseTestPolls++
        $runs = @(
            @{id=100;head_sha=$commit;event='push';head_repository=@{full_name='XEngine/unfold'};status='completed';conclusion='success';html_url='https://github.com/XEngine/unfold/actions/runs/100'},
            @{id=900;head_sha=$commit;event='pull_request';head_repository=@{full_name='XEngine/unfold'};status='completed';conclusion='success'},
            @{id=901;head_sha=('b'*40);event='push';head_repository=@{full_name='XEngine/unfold'};status='completed';conclusion='success'},
            @{id=902;head_sha=$commit;event='push';head_repository=@{full_name='other/fork'};status='completed';conclusion='success'}
        )
        if ($global:unfoldReleaseTestScenario -eq 'failed') { $runs[0].conclusion = 'failure' }
        if ($global:unfoldReleaseTestScenario -eq 'waiting' -and $global:unfoldReleaseTestPolls -eq 1) { $runs[0].status = 'in_progress' }
        return (@{workflow_runs=$runs} | ConvertTo-Json -Depth 6)
    }
    if ($Endpoint -match '/runs/100/artifacts') {
        return (@{artifacts=@(@{id=200;name='Unfold-1.2.3-windows-x64';expired=($global:unfoldReleaseTestScenario -eq 'expired')})} | ConvertTo-Json -Depth 4)
    }
    throw "Unexpected GitHub request: $Endpoint"
}
function Start-Sleep([int]$Seconds) { } # Exercise waiting without an actual delay.
try {
    foreach ($case in @('valid','waiting','failed','expired','wrong-version','invalid-tag')) {
        $global:unfoldReleaseTestScenario = $case
        $global:unfoldReleaseTestPolls = 0
        Set-Content -LiteralPath $output -Value ''
        $tag = if ($case -eq 'wrong-version') { 'v1.2.4' } elseif ($case -eq 'invalid-tag') { 'unsafe/tag' } else { 'v1.2.3' }
        $failure = $null
        try { & $resolver -Repository XEngine/unfold -Tag $tag -OutputFile $output | Out-Null } catch { $failure = $_ }
        if ($case -in @('valid','waiting')) {
            if ($failure) { throw $failure }
            $text = Get-Content -LiteralPath $output -Raw
            if ($text -notmatch 'run_id=100' -or $text -notmatch 'artifact_id=200' -or $text -notmatch "commit=$commit") { throw "Wrong build selected in $case" }
            if ($case -eq 'waiting' -and $global:unfoldReleaseTestPolls -ne 2) { throw 'Did not wait for the original build.' }
        } elseif (-not $failure) { throw "Unsafe release selection was accepted: $case" }
        Write-Output "PASS: release artifact selection ($case)"
    }
} finally {
    Remove-Item -LiteralPath $output -Force
    Remove-Variable -Scope Global -Name unfoldReleaseTestScenario,unfoldReleaseTestPolls
}
