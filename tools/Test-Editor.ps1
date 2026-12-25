#Requires -Version 5.1
# Exercise the real editor dialog against a new, isolated set of local files.
# Input goes only to the child process. No playback samples or global keys.
[CmdletBinding()]
param(
    [string]$Executable = (Join-Path $PSScriptRoot '..\target\release\UltraPXL.exe'),
    [string]$FFmpeg,
    [switch]$PhotoOnly
)
$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $Executable).FullName
$video = Join-Path (Split-Path -Parent $exe) 'video'
if (!$PhotoOnly) {
    foreach ($name in 'ffmpeg.exe','mpv.exe') {
        if (!(Test-Path -LiteralPath (Join-Path $video $name) -PathType Leaf)) {
            throw "Missing $name in $video. Set up the optional runtimes or use -PhotoOnly."
        }
    }
    if (!$FFmpeg) { $FFmpeg = Join-Path $video 'ffmpeg.exe' }
    $FFmpeg = (Get-Item -LiteralPath $FFmpeg).FullName
}

if (!('UltraPxlEditorTest' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public sealed class UltraPxlEditorTest {
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32")] static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32")] static extern bool ShowWindow(IntPtr hwnd, int how);
    [DllImport("user32")] static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp,
                                            uint flags, uint timeout, out IntPtr result);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr wp, string lp,
                                            uint flags, uint timeout, out IntPtr result);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr wp, StringBuilder lp,
                                            uint flags, uint timeout, out IntPtr result);
    readonly int pid;
    public UltraPxlEditorTest(int child) { pid = child; }

    bool Owns(IntPtr h) {
        int owner;
        return h != IntPtr.Zero && GetWindowThreadProcessId(h, out owner) != 0 && owner == pid;
    }
    public IntPtr Find(string cls, string title) {
        IntPtr h = IntPtr.Zero;
        while ((h = FindWindowEx(IntPtr.Zero, h, cls, title == "" ? null : title)) != IntPtr.Zero) {
            if (!Owns(h)) continue;
            if (cls == "UltraPXL.Viewer" && IsWindowVisible(h)) throw new Exception("Expected a hidden test window");
            if (cls == "#32770" && GetDlgItem(h, 606) == IntPtr.Zero) continue;
            return h;
        }
        return IntPtr.Zero;
    }
    public void Hide(IntPtr h) {
        if (Owns(h)) ShowWindow(h, 0);
    }
    public bool ReadyForShortcut(IntPtr h) {
        // The editor is modal. Wait for the owner to be enabled again
        // and for Ctrl, Shift and Alt to clear before sending plain Y.
        return Owns(h) && IsWindowEnabled(h) && GetAsyncKeyState(0x11) >= 0
            && GetAsyncKeyState(0x10) >= 0 && GetAsyncKeyState(0x12) >= 0;
    }
    public void Post(IntPtr h, uint msg, int key) {
        if (!Owns(h) || !PostMessage(h, msg, (IntPtr)key, IntPtr.Zero))
            throw new Exception("Lost test window");
    }
    int Send(IntPtr h, uint msg, int wp, IntPtr lp) {
        IntPtr result;
        if (!Owns(h) || SendMessageTimeout(h, msg, (IntPtr)wp, lp, 2, 5000, out result) == IntPtr.Zero)
            throw new Exception("Test window unavailable or timed out");
        return result.ToInt32();
    }
    public void Click(IntPtr h, int id) {
        Send(h, 0x111, id, GetDlgItem(h, id)); // WM_COMMAND, BN_CLICKED
    }
    public void Toggle(IntPtr h, int row) {
        var toggle = GetDlgItem(h,680 + row);
        int previous = Send(toggle, 0xf0, 0, IntPtr.Zero);
        Send(toggle, 0xf5, 0, IntPtr.Zero); // BM_CLICK
        if (previous == Send(toggle, 0xf0, 0, IntPtr.Zero)) throw new Exception("Switch did not toggle");
    }
    public void Choose(IntPtr h, int row, int index) {
        int id = 660 + row;
        IntPtr list = GetDlgItem(h, id);
        if (Send(list, 0x14e, index, IntPtr.Zero) != index) throw new Exception("Option unavailable");
        Send(h, 0x111, id | 0x10000, list); // CBN_SELCHANGE
    }
    public string Text(IntPtr h, int id) {
        var buffer = new StringBuilder(512);
        IntPtr result;
        IntPtr field = GetDlgItem(h, id);
        if (!Owns(field) || SendMessageTimeout(field, 13, (IntPtr)buffer.Capacity, buffer, 2, 5000, out result) == IntPtr.Zero)
            throw new Exception("Could not read editor control " + id);
        return buffer.ToString();
    }
    public void Type(IntPtr h, int id, string value) {
        IntPtr result;
        IntPtr field = GetDlgItem(h, id);
        if (!Owns(field) || SendMessageTimeout(field, 12, IntPtr.Zero, value, 2, 5000, out result) == IntPtr.Zero ||
            result == IntPtr.Zero) throw new Exception("Could not edit control " + id);
    }
}
'@
}

