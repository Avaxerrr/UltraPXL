# Full packages must work offline on Windows without a system-wide VC++ install.
param([Parameter(Mandatory)][string]$Release, [string]$Setup)
$ErrorActionPreference = 'Stop'
$locator = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $locator -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) { throw 'Install the Visual Studio x64 C++ build tools and redistributable files.' }
function Get-LatestToolset($path) {
    $dir = Get-ChildItem -LiteralPath $path -Directory | Where-Object Name -Match '^\d+(\.\d+)+$' |
        Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
    if (!$dir) { throw "Missing Visual Studio toolset in $path" }
    $dir.FullName
}
$dump = Join-Path (Get-LatestToolset "$vs\VC\Tools\MSVC") 'bin\Hostx64\x64\dumpbin.exe'
$redist = Join-Path (Get-LatestToolset "$vs\VC\Redist\MSVC") 'x64'
$dlls = [ordered]@{}
foreach ($name in 'msvcp140.dll','vcruntime140.dll','vcruntime140_1.dll','vcomp140.dll') {
    $group = if ($name -eq 'vcomp140.dll') { 'OpenMP' } else { 'CRT' }
    $source = @(Get-ChildItem -Path "$redist\Microsoft.VC*.$group\$name" -File)
    if ($source.Count -ne 1) { throw "Expected one x64 $name under $redist" }
    $dlls[$name] = $source[0].FullName
}
function Test-Imports($file, [switch]$Raw) {
    $listing = & $dump /nologo /dependents $file
    if ($LASTEXITCODE) { throw "Cannot inspect imports for $file" }
    foreach ($line in $listing) {
        if ($line -match '^\s*((?:vcruntime|msvcp|vcomp|concrt|mfc)\d+\w*\.dll)\s*$' -and
            (!$Raw -or !$dlls.Contains($Matches[1]))) {
            throw "$file needs an unbundled $($Matches[1]). Check Cargo static CRT flags and the RAW payload."
        }
    }
}
if ($Setup) { Test-Imports $Setup; return }
foreach ($file in 'UltraPXL.exe','video/mpv.exe','video/ffmpeg.exe','video/vulkan-1.dll') { Test-Imports "$Release/$file" }
foreach ($file in @("$Release/raw/libraw.dll","$Release/raw/libraw-parallel.dll") + @($dlls.Values)) {
    Test-Imports $file -Raw
}
$dlls
