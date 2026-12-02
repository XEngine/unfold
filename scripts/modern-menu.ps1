param(
    [ValidateSet('Enable','Disable','Status')][string]$Action = 'Status',
    [string]$InstallationDirectory = (Split-Path $PSScriptRoot -Parent)
)
$ErrorActionPreference = 'Stop'
$packageName = 'Unfold.ExplorerIntegration'
$statusKey = 'HKCU:\Software\Unfold\ExplorerIntegration'
function Save-Status([string]$Status, [string]$Detail) {
    New-Item -Path $statusKey -Force | Out-Null
    New-ItemProperty -LiteralPath $statusKey -Name Status -Value $Status -Force | Out-Null
    New-ItemProperty -LiteralPath $statusKey -Name Detail -Value $Detail -Force | Out-Null
}
if ($Action -eq 'Status') {
    $package = Get-AppxPackage -Name $packageName
    if ($package) { Write-Output 'Windows 11 menu registered' }
    else { Write-Output 'Windows 11 menu is not registered' }
    exit 0
}
if ($Action -eq 'Disable') {
    Get-AppxPackage -Name $packageName | Remove-AppxPackage -ErrorAction Stop
    Save-Status 'Disabled' 'Windows 11 menu disabled; classic menu remains controlled by the Explorer toggle.'
    exit 0
}
if ([Environment]::OSVersion.Version.Build -lt 22000) {
    Save-Status 'Unavailable' 'Modern context menus require Windows 11.'
    exit 2
}
try {
    $identity = Join-Path $InstallationDirectory 'shell-identity'
    $manifest = Join-Path $identity 'AppxManifest.xml'
    if (-not (Test-Path -LiteralPath $manifest)) { throw 'Unfold shell identity manifest is missing. Reinstall the current build.' }
    $signedPackage = Join-Path $identity 'Unfold.ExplorerIntegration.msix'
    if (Test-Path -LiteralPath $signedPackage) {
        # Signed release packages are installed normally; Windows verifies their trust.
        Add-AppxPackage -Path $signedPackage -ExternalLocation $InstallationDirectory -ErrorAction Stop
    } else {
        $developerMode = Get-ItemPropertyValue -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -Name AllowDevelopmentWithoutDevLicense -ErrorAction SilentlyContinue
        if ($developerMode -ne 1) {
            Save-Status 'NeedsIdentity' 'Unsigned local build: enable Windows Developer Mode to test the modern menu, or install a release with a signed identity package. Classic actions remain available under Show more options.'
            exit 2
        }
        # A development identity at another location (for example a local
        # preview) must be removed before registering this installation.
        $existing = Get-AppxPackage -Name $packageName
        if ($existing) {
            if ($existing.InstallLocation -eq $identity -and $existing.Version -eq ([xml](Get-Content -LiteralPath $manifest -Raw)).Package.Identity.Version) {
                Save-Status 'Enabled' 'Windows 11 menu registered. Reopen Explorer windows if its cached menu has not refreshed.'
                exit 0
            }
            $existing | Remove-AppxPackage -ErrorAction Stop
        }
        Add-AppxPackage -Register $manifest -ExternalLocation $InstallationDirectory -ErrorAction Stop
    }
    Save-Status 'Enabled' 'Windows 11 menu registered. Reopen Explorer windows if its cached menu has not refreshed.'
} catch {
    Save-Status 'Error' $_.Exception.Message
    Write-Error $_ -ErrorAction Continue
    exit 1
}