function Wait-EditorCondition([string]$Action, [scriptblock]$Condition) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.ElapsedMilliseconds -lt 15000) {
        if ($child.HasExited) { throw "Viewer exited during $Action." }
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 40
    }
    throw "Timed out during $Action."
}

function Assert-EditorText([int]$Id, [string]$Expected) {
    $actual = $ui.Text($dialog, $Id)
    if ($actual -cne $Expected) { throw "Control $Id expected '$Expected', got '$actual'." }
}

function Open-TestEditor([switch]$AlreadyOpen) {
    if (!$AlreadyOpen) {
        Wait-EditorCondition "$kind viewer ready for Edit shortcut" { $ui.ReadyForShortcut($viewer) }
        $ui.Post($viewer, 0x100, 0x59) # key.edit=Y
        $ui.Post($viewer, 0x101, 0x59)
    }
    Wait-EditorCondition "$kind editor opening for $File" { $ui.Find('#32770','UltraPXL Quick Edit') -ne [IntPtr]::Zero }
    $h = $ui.Find('#32770','UltraPXL Quick Edit')
    $ui.Hide($h)
    # Switching pages is ignored during source probing. A changed action
    # label proves initialization completed before typing in the form.
    $label = if ($kind -eq 'audio') { 'Choose cover*' } else { 'Clear crop' }
    Wait-EditorCondition "$kind source probe" {
        $ui.Click($h,621)
        $ui.Text($h,608) -like $label
    }
    $ui.Click($h,620)
    return $h
}

function Close-TestEditor {
    $ui.Post($dialog, 0x111, 2) # IDCANCEL after all changes are saved
    Wait-EditorCondition 'editor closing' { $ui.Find('#32770','UltraPXL Quick Edit') -eq [IntPtr]::Zero }
}

function Test-EditorPhoto {
    Assert-EditorText 640 '0'
    $ui.Type($dialog,640,'99') # Out-of-range exposure prevents a page change
    $ui.Click($dialog,621)
    Assert-EditorText 608 'Reset adjustments'
    # Typing elsewhere restores only the invalid field. Preserve the new entry.
    $ui.Type($dialog,641,'7')
    Assert-EditorText 640 '0'
    Assert-EditorText 641 '7'
    $ui.Click($dialog,601)
    Assert-EditorText 641 '0'
    $ui.Type($dialog,640,'1.25') # Exposure
    $ui.Click($dialog,601) # Undo
    Assert-EditorText 640 '0'
    $ui.Click($dialog,602) # Redo
    Assert-EditorText 640 '1.25'
    $ui.Type($dialog,641,'-12')
    $ui.Click($dialog,603) # Reset
    Assert-EditorText 640 '0'
    Assert-EditorText 641 '0'
    $ui.Click($dialog,601)
    Assert-EditorText 640 '1.25'
    Assert-EditorText 641 '-12'
    $ui.Click($dialog,604)
    Assert-EditorText 604 'Show edits'
    $ui.Click($dialog,604)
    Assert-EditorText 604 'Original'
    $ui.Click($dialog,621)
    $ui.Choose($dialog,1,1) # Rotate clockwise
    $ui.Click($dialog,623)
    $ui.Choose($dialog,0,1) # JPEG
    $ui.Type($dialog,642,'89')
    $ui.Click($dialog,624)
    $ui.Toggle($dialog,1) # Progressive
    $ui.Click($dialog,625)
    $ui.Type($dialog,641,'Review')
    $ui.Click($dialog,608) # Save named preset
}

