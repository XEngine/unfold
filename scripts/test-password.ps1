param([string]$Executable = '', [switch]$InspectBeforeSubmit, [switch]$Basic, [int]$EditStage = 5)
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
if (-not $Executable) { $Executable = Join-Path $project 'target\release\unfold.exe' }
$root = Join-Path $project ('target\password-validation-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$source = Join-Path $root 'hello.txt'
$archive = Join-Path $root 'secured.7z'
Set-Content -LiteralPath $source -Value 'Password field validation'
# Public fixture password, including non-ASCII text and a surrogate pair.
$emoji = [char]::ConvertFromUtf32(0x1F642)
$password = 'p' + [char]0xE4 + 'ss' + [char]0x65E5 + [char]0x672C + $emoji
$engine = Join-Path (Split-Path $Executable -Parent) 'engine\7z.exe'
if (-not (Test-Path -LiteralPath $engine)) { $engine = "$env:ProgramFiles\7-Zip\7z.exe" }
& $engine a '-mhe=on' ("-p$password") $archive $source | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'Could not create encrypted fixture.' }
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public static class UnfoldKeyboard {
    [StructLayout(LayoutKind.Sequential)] struct Keyboard { public ushort Vk, Scan; public uint Flags, Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] struct Mouse { public int X, Y; public uint Data, Flags, Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)] struct Union { [FieldOffset(0)] public Keyboard Key; [FieldOffset(0)] public Mouse Mouse; }
    [StructLayout(LayoutKind.Sequential)] struct Input { public uint Type; public Union Data; }
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code,uint type);
    [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] input, int size);
    static Input Key(ushort vk, ushort scan, uint flags) {
        if(vk!=0) { scan=(ushort)MapVirtualKey(vk,0); if(vk==0x25 || vk==0x24 || vk==0x23 || vk==0x2E)flags|=1; }
        return new Input { Type=1, Data=new Union { Key=new Keyboard { Vk=vk, Scan=scan, Flags=flags } } };
    }
    static void Send(List<Input> events) { if (SendInput((uint)events.Count,events.ToArray(),Marshal.SizeOf(typeof(Input))) != events.Count) throw new Exception("SendInput failed"); System.Threading.Thread.Sleep(80); }
    public static void Text(string text) { var e=new List<Input>(); foreach(char ch in text) { e.Add(Key(0,ch,4)); e.Add(Key(0,ch,6)); } Send(e); }
    public static void Press(ushort vk, ushort modifier=0) {
        if(modifier!=0) Send(new List<Input>{Key(modifier,0,0)});
        Send(new List<Input>{Key(vk,0,0),Key(vk,0,2)});
        if(modifier!=0) Send(new List<Input>{Key(modifier,0,2)});
    }
}
'@
$app = Start-Process -FilePath $Executable -ArgumentList ('"{0}"' -f $archive) -PassThru
try {
    Start-Sleep -Milliseconds 1200
    $app.Refresh()
    if ($app.HasExited -or $app.MainWindowHandle -eq 0) { throw 'Password window did not open.' }
    [UnfoldKeyboard]::SetForegroundWindow($app.MainWindowHandle) | Out-Null
    Start-Sleep -Milliseconds 200
    if ([UnfoldKeyboard]::GetForegroundWindow() -ne $app.MainWindowHandle) { throw 'Password fixture could not receive focus; no keyboard input was sent.' }
    if ($Basic) {
        [UnfoldKeyboard]::Text($password)
    } else {
    [UnfoldKeyboard]::Text('bad')
    Start-Sleep -Milliseconds 100
    [UnfoldKeyboard]::Press(0x41,0x11) # Ctrl+A selects all
    [UnfoldKeyboard]::Text($password)
    if ($EditStage -ge 2) {
    [UnfoldKeyboard]::Press(0x24) # Home
    [UnfoldKeyboard]::Press(0x23,0x10) # Shift+End selects everything
    [UnfoldKeyboard]::Text($password)
    [UnfoldKeyboard]::Press(0x24) # Home
    [UnfoldKeyboard]::Press(0x2E) # Delete first character
    [UnfoldKeyboard]::Text('p')
    }
    if ($EditStage -ge 3) {
    [UnfoldKeyboard]::Press(0x23) # End
    [UnfoldKeyboard]::Press(0x08) # Backspace complete emoji
    [UnfoldKeyboard]::Text($emoji)
    }
    if ($EditStage -ge 4) {
    [UnfoldKeyboard]::Text('x')
    [UnfoldKeyboard]::Press(0x5A,0x11) # Ctrl+Z removes x
    }
    if ($EditStage -ge 5) {
    [UnfoldKeyboard]::Press(0x25,0x10) # Shift+Left selects emoji
    [UnfoldKeyboard]::Text($emoji)
    }
    }
    if ($InspectBeforeSubmit) { Write-Output "Inspect password fixture window: PID $($app.Id)"; Start-Sleep -Seconds 20 }
    [UnfoldKeyboard]::Press(0x0D) # Enter submits
    if (-not $app.WaitForExit(15000)) { throw 'Password editing/decryption did not complete.' }
    if ($app.ExitCode -ne 0) { throw 'Encrypted extraction failed.' }
    $output = Join-Path $root 'secured\hello.txt'
    if ((Get-Content -LiteralPath $output) -ne 'Password field validation') { throw 'Decrypted content mismatch.' }
    Write-Output "PASS: native Unicode password entry and decryption (editing stage $EditStage, basic=$Basic)"
} finally {
    if (-not $app.HasExited) { $app.CloseMainWindow() | Out-Null; $app.WaitForExit(5000) | Out-Null }
    $shell = New-Object -ComObject Shell.Application
    foreach ($window in @($shell.Windows())) {
        try {
            if ($window.Document.Folder.Self.Path.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) { $window.Quit() }
        } catch { }
    }
}
