param([string]$Installer = '', [string]$LegacyInstaller = '')
# Preserve this project's existing developer registrations while exercising real
# Explorer integration. Installed copies are refused to avoid replacing a user's
# installed app or its uninstaller. No Windows UserChoice value is changed.
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{9A03262C-D951-466A-9980-08A18BDA645A}_is1'
if (Test-Path -LiteralPath $uninstallKey) { throw 'Run release validation in a Windows account without an installed Zip/Unfold copy.' }
$backup = Join-Path $project ('target\registration-backup-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $backup | Out-Null
function Registry-Tool([string]$Arguments) {
    # reg.exe writes even success messages to stderr on some Windows versions.
    # Read both streams directly so PowerShell does not mistake success for an error.
    $process = New-Object System.Diagnostics.Process
    $process.StartInfo.FileName = Join-Path $env:WINDIR 'System32\reg.exe'
    $process.StartInfo.Arguments = $Arguments
    $process.StartInfo.UseShellExecute = $false
    $process.StartInfo.CreateNoWindow = $true
    $process.StartInfo.RedirectStandardOutput = $true
    $process.StartInfo.RedirectStandardError = $true
    $process.Start() | Out-Null
    $null = $process.StandardOutput.ReadToEnd()
    $errorText = $process.StandardError.ReadToEnd()
    $process.WaitForExit()
    if ($process.ExitCode -ne 0) { throw "Registry backup/restore failed: $errorText" }
    $process.Dispose()
}
$formatsSource = (Get-Content (Join-Path $project 'src\settings.rs') -Raw).Split('];')[0]
$formats = [regex]::Matches($formatsSource, '"\.[a-z0-9]+"') | ForEach-Object { $_.Value.Trim('"') } | Select-Object -Unique
$keys = @(
    'HKCU:\Software\Unfold', 'HKCU:\Software\Zip',
    'HKCU:\Software\Classes\Zip.Extract',
    'HKCU:\Software\Classes\Applications\zip.exe',
    'HKCU:\Software\Classes\Applications\unfold.exe'
)
foreach ($kind in @('*','Directory')) {
    foreach ($format in @('ZIP','7z')) { $keys += "HKCU:\Software\Classes\$kind\shell\Zip.Compress$format" }
}
foreach ($format in $formats) { $keys += "HKCU:\Software\Classes\SystemFileAssociations\$format\shell\Zip.Extract" }
$values = @(
    @{ Path='HKCU:\Software\RegisteredApplications'; Name='Zip' },
    @{ Path='HKCU:\Software\RegisteredApplications'; Name='Unfold' }
)
foreach ($format in $formats) { $values += @{ Path="HKCU:\Software\Classes\$format\OpenWithProgids"; Name='Zip.Extract' } }
$savedKeys = @()
foreach ($key in $keys) {
    if (Test-Path -LiteralPath $key) {
        $file = Join-Path $backup ("key-{0}.reg" -f $savedKeys.Count)
        $native = $key.Replace('HKCU:\','HKCU\')
        Registry-Tool ('export "{0}" "{1}" /y' -f $native,$file)
        $savedKeys += @{ Path=$key; File=$file }
    }
}
foreach ($value in $values) {
    $value.Exists = $false
    if (Test-Path -LiteralPath $value.Path) {
        $key = Get-Item -LiteralPath $value.Path
        if ($key.GetValueNames() -contains $value.Name) {
            $value.Exists = $true
            $value.Data = $key.GetValue($value.Name,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            $value.Kind = $key.GetValueKind($value.Name)
        }
    }
}
$values | Export-Clixml -LiteralPath (Join-Path $backup 'values.xml')
Write-Output "Developer registrations backed up to $backup"
try {
    # These are exact app-owned keys, never an extension root or another app's key.
    foreach ($key in $keys) { if (Test-Path -LiteralPath $key) { Remove-Item -LiteralPath $key -Recurse } }
    foreach ($value in $values) { if ($value.Exists) { Remove-ItemProperty -LiteralPath $value.Path -Name $value.Name } }
    $parameters = @{}
    if ($Installer) { $parameters.Installer = $Installer }
    if ($LegacyInstaller) { $parameters.LegacyInstaller = $LegacyInstaller }
    & (Join-Path $PSScriptRoot 'test-installer.ps1') @parameters
} finally {
    foreach ($key in $keys) { if (Test-Path -LiteralPath $key) { Remove-Item -LiteralPath $key -Recurse } }
    foreach ($value in $values) {
        if ($value.Exists) {
            $writable = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($value.Path.Substring(6))
            try { $writable.SetValue($value.Name,$value.Data,$value.Kind) } finally { $writable.Dispose() }
        } elseif (Test-Path -LiteralPath $value.Path) {
            Remove-ItemProperty -LiteralPath $value.Path -Name $value.Name -ErrorAction SilentlyContinue
        }
    }
    foreach ($key in $savedKeys) {
        Registry-Tool ('import "{0}"' -f $key.File)
    }
    Add-Type @'
using System;
using System.Runtime.InteropServices;
public class UnfoldRefresh {
    [DllImport("shell32.dll")] public static extern void SHChangeNotify(int e,uint f,IntPtr a,IntPtr b);
}
'@
    [UnfoldRefresh]::SHChangeNotify(0x08000000,0,[IntPtr]::Zero,[IntPtr]::Zero)
    Write-Output 'Existing developer registrations and preferences restored.'
}
