# FFmpeg creates private fixtures only. Test playback uses mpv's null sink.
[CmdletBinding()]
param(
    [string]$FFmpeg = 'ffmpeg.exe',
    [switch]$DebugBuild,
    [string]$ExtraFormats,
    [ValidateRange(0, 86400)][int]$EnduranceSeconds = 0
)
$ErrorActionPreference = 'Stop'
$root = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
$dir = (New-Item -ItemType Directory -Path (Join-Path $root ('target\audio-test-' + [guid]::NewGuid()))).FullName
$mpv = Get-Item -LiteralPath (Join-Path $root 'target\release\video\mpv.exe')
function New-AudioFixture {
    & $FFmpeg -loglevel error -nostdin @args
    if ($LASTEXITCODE) { throw "FFmpeg failed. See $dir." }
}
$album = (New-Item -ItemType Directory -Path (Join-Path $dir 'audio-fixtures')).FullName
New-AudioFixture -f lavfi -i 'testsrc2=size=480x480' '-frames:v' 1 "$dir\cover.jpg"
New-AudioFixture -f lavfi -i 'anullsrc=r=44100:cl=stereo' -i "$dir\cover.jpg" -map '0:a' -map '1:v' -t 8 '-c:a' libmp3lame '-c:v' copy '-disposition:v' attached_pic -metadata 'title=Deep Water' -metadata 'artist=Studio Sessions' -metadata 'album=Morning Tides' "$album\01.mp3"
New-AudioFixture -f lavfi -i 'anullsrc=r=96000:cl=stereo' -t 8 '-c:a' flac -sample_fmt s32 -metadata 'title=Second' "$album\02.flac"
New-AudioFixture -f lavfi -i 'anullsrc=r=48000:cl=stereo' -t 8 '-c:a' libopus "$album\03.opus"
Set-Content -LiteralPath "$album\01.lrc" -Value @('[00:00.00]Opening','[00:03.00]Second line') -Encoding ASCII
Set-Content -LiteralPath "$dir\cuts.cue" -Value @('FILE "audio-fixtures\02.flac" WAVE','TRACK 01 AUDIO','TITLE "Part one"','INDEX 01 00:00:00','TRACK 02 AUDIO','TITLE "Part two"','INDEX 01 00:03:00') -Encoding ASCII
Set-Content -LiteralPath "$dir\broken.mp3" -Value 'Invalid stream' -Encoding ASCII
New-AudioFixture -f lavfi -i 'sine=frequency=520:sample_rate=44100' -t 30 '-c:a' flac "$dir\analysis-tone.flac"
New-AudioFixture -f lavfi -i 'sine=frequency=1000:sample_rate=48000' -t 1 '-c:a' flac -metadata 'REPLAYGAIN_TRACK_GAIN=-6.0 dB' "$dir\calibration.flac"
New-AudioFixture -f lavfi -i 'anullsrc=r=96000:cl=stereo' -t 1861 '-c:a' flac -sample_fmt s32 "$dir\long.flac"
$clips = (New-Item -ItemType Directory -Path (Join-Path $dir 'formats')).FullName
foreach ($spec in @(
    'mp3.mp3 libmp3lame', 'adts.aac aac', 'aac.m4a aac', 'alac.m4a alac', 'wma.wma wmav2',
    'pcm.wav pcm_s24le', 'lossless.flac flac', 'aiff.aiff pcm_s16be', 'packed.wv wavpack',
    'vorbis.ogg libvorbis', 'opus.opus libopus', 'a.caf pcm_s16le', 'a.au pcm_s16be',
    'surround.ac3 ac3', 'enhanced.eac3 eac3', 'coherent.dts dca', 'audio.mka flac',
    'layer.mp2 mp2','true.tta tta'
)) {
    $file,$codec = $spec.Split(' ')
    New-AudioFixture -f lavfi -i 'anullsrc=r=48000:cl=stereo' -t 5 '-c:a' $codec -strict -2 (Join-Path $clips $file)
}
New-AudioFixture -f lavfi -i 'anullsrc=r=48000:cl=stereo' -t 5 '-c:a' libopus -f webm "$clips\sound.weba"
New-AudioFixture -f lavfi -i 'anullsrc=r=16000:cl=mono' -t 5 '-c:a' libspeex "$clips\speech.spx"
New-AudioFixture -f lavfi -i 'anullsrc=r=192000:cl=7.1' -t 5 '-c:a' flac -sample_fmt s32 "$clips\hires.flac"
if ($ExtraFormats) {
    Get-ChildItem -LiteralPath $ExtraFormats -File |
        Where-Object { $_.Extension -in '.ape','.tak','.mpc','.amr' } |
        Copy-Item -Destination $clips
}
# FFmpeg cannot convert PCM to one-bit DSD. Write stereo DSD64 silence.
$data = [byte[]]::new(432 * 8192)
[Array]::Fill[byte]($data,0x69)
$writer = [IO.BinaryWriter]::new([IO.File]::Create("$clips\dsd.dsf"))
try {
    $writer.Write([Text.Encoding]::ASCII.GetBytes('DSD '))
    $writer.Write([long]28)
    $writer.Write([long](92 + $data.Length))
    $writer.Write([long]0)
    $writer.Write([Text.Encoding]::ASCII.GetBytes('fmt '))
    $writer.Write([long]52)
    foreach ($v in @(1,0,2,2,2822400,1)) { $writer.Write([int]$v) }
    $writer.Write([long]($data.Length * 4))
    $writer.Write([int]4096)
    $writer.Write([int]0)
    $writer.Write([Text.Encoding]::ASCII.GetBytes('data'))
    $writer.Write([long](12 + $data.Length))
    $writer.Write($data)
} finally { $writer.Dispose() }
# DSDIFF uses big-endian lengths, interleaved samples and even padding.
$writer = [IO.BinaryWriter]::new([IO.File]::Create("$clips\dsd.dff"))
function Write-Chunk([string]$tag,[long]$size) {
    $writer.Write([Text.Encoding]::ASCII.GetBytes($tag))
    $writer.Write([Net.IPAddress]::HostToNetworkOrder($size))
}
try {
    Write-Chunk 'FRM8' (118 + $data.Length)
    $writer.Write([Text.Encoding]::ASCII.GetBytes('DSD '))
    Write-Chunk 'FVER' 4
    $writer.Write([Net.IPAddress]::HostToNetworkOrder([int]0x01050000))
    Write-Chunk 'PROP' 74
    $writer.Write([Text.Encoding]::ASCII.GetBytes('SND '))
    Write-Chunk 'FS  ' 4
    $writer.Write([Net.IPAddress]::HostToNetworkOrder([int]2822400))
    Write-Chunk 'CHNL' 10
    $writer.Write([Net.IPAddress]::HostToNetworkOrder([short]2))
    $writer.Write([Text.Encoding]::ASCII.GetBytes('SLFTSRGT'))
    Write-Chunk 'CMPR' 19
    $writer.Write([Text.Encoding]::ASCII.GetBytes('DSD '))
    $writer.Write([byte]14)
    $writer.Write([Text.Encoding]::ASCII.GetBytes('not compressed'))
    $writer.Write([byte]0)
    Write-Chunk 'DSD ' $data.Length
    $writer.Write($data)
} finally { $writer.Dispose() }
$profile = if (!$DebugBuild) { '--release' }
$tests = cargo test --manifest-path (Join-Path $root 'Cargo.toml') --locked $profile -p ultrapxl-desktop --no-run --message-format=json |
    ForEach-Object { ConvertFrom-Json $_ } | Where-Object { $_.executable -and $_.profile.test }
