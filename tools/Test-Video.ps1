# Generate a private, silent corpus and exercise the real Windows video worker.
# Requires the optional runtime, FFmpeg with the encoders below, and a release build.
[CmdletBinding()]
param([string]$FFmpeg = 'ffmpeg.exe', [ValidateRange(1, 100)][int]$SwitchRounds = 1)
$ErrorActionPreference = 'Stop'
$root = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
$dir = (New-Item -ItemType Directory -Path (Join-Path $root ('target\video-test-' + [guid]::NewGuid()))).FullName
$release = Join-Path $root 'target\release'
$mpv = Get-Item -LiteralPath (Join-Path $release 'video\mpv.exe')
function New-SilentFixture {
    & $FFmpeg -loglevel error -nostdin @args
    if ($LASTEXITCODE) { throw "FFmpeg failed. See $dir." }
}
$clip = Join-Path $dir '02.mp4'
$sub = Join-Path $dir '02.srt'
Set-Content -LiteralPath $sub -Encoding ASCII -Value @('1','00:00:00,100 --> 00:00:07,800','UltraPXL captions')
New-SilentFixture -f lavfi -i 'testsrc2=size=1280x720:rate=30' -f lavfi -i 'anullsrc=r=48000:cl=stereo' -t 9 '-c:v' libx264 -preset ultrafast -g 60 '-c:a' aac $clip
New-SilentFixture -i $clip -i $sub -map 0:v -map 0:a -map 0:a -map 1 -c copy '-c:a:1' libopus '-metadata:s:a:0' language=eng '-metadata:s:a:1' language=fra (Join-Path $dir 'tracks.mkv')
New-SilentFixture -f lavfi -i 'testsrc2=size=900x600' '-frames:v' 1 (Join-Path $dir '01.png')
New-SilentFixture -f lavfi -i 'testsrc2=size=1920x1080' '-frames:v' 1 (Join-Path $dir '03.jpg')
$encoders = [ordered]@{
    '04.mkv'='libx265'; '05.webm'='libvpx-vp9'; '06.mp4'='libsvtav1'; '07.avi'='mpeg4'
    '08.wmv'='wmv2'; '09.ts'='mpeg2video'; '10.mov'='prores_ks'; '11.mpg'='mpeg2video'
    '12.flv'='flv'; '13.m4v'='libx264'
}
foreach ($name in $encoders.Keys) {
    New-SilentFixture -f lavfi -i 'testsrc2=size=480x270:rate=25' -t 3 -threads 4 '-c:v' $encoders[$name] (Join-Path $dir $name)
}
Set-Content -LiteralPath (Join-Path $dir 'broken.mp4') -Value 'broken'
# Remux without rotating the coded pixels, as a phone recording would.
$previews = (New-Item -ItemType Directory -Path (Join-Path $dir 'previews')).FullName
foreach ($codec in @('libx264', 'libx265')) {
    $source = Join-Path $previews "$codec.mp4"
    New-SilentFixture -f lavfi -i 'color=red:size=480x270:rate=10,drawbox=x=240:w=240:h=270:color=blue:t=fill' -t 2 -threads 4 '-c:v' $codec -preset ultrafast $source
    foreach ($rotation in @(90, 270)) {
        New-SilentFixture -display_rotation $rotation -i $source -c copy (Join-Path $previews "$codec-$rotation.mp4")
    }
}
# Tagged HDR fixtures exercise mapped previews, output gating and warm HDR/SDR changes.
foreach ($transfer in 'smpte2084','arib-std-b67') {
    New-SilentFixture -f lavfi -i 'testsrc2=size=480x270:rate=10' -t 3 -threads 4 '-c:v' libx265 -preset ultrafast -pix_fmt yuv420p10le -color_primaries bt2020 -colorspace bt2020nc -color_trc $transfer (Join-Path $previews "$transfer.mp4")
}
$warm = (New-Item -ItemType Directory -Path (Join-Path $dir 'switch')).FullName
foreach ($spec in @(
    'vp8.webm libvpx libvorbis', 'archive.mkv ffv1 flac', 'avc.mp4 libx264 ac3',
    'legacy.avi mpeg4 libmp3lame', 'hevc.mkv libx265 eac3'
)) {
    $file, $videoCodec, $audioCodec = $spec.Split(' ')
    New-SilentFixture -f lavfi -i 'testsrc2=size=640x360:rate=30' -f lavfi -i 'anullsrc=r=48000:cl=stereo' -t 3 -threads 4 '-c:v' $videoCodec '-c:a' $audioCodec (Join-Path $warm $file)
}
$tests = cargo test --manifest-path (Join-Path $root 'Cargo.toml') --locked --release -p ultrapxl-desktop --no-run --message-format=json |
    ForEach-Object { ConvertFrom-Json $_ } | Where-Object { $_.executable -and $_.profile.test }
if ($LASTEXITCODE -or !$tests) { throw 'Test build failed.' }
$test = Join-Path $dir 'video-test.exe'
Copy-Item -LiteralPath $tests.executable -Destination $test
# Keep GPU shader files in the temporary test profile.
New-Item -ItemType File -Path (Join-Path $dir 'UltraPXL.portable') | Out-Null
$runtime = New-Item -ItemType Directory -Path (Join-Path $dir 'video')
$playerFiles = @('mpv.exe')
if (Test-Path -LiteralPath "$($mpv.DirectoryName)/vulkan-1.dll") { $playerFiles += 'vulkan-1.dll' }
foreach ($file in $playerFiles) {
    Copy-Item -LiteralPath (Join-Path $mpv.DirectoryName $file) -Destination $runtime.FullName
}
$original = $env:ULTRAPXL_VIDEO_DIR
$oldRounds = $env:ULTRAPXL_SWITCH_ROUNDS
try {
    $env:ULTRAPXL_VIDEO_DIR = $dir
    $env:ULTRAPXL_SWITCH_ROUNDS = "$SwitchRounds"
    $run = Start-Process -FilePath $test -PassThru -Wait -WindowStyle Hidden -ArgumentList 'silent_playback --ignored --nocapture' -RedirectStandardOutput "$dir\test.log" -RedirectStandardError "$dir\error.log"
    Get-Content -LiteralPath "$dir\test.log","$dir\error.log"
    if ($run.ExitCode) { throw "Playback check failed in $dir." }
    # Preserve the gallery and reports without accumulating player copies.
    Remove-Item -LiteralPath $test
    foreach ($file in $playerFiles) { Remove-Item -LiteralPath (Join-Path $runtime.FullName $file) }
    [IO.Directory]::Delete($runtime.FullName, $false)
    Write-Output "Silent mixed gallery and test reports in $dir"
} finally {
    $env:ULTRAPXL_VIDEO_DIR = $original
    $env:ULTRAPXL_SWITCH_ROUNDS = $oldRounds
}
