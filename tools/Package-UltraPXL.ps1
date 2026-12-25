#Requires -Version 5.1
# Assemble a local preview from the locked Windows x64 release.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$OutputPath, [switch]$Full)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if ([IO.Path]::GetExtension($path) -ne '.zip' -or (Test-Path -LiteralPath $path)) {
    throw 'Choose a new .zip filename.'
}
$manifest = Join-Path $PSScriptRoot '..\Cargo.toml'
$metadata = cargo metadata --manifest-path $manifest --format-version 1 --locked --offline --filter-platform x86_64-pc-windows-msvc
if ($LASTEXITCODE) { throw 'Build the locked release before packaging.' }
$graph = $metadata | ConvertFrom-Json
$release = Join-Path $graph.target_directory 'release'
$exe = Get-Item -LiteralPath (Join-Path $release 'UltraPXL.exe')
$version = ($graph.packages | Where-Object name -eq 'ultrapxl-desktop').version
if ($exe.VersionInfo.ProductVersion -ne $version -or $exe.VersionInfo.ProductName -ne 'UltraPXL') {
    throw 'Rebuild the release for this checkout.'
}
$files = [ordered]@{
    'UltraPXL.exe' = $exe.FullName
    'LICENSE' = (Get-Item -LiteralPath (Join-Path $graph.workspace_root 'LICENSE')).FullName
    'PRIVACY.md' = Join-Path $graph.workspace_root 'PRIVACY.md'
}
if ($Full) {
    & "$PSScriptRoot/Install-VulkanLoader.ps1" -Directory "$release/video" -VerifyOnly
    $runtime = & "$PSScriptRoot/Resolve-NativeRuntime.ps1" -Release $release
    foreach ($name in $runtime.Keys) { $files["raw/$name"] = $runtime[$name] }
    foreach ($file in 'libraw.dll','libraw-parallel.dll') {
        if (!(Test-Path -LiteralPath (Join-Path $release "raw\$file") -PathType Leaf)) { throw "Missing $file" }
    }
    foreach ($file in 'mpv.exe','ffmpeg.exe','vulkan-1.dll','VulkanRT-License.txt','Copyright','LICENSE.GPL','SOURCE.txt','COPYING.GPLv3','FFmpeg.txt') {
        $files["video/$file"] = (Get-Item -LiteralPath (Join-Path $release "video\$file")).FullName
    }
    $files['UltraPXL.portable'] = Join-Path $PSScriptRoot 'UltraPXL.portable'
} else {
    foreach ($name in 'Install-Editor.ps1','Install-Video.ps1','Install-VulkanLoader.ps1','Install-UltraPXL.ps1') {
        $files[$name] = Join-Path $PSScriptRoot $name
    }
}
if (Test-Path -LiteralPath (Join-Path $release 'raw\libraw.dll')) {
    $raw = @('libraw.dll','COPYRIGHT','LICENSE.LGPL','LICENSE.CDDL','SOURCE.txt')
    if (Test-Path -LiteralPath (Join-Path $release 'raw\libraw-parallel.dll')) { $raw += 'libraw-parallel.dll' }
    foreach ($file in $raw) {
        $files["raw/$file"] = (Get-Item -LiteralPath (Join-Path $release "raw\$file")).FullName
    }
}
# Include the entire target graph, including build dependencies, for review.
$notices = [Text.StringBuilder]::new()
[void]$notices.AppendLine("UltraPXL $version - Windows x64 dependency inventory and bundled notices")
if ($Full) {
    [void]$notices.AppendLine("RAW runtime dependencies from Microsoft Visual C++ Redistributable (x64), copyright Microsoft Corporation. See https://aka.ms/vs/17/redist.txt")
    foreach ($name in $runtime.Keys) {
        [void]$notices.AppendLine("$name $((Get-Item -LiteralPath $runtime[$name]).VersionInfo.FileVersion)")
    }
}
foreach ($package in ($graph.packages | Where-Object source | Sort-Object name, version)) {
    $id = "$($package.name) $($package.version)"
    [void]$notices.AppendLine().AppendLine("===== $id =====").AppendLine($package.license)
    [void]$notices.AppendLine("https://crates.io/crates/$($package.name)/$($package.version)")
    $dir = Split-Path -Parent $package.manifest_path
    $texts = @(Get-ChildItem -LiteralPath $dir -File | Where-Object {
        $_.Name -match '^(LICENSE|NOTICE|COPYING|COPYRIGHT|UNLICENSE)' -or $_.FullName -eq $package.license_file
    } | Sort-Object Name)
    if (!$texts.Count -and $id -eq 'alloc-stdlib 0.2.4') {
        # This crate's archive omits the identical project license. See CONTRIBUTING.
        $sibling = $graph.packages | Where-Object { $_.name -eq 'alloc-no-stdlib' -and $_.version -eq '2.0.4' }
        $license = Get-Item -LiteralPath (Join-Path (Split-Path -Parent $sibling.manifest_path) 'LICENSE')
        if ((Get-FileHash -LiteralPath $license.FullName).Hash -ne 'C0C56F26D9C051CAC4D200C34C84E7AE9AAA853E01A982A1DF08B09931E518AE') {
            throw 'Recheck the alloc-stdlib license'
        }
        $texts = @($license)
    }
    if (!$texts.Count) {
        Write-Warning "Review $id manually. No top-level license text found."
        [void]$notices.AppendLine("No top-level license text found. See $($package.repository)")
    }
    foreach ($file in $texts) {
        [void]$notices.AppendLine($file.Name).AppendLine([IO.File]::ReadAllText($file.FullName))
    }
}
$archive = [IO.Compression.ZipFile]::Open($path, 'Create')
try {
    foreach ($name in $files.Keys) {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $files[$name], $name)
    }
    $writer = [IO.StreamWriter]::new($archive.CreateEntry('THIRD-PARTY.txt').Open())
    try { $writer.Write($notices.ToString()) } finally { $writer.Dispose() }
} finally { $archive.Dispose() }
Get-FileHash -LiteralPath $path
