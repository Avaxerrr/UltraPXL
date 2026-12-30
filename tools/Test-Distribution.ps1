#Requires -Version 7.2
# Exercise only the exact packages built locally from trusted sources.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Directory,
    [string]$Version = '0.3.0-beta.1',
    [string]$PreviousSetup,
    [switch]$Signed
)
$ErrorActionPreference = 'Stop'
$dir=(Resolve-Path -LiteralPath $Directory).ProviderPath
$setup=Join-Path $dir "UltraPXL-$Version-Setup-x64.exe"
$zip=Join-Path $dir "UltraPXL-$Version-Portable-x64.zip"
foreach ($file in $setup,$zip) {
    $expected=(Get-Content -LiteralPath "$file.sha256" -Raw).Trim()
    $hash=(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($expected -cne "$hash  $([IO.Path]::GetFileName($file))") { throw "Checksum mismatch for $file" }
}
if ($Signed) { & "$PSScriptRoot/Sign-Update.ps1" -VerifyOnly -Version $Version -Installer $setup }
$test = (New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) "ultrapxl-distribution-$([guid]::NewGuid())")).FullName
$box=(New-Item -ItemType Directory -Path (Join-Path $test 'isolated')).FullName
$portable=Join-Path $test 'portable'
# Inspect only the disposable hive, never the user's Windows defaults.
if (!('UltraPXL.SandboxHive' -as [type])) {
    Add-Type -Namespace UltraPXL -Name SandboxHive -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("advapi32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, ExactSpelling = true)]
public static extern int RegLoadAppKeyW(string file, out Microsoft.Win32.SafeHandles.SafeRegistryHandle key, int access, int options, int reserved);
'@
}
function Assert-TypeLabels([string]$Hive, [hashtable]$Types) {
    $handle=$null
    $errorCode=[UltraPXL.SandboxHive]::RegLoadAppKeyW((Join-Path $box $Hive),[ref]$handle,0x20019,0,0)
    if ($errorCode) { throw "Cannot read sandbox hive ($errorCode)" }
    $registry=[Microsoft.Win32.RegistryKey]::FromHandle($handle)
    try {
        foreach ($item in $Types.GetEnumerator()) {
            $key=$registry.OpenSubKey("Software\Classes\UltraPXL.$($item.Key)")
            try {
                if (!$key -or $key.GetValue('') -cne $item.Value) { throw "Wrong Explorer label for $($item.Key)" }
            } finally { if ($key) { $key.Dispose() } }
        }
    } finally {
        $registry.Dispose()
        $handle.Dispose()
    }
}
function Invoke-PackageAction([string]$Action,[string[]]$Options=@(),[string]$Package=$setup) {
    $result=& $Package $Action --sandbox $box --json @Options | Out-String | ConvertFrom-Json
    if ($LASTEXITCODE -or !$result.success) { throw "$Action failed. $($result.error)" }
    $result
}
try {
    [IO.Compression.ZipFile]::ExtractToDirectory($zip,$portable)
    $allowed=@('UltraPXL.exe','UltraPXL.portable','THIRD-PARTY.txt','LICENSE','PRIVACY.md',
        'raw/vcruntime140.dll','raw/vcruntime140_1.dll','raw/msvcp140.dll','raw/vcomp140.dll',
        'raw/libraw.dll','raw/libraw-parallel.dll','raw/LICENSE.LGPL','raw/LICENSE.CDDL','raw/SOURCE.txt','raw/COPYRIGHT',
        'video/vulkan-1.dll','video/VulkanRT-License.txt','video/ffmpeg.exe','video/mpv.exe','video/COPYING.GPLv3','video/FFmpeg.txt','video/LICENSE.GPL','video/Copyright','video/SOURCE.txt')
    $actual=@(Get-ChildItem -LiteralPath $portable -File -Recurse -Force | ForEach-Object { [IO.Path]::GetRelativePath($portable,$_.FullName).Replace('\','/') })
    & "$PSScriptRoot/Install-VulkanLoader.ps1" -Directory "$portable/video" -VerifyOnly
    if (Compare-Object $allowed $actual) {throw 'Unexpected portable contents'}
    if ((Get-Item -LiteralPath "$portable/UltraPXL.exe").VersionInfo.ProductVersion -ne $Version) { throw 'Wrong portable version' }
    if ($PreviousSetup) {
        $first=Invoke-PackageAction install @('--extensions','jpg,webp,mp4,mp3') $PreviousSetup
        $old=& $setup upgrade --sandbox $box --silent --wait-for-close | Out-String
        if ($LASTEXITCODE) {throw 'Silent upgrade failed'}
        $result=Invoke-PackageAction status
        if ($result.installed_version -ne $Version -or (Compare-Object $result.registered_extensions @('jpg','webp','mp4','mp3'))) { throw 'Upgrade lost selected formats' }
        'Silent upgrade retained file associations.'
    } else {
        $result=Invoke-PackageAction install @('--extensions','jpg,webp,dng,dvr-ms,mp4,flac,m3u,upxl')
        if ($result.registered_extensions.Count -ne 8) { throw 'Unexpected file type selection' }
    }
    Assert-TypeLabels 'registry.dat' @{
        'Document'='UltraPXL image'; 'Document.2'='UltraPXL video'; 'Document.3'='UltraPXL audio'
        'File.webp'='WEBP image'; 'File.mp4'='MP4 video'
    }
    if (!$PreviousSetup) {
        Assert-TypeLabels 'registry.dat' @{
            'File.dng'='DNG RAW image'; 'File.m3u'='M3U playlist'; 'File.upxl'='UltraPXL project'
        }
    }
    $installed=$result.directory
    if ($installed -ne (Join-Path $box 'LocalAppData/Programs/UltraPXL')) {throw 'Unexpected install path'}
    if (Test-Path -LiteralPath "$installed/UltraPXL.portable") {throw 'Installed copy would use portable settings'}
    foreach($item in $allowed | Where-Object {$_ -ne 'UltraPXL.portable'}) {
        if((Get-FileHash -LiteralPath "$installed/$item").Hash -ne (Get-FileHash -LiteralPath "$portable/$item").Hash) {throw "Payload mismatch $item"}
    }
    # Launch only after the installed files match the archive. Decode a frame
    # using both bundled tools without opening a device or requesting audio.
    $fixture = Join-Path $PSScriptRoot '../crates/ultrapxl-image/tests/fixtures/grid.png'
    & "$installed/video/mpv.exe" --no-config --ao=null --vo=null --frames=1 -- $fixture | Out-Null
    if ($LASTEXITCODE) { throw "Installed mpv failed with exit $LASTEXITCODE" }
    & "$portable/video/ffmpeg.exe" -nostdin -loglevel error -i $fixture -frames:v 1 -f null -
    if ($LASTEXITCODE) { throw "Portable FFmpeg failed with exit $LASTEXITCODE" }
    $null=Invoke-PackageAction verify
    $null=Invoke-PackageAction repair
    $null=Invoke-PackageAction verify
    $machine=Invoke-PackageAction install @('--all-users','--desktop','true','--extensions','heic,mkv,flac')
    Assert-TypeLabels 'machine.dat' @{
        'File.heic'='HEIC image'; 'File.mkv'='MKV video'; 'File.flac'='FLAC audio'
    }
    $shared=Join-Path $box 'Program Files/UltraPXL'
    $links=@("$box/CommonPrograms/UltraPXL.lnk","$box/PublicDesktop/UltraPXL.lnk")
    if ($machine.scope -ne 'machine' -or $machine.directory -ne $shared -or
        (Compare-Object $machine.registered_extensions @('heic','mkv','flac'))) {throw 'Unexpected shared install'}
    foreach($link in $links) { if (!(Test-Path -LiteralPath $link)) { throw "Missing common shortcut $link" } }
    if ((Get-FileHash -LiteralPath "$shared/UltraPXL.exe").Hash -ne (Get-FileHash -LiteralPath "$portable/UltraPXL.exe").Hash) { throw 'Shared viewer differs' }
    $null=Invoke-PackageAction verify @('--all-users')
    $null=Invoke-PackageAction repair @('--all-users')
    $null=Invoke-PackageAction verify @('--all-users')
    $null=Invoke-PackageAction uninstall @('--all-users')
    foreach($item in $links + @("$shared/UltraPXL.exe")) {
        if (Test-Path -LiteralPath $item) { throw "Shared installation leftover $item" }
    }
    $null=Invoke-PackageAction verify
    $null=Invoke-PackageAction uninstall
    if (Test-Path -LiteralPath "$installed/UltraPXL.exe") {throw 'Uninstall failed'}
    & "$PSScriptRoot/Test-UltraPXL.ps1" -Executable "$portable/UltraPXL.exe" -Features -Rounds 1
    if (!(Test-Path -LiteralPath "$portable/Data/window.ini")) { throw 'Portable settings missing' }
    'Distribution inventory, payload hashes, both isolated setup scopes, repair, removal and portable preferences passed.'
} finally {
    $root=[IO.Path]::GetTempPath().TrimEnd('\')
    $folder=Get-Item -LiteralPath $test
    if ($folder.Parent.FullName -eq $root -and $folder.Name -match '^ultrapxl-distribution-[a-f0-9-]{36}$' -and
        !($folder.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
        !(Get-ChildItem -LiteralPath $test -Force -Attributes ReparsePoint -Recurse | Select-Object -First 1)) {
        Remove-Item -LiteralPath $folder.FullName -Force -Recurse
    }
}
