#Requires -Version 5.1
# Assemble a local preview from the locked Windows x64 release.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$OutputPath)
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
    # Fetch the third-party player separately. Do not redistribute a local copy.
    'Install-Editor.ps1' = Join-Path $PSScriptRoot 'Install-Editor.ps1'
    'Install-Video.ps1' = Join-Path $PSScriptRoot 'Install-Video.ps1'
    'Install-UltraPXL.ps1' = Join-Path $PSScriptRoot 'Install-UltraPXL.ps1'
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
foreach ($package in ($graph.packages | Where-Object source | Sort-Object name, version)) {
    $id = "$($package.name) $($package.version)"
    [void]$notices.AppendLine().AppendLine("===== $id =====").AppendLine($package.license)
    [void]$notices.AppendLine("https://crates.io/crates/$($package.name)/$($package.version)")
    $dir = Split-Path -Parent $package.manifest_path
    $texts = @(Get-ChildItem -LiteralPath $dir -File | Where-Object {
        $_.Name -match '^(LICENSE|NOTICE|COPYING|COPYRIGHT|UNLICENSE)' -or $_.FullName -eq $package.license_file
    } | Sort-Object Name)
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