if ($LASTEXITCODE -or !$tests) { throw 'Test build failed.' }
$test = Join-Path $dir 'audio-test.exe'
Copy-Item -LiteralPath $tests.executable -Destination $test
$runtime = New-Item -ItemType Directory -Path (Join-Path $dir 'video')
$playerFiles = @('mpv.exe')
if (Test-Path -LiteralPath "$($mpv.DirectoryName)/vulkan-1.dll") { $playerFiles += 'vulkan-1.dll' }
foreach ($file in $playerFiles) {
    Copy-Item -LiteralPath (Join-Path $mpv.DirectoryName $file) -Destination $runtime.FullName
}
$original = $env:ULTRAPXL_ANALYSIS
$local = $env:LOCALAPPDATA
try {
    $env:LOCALAPPDATA = $dir
    $env:ULTRAPXL_ANALYSIS = Join-Path $dir 'analysis-tone.flac'
    $run = Start-Process -FilePath $test -PassThru -Wait -WindowStyle Hidden -ArgumentList 'decoded_audio --ignored --nocapture --test-threads=1' -RedirectStandardOutput "$dir\test.log" -RedirectStandardError "$dir\error.log"
    Get-Content -LiteralPath "$dir\test.log","$dir\error.log"
    if ($run.ExitCode) { throw "Audio check failed in $dir." }
    Write-Output "Audio fixtures and reports in $dir"
} finally {
    $env:LOCALAPPDATA = $local
    $env:ULTRAPXL_ANALYSIS = $original
    Remove-Item -LiteralPath $test
    foreach ($file in $playerFiles) { Remove-Item -LiteralPath (Join-Path $runtime.FullName $file) }
}


