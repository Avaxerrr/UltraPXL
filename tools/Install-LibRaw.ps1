# Stage the optional camera RAW runtime beside Cargo binaries and tests.
# The pinned Win64 archive includes the corresponding source and notices.
[CmdletBinding()]
param(
    [string]$TargetDirectory = $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot '..\target' }),
    [string]$Archive
)
$ErrorActionPreference = 'Stop'
$version = '0.22.3'
$file = "LibRaw-$version-Win64.zip"
$source = "https://www.libraw.org/data/$file"
$hash = '4E2213A0B10E32199A30B9114A61376CDB40F94DF861262B4A6DCA659701276B'
$cache = Join-Path $TargetDirectory 'libraw-dist'
New-Item -ItemType Directory -Path $cache -Force | Out-Null
if (-not $Archive) {
    $Archive = Join-Path $cache $file
    if (-not (Test-Path -LiteralPath $Archive -PathType Leaf)) {
        Invoke-WebRequest -Uri $source -OutFile $Archive -UseBasicParsing
    }
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$archivePath = (Resolve-Path -LiteralPath $Archive).ProviderPath
$stream = [System.IO.File]::OpenRead($archivePath)
try {
    if ((Get-FileHash -InputStream $stream -Algorithm SHA256).Hash -ne $hash) {
        throw "Unexpected SHA-256 for $file. Check the download at $archivePath."
    }
    $stream.Position = 0
    $zip = [System.IO.Compression.ZipArchive]::new($stream, [System.IO.Compression.ZipArchiveMode]::Read)
    try {
        foreach ($profile in 'debug', 'release', 'debug\deps', 'release\deps') {
            $folder = Join-Path $TargetDirectory "$profile\raw"
            New-Item -ItemType Directory -Path $folder -Force | Out-Null
            $folder = (Resolve-Path -LiteralPath $folder).ProviderPath
            foreach ($name in 'bin/libraw.dll', 'COPYRIGHT', 'LICENSE.CDDL', 'LICENSE.LGPL') {
                $entry = $zip.GetEntry("LibRaw-$version/$name")
                $out = Join-Path $folder $entry.Name
                if ($name -eq 'bin/libraw.dll' -and (Test-Path -LiteralPath $out -PathType Leaf) -and
                    (Get-FileHash -LiteralPath $out -Algorithm SHA256).Hash -eq '2C4DF36D9011267FD3FFD5C23E80D69D5F42C3D503F03AC02448F5C8A7FE0FA2') {
                    continue
                }
                [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $out, $true)
            }
            "LibRaw $version, unmodified Win64 binary. Source, binary and license texts available at $source (SHA-256 $hash)." |
                Set-Content -LiteralPath (Join-Path $folder 'SOURCE.txt') -Encoding ASCII
            Write-Output "Staged LibRaw $version in $folder"
        }
    } finally {
        $zip.Dispose()
    }
} finally {
    $stream.Dispose()
}
