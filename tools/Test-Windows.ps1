#Requires -Version 5.1
# Run against a disposable copy. No host associations, real media or system input.
[CmdletBinding()]
param([string]$Release=(Join-Path $PSScriptRoot '..\target\release'))
$ErrorActionPreference='Stop'
$Release=(Resolve-Path -LiteralPath $Release).Path
$ff=Join-Path $Release 'video\ffmpeg.exe'
$root=(New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("UltraPXL-windows-"+[guid]::NewGuid()))).FullName
$exe=Join-Path $root 'UltraPXL.exe'
$children=New-Object System.Collections.ArrayList
if(!('UltraWindow' -as [type])){
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class UltraWindow {
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr c, string name, string title);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder s,int size);
    [DllImport("user32",CharSet=CharSet.Unicode)] public static extern IntPtr GetProp(IntPtr h,string name);
    [DllImport("user32")] public static extern bool EnableWindow(IntPtr h,bool enabled);
    [DllImport("user32")] public static extern bool PostMessage(IntPtr h,int m,int w,int l);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr h,int m,int w,int l,int flags,int t,out IntPtr result);
    public static IntPtr Find(int pid){
        int p; IntPtr h=IntPtr.Zero;
        while((h=FindWindowEx(IntPtr.Zero,h,"UltraPXL.Viewer",null))!=IntPtr.Zero){
            GetWindowThreadProcessId(h,out p);
            if(p==pid)return h;
        }
        return h;
    }
    public static string Title(IntPtr h){
        var text=new StringBuilder(255);
        GetWindowText(h,text,255);
        return text.ToString();
    }
    public static long Send(IntPtr h,int m,int w,int l){
        IntPtr r;
        if(SendMessageTimeout(h,m,w,l,2,4000,out r)==IntPtr.Zero)throw new Exception("Window did not reply");
        return r.ToInt64();
    }
}
'@
}
function Start-Viewer([string]$Files) {
    $p=Start-Process -FilePath $exe -ArgumentList $Files -WorkingDirectory $root -WindowStyle Hidden -PassThru
    $null=$children.Add($p)
    return $p
}
function Wait-Viewer($Child,[string]$Name,[int]$Role) {
    for($i=0;$i -lt 160;$i++){
        if($Child.HasExited){ throw "Expected a window for $Name, exit $($Child.ExitCode)" }
        $h=[UltraWindow]::Find($Child.Id)
        if($h -ne [IntPtr]::Zero -and [UltraWindow]::Title($h).StartsWith("$Name ") -and [UltraWindow]::GetProp($h,'UltraPXL.Media').ToInt64() -eq $Role){
            if(![UltraWindow]::Send($h,0x7f,1,0)){throw 'No large icon'}
            return $h
        }
        Start-Sleep -Milliseconds 50
    }
    throw "Expected $Name, got $([UltraWindow]::Title($h))"
}
function Confirm-Reuse([string]$Files) {
    $p=Start-Viewer $Files
    if(!$p.WaitForExit(4500) -or $p.ExitCode){throw "Launch was not forwarded for $Files"}
}
function Stop-Viewer($Child) {
    $h=[UltraWindow]::Find($Child.Id)
    $null=[UltraWindow]::PostMessage($h,16,0,0)
    if(!$Child.WaitForExit(5000) -or $Child.ExitCode){throw 'Viewer shutdown failed'}
}
function Send-Tap($window,$key) {
    $null=[UltraWindow]::Send($window,256,$key,1)
    $null=[UltraWindow]::Send($window,257,$key,-1073741823)
}
function New-Fixture {
    & $ff -nostdin -loglevel error @args
    if($LASTEXITCODE){throw 'Fixture failed'}
}
try {
    Copy-Item -LiteralPath (Join-Path $Release 'UltraPXL.exe') -Destination $exe
    $null=New-Item -ItemType Directory "$root\video","$root\Data"
    foreach($file in 'mpv.exe','vulkan-1.dll'){ Copy-Item -LiteralPath "$Release\video\$file" -Destination "$root\video" }
    $null=New-Item -ItemType File "$root\UltraPXL.portable"
    $policy="$root\Data\opening.json"
    Set-Content $policy '{"focus":false}' -Encoding ascii
    New-Fixture -f lavfi -i 'color=teal:size=128x96' '-frames:v' 1 "$root\test.png"
    New-Fixture -f lavfi -i 'anullsrc=r=48000:cl=stereo' -t 16 "$root\one.wav"
    Copy-Item "$root\one.wav" "$root\two words.wav"
    New-Fixture -f lavfi -i 'anullsrc=r=48000:cl=stereo' -t 4 "$root\short.wav"
    New-Fixture -f lavfi -i 'color=purple:size=160x120:rate=10' -t 18 '-c:v' libx264 "$root\first.mp4"
    Copy-Item "$root\first.mp4" "$root\second.mp4"
    New-Fixture -f lavfi -i 'color=navy:size=160x120:rate=10' -t 6 '-c:v' libx264 "$root\last.mp4"
    Set-Content "$root\album.m3u" @('two words.wav','one.wav') -Encoding ascii

    $photo=Start-Viewer 'test.png'
    $hp=Wait-Viewer $photo 'test.png' 1
    $second=Start-Viewer 'test.png'
    $null=Wait-Viewer $second 'test.png' 1
    Stop-Viewer $second
    $audio=Start-Viewer 'one.wav'
    $ha=Wait-Viewer $audio 'one.wav' 3
    Confirm-Reuse '"two words.wav"'
    $null=Wait-Viewer $audio 'two words.wav' 3
    Confirm-Reuse 'album.m3u'
    $null=Wait-Viewer $audio 'two words.wav' 3
    Confirm-Reuse '--play one.wav'
    Confirm-Reuse '--enqueue "two words.wav"'
    $null=Wait-Viewer $audio 'one.wav' 3
    Send-Tap $ha 78
    $null=Wait-Viewer $audio 'two words.wav' 3
    $extra=Start-Viewer '--new-window one.wav'
    $null=Wait-Viewer $extra 'one.wav' 3
    Stop-Viewer $extra
    $null=[UltraWindow]::EnableWindow($ha,$false)
    $extra=Start-Viewer 'one.wav'
    $null=Wait-Viewer $extra 'one.wav' 3
    Stop-Viewer $extra
    $null=[UltraWindow]::EnableWindow($ha,$true)
    'Photo isolation, audio replacement, playlists, queue, override and disabled owner passed.'
    Confirm-Reuse 'short.wav one.wav'
    $null=Wait-Viewer $audio 'short.wav' 3
    $video=Start-Viewer 'first.mp4'
    $hv=Wait-Viewer $video 'first.mp4' 2
    $icons=@($hp,$ha,$hv | ForEach-Object {[UltraWindow]::Send($_,127,1,0)} | Sort-Object -Unique)
    if($icons.Count -ne 3){throw 'Expected distinct large icons'}
    for($i=0;$i -lt 60 -and [UltraWindow]::GetProp($hv,'UltraPXL.Video') -eq [IntPtr]::Zero;$i++){Start-Sleep -Milliseconds 50}
    if([UltraWindow]::GetProp($hv,'UltraPXL.Video') -eq [IntPtr]::Zero){throw 'Video never started'}
    Confirm-Reuse 'second.mp4'
    $null=Wait-Viewer $video 'second.mp4' 2
    Start-Sleep -Seconds 5
    $null=Wait-Viewer $audio 'short.wav' 3
    Stop-Viewer $video
    $null=Wait-Viewer $audio 'one.wav' 3
    'Video replacement, icon changes, automatic pause and resume passed.'
    Confirm-Reuse 'short.wav one.wav'
    $null=Wait-Viewer $audio 'short.wav' 3
    $video=Start-Viewer 'first.mp4'
    $hv=Wait-Viewer $video 'first.mp4' 2
    $last=Start-Viewer '--new-window last.mp4'
    $hl=Wait-Viewer $last 'last.mp4' 2
    foreach($handle in $hv,$hl){
        for($i=0;$i -lt 60 -and [UltraWindow]::GetProp($handle,'UltraPXL.Video') -eq [IntPtr]::Zero;$i++){Start-Sleep -Milliseconds 50}
        if([UltraWindow]::GetProp($handle,'UltraPXL.Video') -eq [IntPtr]::Zero){throw 'Expected two playing videos'}
    }
    Stop-Viewer $video
    Start-Sleep -Milliseconds 4500
    if(![UltraWindow]::Title($ha).StartsWith('short.wav ')){throw 'Music resumed before last video ended'}
    $null=Wait-Viewer $audio 'one.wav' 3
    if([UltraWindow]::GetProp($hl,'UltraPXL.Video') -ne [IntPtr]::Zero){throw 'Natural end was not reported'}
    Stop-Viewer $last
    'Music stayed paused until the last video ended naturally.'
    # A duplicate open must not reset a track or replace its queue.
    Confirm-Reuse 'short.wav one.wav'
    $null=Wait-Viewer $audio 'short.wav' 3
    Start-Sleep -Milliseconds 2500
    Confirm-Reuse 'short.wav'
    Start-Sleep -Milliseconds 2600
    if(![UltraWindow]::Title($ha).StartsWith('one.wav ')){throw 'Duplicate launch restarted playback'}
    Stop-Viewer $audio
    Set-Content $policy '{"photos":"Recent","audio":"Recent","videos":"Recent","focus":false}' -Encoding ascii
    $photoIcon=[UltraWindow]::Send($hp,127,1,0)
    # Explorer sends Play once per selected song. A switch from a photo
    # to music must keep the first item when the second request arrives.
    Confirm-Reuse '--play one.wav'
    if([UltraWindow]::GetProp($hp,'UltraPXL.Selection') -eq [IntPtr]::Zero){throw 'Play selection cleared on media change'}
    Confirm-Reuse '--play "two words.wav"'
    $null=Wait-Viewer $photo 'one.wav' 3
    $audioIcon=[UltraWindow]::Send($hp,127,1,0)
    Send-Tap $hp 78
    $null=Wait-Viewer $photo 'two words.wav' 3
    'Explorer Play selection survived a change from photos to music.'
    Confirm-Reuse 'first.mp4'
    $null=Wait-Viewer $photo 'first.mp4' 2
    $videoIcon=[UltraWindow]::Send($hp,127,1,0)
    if(@($photoIcon,$audioIcon,$videoIcon | Sort-Object -Unique).Count -ne 3){throw 'Stale icon after switching media'}
    Confirm-Reuse 'test.png'
    $null=Wait-Viewer $photo 'test.png' 1
    if([UltraWindow]::Send($hp,127,1,0) -ne $photoIcon){throw 'Did not restore the photo icon'}
    Confirm-Reuse 'one.wav'
    $null=Wait-Viewer $photo 'one.wav' 3
    'One window switched photo, music, video and back with distinct icons.'
    Set-Content $policy '{"audio":"New","focus":false}' -Encoding ascii
    $extra=Start-Viewer 'one.wav'
    $null=Wait-Viewer $extra 'one.wav' 3
    Stop-Viewer $extra
    Stop-Viewer $photo
    Set-Content $policy '{"focus":false}' -Encoding ascii
    $burst=@(1..6 | ForEach-Object {Start-Viewer 'one.wav'})
    Start-Sleep -Seconds 4
    $remaining=@($burst | Where-Object {!$_.HasExited})
    if($remaining.Count -ne 1){throw "Unexpected window count after simultaneous launches $($remaining.Count)"}
    $null=Wait-Viewer $remaining[0] 'one.wav' 3
    Stop-Viewer $remaining[0]
    'Recent, new, same-type and simultaneous startup passed.'
} finally {
    foreach($p in $children){
        if(!$p.HasExited){$p.Kill();$p.WaitForExit()}
        $p.Dispose()
    }
    $dir=Get-Item -LiteralPath $root
    if($dir.FullName -eq $root -and $dir.Name -match '^UltraPXL-windows-[0-9a-f-]{36}$' -and
        $dir.Parent.FullName -eq [IO.Path]::GetTempPath().TrimEnd('\') -and
        !($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
        !(Get-ChildItem -LiteralPath $root -Force -Recurse -Attributes ReparsePoint)){
        # A retiring playback process can still have its image mapped
        # briefly after the viewer closes, especially under CPU load.
        for($attempt=0;;$attempt++){
            try {
                Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction Stop
                break
            } catch [System.IO.IOException], [System.UnauthorizedAccessException] {
                if($attempt -ge 20){throw}
                Start-Sleep -Milliseconds 250
            }
        }
    }
}
