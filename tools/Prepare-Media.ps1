#Requires -Version 7.2
# Reuse pinned media binaries when present. Never run an unverified download.
[CmdletBinding()]
param(
    [string]$Release = (Join-Path $PSScriptRoot '..\target\release'),
    [string]$SevenZip = (Join-Path $env:ProgramFiles '7-Zip\7z.exe')
)
$ErrorActionPreference='Stop'
$Release=(Resolve-Path -LiteralPath $Release).ProviderPath
$video=Join-Path $Release 'video'
if (!(Test-Path -LiteralPath $video)) {
    & "$PSScriptRoot/Install-Video.ps1" -Release $Release -SevenZip $SevenZip
}
if ((Get-Item -LiteralPath $video).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Expected a local video folder' }
function Confirm-MediaFile($File, $Expected) {
    if ((Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash -ne $Expected) { throw "Unexpected SHA-256 for $File" }
}
Confirm-MediaFile "$video/mpv.exe" '1559EF0D9F6C52316BD6BDEF22A28B0200D84AEEB991E62B90160103818A9D89'
Confirm-MediaFile "$video/Copyright" 'BFE9EE4CCEABCB8ECBFADF208D04156F73D801E6A57369A5606BB8341E204A23'
Confirm-MediaFile "$video/LICENSE.GPL" 'EDAEF632CBB643E4E7A221717A6C441A4C1A7C918E6E4D56DEBC3D8739B233F6'
& "$PSScriptRoot/Install-VulkanLoader.ps1" -Directory $video
$url='https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-21-af4a2cd749/ffmpeg-x86_64-git-065ec55e1.7z'
$digest='5D56926E21F3AA3982D8675FE5CCE779CCF00099C0ECFA99B73232F24E2CBC5A'
if (!(Test-Path -LiteralPath "$video/ffmpeg.exe")) {
    $work=(New-Item -ItemType Directory -Path (Join-Path $Release "media-$([guid]::NewGuid())")).FullName
    Invoke-WebRequest -Uri $url -OutFile "$work/media.7z"
    Confirm-MediaFile "$work/media.7z" '8639c3825f3cf3206844a3f2222c34ff6e1b55d2531df6fe85ecc42984af52d6'
    & $SevenZip e "$work/media.7z" "-o$work" 'ffmpeg.exe'
    if ($LASTEXITCODE) {throw 'FFmpeg extraction failed'}
    Confirm-MediaFile "$work/ffmpeg.exe" $digest
    Move-Item -LiteralPath "$work/ffmpeg.exe" -Destination "$video/ffmpeg.exe"
    Remove-Item -LiteralPath "$work/media.7z"
}
Confirm-MediaFile "$video/ffmpeg.exe" $digest
if (!(Test-Path -LiteralPath "$video/COPYING.GPLv3")) {
    Invoke-WebRequest -Uri 'https://raw.githubusercontent.com/FFmpeg/FFmpeg/065ec55e1/COPYING.GPLv3' -OutFile "$video/COPYING.GPLv3"
}
Confirm-MediaFile "$video/COPYING.GPLv3" '8CEB4B9EE5ADEDDE47B31E975C1D90C73AD27B6B165A1DCD80C7C545EB65B903'
# Check startup on the actual machine, even when the executable hashes match.
# Report the failed program here instead of leaking a native exit code into CI.
# Piping makes PowerShell wait for the Windows GUI executable.
$player = & "$video/mpv.exe" --no-config --version | Out-String -Stream
if ($LASTEXITCODE -ne 0 -or @($player)[0] -notmatch '^mpv ') {
    throw "mpv startup failed (exit $LASTEXITCODE). Check the video directory and its native dependencies."
}
$info = & "$video/ffmpeg.exe" -version
if ($LASTEXITCODE -ne 0 -or @($info)[0] -notmatch '^ffmpeg version ') {
    throw "FFmpeg startup failed (exit $LASTEXITCODE). Check the video directory and its native dependencies."
}
"Verified $(@($player)[0]) and $(@($info)[0])"
@(
    'FFmpeg, a separate Windows x64 program. See COPYING.GPLv3.'
    $url
    'https://github.com/FFmpeg/FFmpeg/tree/065ec55e1'
    'https://github.com/zhongfly/mpv-winbuild'
    $info
) | Set-Content -LiteralPath "$video/FFmpeg.txt" -Encoding utf8
