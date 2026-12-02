param(
    [string]$Installer = '',
    [string]$LegacyInstaller = ''
)
# This is a real per-user install/upgrade/uninstall test. Run in a clean Windows
# account: the preflight refuses an existing Zip/Unfold registration or settings.
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
$packageVersion = [regex]::Match((Get-Content (Join-Path $project 'Cargo.toml') -Raw), 'version = "([^"]+)"').Groups[1].Value
if (-not $Installer) { $Installer = Join-Path $project "dist\Unfold-Setup-$packageVersion-x64.exe" }
if (-not $LegacyInstaller) { $LegacyInstaller = Join-Path $project 'dist\Zip-Setup-0.2.0-x64.exe' }
foreach ($file in @($Installer, $LegacyInstaller)) {
    if (-not (Test-Path -LiteralPath $file)) { throw "Missing test installer: $file" }
}
$ownedKeys = @(
    'HKCU:\Software\Unfold', 'HKCU:\Software\Zip',
    'HKCU:\Software\Classes\Zip.Extract',
    'HKCU:\Software\Classes\Applications\zip.exe',
    'HKCU:\Software\Classes\Applications\unfold.exe',
    'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{9A03262C-D951-466A-9980-08A18BDA645A}_is1'
)
foreach ($key in $ownedKeys) {
    if (Test-Path -LiteralPath $key) { throw "Use a clean Windows account. Existing app data was found at $key" }
}
$runId = [guid]::NewGuid().ToString('N')
$testRoot = Join-Path $project "target\installer-validation-$runId"
New-Item -ItemType Directory -Path $testRoot | Out-Null
$results = [System.Collections.Generic.List[string]]::new()
$activeInstall = ''
$completed = $false

function Check([bool]$Condition, [string]$Description) {
    if (-not $Condition) { throw "FAIL: $Description" }
    $results.Add($Description)
    Write-Output "PASS: $Description"
}

function Run-Setup([string]$Setup, [string]$Directory, [string]$Label) {
    $process = Start-Process -FilePath $Setup -ArgumentList @(
        '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-',
        ('/DIR="{0}"' -f $Directory), ('/GROUP="Unfold Validation {0}"' -f $runId),
        ('/LOG="{0}"' -f (Join-Path $testRoot "$Label.log"))
    ) -WindowStyle Hidden -Wait -PassThru
    Check ($process.ExitCode -eq 0) "$Label installer exits successfully"
}

function Uninstall([string]$Directory, [string]$Label) {
    $path = Join-Path $Directory 'unins000.exe'
    if (-not (Test-Path -LiteralPath $path)) { throw "Missing uninstaller at $path" }
    $process = Start-Process -FilePath $path -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',('/LOG="{0}"' -f (Join-Path $testRoot "$Label.log"))) -WindowStyle Hidden -Wait -PassThru
    Check ($process.ExitCode -eq 0) "$Label uninstaller exits successfully"
}

function Wait-For([scriptblock]$Predicate, [string]$Description) {
    $deadline = [datetime]::UtcNow.AddSeconds(15)
    while (-not (& $Predicate)) {
        if ([datetime]::UtcNow -gt $deadline) { throw "Timed out: $Description" }
        Start-Sleep -Milliseconds 100
    }
}

function Check-Installed([string]$Directory) {
    $app = Join-Path $Directory 'unfold.exe'
    Check (Test-Path -LiteralPath $app) 'App executable installed'
    Check (Test-Path -LiteralPath (Join-Path $Directory 'engine\7z.dll')) '7-Zip engine bundled'
    $version = (Get-Item -LiteralPath $app).VersionInfo
    Check ($version.ProductName -eq 'Unfold' -and $version.FileVersion -eq $script:packageVersion) 'Executable branding and version metadata'
    Add-Type -AssemblyName System.Drawing
    $icon = [System.Drawing.Icon]::ExtractAssociatedIcon($app)
    Check ($null -ne $icon -and $icon.Width -gt 0) 'Executable contains a Windows icon'
    $icon.Dispose()
    $command = (Get-Item 'HKCU:\Software\Classes\Zip.Extract\shell\open\command').GetValue('')
    Check ($command -eq ('"{0}" "%1"' -f $app)) 'Archive open command points to installed executable'
    $registered = (Get-Item 'HKCU:\Software\RegisteredApplications').GetValue('Unfold')
    Check ($registered -eq 'Software\Unfold\Capabilities') 'Windows Default Apps registration'
    $shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Unfold\Unfold.lnk'
    Check (Test-Path -LiteralPath $shortcut) 'Start menu settings shortcut'
}