function Test-EditorTrim {
    # A syntactically valid time beyond these fixtures must never be persisted.
    $ui.Type($dialog,642,'60')
    $ui.Click($dialog,606)
    Wait-EditorCondition 'out-of-bounds trim rejection' { $ui.Text($dialog,2) -eq 'Close' }
    if (Test-Path -LiteralPath $sidecar) { throw 'Invalid trim persisted.' }
    $ui.Click($dialog,601)
    Assert-EditorText 642 '0'
    $ui.Type($dialog,641,'1.25')
    $ui.Type($dialog,642,'4.5')
    $ui.Click($dialog,601)
    Assert-EditorText 641 '1.25'
    Assert-EditorText 642 '0'
    $ui.Click($dialog,602)
    Assert-EditorText 642 '4.5'
    if ($kind -eq 'audio') {
        $ui.Click($dialog,621)
        $ui.Type($dialog,640,'Silent demo')
    } else {
        $ui.Click($dialog,622)
        $ui.Type($dialog,640,'-12')
    }
}

function Invoke-EditorSession([string]$File, [scriptblock]$Run, [switch]$Direct) {
    $old = $env:LOCALAPPDATA
    try {
        $env:LOCALAPPDATA = $work
        $arguments = '"{0}"' -f $File
        if ($Direct) { $arguments = "--edit $arguments" }
        $child = Start-Process -FilePath $exe -WindowStyle Hidden -WorkingDirectory $work -PassThru -ArgumentList $arguments
    } finally { $env:LOCALAPPDATA = $old }
    try {
        if (!$child.WaitForInputIdle(10000)) { throw 'Startup timeout.' }
        $ui = [UltraPxlEditorTest]::new($child.Id)
        if ($Direct) {
            $dialog = Open-TestEditor -AlreadyOpen
            if ($ui.Find('UltraPXL.Viewer','') -ne [IntPtr]::Zero) { throw 'Direct edit also opened a viewer.' }
            & $Run
            $ui.Post($dialog, 0x111, 2) # Closing the standalone dialog also exits the process.
            if (!$child.WaitForExit(6000) -or $child.ExitCode) { throw 'Direct editor did not exit cleanly.' }
            return
        }
        Wait-EditorCondition 'hidden viewer' { $ui.Find('UltraPXL.Viewer','') -ne [IntPtr]::Zero }
        $viewer = $ui.Find('UltraPXL.Viewer','')
        if ([IO.Path]::GetExtension($File) -ne '.upxl') { Start-Sleep -Milliseconds 700 }
        & $Run
        $ui.Post($viewer, 0x10, 0) # WM_CLOSE
        if (!$child.WaitForExit(6000)) { throw 'Viewer failed to close.' }
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
    }
}

