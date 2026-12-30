#Requires -Version 7.2
# Create both complete offline editions. Never publish or change file associations.
[CmdletBinding()]
param(
    [string]$SetupWeave = (Join-Path $PSScriptRoot '..\..\SetupWeave'),
    [string]$OutputDirectory = (Join-Path $PSScriptRoot '..\target\dist'),
    [switch]$Sign
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").ProviderPath
$weave = (Resolve-Path -LiteralPath $SetupWeave).ProviderPath
$metadata = cargo metadata --manifest-path "$root/Cargo.toml" --locked --no-deps --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Cannot read the project manifest' }
$version = ($metadata.packages | Where-Object name -eq 'ultrapxl-desktop').version
$target = $metadata.target_directory
$release = Join-Path $target 'release'
$out = [IO.Directory]::CreateDirectory([IO.Path]::GetFullPath($OutputDirectory)).FullName
$zip = Join-Path $out "UltraPXL-$version-Portable-x64.zip"
$setup = Join-Path $out "UltraPXL-$version-Setup-x64.exe"
foreach ($file in $zip,$setup,"$zip.sha256","$setup.sha256","$setup.sig") {
    if (Test-Path -LiteralPath $file) { throw "Choose a fresh output directory. $file already exists." }
}
# Rust embeds dependency source locations even when debug symbols are
# stripped. Append remappings to each workspace's existing static CRT flags.
$sources = [ordered]@{
    profile = [Environment]::GetFolderPath('UserProfile')
    cargo = $env:CARGO_HOME
    viewer = $root
    setup = $weave
}
$flags = @(foreach ($source in $sources.GetEnumerator()) {
    if ($source.Value) { "--remap-path-prefix=$($source.Value)=/$($source.Key)" }
})
$configFlag = 'target.x86_64-pc-windows-msvc.rustflags=' + (ConvertTo-Json -InputObject $flags -Compress)
function Assert-PortableBuildPaths([string]$Binary) {
    $bytes = [IO.File]::ReadAllBytes($Binary)
    $text = [Text.Encoding]::Latin1.GetString($bytes)
    foreach ($path in $sources.Values) {
        if (!$path) { continue }
        foreach ($encoding in [Text.Encoding]::UTF8, [Text.Encoding]::Unicode) {
            $needle = [Text.Encoding]::Latin1.GetString($encoding.GetBytes("$path\"))
            if ($text.Contains($needle, [StringComparison]::Ordinal)) {
                throw "Local source path embedded in $Binary. Check for overriding Rust flags."
            }
        }
    }
}
Push-Location -LiteralPath $root
try { cargo build --config $configFlag --release --locked --workspace } finally { Pop-Location }
if ($LASTEXITCODE) { throw 'UltraPXL build failed' }
Assert-PortableBuildPaths "$release/UltraPXL.exe"
if (!(Test-Path -LiteralPath "$release/raw/libraw-parallel.dll") -or
    !(Test-Path -LiteralPath "$release/raw/SOURCE.txt") -or
    !(Select-String -LiteralPath "$release/raw/SOURCE.txt" -SimpleMatch 'parallel.patch') -or
    !(Select-String -LiteralPath "$release/raw/SOURCE.txt" -SimpleMatch 'UltraPXL optional AHD hook')) {
    & "$PSScriptRoot/Install-LibRaw.ps1" -TargetDirectory $target -Gpu
}
& "$PSScriptRoot/Prepare-Media.ps1" -Release $release
$icon=Get-ChildItem -LiteralPath "$release/build" -Recurse -File -Filter UltraPXL.ico | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1
if (!$icon) { throw 'The release build must provide an icon' }
$old=@($env:SETUP_PRODUCT,$env:SETUP_ICON,$env:SETUP_VERSION,$env:CARGO_TARGET_DIR)
Push-Location -LiteralPath $weave
try {
    $env:SETUP_PRODUCT='UltraPXL'
    $env:SETUP_VERSION=$version
    $env:SETUP_ICON=$icon.FullName
    $env:CARGO_TARGET_DIR=Join-Path $target 'setupweave'
    cargo build --config $configFlag --release --locked --workspace
    if ($LASTEXITCODE) { throw 'SetupWeave build failed' }
    Assert-PortableBuildPaths "$env:CARGO_TARGET_DIR/release/installer-runtime.exe"
    $builder=Join-Path $env:CARGO_TARGET_DIR 'release/installer-builder.exe'
} finally {
    $env:SETUP_PRODUCT,$env:SETUP_ICON,$env:SETUP_VERSION,$env:CARGO_TARGET_DIR=$old
    Pop-Location
}
& "$PSScriptRoot/Package-UltraPXL.ps1" -OutputPath $zip -Full
$stage=(New-Item -ItemType Directory -Path "$target/package-$([guid]::NewGuid())").FullName
$payload=Join-Path $stage 'payload'
[IO.Compression.ZipFile]::ExtractToDirectory($zip,$payload)
Copy-Item -LiteralPath "$weave/LICENSE" -Destination "$payload/SETUP-LICENSE.txt"
$files=@(Get-ChildItem -LiteralPath $payload -File -Recurse | Where-Object Name -ne 'UltraPXL.portable' |
    ForEach-Object { [IO.Path]::GetRelativePath($payload,$_.FullName).Replace('\','/') } | Sort-Object)
$src=Join-Path $root 'crates'
function Read-UltraExtensions($file){
 $s=Get-Content -LiteralPath "$src/$file" -Raw
 $table=[regex]::Match($s,'(?s)pub const (?:RAW_)?EXTENSIONS:.*?= &\[(.*?)\];')
 if (!$table.Success){throw $file}
 [regex]::Matches($table.Groups[1].Value,'"([^"]+)"') | ForEach-Object {$_.Groups[1].Value}
}
$audio=Read-UltraExtensions 'ultrapxl-desktop/src/runtime/audio.rs'
$groups=[ordered]@{
 Photos=@(Read-UltraExtensions 'ultrapxl-image/src/lib.rs')
 'Camera RAW'=@(Read-UltraExtensions 'ultrapxl-image/src/still.rs')
 Video=@(Read-UltraExtensions 'ultrapxl-desktop/src/runtime/video.rs')
 Audio=@($audio | Where-Object {$_ -notin 'm3u','m3u8','cue'})
 Playlists=@('m3u','m3u8','cue')
 Projects=@('upxl')
}
$all=@($groups.Values | ForEach-Object {$_})
"Total $($all.Count) unique $(@($all|Sort-Object -Unique).Count)"
if($all.Count -ne @($all | Sort-Object -Unique).Count) { throw 'Overlapping media extensions' }
$toml=@"
schema_version = 3
[app]
id = "com.avaxerrr.ultrapxl"
name = "UltraPXL"
publisher = "Avaxerrr"
version = "$version"
executable = "UltraPXL.exe"
allow_machine = true
[shortcuts]
desktop = false
start_menu = true
[appearance]
accent = "#82cfff"
style = "media"
[payload]
files = $(ConvertTo-Json -InputObject $files -Compress)
[associations]
primary_name = "Photos"
enabled = true
argument_separator = false
default_icon = 1
thumbnail_overlays = true
"@
foreach($name in $groups.Keys){
 if($name -ne 'Photos'){$toml += "`n[[associations.groups]]`nname = `"$name`""}
 $toml+="`nextensions = "+(ConvertTo-Json -InputObject $groups[$name] -Compress)
}

# Existing Windows defaults still refer to shared classes. Give them
# category labels and advertise a more specific type for each new choice.
$toml += @"

[associations.class_labels]
default = "UltraPXL image"
2 = "UltraPXL video"
3 = "UltraPXL audio"
4 = "UltraPXL project"

[associations.type_names]
"@
$kinds = @{Photos='image'; 'Camera RAW'='RAW image'; Video='video'; Audio='audio'; Playlists='playlist'; Projects='project'}
foreach ($group in $groups.GetEnumerator()) {
    foreach ($ext in $group.Value) {
        $label = "$($ext.ToUpperInvariant()) $($kinds[$group.Key])"
        if ($ext -eq 'cue') { $label = 'CUE sheet' }
        if ($ext -eq 'upxl') { $label = 'UltraPXL project' }
        $toml += "`n$ext = `"$label`""
    }
}

$toml+="`n[associations.icons]"
foreach ($item in @{Video=2; Audio=3; Playlists=3; Projects=4}.GetEnumerator()) {
    foreach ($ext in $groups[$item.Key]) { $toml+="`n$ext = $($item.Value)" }
}
foreach ($item in @{play='Play with UltraPXL'; enqueue='Add to UltraPXL queue'}.GetEnumerator()) {
    $toml+="`n[associations.verbs.$($item.Key)]`nlabel = `"$($item.Value)`"`nextensions = "+(ConvertTo-Json -InputObject $groups.Audio -Compress)
}
$editable = @($groups.Photos + $groups['Camera RAW'] + $groups.Video + $groups.Audio)
$toml += @"

[associations.verbs.edit]
label = "Edit with UltraPXL"
single = true
icon = 4
extensions = $(ConvertTo-Json -InputObject $editable -Compress)
"@
$config=Join-Path $stage 'installer.toml'
$toml | Set-Content -LiteralPath $config -Encoding utf8
& $builder build --config $config --source $payload --output $setup --json
if ($LASTEXITCODE) { throw 'SetupWeave packaging failed' }
& "$PSScriptRoot/Resolve-NativeRuntime.ps1" -Release $release -Setup $setup
if ($Sign) { & "$PSScriptRoot/Sign-Update.ps1" -Version $version -Installer $setup }
foreach ($file in $setup,$zip) {
    $digest=(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    "$digest  $([IO.Path]::GetFileName($file))" | Set-Content -LiteralPath "$file.sha256" -Encoding ascii
}
# Discard only the temporary extraction we just created. Keep the small
# manifest for review alongside build diagnostics outside the distribution.
$expected=Join-Path $stage 'payload'
if ((Resolve-Path -LiteralPath $payload).ProviderPath -eq $expected -and
    (Split-Path -Parent $stage) -eq $target -and (Split-Path -Leaf $stage) -match '^package-[0-9a-f-]{36}$' -and
    !((Get-Item -LiteralPath $payload).Attributes -band [IO.FileAttributes]::ReparsePoint) -and
    !(Get-ChildItem -LiteralPath $payload -Force -Recurse -Attributes ReparsePoint | Select-Object -First 1)) {
    Remove-Item -LiteralPath $payload -Recurse -Force
}
"Local packages in $out. SetupWeave manifest in $config."
