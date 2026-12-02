param([string]$Executable = '')
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
if (-not $Executable) { $Executable = Join-Path $project 'target\release\unfold.exe' }
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$base = Join-Path $env:TEMP 'Unfold\ExplorerInlinePrototype'
$shell = New-Object -ComObject Shell.Application
$app = Start-Process -FilePath $Executable -ArgumentList '--test-explorer-progress' -PassThru
$window = $null
$sawPercentage = $false
$sawLiveChange = $false
$previous = @{}
$observed = [Collections.Generic.List[string]]::new()
$deadline = [DateTime]::UtcNow.AddSeconds(25)
function Read-Cells($window) {
    $root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$window.HWND)
    $nodes = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,
            [System.Windows.Automation.ControlType]::ListItem))
    $values = @{}
    foreach ($row in $nodes) {
        $cells = $row.FindAll([System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,'Extraction (prototype)'))
        foreach ($cell in $cells) {
            $pattern = $null
            if ($cell.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$pattern)) {
                $values[$row.Current.Name] = ([System.Windows.Automation.ValuePattern]$pattern).Current.Value
            }
        }
    }
    return $values
}
try {
    do {
        if (-not $window) {
            foreach ($candidate in @($shell.Windows())) {
                try {
                    $path = $candidate.Document.Folder.Self.Path
                    if ($path.StartsWith((Join-Path $base ($app.Id.ToString() + '-')),[StringComparison]::OrdinalIgnoreCase)) { $window = $candidate; break }
                } catch { }
            }
        }
        if ($window) {
            $values = Read-Cells $window
            foreach ($name in @('01 Photos.bin','02 Documents.bin','03 Music.bin')) {
                if ($values.ContainsKey($name)) {
                    $value = $values[$name]
                    if ($value -match 'Extracting\.\.\. \d+% \(simulated\)') { $sawPercentage = $true }
                    if ($previous.ContainsKey($name) -and $previous[$name] -ne $value) { $sawLiveChange = $true }
                    if (-not $previous.ContainsKey($name) -or $previous[$name] -ne $value) { $observed.Add("${name}: $value") }
                    $previous[$name] = $value
                }
            }
        }
        Start-Sleep -Milliseconds 100
        $app.Refresh()
    } while (-not $app.HasExited -and [DateTime]::UtcNow -lt $deadline)
    if (-not $app.HasExited) { throw 'Prototype timed out.' }
    if ($app.ExitCode -ne 0) { throw "Prototype failed with exit code $($app.ExitCode)." }
    if (-not $window -or -not $sawPercentage -or -not $sawLiveChange) { throw 'Did not observe live progress inside actual Explorer cells.' }
    $final = Read-Cells $window
    foreach ($name in @('01 Photos.bin','02 Documents.bin','03 Music.bin')) {
        if ($final[$name] -ne 'Done') { throw "Final status missing for $name" }
    }
    $directory = $window.Document.Folder.Self.Path
    $report = Join-Path $directory 'probe-report.txt'
    if ((Get-Content -LiteralPath $report -Raw) -notmatch 'All updates read back successfully') { throw 'Native API or metadata validation failed.' }
    $observed | Set-Content -LiteralPath (Join-Path $directory 'uia-observations.txt')
    Write-Output 'PASS: visible percentages change in real Explorer Details cells; all three rows finish with Done.'
    Write-Output 'PASS: native readback, empty stored file properties, and unchanged fixture content.'
    Write-Output "Report: $report"
} finally {
    if (-not $app.HasExited) { Stop-Process -Id $app.Id }
    if ($window) {
        try {
            if ($window.Document.Folder.Self.Path.StartsWith((Join-Path $base ($app.Id.ToString() + '-')),[StringComparison]::OrdinalIgnoreCase)) { $window.Quit() }
        } catch { }
    }
}