function Invoke-EditorCase([string]$Kind, [string]$Source) {
    $before = (Get-FileHash -LiteralPath $Source).Hash
    $sidecar = "$Source.upxl"
    Invoke-EditorSession $Source -Direct {}
    if (Test-Path -LiteralPath $sidecar) { throw 'Direct edit saved an untouched file.' }
    Invoke-EditorSession $Source {
        $dialog = Open-TestEditor
        if ($Kind -eq 'photo') { Test-EditorPhoto } else { Test-EditorTrim }
        $ui.Post($dialog, 0x111, 606) # Save edits
        Wait-EditorCondition "$Kind project save" { Test-Path -LiteralPath $sidecar -PathType Leaf }
        $project = Get-Content -LiteralPath $sidecar -Encoding UTF8 -Raw | ConvertFrom-Json
        if ($project.version -ne 1 -or $project.kind -ne $Kind -or $project.source -ne [IO.Path]::GetFileName($Source)) {
            throw "Unexpected $Kind project header."
        }
        $edits = $project.recipe.edits
        $out = $project.recipe.output
        if ($Kind -eq 'photo') {
            if ($edits.exposure -ne 1.25 -or $edits.brightness -ne -12 -or $edits.turns -ne 1 -or
                $out.format -ne 'jpg' -or $out.quality -ne 89 -or !$out.progressive) { throw 'Photo recipe mismatch.' }
            $settings = Get-Content -LiteralPath $config -Encoding UTF8 -Raw | ConvertFrom-Json
            if ($settings.presets[0].name -ne 'Review' -or $settings.presets[0].output.quality -ne 89) { throw 'Missing preset.' }
        } else {
            if ($edits.start -ne 1.25 -or $edits.end -ne 4.5) { throw 'Trim range mismatch.' }
            if ($Kind -eq 'audio' -and $edits.title -ne 'Silent demo') { throw 'Audio title mismatch.' }
            if ($Kind -eq 'video' -and $edits.brightness -ne -12) { throw 'Video brightness mismatch.' }
        }
        # The worker publishes the file just before the dialog consumes
        # the completion notification and re-enables Close.
        Wait-EditorCondition "$Kind save completion" { $ui.Text($dialog,2) -eq 'Close' }
        Close-TestEditor
        $dialog = Open-TestEditor
        if ($Kind -eq 'photo') {
            Assert-EditorText 640 '1.25'
            Assert-EditorText 641 '-12'
            $ui.Click($dialog,623)
            Assert-EditorText 642 '89'
        } else {
            Assert-EditorText 641 '1.25'
            Assert-EditorText 642 '4.5'
        }
        Close-TestEditor
    }
    Invoke-EditorSession $Source -Direct {
        if ($Kind -eq 'photo') {
            Assert-EditorText 640 '1.25'
            Assert-EditorText 641 '-12'
        } else {
            Assert-EditorText 641 '1.25'
            Assert-EditorText 642 '4.5'
        }
    }
    if ($Kind -eq 'photo') {
        Invoke-EditorSession $sidecar {
            $dialog = Open-TestEditor -AlreadyOpen
            Assert-EditorText 640 '1.25'
            Assert-EditorText 641 '-12'
            Close-TestEditor
        }
        # A new source has no sidecar. Closing with unsaved edits in library
        # mode should create one private project and leave the media intact.
        $copy = Join-Path $work 'library.png'
        Copy-Item -LiteralPath $Source -Destination $copy
        $prefs = Get-Content -LiteralPath $config -Raw -Encoding UTF8 | ConvertFrom-Json
        $prefs.storage = 'library'
        # Use BOM-less UTF-8 on Windows PowerShell as well as PowerShell 7.
        [IO.File]::WriteAllText($config, ($prefs | ConvertTo-Json -Depth 10))
        Invoke-EditorSession $copy {
            $dialog = Open-TestEditor
            Assert-EditorText 640 '0'
            $ui.Type($dialog,640,'-0.5')
            Close-TestEditor
            $dialog = Open-TestEditor
            Assert-EditorText 640 '-0.5'
            Close-TestEditor
        }
        $library = @(Get-ChildItem -LiteralPath (Join-Path $profileDir 'Edits') -Filter '*.upxl')
        if ($library.Count -ne 1 -or (Test-Path -LiteralPath "$copy.upxl") -or
            (Get-FileHash -LiteralPath $copy).Hash -ne $before) { throw 'Library autosave failed.' }
        $prefs.storage = 'manual'
        [IO.File]::WriteAllText($config, ($prefs | ConvertTo-Json -Depth 10))
    }
    if ((Get-FileHash -LiteralPath $Source).Hash -ne $before) { throw "Original $Kind file changed." }
    Write-Output "$Kind passed. Saved, reopened and verified unchanged source bytes."
}

$work = (New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot ("..\target\editor-test-" + [guid]::NewGuid()))).FullName
Write-Output "Quick Edit test files in $work"
$profileDir = (New-Item -ItemType Directory -Path (Join-Path $work 'UltraPXL')).FullName
$config = Join-Path $profileDir 'editor.json'
Set-Content -LiteralPath (Join-Path $profileDir 'window.ini') -Encoding ASCII -Value @('key.edit=Y','video_muted=true','video_autoplay=false')
$photo = Join-Path $work 'source.png'
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\crates\ultrapxl-image\tests\fixtures\grid.png') -Destination $photo
Invoke-EditorCase 'photo' $photo
if (!$PhotoOnly) {
    $clip = Join-Path $work 'movie.mp4'
    $song = Join-Path $work 'silence.flac'
    & $FFmpeg -nostdin -loglevel error -f lavfi -i 'testsrc2=size=640x360:rate=24' -f lavfi -i 'anullsrc=r=48000:cl=stereo' -t 12 -c:v libx264 -preset ultrafast -c:a aac $clip
    if ($LASTEXITCODE) { throw 'Unable to generate test movie.' }
    & $FFmpeg -nostdin -loglevel error -f lavfi -i 'anullsrc=r=48000:cl=stereo' -t 20 -c:a flac $song
    if ($LASTEXITCODE) { throw 'Unable to generate silent audio.' }
    Invoke-EditorCase 'video' $clip
    Invoke-EditorCase 'audio' $song
}
