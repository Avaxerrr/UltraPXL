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
    [DllImport("user32")] static extern short GetAsyncKeyState(int key);
    [StructLayout(LayoutKind.Sequential)]
    struct IO { public ulong reads, writes, other, bytesRead, bytesWritten, otherBytes; }
    [DllImport("kernel32", SetLastError=true)]
    static extern bool GetProcessIoCounters(IntPtr handle, out IO counters);
    [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint flags);
    [StructLayout(LayoutKind.Sequential)]
    struct PerformanceInfo {
        public uint size;
        public UIntPtr commit, limit, peak, total, available, cache, kernel, paged, nonpaged, pageSize;
        public uint handles, processes, threads;
    }
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool K32GetPerformanceInfo(out PerformanceInfo info, uint size);
    public static double[] SystemPoolMiB() {
        PerformanceInfo info;
        if (!K32GetPerformanceInfo(out info, (uint)Marshal.SizeOf(typeof(PerformanceInfo))))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        double scale = info.pageSize.ToUInt64() / 1048576.0;
        return new double[] { Math.Round(info.paged.ToUInt64()*scale, 2),
                              Math.Round(info.nonpaged.ToUInt64()*scale, 2) };
    }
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
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int left, top, right, bottom; }
    [DllImport("user32")] static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32")] static extern uint GetDpiForWindow(IntPtr hwnd);
    public static void ClickPhotoControl(IntPtr hwnd, int pid, int x, int y, bool footer) {
        Rect r;
        if (!GetClientRect(hwnd, out r)) throw new Exception("Missing client area");
        double dpi = GetDpiForWindow(hwnd) / 96.0;
        int px = (int)Math.Round(x*dpi) + (x < 0 ? r.right : 0);
        int py = footer ? r.bottom + (int)Math.Round(y*dpi)
                        : (int)Math.Round((r.bottom + y*dpi)/2);
        int point = (py << 16) | px;
        Send(hwnd, pid, 0x200, 0, point);
        Send(hwnd, pid, 0x201, 1, point);
        Send(hwnd, pid, 0x202, 0, point);
        Send(hwnd, pid, 0x0f);
    }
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
        // WM_KEYDOWN supplies the key, but the viewer resolves Ctrl and Shift
        // separately. A held modifier on the desktop can turn F7 into Ctrl+F7.
        // Wait only before the first press, never between repeats or on keyup.
        if (msg == 0x100 && flags == 1) {
            var wait = System.Diagnostics.Stopwatch.StartNew();
            while (GetAsyncKeyState(0x11) < 0 || GetAsyncKeyState(0x10) < 0) {
                if (wait.ElapsedMilliseconds >= 5000)
                    throw new TimeoutException("Ctrl or Shift held during the shortcut test");
                System.Threading.Thread.Sleep(50);
            }
        }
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

function Test-UltraPxlPhotoInput {
    # A fixture larger than the canvas lets us tell panning from navigation
    # by checking which filename is selected after the same Right key.
    Add-Type -AssemblyName System.Drawing
    $folder = New-Item -ItemType Directory -Path (Join-Path $temp.FullName 'photo-input')
    $first = Join-Path $folder.FullName '1.png'
    $bitmap = [System.Drawing.Bitmap]::new(2400, 1800)
    try {
        $bitmap.Save($first, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $bitmap.Dispose()
    }
    Copy-Item -LiteralPath $fixture -Destination (Join-Path $folder.FullName '2.png')
    Set-Content -LiteralPath $ini -Value @('bounds=100,100,800,620','show_memory=true') -Encoding ASCII
    Invoke-UltraPxlSession $first {
        Wait-UltraPxlSelection 0 1
        [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
        Send-UltraPxlTap 0x6b # keypad Plus
        Send-UltraPxlTap 0x27 # Right pans
        [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
        if (![UltraPxlInputTest]::Title($window).StartsWith('1.png ')) {
            throw 'Right changed images during zoom'
        }
        # Double-click the canvas. Right should now navigate.
        [UltraPxlInputTest]::Send($window, $child.Id, 0x203, 1, ((200 -shl 16) + 200))
        [UltraPxlInputTest]::Send($window, $child.Id, 0x202, 0, ((200 -shl 16) + 200))
        if (![UltraPxlInputTest]::Find($child.Id)) { throw 'Double-click changed fullscreen' }
        Send-UltraPxlTap 0x27
        Wait-UltraPxlSelection 1 2
        [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
        [UltraPxlInputTest]::Send($window, $child.Id, 0x20b, (1 -shl 16))
        Wait-UltraPxlSelection 2 1
        [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
        [UltraPxlInputTest]::Send($window, $child.Id, 0x20b, (2 -shl 16))
        Wait-UltraPxlSelection 1 2
        [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
        # Arrows are centered between the 40 DIP title and 42 DIP footer.
        [UltraPxlInputTest]::ClickPhotoControl($window, $child.Id, 26, -2, $false)
        Wait-UltraPxlSelection 2 1
        [UltraPxlInputTest]::Send($window, $child.Id, 0x0f)
        [UltraPxlInputTest]::ClickPhotoControl($window, $child.Id, 26, -21, $true)
        # Opening the strip reserves 64 DIPs above the footer.
        [UltraPxlInputTest]::ClickPhotoControl($window, $child.Id, -26, -66, $false)
        Wait-UltraPxlSelection 1 2
    }
    $saved = Get-Content -LiteralPath $ini
    if ('thumbnails=true' -notin $saved -or 'show_memory=true' -notin $saved) {
        throw 'Filmstrip click or RAM preference did not persist'
    }
    [pscustomobject]@{ PhotoInput = 'Passed' }
}

function Test-UltraPxlFeatures {
    Test-UltraPxlPhotoInput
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
    # The kernel pools cover the entire machine. Keep them distinct from
    # the viewer's private bytes and per-process graphics handles.
    $pool = [UltraPxlInputTest]::SystemPoolMiB()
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
        GdiObjects = [UltraPxlInputTest]::GetGuiResources($child.Handle, 0)
        PeakGdiObjects = [UltraPxlInputTest]::GetGuiResources($child.Handle, 2)
        UserObjects = [UltraPxlInputTest]::GetGuiResources($child.Handle, 1)
        SystemPagedPoolMiB = $pool[0]
        SystemNonpagedPoolMiB = $pool[1]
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
    Set-Content -LiteralPath $ini -Encoding ASCII -Value @('browse_ms=65','bounds=100,100,800,620','thumbnails=true','show_memory=true')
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
    $parent = Split-Path -Parent $exe
    if (Test-Path -LiteralPath (Join-Path $parent 'UltraPXL.portable')) {
        # Only use a fresh, disposable extraction for portable tests.
        $data = Join-Path $parent 'Data'
        if (Test-Path -LiteralPath $data) { throw 'Portable Data already exists. Test a fresh extraction.' }
        $settings = New-Item -ItemType Directory -Path $data
    } else {
        $settings = New-Item -ItemType Directory -Path (Join-Path $temp.FullName 'UltraPXL')
    }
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
