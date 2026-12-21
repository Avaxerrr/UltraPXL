#Requires -Version 5.1
# Functional Win32 hold test. A hidden window needs explicit paint messages,
# so the titles below verify selection order only, never display timing.
[CmdletBinding()]
param(
    [string]$Executable = (Join-Path $PSScriptRoot '..\UltraPXL.exe'),
    [ValidateRange(1,100)][int]$Rounds = 2,
    [switch]$Features,
    [switch]$Endurance,
    [ValidateRange(1,604800)][int]$DurationSeconds = 28800,
    [ValidateRange(1,86400)][int]$SampleSeconds = 60,
    [string]$Report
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
    [StructLayout(LayoutKind.Sequential)]
    struct IO { public ulong reads, writes, other, bytesRead, bytesWritten, otherBytes; }
    [DllImport("kernel32", SetLastError=true)]
    static extern bool GetProcessIoCounters(IntPtr handle, out IO counters);
    public static ulong Reads(IntPtr process) {
        IO counters;
        if (!GetProcessIoCounters(process, out counters))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return counters.reads;
    }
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

function Wait-UltraPxlImage([string]$From, [string]$To) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $paintAt = 0
    while ($watch.ElapsedMilliseconds -lt 5000) {
        $title = [UltraPxlInputTest]::Title($window)
        if ($title.StartsWith("$To ")) { return }
        if ($From -and !$title.StartsWith("$From ")) {
            throw "Expected $From -> $To, saw $title"
        }
        if ($watch.ElapsedMilliseconds -ge $paintAt) {
            [UltraPxlInputTest]::Send($window, $child.Id, 0x0f) # WM_PAINT
            $paintAt = $watch.ElapsedMilliseconds + 60
        }
        Start-Sleep -Milliseconds 5
    }
    throw "Timed out waiting for $To, last title $title"
}

