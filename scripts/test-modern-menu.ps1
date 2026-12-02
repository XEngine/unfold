param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @'
using System; using System.Runtime.InteropServices;
public class UnfoldMenuInput {
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr context);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint f,uint x,uint y,uint data,UIntPtr extra);
}
'@
[UnfoldMenuInput]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null
$Directory = (Resolve-Path -LiteralPath $Directory).Path
$fixture = 'modern menu fixture ' + [guid]::NewGuid().ToString('N')
Set-Content -LiteralPath (Join-Path $Directory "$fixture.txt") -Value 'Modern Explorer menu validation'
$shell=New-Object -ComObject Shell.Application
$window=$null
function Menu-Items {
    [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
        [System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::MenuItem))
}
try {
    Start-Process explorer.exe -ArgumentList ('"{0}"' -f $Directory)
    Start-Sleep -Milliseconds 800
    $window=@($shell.Windows()) | Where-Object { try { $_.Document.Folder.Self.Path -eq $Directory } catch { $false } } | Select-Object -First 1
    if (-not $window) { throw 'Explorer test window not found' }
    $root=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$window.HWND)
    $items=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::ListItem))
    $item=$items | Where-Object { $_.Current.Name -like "$fixture*" } | Select-Object -First 1
    if (-not $item) { throw 'Explorer test item not found' }
    [UnfoldMenuInput]::SetForegroundWindow([IntPtr]$window.HWND) | Out-Null
    Start-Sleep -Milliseconds 200
    $scroll=$null
    if ($item.TryGetCurrentPattern([System.Windows.Automation.ScrollItemPattern]::Pattern,[ref]$scroll)) { $scroll.ScrollIntoView() }
    Start-Sleep -Milliseconds 150
    $rect=$item.Current.BoundingRectangle
    [UnfoldMenuInput]::SetForegroundWindow([IntPtr]$window.HWND) | Out-Null
    [UnfoldMenuInput]::SetCursorPos([int]($rect.Left+80),[int]($rect.Top+10)) | Out-Null
    [UnfoldMenuInput]::mouse_event(0x8,0,0,0,[UIntPtr]::Zero)
    [UnfoldMenuInput]::mouse_event(0x10,0,0,0,[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 350
    $menuItems=Menu-Items
    $names=@($menuItems | ForEach-Object { $_.Current.Name })
    $deadline=[datetime]::UtcNow.AddSeconds(3)
    while ($names -notcontains 'Show more options' -and [datetime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 100
        $menuItems=Menu-Items
        $names=@($menuItems | ForEach-Object { $_.Current.Name })
    }
    if ($names -notcontains 'Show more options') { throw ('Expected the modern Windows 11 menu. Found: ' + ($names -join ', ')) }
    $unfold=$menuItems | Where-Object { $_.Current.Name -eq 'Unfold' -and -not $_.Current.IsOffscreen } | Select-Object -First 1
    if (-not $unfold) { throw 'Unfold is missing from the modern menu' }
    $submenuRect=$unfold.Current.BoundingRectangle
    [UnfoldMenuInput]::SetCursorPos([int]($submenuRect.Right-20),[int]($submenuRect.Top+$submenuRect.Height/2)) | Out-Null
    [UnfoldMenuInput]::mouse_event(0x2,0,0,0,[UIntPtr]::Zero)
    [UnfoldMenuInput]::mouse_event(0x4,0,0,0,[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 500
    $names=@(Menu-Items | ForEach-Object { $_.Current.Name })
    Add-Type -AssemblyName System.Drawing
    $visible=@(Menu-Items | Where-Object { $_.Current.Name -ne 'System' -and -not $_.Current.IsOffscreen })
    $top=($visible | ForEach-Object { $_.Current.BoundingRectangle.Top } | Measure-Object -Minimum).Minimum-10
    $bottom=($visible | ForEach-Object { $_.Current.BoundingRectangle.Bottom } | Measure-Object -Maximum).Maximum+10
    $bitmap=New-Object System.Drawing.Bitmap([int]($submenuRect.Width+30),[int]($bottom-$top))
    $graphics=[System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen([int]($submenuRect.Left-10),[int]$top,0,0,$bitmap.Size)
    $bitmap.Save((Join-Path (Split-Path $PSScriptRoot -Parent) 'target\modern-menu-ui.png'))
    $graphics.Dispose(); $bitmap.Dispose()
    if ($names -notcontains 'Compress to ZIP' -or $names -notcontains 'Compress to 7z') { throw ('Modern submenu commands missing: ' + ($names -join ', ')) }
    Write-Output 'PASS: real Windows 11 menu contains Unfold and expands to its ZIP/7z commands'
} finally {
    if ($window) { $window.Quit() }
}
