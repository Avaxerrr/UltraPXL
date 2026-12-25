#Requires -Version 5.1
# Both pinned media tools import vulkan-1.dll before choosing a renderer.
# Stage only the x64 loader and notice. Never install drivers or change PATH.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Directory, [switch]$VerifyOnly)
$ErrorActionPreference = 'Stop'
$folder = Get-Item -LiteralPath $Directory
if (!$folder.PSIsContainer -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Expected a local video directory' }
$base = 'VulkanRT-X64-1.4.370.0-Components'
$files = @{
    'x64/vulkan-1.dll' = '9498883131FF5CF0519700BDCDA52713C917B2355CC277AF8FADE5FD2FE45969'
    'VulkanRT-License.txt' = '404DEB98DABF3E54BF9070D59676B31D69A3DA2F9F6E56BDF09AD315C04C718C'
}
$archive = $null
$zip = $null
try {
    foreach ($entry in $files.Keys) {
        $path = Join-Path $folder.FullName ([IO.Path]::GetFileName($entry))
        if (!$VerifyOnly -and !(Test-Path -LiteralPath $path)) {
            if (!$zip) {
                Add-Type -AssemblyName System.IO.Compression.FileSystem
                $archive = [IO.Path]::GetTempFileName()
                Invoke-WebRequest -Uri "https://sdk.lunarg.com/sdk/download/1.4.370.0/windows/$base.zip" -OutFile $archive -UseBasicParsing
                if ((Get-FileHash -LiteralPath $archive).Hash -ne 'C6DA9E9A9CD77302E93FA4D1C5E1BBE7587ABAD80108D5DBEBEBE0D9EE9DD82F') {
                    throw 'Unexpected SHA-256 for LunarG Vulkan runtime components'
                }
                $zip = [IO.Compression.ZipFile]::OpenRead($archive)
            }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry("$base/$entry"), $path, $false)
        }
        if (((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            (Get-FileHash -LiteralPath $path).Hash -ne $files[$entry]) {
            throw "Unexpected Vulkan runtime file at $path"
        }
    }
} finally {
    if ($zip) { $zip.Dispose() }
    if ($archive) { Remove-Item -LiteralPath $archive -Force }
}
