#Requires -Version 5.1
# Install a trusted, standalone FFmpeg supplied by the local user. No downloads.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$FFmpeg,
    [string]$Release = $(if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'UltraPXL.exe')) { $PSScriptRoot } else { Join-Path $PSScriptRoot '..\target\release' }),
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$Sha256
)
$ErrorActionPreference = 'Stop'
$build = Get-Item -LiteralPath $Release
$binary = Get-Item -LiteralPath $FFmpeg
foreach ($item in @($build, $binary)) {
    if ($item.PSProvider.Name -ne 'FileSystem' -or $item.FullName -notmatch '^[A-Za-z]:\\' -or
        ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($item.FullName))).DriveType -eq 'Network' -or
        $item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Choose a regular local path.'
    }
}
if (!$build.PSIsContainer -or !(Test-Path -LiteralPath (Join-Path $build.FullName 'UltraPXL.exe') -PathType Leaf)) {
    throw 'Choose a directory containing UltraPXL.exe.'
}
if ($binary.PSIsContainer -or $binary.Name -ne 'ffmpeg.exe') {
    throw 'Choose a trusted standalone ffmpeg.exe.'
}
$video = Join-Path $build.FullName 'video'
if (!(Test-Path -LiteralPath $video)) {
    [void][IO.Directory]::CreateDirectory($video)
}
if ((Get-Item -LiteralPath $video).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw 'Choose a regular video directory.'
}
$target = Join-Path $video 'ffmpeg.exe'
if (Test-Path -LiteralPath $target) { throw 'ffmpeg.exe already exists. Move it aside before upgrading.' }
$stage = Join-Path $video ("ffmpeg-{0}.exe" -f [guid]::NewGuid())
[IO.File]::Copy($binary.FullName, $stage, $false)
try {
    $digest = (Get-FileHash -LiteralPath $stage -Algorithm SHA256).Hash
    if ($Sha256 -and $digest -ne $Sha256) { throw 'SHA256 mismatch for ffmpeg.exe.' }
    $info = & $stage -hide_banner -version
    if ($LASTEXITCODE -ne 0 -or @($info)[0] -notmatch '^ffmpeg version \S+') {
        throw 'The supplied program did not report a valid FFmpeg version.'
    }
    [IO.File]::Move($stage, $target)
    Write-Output @($info)[0]
    Write-Output "Installed $target (SHA256 $digest)."
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage }
}