function Wait-UltraPxlSelection([int]$From, [int]$To) {
    $oldName = if ($From) { "$From.png" } else { '' }
    Wait-UltraPxlImage $oldName "$To.png"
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

function Invoke-UltraPxlSession([string]$Image, [scriptblock]$Test) {
    # Windows PowerShell lacks Start-Process -Environment. Override
    # the process variable only for launch, never the user's setting.
    $original = $env:LOCALAPPDATA
    try {
        $env:LOCALAPPDATA = $temp.FullName
        $child = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden `
            -WorkingDirectory $temp.FullName -ArgumentList ('"{0}"' -f $Image)
    } finally {
        $env:LOCALAPPDATA = $original
    }
    try {
        if (!$child.WaitForInputIdle(10000)) { throw 'Startup timeout' }
        $window = [UltraPxlInputTest]::Find($child.Id)
        if (!$window) { throw 'Hidden viewer window unavailable' }
        & $Test
        [UltraPxlInputTest]::Send($window, $child.Id, 0x10) # WM_CLOSE
        if (!$child.WaitForExit(5000) -or $child.ExitCode -ne 0) { throw 'Unclean shutdown' }
    } finally {
        if (!$child.HasExited) { $child.Kill(); $child.WaitForExit() }
        $child.Dispose()
    }
}

function Send-UltraPxlTap([int]$Key) {
    [UltraPxlInputTest]::Send($window, $child.Id, 0x100, $Key, 1)
    [UltraPxlInputTest]::Send($window, $child.Id, 0x101, $Key, 0xc0000001)
}

function Wait-UltraPxlAnimation {
    # The looping WebP reopens its file each cycle. Poll process reads
    # across several cycles to distinguish streaming from a single poster.
    [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
    $watch = [Diagnostics.Stopwatch]::StartNew()
    foreach ($i in 1..4) {
        $before = [UltraPxlInputTest]::Reads($child.Handle)
        do {
            if ($watch.ElapsedMilliseconds -ge 5000) { throw "WebP playback stalled at read $i" }
            Start-Sleep -Milliseconds 50
        } while ([UltraPxlInputTest]::Reads($child.Handle) -eq $before)
    }
}

function Test-UltraPxlFeatures {
    $clips = Join-Path $PSScriptRoot '..\crates\ultrapxl-image\src\animation\fixtures'
    $folder = New-Item -ItemType Directory -Path (Join-Path $temp.FullName 'mixed')
    foreach ($ext in 'gif','webp','apng') {
        Copy-Item -LiteralPath (Join-Path $clips "slide.$ext") -Destination $folder.FullName
    }
    Copy-Item -LiteralPath $fixture -Destination (Join-Path $folder.FullName 'photo.png')
    # Type descending deliberately differs from natural filename order.
    $order = 'slide.webp','photo.png','slide.gif','slide.apng'
    $options = 'sort=File type','descending=true','slide_ms=350','key.slideshow=F6','key.animation=F7'
    Set-Content -LiteralPath $ini -Encoding ASCII -Value ($options + 'bounds=100,100,800,620')
    Invoke-UltraPxlSession (Join-Path $folder.FullName $order[0]) {
        Wait-UltraPxlImage '' $order[0]
        Wait-UltraPxlAnimation
        Send-UltraPxlTap 0x76 # F7 pause
        [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
        Start-Sleep -Milliseconds 150
        $paused = [UltraPxlInputTest]::Reads($child.Handle)
        Start-Sleep -Milliseconds 600
        if ([UltraPxlInputTest]::Reads($child.Handle) -gt $paused + 1) {
            throw 'Repeated reads continued while paused'
        }
        Send-UltraPxlTap 0x76 # F7 resume
        Wait-UltraPxlAnimation
        Send-UltraPxlTap 0x49 # I information
        Send-UltraPxlTap 0x42 # B checkerboard
        Send-UltraPxlTap 0x54 # T thumbnails
        Send-UltraPxlTap 0x75 # F6 slideshow
        foreach ($i in 1..3) {
            Wait-UltraPxlImage $order[$i - 1] $order[$i]
        }
        Send-UltraPxlTap 0x1b # Escape stops slideshow
        # Queue two taps during an animation, then return to the looping WebP.
        Send-UltraPxlTap 0x25
        Send-UltraPxlTap 0x25
        Wait-UltraPxlImage $order[3] $order[2]
        Wait-UltraPxlImage $order[2] $order[1]
        Send-UltraPxlTap 0x25
        Wait-UltraPxlImage $order[1] $order[0]
        Wait-UltraPxlAnimation
    }
    $saved = Get-Content -LiteralPath $ini
    foreach ($line in ($options + 'checkerboard=true' + 'thumbnails=true')) {
        if ($line -notin $saved) { throw "Preference round trip failed for $line" }
    }
    [pscustomobject]@{ Features = 'Passed'; Selections = 7; SlideshowMs = 350; Settings = 'Verified' }
}

function Write-UltraPxlSample([string]$Stage) {
    $child.Refresh()
    $cpu = $child.TotalProcessorTime.TotalSeconds
    $now = $clock.Elapsed.TotalSeconds
    $load = if ($null -ne $previous.Time -and $now -gt $previous.Time) {
        [math]::Round(100 * ($cpu - $previous.Cpu) / ($now - $previous.Time) / [Environment]::ProcessorCount, 3)
    }
    $previous.Time = $now
    $previous.Cpu = $cpu
    $row = [pscustomobject]@{
        Stage = $Stage
        ElapsedSec = [math]::Round($now, 2)
        Selections = $steps
        CpuPercent = $load
        WorkingSetMiB = [math]::Round($child.WorkingSet64 / 1MB, 2)
        PeakWorkingSetMiB = [math]::Round($child.PeakWorkingSet64 / 1MB, 2)
        PrivateCommitMiB = [math]::Round($child.PrivateMemorySize64 / 1MB, 2)
        Handles = $child.HandleCount
        Threads = $child.Threads.Count
    }
    $options = @{}
    if ($PSVersionTable.PSVersion.Major -lt 6) { $options.NoTypeInformation = $true }
    $row | Export-Csv -LiteralPath $Report -Encoding ASCII -Append @options
    $row
}

function Test-UltraPxlEndurance {
    if (!$Report) {
        $Report = Join-Path (Get-Location).Path ("UltraPXL-endurance-" + [guid]::NewGuid().ToString('N') + ".csv")
    }
    $Report = (New-Item -ItemType File -Path $Report).FullName
    Write-Host "Writing $Report"
    $folder = New-Item -ItemType Directory -Path (Join-Path $temp.FullName 'endurance')
    $clips = Join-Path $PSScriptRoot '..\crates\ultrapxl-image\src\animation\fixtures'
    $stills = Split-Path -Parent $fixture
    $names = @()
    foreach ($source in 'grid.png','grid.jpeg','slide.webp','grid.bmp','slide.gif','grid.tiff','slide.apng','grid.gif') {
        $root = if ($source.StartsWith('slide')) { $clips } else { $stills }
        $name = "$($names.Count + 1)-$source"
        Copy-Item -LiteralPath (Join-Path $root $source) -Destination (Join-Path $folder.FullName $name)
        $names += $name
    }
    Set-Content -LiteralPath $ini -Encoding ASCII -Value @('browse_ms=65','bounds=100,100,800,620')
    Invoke-UltraPxlSession (Join-Path $folder.FullName $names[0]) {
        Wait-UltraPxlImage '' $names[0]
        $steps = 0
        $previous = @{}
        $clock = [Diagnostics.Stopwatch]::StartNew()
        Write-UltraPxlSample 'Start'
        $next = $SampleSeconds
        $index = 0
        $direction = 1
        while ($clock.Elapsed.TotalSeconds -lt $DurationSeconds) {
            if ($index -eq $names.Count - 1) { $direction = -1 }
            if ($index -eq 0) { $direction = 1 }
            $key = if ($direction -gt 0) { 0x27 } else { 0x25 }
            Send-UltraPxlTap $key
            Wait-UltraPxlImage $names[$index] $names[$index + $direction]
            $index += $direction
            $steps++
            [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
            Start-Sleep -Milliseconds 65
            if ($clock.Elapsed.TotalSeconds -ge $next) {
                Write-UltraPxlSample 'Active'
                $next += $SampleSeconds
            }
        }
        # Return to the original still before comparing settled counters.
        Send-UltraPxlTap 0x24 # Home
        Wait-UltraPxlImage $names[$index] $names[0]
        [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
        Write-UltraPxlSample 'Finish'
        Start-Sleep -Seconds 5
        Write-UltraPxlSample 'Settled'
    }
}

$tempName = 'ultrapxl-check-' + [guid]::NewGuid().ToString('N')
$temp = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) $tempName)
try {
    $settings = New-Item -ItemType Directory -Path (Join-Path $temp.FullName 'UltraPXL')
    $ini = Join-Path $settings.FullName 'window.ini'
    if ($Endurance) {
        Test-UltraPxlEndurance
        return
    }
    foreach ($i in 1..10) {
        Copy-Item -LiteralPath $fixture -Destination (Join-Path $temp.FullName "$i.png")
    }
    foreach ($speed in 65,100,150) {
        Set-Content -LiteralPath $ini -Value @("browse_ms=$speed", 'bounds=100,100,500,420')
        Invoke-UltraPxlSession (Join-Path $temp.FullName '1.png') {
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
        }
        $saved = Get-Content -LiteralPath $ini
        if ("browse_ms=$speed" -notin $saved -or 'wheel=false' -notin $saved) {
            throw 'Preference round trip failed'
        }
    }
    if ($Features) { Test-UltraPxlFeatures }
} finally {
    $resolved = (Resolve-Path -LiteralPath $temp.FullName).ProviderPath
    if ($resolved -eq $temp.FullName -and $temp.Name -eq $tempName -and
        $temp.Parent.FullName -eq [IO.Path]::GetTempPath().TrimEnd('\')) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
