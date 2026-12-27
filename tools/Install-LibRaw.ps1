# Stage the optional camera RAW runtime beside Cargo binaries and tests.
# The pinned Win64 archive includes the corresponding source and notices.
[CmdletBinding()]
param(
    [string]$TargetDirectory = $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot '..\target' }),
    [string]$Archive,
    [switch]$Parallel,
    [switch]$Gpu
)
$ErrorActionPreference = 'Stop'
if ($Gpu) { $Parallel = $true }
$rawSource = Join-Path $PSScriptRoot '../crates/ultrapxl-image/src/raw'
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
        if ($Parallel) {
            if ($env:VSCMD_ARG_TGT_ARCH -ne 'x64') {
                $locator = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
                $vs = & $locator -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
                if (-not $vs) { throw 'The parallel build requires Visual Studio x64 C++ tools.' }
                Import-Module (Join-Path $vs 'Common7\Tools\Microsoft.VisualStudio.DevShell.dll')
                Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64'
            }
            # Compile only the DLL, always in a fresh copy of the verified source.
            $scratch = Join-Path (Resolve-Path -LiteralPath $cache).ProviderPath ([guid]::NewGuid().ToString())
            [System.IO.Compression.ZipFileExtensions]::ExtractToDirectory($zip, $scratch)
            Push-Location (Join-Path $scratch "LibRaw-$version")
            try {
                # Apply the row-parallel changes to this pinned copy only.
                # Stop Git at the scratch directory so it cannot select the
                # parent checkout and silently skip the extracted files.
                $ceiling = $env:GIT_CEILING_DIRECTORIES
                try {
                    $env:GIT_CEILING_DIRECTORIES = $scratch
                    # Normalize CRLF checkouts, including blank context lines.
                    $patch = [IO.File]::ReadAllText("$rawSource\parallel.patch")
                    [IO.File]::WriteAllText("$scratch\parallel.patch", $patch.Replace([string][char]13, ''))
                    & git.exe apply --ignore-space-change "$scratch\parallel.patch"
                    if ($LASTEXITCODE) { throw 'Unexpected LibRaw postprocessing source' }
                } finally {
                    $env:GIT_CEILING_DIRECTORIES = $ceiling
                }
                $extra = @()
                if ($Gpu) {
                    # Modify only the freshly extracted, hash-checked build copy.
                    # Leave LibRaw's algorithm selection and border handling intact.
                    $ahd = (Resolve-Path 'src\demosaic\ahd_demosaic.cpp').Path
                    $sourceText = [IO.File]::ReadAllText($ahd)
                    $anchor = '    border_interpolate(5);'
                    if ([regex]::Matches($sourceText, [regex]::Escape($anchor)).Count -ne 1) {
                        throw 'Unexpected LibRaw AHD source'
                    }
                    $hook = $anchor + @'

    extern bool ultrapxl_ahd(libraw_data_t&, const libraw_callbacks_t&);
    if (ultrapxl_ahd(imgdata, callbacks)) return;
'@
                    [IO.File]::WriteAllText($ahd, $sourceText.Replace($anchor, $hook))
                    & fxc.exe /nologo /O3 /Gis /T cs_5_0 /E main /Fh shader.h /Vn shader "$rawSource\ahd.hlsl"
                    if ($LASTEXITCODE) { throw 'RAW compute shader compilation failed' }
                    & cl.exe /nologo /EHsc /MD /O2 /openmp /std:c++17 /I. /DLIBRAW_BUILDLIB /c "$rawSource\gpu.cpp" /Foobject\gpu.obj
                    if ($LASTEXITCODE) { throw 'RAW GPU extension compilation failed' }
                    $extra = @('LDFLAGS_DNG=object\gpu.obj d3d11.lib')
                }
                & nmake.exe /nologo /f Makefile.msvc COPT_OPT=/openmp @extra 'DLL=bin\parallel.dll' 'LIBDLL=lib\parallel.lib' 'bin\parallel.dll'
                if ($LASTEXITCODE) { throw "LibRaw build failed with exit code $LASTEXITCODE" }
                $built = (Resolve-Path -LiteralPath 'bin\parallel.dll').ProviderPath
            } finally {
                Pop-Location
            }
        }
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
            $accelerated = Join-Path $folder 'libraw-parallel.dll'
            if ($Parallel) { Copy-Item -LiteralPath $built -Destination $accelerated -Force }
            $notice = "LibRaw $version, stock Win64 binary. Source, binary and license texts available at $source (SHA-256 $hash)."
            if (Test-Path -LiteralPath $accelerated) {
                $notice += " libraw-parallel.dll built from the same source with Makefile.msvc COPT_OPT=/openmp and UltraPXL parallel.patch in crates/ultrapxl-image/src/raw."
                if ($Gpu) { $notice += " Includes the UltraPXL optional AHD hook and Direct3D 11 shader. See tools/Install-LibRaw.ps1 -Gpu." }
            }
            $notice |
                Set-Content -LiteralPath (Join-Path $folder 'SOURCE.txt') -Encoding ASCII
            Write-Output "Staged LibRaw $version in $folder"
        }
    } finally {
        $zip.Dispose()
    }
} finally {
    $stream.Dispose()
}