# A close during cover extraction used to strand a headless player.
# Exercise the actual application, using only the digitally silent MP3.
if (-not ('UltraPxlAudioWindow' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class UltraPxlAudioWindow {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")]
    static extern bool PostMessageW(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    static IntPtr Viewer(uint id) {
        IntPtr w = IntPtr.Zero;
        while ((w = FindWindowEx(IntPtr.Zero, w, "UltraPXL.Viewer", null)) != IntPtr.Zero) {
            uint owner;
            GetWindowThreadProcessId(w, out owner);
            if (id == owner) return w;
        }
        return IntPtr.Zero;
    }
    public static bool Close(uint id) {
        IntPtr w = Viewer(id);
        return w != IntPtr.Zero && PostMessageW(w, 0x10, IntPtr.Zero, IntPtr.Zero);
    }
    public static bool Key(uint id, int key) {
        IntPtr w = Viewer(id);
        return w != IntPtr.Zero && PostMessageW(w, 0x100, (IntPtr)key, IntPtr.Zero)
            && PostMessageW(w, 0x101, (IntPtr)key, IntPtr.Zero);
    }
}
'@
}
$local = $env:LOCALAPPDATA
try {
    $env:LOCALAPPDATA = $dir
    foreach ($delay in @(40, 150, 180, 210, 240, 270, 300, 350)) {
        $app = Start-Process -FilePath (Join-Path $root 'target\release\UltraPXL.exe') -WindowStyle Hidden -PassThru -ArgumentList ('"' + "$album\01.mp3" + '"')
        try {
            Start-Sleep -Milliseconds $delay
            $timer = [Diagnostics.Stopwatch]::StartNew()
            while (![UltraPxlAudioWindow]::Close($app.Id)) {
                if ($app.HasExited -or $timer.Elapsed.TotalSeconds -gt 5) { throw 'Viewer did not open.' }
                Start-Sleep -Milliseconds 10
            }
            if (!$app.WaitForExit(5000) -or $app.ExitCode) { throw 'Viewer did not exit cleanly.' }
            Start-Sleep -Milliseconds 180
            $left = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($app.Id) AND Name='mpv.exe'"
            if ($left) { throw "Player remained after closing at $delay ms." }
        } finally {
            if (!$app.HasExited) { $app.Kill() }
            $app.Dispose()
        }
    }
    Write-Output 'Native audio close checks passed.'
    if ($EnduranceSeconds) {
        # Only the generated eight-second silent songs are in this folder.
        $app = Start-Process -FilePath (Join-Path $root 'target\release\UltraPXL.exe') -WindowStyle Hidden -PassThru -ArgumentList ('"' + "$album\01.mp3" + '"')
        try {
            $filter = "ParentProcessId=$($app.Id) AND Name='mpv.exe'"
            $timer = [Diagnostics.Stopwatch]::StartNew()
            do {
                Start-Sleep -Milliseconds 250
                $deck = Get-CimInstance Win32_Process -Filter $filter |
                    Where-Object { $_.CommandLine -like '*--audio-display=no*' }
                if ($app.HasExited -or $timer.Elapsed.TotalSeconds -gt 8) { throw 'Audio worker did not start.' }
            } until ($deck)
            $player = Get-Process -Id $deck.ProcessId
            # Repeat queue. Alternate unattended transitions with fast
            # reversals, spectrum toggles and seeks. Keys target our HWND only.
            $timer.Restart()
            $samples = for ($i = 0; $timer.Elapsed.TotalSeconds -lt $EnduranceSeconds; $i++) {
                $keys = switch ($i % 6) {
                    0 { if ($i -eq 0) { 82; 82 } }
                    1 { 78; 80; 78; 80; 39; 37 }
                    2 { 86 }
                    3 { 80; 78; 80; 78 }
                    4 { 86 }
                }
                foreach ($key in $keys) {
                    if (![UltraPxlAudioWindow]::Key($app.Id,$key)) { throw 'Audio window closed.' }
                    Start-Sleep -Milliseconds 60
                }
                Start-Sleep -Milliseconds 2000
                $app.Refresh()
                $player.Refresh()
                if ($app.HasExited -or $player.HasExited) { throw 'Playback process exited during the soak.' }
                [pscustomobject]@{
                    Seconds = [math]::Round($timer.Elapsed.TotalSeconds,2)
                    WorkerId = $player.Id
                    Handles = $app.HandleCount + $player.HandleCount
                    WorkingSetMiB = [math]::Round(($app.WorkingSet64 + $player.WorkingSet64) / 1MB,2)
                    CpuSeconds = $app.TotalProcessorTime.TotalSeconds + $player.TotalProcessorTime.TotalSeconds
                }
            }
            $samples | Export-Csv -LiteralPath "$dir\endurance.csv"
            if (![UltraPxlAudioWindow]::Close($app.Id) -or !$app.WaitForExit(5000) -or $app.ExitCode) {
                throw 'Failed to close the player after the soak.'
            }
            Start-Sleep -Milliseconds 250
            if (Get-CimInstance Win32_Process -Filter $filter) { throw 'A playback process remained after the soak.' }
            Write-Output "Audio endurance passed. See $dir\endurance.csv"
        } finally {
            if (!$app.HasExited) { $app.Kill() }
            $app.Dispose()
        }
    }
} finally {
    $env:LOCALAPPDATA = $local
}
