# Optional, local Windows x64 playback runtime. Run before Install-UltraPXL.
[CmdletBinding()]
param(
    [string]$Release,
    [string]$SevenZip = (Join-Path $env:ProgramFiles '7-Zip\7z.exe')
)
$ErrorActionPreference = 'Stop'
if (!$Release) {
    $Release = if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'UltraPXL.exe')) {
        $PSScriptRoot
    } else {
        Join-Path $PSScriptRoot '..\target\release'
    }
}
$Release = (Get-Item -LiteralPath $Release).FullName
if (!(Test-Path -LiteralPath (Join-Path $Release 'UltraPXL.exe') -PathType Leaf)) {
    throw 'Choose a folder containing UltraPXL.exe.'
}
$destination = Join-Path $Release 'video'
if (Test-Path -LiteralPath $destination) { throw 'The video directory already exists. Move it aside before upgrading.' }
$SevenZip = (Get-Item -LiteralPath $SevenZip).FullName
$archive = 'mpv-x86_64-20261221-git-af4a2cd749.7z'
$url = "https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-21-af4a2cd749/$archive"
$source = 'https://raw.githubusercontent.com/mpv-player/mpv/af4a2cd749'
$work = (New-Item -ItemType Directory -Path (Join-Path $Release ([guid]::NewGuid().ToString()))).FullName
function Get-VerifiedVideoFile([string]$Uri, [string]$Name, [string]$Sha256) {
    $file = Join-Path $work $Name
    Invoke-WebRequest -Uri $Uri -UseBasicParsing -OutFile $file
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $Sha256) {
        throw "SHA256 mismatch for $Name."
    }
}
Get-VerifiedVideoFile $url $archive 'd292ea77bfbfb2b19fa3a2e2f0c2297028236e845a67799d0dab52d1721c132e'
Get-VerifiedVideoFile "$source/Copyright" 'Copyright' 'BFE9EE4CCEABCB8ECBFADF208D04156F73D801E6A57369A5606BB8341E204A23'
Get-VerifiedVideoFile "$source/LICENSE.GPL" 'LICENSE.GPL' 'EDAEF632CBB643E4E7A221717A6C441A4C1A7C918E6E4D56DEBC3D8739B233F6'
& $SevenZip e (Join-Path $work $archive) "-o$work" 'mpv.exe'
if ($LASTEXITCODE -or (Get-FileHash -LiteralPath (Join-Path $work 'mpv.exe')).Hash -ne '1559EF0D9F6C52316BD6BDEF22A28B0200D84AEEB991E62B90160103818A9D89') {
    throw 'Could not verify extracted mpv.exe.'
}
Remove-Item -LiteralPath (Join-Path $work $archive)
& "$PSScriptRoot/Install-VulkanLoader.ps1" -Directory $work
@(
    'Optional third-party mpv Windows x64 player. Separate from UltraPXL.'
    $url
    'https://github.com/mpv-player/mpv/tree/af4a2cd749'
    'https://github.com/zhongfly/mpv-winbuild'
    'See Copyright and LICENSE.GPL. Review the entire build and source requirements before redistribution.'
) | Set-Content -LiteralPath (Join-Path $work 'SOURCE.txt') -Encoding UTF8
[IO.Directory]::Move($work, $destination)
Write-Output "Installed video playback in $destination."
