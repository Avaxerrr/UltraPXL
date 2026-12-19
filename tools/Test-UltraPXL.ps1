#Requires -Version 5.1
# Functional Win32 hold test. A hidden window needs explicit paint messages,
# so the titles below verify selection order only, never display timing.
[CmdletBinding()]
param(
    [string]$Executable = (Join-Path $PSScriptRoot '..\UltraPXL.exe'),
    [ValidateRange(1,100)][int]$Rounds = 2
)
$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $Executable).FullName
$fixture = Join-Path $PSScriptRoot '..\crates\ultrapxl-image\tests\fixtures\grid.png'

if (-not ('UltraPxlInputTest' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class UltraPxlInputTest {
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int size);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp,
                                            uint flags, uint timeout, out IntPtr result);
    public static IntPtr Find(int pid) {
        IntPtr hwnd = IntPtr.Zero;
        int owner;
        while ((hwnd = FindWindowEx(IntPtr.Zero, hwnd, "UltraPXL.Viewer", null)) != IntPtr.Zero) {
            GetWindowThreadProcessId(hwnd, out owner);
            if (owner == pid && !IsWindowVisible(hwnd)) return hwnd;
        }
        return IntPtr.Zero;
    }
    public static string Title(IntPtr hwnd) {
        var text = new StringBuilder(128);
        GetWindowText(hwnd, text, text.Capacity);
        return text.ToString();
    }
    public static void Send(IntPtr hwnd, int pid, uint msg, int key = 0, int flags = 0) {
        int owner;
        IntPtr result;
        GetWindowThreadProcessId(hwnd, out owner);
        if (owner != pid || SendMessageTimeout(hwnd, msg, (IntPtr)key, (IntPtr)flags,
                                              2, 5000, out result) == IntPtr.Zero)
            throw new Exception("Lost test window or message timed out");
    }
}
'@
}

function Wait-UltraPxlSelection([int]$From, [int]$To) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $paintAt = 0
    while ($watch.ElapsedMilliseconds -lt 5000) {
        $title = [UltraPxlInputTest]::Title($window)
        if ($title.StartsWith("$To.png ")) { return }
        if ($From -and !$title.StartsWith("$From.png ")) {
            throw "Expected $From -> $To, saw $title"
        }
        if ($watch.ElapsedMilliseconds -ge $paintAt) {
            [UltraPxlInputTest]::Send($window, $child.Id, 0x0f) # WM_PAINT
            $paintAt = $watch.ElapsedMilliseconds + 60
        }
        Start-Sleep -Milliseconds 5
    }
    throw "Timed out waiting for $To.png, last title $title"
}

function Test-UltraPxlHold([int]$From, [int]$Direction, [bool]$FocusLoss) {
    $key = if ($Direction -gt 0) { 0x27 } else { 0x25 }
    [UltraPxlInputTest]::Send($window, $child.Id, 0x100, $key, 1) # first keydown
    [UltraPxlInputTest]::Send($window, $child.Id, 0x100, $key, 0x40000001) # native repeat
    for ($step = 0; $step -lt 4; $step++) {
        Wait-UltraPxlSelection $From ($From + $Direction)
        $From += $Direction
    }
    [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
    if ($FocusLoss) {
        [UltraPxlInputTest]::Send($window, $child.Id, 0x08) # WM_KILLFOCUS
    } else {
        [UltraPxlInputTest]::Send($window, $child.Id, 0x101, $key, 0xc0000001)
    }
    # Late repeats must not resume movement after cancellation.
    [UltraPxlInputTest]::Send($window, $child.Id, 0x100, $key, 0x40000001)
    [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
    Start-Sleep -Milliseconds ($speed + 60)
    if (![UltraPxlInputTest]::Title($window).StartsWith("$From.png ")) {
        throw "Navigation continued after cancellation at $From.png"
    }
}

$tempName = 'ultrapxl-check-' + [guid]::NewGuid().ToString('N')
$temp = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) $tempName)
try {
    $settings = New-Item -ItemType Directory -Path (Join-Path $temp.FullName 'UltraPXL')
    $ini = Join-Path $settings.FullName 'window.ini'
    foreach ($i in 1..10) {
        Copy-Item -LiteralPath $fixture -Destination (Join-Path $temp.FullName "$i.png")
    }
    foreach ($speed in 65,100,150) {
        Set-Content -LiteralPath $ini -Value @("browse_ms=$speed", 'bounds=100,100,500,420')
        # Windows PowerShell lacks Start-Process -Environment. Override
        # the process variable only for launch, never the user's setting.
        $original = $env:LOCALAPPDATA
        try {
            $env:LOCALAPPDATA = $temp.FullName
            $child = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden `
                -WorkingDirectory $temp.FullName -ArgumentList ('"{0}\1.png"' -f $temp.FullName)
        } finally {
            $env:LOCALAPPDATA = $original
        }
        try {
            if (!$child.WaitForInputIdle(10000)) { throw 'Startup timeout' }
            $window = [UltraPxlInputTest]::Find($child.Id)
            if (!$window) { throw 'Hidden viewer window unavailable' }
            Wait-UltraPxlSelection 0 1
            foreach ($round in 1..$Rounds) {
                Test-UltraPxlHold 1 1 $false
                Test-UltraPxlHold 5 1 $true
                Test-UltraPxlHold 9 -1 $false
                Test-UltraPxlHold 5 -1 $true
                $child.Refresh()
                [pscustomobject]@{
                    BrowseMs = $speed
                    Round = $round
                    Steps = 16
                    Handles = $child.HandleCount
                    PrivateMiB = [math]::Round($child.PrivateMemorySize64 / 1MB, 2)
                }
            }
            [UltraPxlInputTest]::Send($window, $child.Id, 0x10) # WM_CLOSE
            if (!$child.WaitForExit(5000) -or $child.ExitCode -ne 0) { throw 'Unclean shutdown' }
            $saved = Get-Content -LiteralPath $ini
            if ("browse_ms=$speed" -notin $saved -or 'wheel=false' -notin $saved) {
                throw 'Preference round trip failed'
            }
        } finally {
            if (!$child.HasExited) { $child.Kill(); $child.WaitForExit() }
            $child.Dispose()
        }
    }
} finally {
    $resolved = (Resolve-Path -LiteralPath $temp.FullName).ProviderPath
    if ($resolved -eq $temp.FullName -and $temp.Name -eq $tempName -and
        $temp.Parent.FullName -eq [IO.Path]::GetTempPath().TrimEnd('\')) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