function Check-Explorer([string]$Directory) {
    $fixtures = Join-Path $testRoot ('Explorer fixture ' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $fixtures | Out-Null
    $source = Join-Path $fixtures 'sample with spaces.txt'
    Set-Content -LiteralPath $source -Value 'Explorer integration fixture'
    $shell = New-Object -ComObject Shell.Application
    $folder = $shell.NameSpace($fixtures)
    $item = $folder.ParseName('sample with spaces.txt')
    $verbs = @($item.Verbs())
    $zip = $verbs | Where-Object { $_.Name.Replace('&','') -eq 'Compress to ZIP with Unfold' } | Select-Object -First 1
    $seven = $verbs | Where-Object { $_.Name.Replace('&','') -eq 'Compress to 7z with Unfold' } | Select-Object -First 1
    Check ($null -ne $zip -and $null -ne $seven) 'Explorer exposes both installed compression actions'
    $zip.DoIt()
    $archive = "$source.zip"
    Wait-For { Test-Path -LiteralPath $archive } 'Explorer ZIP compression'
    & (Join-Path $Directory 'engine\7z.exe') t $archive | Out-Null
    Check ($LASTEXITCODE -eq 0) 'Explorer action creates a valid ZIP archive'
    $archiveItem = $folder.ParseName('sample with spaces.txt.zip')
    $extract = @($archiveItem.Verbs()) | Where-Object { $_.Name.Replace('&','') -eq 'Extract with Unfold' } | Select-Object -First 1
    Check ($null -ne $extract) 'Explorer exposes archive extraction action'
    $extract.DoIt()
    $output = Join-Path $fixtures 'sample with spaces.txt (2)\sample with spaces.txt'
    Wait-For { Test-Path -LiteralPath $output } 'Explorer extraction'
    Check ((Get-Content -LiteralPath $output) -eq 'Explorer integration fixture') 'Explorer extraction preserves content'
    Check (Test-Path -LiteralPath $source) 'Compression preserves original file'
}

function Check-Uninstalled([string]$Directory) {
    Check (-not (Test-Path -LiteralPath (Join-Path $Directory 'unfold.exe'))) 'Uninstall removes executable'
    Check (-not (Test-Path -LiteralPath (Join-Path $Directory 'engine\7z.dll'))) 'Uninstall removes bundled engine'
    Check (-not (Test-Path 'HKCU:\Software\Classes\Zip.Extract')) 'Uninstall removes archive ProgID'
    Check (-not (Test-Path -LiteralPath 'HKCU:\Software\Classes\*\shell\Zip.CompressZIP')) 'Uninstall removes Explorer compression action'
    Check ($null -eq (Get-Item 'HKCU:\Software\RegisteredApplications').GetValue('Unfold')) 'Uninstall removes Default Apps registration'
}

try {
    $activeInstall = Join-Path $testRoot 'Clean install'
    Run-Setup $Installer $activeInstall 'clean-install'
    Check-Installed $activeInstall
    Check-Explorer $activeInstall
    $preferences = 'HKCU:\Software\Unfold\Settings'
    Set-ItemProperty -LiteralPath $preferences -Name CompressionLevel -Value 9
    Set-ItemProperty -LiteralPath $preferences -Name Extensions -Value @('.zip','.7z')
    Run-Setup $Installer $activeInstall 'upgrade-existing'
    Check ((Get-ItemPropertyValue -LiteralPath $preferences -Name CompressionLevel) -eq 9) 'Upgrade preserves compression preference'
    Check ((Get-ItemPropertyValue -LiteralPath $preferences -Name Extensions).Count -eq 2) 'Upgrade preserves selected file types'
    Uninstall $activeInstall 'clean-uninstall'
    Check-Uninstalled $activeInstall
    Check (Test-Path -LiteralPath $preferences) 'Uninstall retains saved preferences'
    # Preflight established these exact app keys did not exist before this run.
    Remove-Item -LiteralPath 'HKCU:\Software\Unfold' -Recurse
    $activeInstall = Join-Path $testRoot 'Legacy upgrade'
    Run-Setup $LegacyInstaller $activeInstall 'legacy-install'
    $legacyPreferences = 'HKCU:\Software\Zip\Settings'
    New-Item -Path $legacyPreferences -Force | Out-Null
    New-ItemProperty -LiteralPath $legacyPreferences -Name CompressionLevel -PropertyType DWord -Value 1 -Force | Out-Null
    New-ItemProperty -LiteralPath $legacyPreferences -Name AutoClose -PropertyType DWord -Value 1 -Force | Out-Null
    Run-Setup $Installer $activeInstall 'legacy-to-unfold-upgrade'
    Check-Installed $activeInstall
    Check (-not (Test-Path -LiteralPath (Join-Path $activeInstall 'zip.exe'))) 'Upgrade removes obsolete ZIP executable'
    Check (-not (Test-Path 'HKCU:\Software\Classes\Applications\zip.exe')) 'Upgrade removes obsolete executable registration'
    Check ($null -eq (Get-Item 'HKCU:\Software\RegisteredApplications').GetValue('Zip')) 'Upgrade removes obsolete Default Apps registration'
    Check ((Get-ItemPropertyValue -LiteralPath $preferences -Name CompressionLevel) -eq 1) 'ZIP preferences migrate to Unfold'
    Check-Explorer $activeInstall
    Uninstall $activeInstall 'upgraded-uninstall'
    Check-Uninstalled $activeInstall
    $activeInstall = ''
    $completed = $true
} finally {
    if ($activeInstall -and (Test-Path -LiteralPath (Join-Path $activeInstall 'unins000.exe'))) {
        Uninstall $activeInstall 'cleanup'
    }
    # Only our fixture preferences are removed; real installs fail preflight.
    if (Test-Path 'HKCU:\Software\Unfold') { Remove-Item -LiteralPath 'HKCU:\Software\Unfold' -Recurse }
    if (Test-Path 'HKCU:\Software\Zip') { Remove-Item -LiteralPath 'HKCU:\Software\Zip' -Recurse }
    $report = Join-Path $testRoot 'results.json'
    @{ success = $completed; timestamp = [datetime]::UtcNow.ToString('o'); assertions = $results.ToArray() } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $report -Encoding UTF8
    Write-Output "Report: $report"
}
