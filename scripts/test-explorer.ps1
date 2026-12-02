param([string]$Executable = '')
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
if (-not $Executable) { $Executable = Join-Path $project 'target\release\unfold.exe' }
$preferences = Get-ItemProperty 'HKCU:\Software\Unfold\Settings' -ErrorAction SilentlyContinue
if ($null -ne $preferences.ExplorerProgress -and $preferences.ExplorerProgress -eq 0) {
    throw 'Enable Show extraction in File Explorer before running this interactive test.'
}
$root = Join-Path $project ('target\explorer-validation-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$shell = New-Object -ComObject Shell.Application
$apps = @()
$previousEngine = $env:UNFOLD_7ZIP
function Find-Folder([string]$path) {
    foreach ($window in @($shell.Windows())) {
        try { if ($window.Document.Folder.Self.Path -eq $path) { return $window } } catch { }
    }
    return $null
}
function Wait-Folder([string]$path) {
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    do {
        $window = Find-Folder $path
        if ($window) { return $window }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Explorer did not open $path"
}
try {
    # A controlled slow engine makes live-folder behavior observable without a
    # huge archive. Real 7-Zip extraction is checked separately below.
    $slowEngine = Join-Path $root 'slow-engine.exe'
    Add-Type -OutputAssembly $slowEngine -OutputType ConsoleApplication -TypeDefinition @'
using System;
using System.IO;
using System.Threading;
public class SlowEngine {
    public static int Main(string[] args) {
        string destination = null;
        foreach(string arg in args) if(arg.StartsWith("-o")) destination = arg.Substring(2);
        // The .NET Framework fixture does not accept Rust's extended path prefix.
        if(destination.StartsWith(@"\\?\UNC\")) destination = @"\\" + destination.Substring(8);
        else if(destination.StartsWith(@"\\?\")) destination = destination.Substring(4);
        Directory.CreateDirectory(destination);
        for(int i=0; i<24; i++) {
            File.WriteAllText(Path.Combine(destination, "file-" + i + ".txt"), "Live extraction fixture");
            Console.WriteLine((i * 100 / 24) + "% - file-" + i + ".txt");
            Console.Out.Flush();
            Thread.Sleep(300);
        }
        return 0;
    }
}
'@
    $archive = Join-Path $root 'live archive.zip'
    Set-Content -LiteralPath $archive -Value 'Controlled engine fixture'
    $env:UNFOLD_7ZIP = $slowEngine
    $app = Start-Process -FilePath $Executable -ArgumentList ('"{0}"' -f $archive) -PassThru
    $apps += $app
    $env:UNFOLD_7ZIP = $previousEngine
    $destination = Join-Path $root 'live archive'
    $window = Wait-Folder $destination
    Start-Sleep -Milliseconds 400
    $app.Refresh()
    $count = @(Get-ChildItem -LiteralPath $destination -File).Count
    if ($app.HasExited -or $count -eq 0 -or $count -ge 24) { throw "Did not observe files arriving during extraction (exited=$($app.HasExited), files=$count, exit=$($app.ExitCode))." }
    if ($app.MainWindowHandle -ne 0) { throw 'Unfold displayed a normal progress window in Explorer mode.' }
    if ($window.Document.CurrentViewMode -ne 4) { throw 'Destination is not in Details view.' }
    if (-not $app.WaitForExit(15000) -or $app.ExitCode -ne 0) { throw 'Live extraction did not complete successfully.' }
    if (@(Get-ChildItem -LiteralPath $destination -File).Count -ne 24) { throw 'Live extraction contents mismatch.' }
    if (-not (Find-Folder $destination)) { throw 'Explorer closed when extraction completed.' }
    Write-Output 'PASS: Explorer opens during extraction, files arrive live, no progress dialog, Details view, and folder stays open.'

    $engine = Join-Path (Split-Path $Executable -Parent) 'engine\7z.exe'
    if (-not (Test-Path -LiteralPath $engine)) { $engine = "$env:ProgramFiles\7-Zip\7z.exe" }
    $source = Join-Path $root 'hello.txt'
    Set-Content -LiteralPath $source -Value 'Real fast extraction fixture'
    $archive = Join-Path $root 'fast.zip'
    & $engine a $archive $source | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Could not create real archive fixture.' }
    $secondArchive = Join-Path $root 'fast-second.zip'
    Copy-Item -LiteralPath $archive -Destination $secondArchive
    $app = Start-Process -FilePath $Executable -ArgumentList ('"{0}" "{1}"' -f $archive, $secondArchive) -PassThru
    $apps += $app
    if (-not $app.WaitForExit(15000) -or $app.ExitCode -ne 0) { throw 'Real extraction failed.' }
    $window = Wait-Folder (Join-Path $root 'fast')
    if ((Get-Content -LiteralPath (Join-Path $root 'fast\hello.txt')) -ne 'Real fast extraction fixture') { throw 'Real contents mismatch.' }
    if ($window.Document.CurrentViewMode -ne 4) { throw 'Fast extraction is not in Details view.' }
    $secondWindow = Wait-Folder (Join-Path $root 'fast-second')
    if ($secondWindow.Document.CurrentViewMode -ne 4) { throw 'Second fast extraction is not in Details view.' }
    Write-Output 'PASS: real 7-Zip extraction and folder opening even when extraction finishes immediately.'

    $archive = Join-Path $root 'corrupt.zip'
    Set-Content -LiteralPath $archive -Value 'Invalid archive fixture'
    $app = Start-Process -FilePath $Executable -ArgumentList ('"{0}"' -f $archive) -PassThru
    $apps += $app
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    do {
        Start-Sleep -Milliseconds 100
        $app.Refresh()
    } while (-not $app.HasExited -and $app.MainWindowHandle -eq 0 -and [DateTime]::UtcNow -lt $deadline)
    if ($app.HasExited -or $app.MainWindowHandle -eq 0) { throw 'Extraction error dialog did not become visible.' }
    $app.CloseMainWindow() | Out-Null
    if (-not $app.WaitForExit(5000) -or $app.ExitCode -ne 1) { throw 'Error exit status mismatch.' }
    Write-Output 'PASS: a corrupt archive brings the hidden dialog forward and reports failure.'
} finally {
    $env:UNFOLD_7ZIP = $previousEngine
    foreach ($app in $apps) {
        $app.Refresh()
        if (-not $app.HasExited) { $app.CloseMainWindow() | Out-Null; $app.WaitForExit(5000) | Out-Null }
    }
    foreach ($window in @($shell.Windows())) {
        try {
            if ($window.Document.Folder.Self.Path.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) { $window.Quit() }
        } catch { }
    }
}
