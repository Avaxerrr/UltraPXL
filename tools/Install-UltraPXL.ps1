# Run in 64-bit PowerShell. In a portable build place this script beside UltraPXL.exe.
[CmdletBinding(DefaultParameterSetName='Install')]
param(
    [Parameter(ParameterSetName='Install')]
    [Parameter(ParameterSetName='Test')]
    [string]$Source,
    [Parameter(ParameterSetName='Install')]
    [switch]$Register,
    [Parameter(ParameterSetName='Remove', Mandatory)]
    [switch]$Uninstall,
    [Parameter(ParameterSetName='Test', Mandatory)]
    [switch]$Test
)
$ErrorActionPreference = 'Stop'
if (-not [Environment]::Is64BitProcess) { throw 'Use 64-bit PowerShell.' }

# The portable script runs without a checkout. -Test checks this list against both Rust tables.
$extensions = @(
    'jpg','jpeg','jfif','jpe','png','bmp','gif','webp','tif','tiff','ico','apng',
    'heic','heif','avif','avis','jxl','qoi','tga','pbm','pgm','ppm','pam','pnm','svg',
    'psd','hdr','exr','ff','farbfeld',
    'cr2','cr3','nef','nrw','dng','arw','orf','rw2','raf','pef','srw'
)
$runtime = @('raw\libraw.dll','raw\COPYRIGHT','raw\LICENSE.LGPL','raw\LICENSE.CDDL','raw\SOURCE.txt')
$video = @('video\mpv.exe','video\Copyright','video\LICENSE.GPL','video\SOURCE.txt')
$loader = @('video\vulkan-1.dll','video\VulkanRT-License.txt')
$parallel = 'raw\libraw-parallel.dll'
$scriptFile = 'Install-UltraPXL.ps1'
$uninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\UltraPXL'
$capabilities = 'Software\UltraPXL\Capabilities'
$progId = 'UltraPXL.Image'
$class = "Software\Classes\$progId"
$root = [Microsoft.Win32.Registry]::CurrentUser

# Value names, including the empty ProgID default, are always defined by this script.
function Get-Entries([string]$Version, [bool]$Associations, [string]$PowerShellPath) {
    $exe = Join-Path $destination 'UltraPXL.exe'
    $uninstaller = Join-Path $destination $scriptFile
    $entries = [ordered]@{}
    $entries[$uninstallKey] = @{
        DisplayName = 'UltraPXL'
        DisplayVersion = $Version
        DisplayIcon = ('"{0}",0' -f $exe)
        InstallLocation = $destination
        UninstallString = ('"{0}" -NoProfile -File "{1}" -Uninstall' -f $PowerShellPath,$uninstaller)
    }
    if ($Associations) {
        $entries[$class] = @{ '' = 'UltraPXL image' }
        $entries["$class\DefaultIcon"] = @{ '' = ('"{0}",0' -f $exe) }
        $entries["$class\shell\open\command"] = @{ '' = ('"{0}" "%1"' -f $exe) }
        $entries[$capabilities] = @{
            ApplicationName = 'UltraPXL'
            ApplicationDescription = 'View photos and animated images.'
            ApplicationIcon = ('"{0}",0' -f $exe)
        }
        $types = @{}
        foreach ($ext in $extensions) {
            $types[".$ext"] = $progId
            $entries["Software\Classes\.$ext\OpenWithProgids"] = @{ $progId = '' }
        }
        $entries["$capabilities\FileAssociations"] = $types
        $entries['Software\RegisteredApplications'] = @{ UltraPXL = $capabilities }
    }
    return $entries
}

function Test-PlainPath([string]$Path) {
    if (Test-Path -LiteralPath $Path) {
        $item = Get-Item -LiteralPath $Path -Force
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Refusing to follow a link at $Path."
        }
    }
}

function Remove-OwnedItems($Receipt) {
    Test-PlainPath $destination
    Test-PlainPath (Join-Path $destination 'video')
    Test-PlainPath (Join-Path $destination 'raw')
    $entries = Get-Entries $Receipt.Version $Receipt.Registered $Receipt.PowerShellPath
    foreach ($path in $entries.Keys) {
        $key = $root.OpenSubKey($path, $true)
        if (!$key) { continue }
        try {
            foreach ($name in $entries[$path].Keys) {
                if ($key.GetValueNames() -contains $name -and
                    $key.GetValueKind($name) -eq 'String' -and
                    $key.GetValue($name) -ceq $entries[$path][$name]) {
                    $key.DeleteValue($name)
                }
            }
        } finally { $key.Dispose() }
    }
    # Remove only empty keys this installation created, deepest first.
    foreach ($path in ($Receipt.Created | Sort-Object Length -Descending)) {
        if (!($entries.Keys | Where-Object { $_ -eq $path -or $_.StartsWith("$path\") })) { continue }
        $key = $root.OpenSubKey($path)
        if (!$key) { continue }
        $empty = $key.ValueCount -eq 0 -and $key.SubKeyCount -eq 0
        $key.Dispose()
        if ($empty) { $root.DeleteSubKey($path, $false) }
    }

    foreach ($name in (@('UltraPXL.exe', $scriptFile, $parallel, 'LICENSE', 'THIRD-PARTY.txt', 'StartMenu') + $runtime + $video + $loader)) {
        $file = if ($name -eq 'StartMenu') { $shortcut } else { Join-Path $destination $name }
        $hash = $Receipt.Files.$name
        if (!$hash -or !(Test-Path -LiteralPath $file -PathType Leaf)) { continue }
        Test-PlainPath $file
        if ((Get-FileHash -LiteralPath $file).Hash -eq $hash) {
            Remove-Item -LiteralPath $file
        } else {
            Write-Warning "Preserving modified file $file."
        }
    }
    if (Test-Path -LiteralPath $manifest) { Remove-Item -LiteralPath $manifest }
    foreach ($dir in @((Join-Path $destination 'raw'),(Join-Path $destination 'video'),$destination)) {
        if ((Test-Path -LiteralPath $dir -PathType Container) -and !(Get-ChildItem -LiteralPath $dir -Force)) {
            [IO.Directory]::Delete($dir, $false)
        }
    }
}

function Remove-Viewer {
    Test-PlainPath $destination
    Test-PlainPath $manifest
    $exe = Join-Path $destination 'UltraPXL.exe'
    if (Get-Process -Name UltraPXL -ErrorAction SilentlyContinue | Where-Object Path -eq $exe) {
        throw 'Close the installed viewer before uninstalling it.'
    }
    $receipt = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json
    if ($receipt.Location -ne $destination -or $receipt.Product -ne 'UltraPXL' -or !$receipt.Files.'UltraPXL.exe') {
        throw 'Invalid UltraPXL installation receipt.'
    }
    Remove-OwnedItems $receipt
    return $receipt.Registered
}

function Install-Viewer([bool]$Associations) {
    if ((Test-Path -LiteralPath $destination) -or (Test-Path -LiteralPath $shortcut)) {
        throw 'UltraPXL destination or shortcut already exists. Uninstall the previous copy first.'
    }
    $sourceExe = Get-Item -LiteralPath (Join-Path $Source 'UltraPXL.exe')
    $version = $sourceExe.VersionInfo.ProductVersion
    if (!$version -or $sourceExe.VersionInfo.ProductName -ne 'UltraPXL') { throw 'Unexpected viewer executable.' }
    $license = Join-Path $Source 'LICENSE'
    if (!(Test-Path -LiteralPath $license -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $PSScriptRoot '..\crates\ultrapxl-desktop\Cargo.toml'))) {
        # A direct Cargo build keeps the project license in the checkout.
        $license = Join-Path $PSScriptRoot '..\LICENSE'
    }
    if (!(Test-Path -LiteralPath $license -PathType Leaf)) { throw 'Missing UltraPXL LICENSE.' }
    $files = @('UltraPXL.exe',$scriptFile,'LICENSE')
    if (Test-Path -LiteralPath (Join-Path $Source 'THIRD-PARTY.txt')) { $files += 'THIRD-PARTY.txt' }
    if (Test-Path -LiteralPath (Join-Path $Source 'raw\libraw.dll')) {
        $files += $runtime
        if (Test-Path -LiteralPath (Join-Path $Source $parallel)) { $files += $parallel }
    }
    if (Test-Path -LiteralPath (Join-Path $Source 'video\mpv.exe')) {
        $files += $video
        if (Test-Path -LiteralPath (Join-Path $Source 'video\vulkan-1.dll')) { $files += $loader }
    }
    $hostName = if ($PSVersionTable.PSEdition -eq 'Core') { 'pwsh.exe' } else { 'powershell.exe' }
    $powerShellPath = (Get-Item -LiteralPath (Join-Path $PSHOME $hostName)).FullName
    $entries = Get-Entries $version $Associations $powerShellPath
    foreach ($path in $entries.Keys) {
        $key = $root.OpenSubKey($path)
        if (!$key) { continue }
        try {
            if ($path -in @($uninstallKey, $class, $capabilities)) { throw "Existing registration at $path." }
            foreach ($name in $entries[$path].Keys) {
                if ($key.GetValueNames() -contains $name) { throw "Existing application value at $path." }
            }
        } finally { $key.Dispose() }
    }

    $receipt = @{
        Product = 'UltraPXL'
        Location = $destination
        Version = $version
        Registered = $Associations
        PowerShellPath = $powerShellPath
        Files = @{}
        Created = @()
    }
    New-Item -ItemType Directory -Path $destination | Out-Null
    try {
        foreach ($name in $files) {
            $from = switch ($name) {
                $scriptFile { $PSCommandPath }
                'LICENSE' { $license }
                default { Join-Path $Source $name }
            }
            $to = Join-Path $destination $name
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to)) | Out-Null
            [IO.File]::Copy($from, $to, $false)
            $receipt.Files[$name] = (Get-FileHash -LiteralPath $to).Hash
        }
        $shell = New-Object -ComObject WScript.Shell
        $link = $shell.CreateShortcut($shortcut)
        $link.TargetPath = Join-Path $destination 'UltraPXL.exe'
        $link.WorkingDirectory = $destination
        $link.Save()
        $receipt.Files.StartMenu = (Get-FileHash -LiteralPath $shortcut).Hash
        foreach ($path in $entries.Keys) {
            $part = ''
            foreach ($component in $path.Split('\')) {
                $part = if ($part) { "$part\$component" } else { $component }
                $key = $root.OpenSubKey($part)
                if (!$key) {
                    $key = $root.CreateSubKey($part)
                    $receipt.Created += $part
                }
                $key.Dispose()
            }
            $key = $root.OpenSubKey($path, $true)
            try {
                foreach ($name in $entries[$path].Keys) {
                    $key.SetValue($name, $entries[$path][$name], 'String')
                }
            } finally { $key.Dispose() }
        }
        $receipt | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $manifest -Encoding UTF8
    } catch {
        Remove-OwnedItems $receipt
        throw
    }
}

function Test-Installer {
    $src = Join-Path $PSScriptRoot '..\crates\ultrapxl-image\src'
    $expected = foreach ($file in 'lib.rs','still.rs') {
        $body = Get-Content -Raw -LiteralPath (Join-Path $src $file)
        $table = [regex]::Match($body,'(?s)pub const (?:RAW_)?EXTENSIONS:.*?= &\[(.*?)\];')
        foreach ($match in [regex]::Matches($table.Groups[1].Value, '"([a-z0-9]+)"')) {
            $match.Groups[1].Value
        }
    }
    if (Compare-Object $extensions $expected) { throw 'Installer extensions differ from the Rust tables.' }

    # Substitute both destinations and the registry root before running either path.
    $id = [guid]::NewGuid().ToString('N')
    $scratch = Join-Path ([IO.Path]::GetTempPath()) "UltraPXL test $id"
    $destination = Join-Path $scratch 'Viewer'
    $shortcut = Join-Path $scratch 'UltraPXL.lnk'
    $manifest = Join-Path $destination 'install.json'
    $branch = "Software\UltraPXL-Test-$id"
    New-Item -Path $scratch -ItemType Directory | Out-Null
    $root = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($branch)
    try {
        Install-Viewer $false
        if ((Test-Path -LiteralPath (Join-Path $Source 'video\mpv.exe')) -and
            !(Test-Path -LiteralPath (Join-Path $destination 'video\mpv.exe'))) { throw 'Video runtime missing.' }
        $expectedLicense = Get-FileHash -LiteralPath (Join-Path $PSScriptRoot '..\LICENSE')
        $installedLicense = Get-FileHash -LiteralPath (Join-Path $destination 'LICENSE')
        if ($installedLicense.Hash -ne $expectedLicense.Hash) { throw 'Installed license differs from the project license.' }
        if ($root.OpenSubKey('Software\Classes')) { throw 'Unexpected default registration.' }
        if ((Remove-Viewer) -or (Test-Path -LiteralPath $destination) -or (Test-Path -LiteralPath $shortcut) -or $root.SubKeyCount) {
            throw 'Plain uninstall left files or registration behind.'
        }
        $existing = $root.CreateSubKey('Software\Classes\.png')
        $existing.SetValue('', 'Existing.Photo')
        $app = $root.CreateSubKey('Software\RegisteredApplications')
        $app.SetValue('UltraPXL','Keep existing')
        $refused = $false
        try { Install-Viewer $true } catch { $refused = $_.Exception.Message -like 'Existing application value*' }
        if (!$refused -or $app.GetValue('UltraPXL') -ne 'Keep existing' -or (Test-Path -LiteralPath $destination)) {
            throw 'A conflicting registration must prevent installation.'
        }
        $app.DeleteValue('UltraPXL')
        $app.Dispose()
        Install-Viewer $true
        $exe = Join-Path $destination 'UltraPXL.exe'
        $shell = New-Object -ComObject WScript.Shell
        if ($shell.CreateShortcut($shortcut).TargetPath -ne $exe) { throw 'Broken shortcut.' }
        $open = $root.OpenSubKey("$class\shell\open\command")
        if ($open.GetValue('') -ne ('"{0}" "%1"' -f $exe)) { throw 'Broken file command.' }
        $open.Dispose()
        $types = $root.OpenSubKey("$capabilities\FileAssociations")
        foreach ($ext in $extensions) {
            $entry = $root.OpenSubKey("Software\Classes\.$ext\OpenWithProgids")
            if ($entry.GetValueNames() -notcontains $progId -or $types.GetValue(".$ext") -ne $progId) {
                throw "Missing $ext."
            }
            $entry.Dispose()
        }
        $types.Dispose()
        if ($existing.GetValue('') -ne 'Existing.Photo') { throw 'Changed existing file association.' }
        $sentinel = Join-Path $destination 'other.txt'
        Set-Content -LiteralPath $sentinel -Value 'unrelated'
        $shared = $root.OpenSubKey('Software\RegisteredApplications', $true)
        $shared.SetValue('Other','Preserve')
        $shared.Dispose()
        if (!(Remove-Viewer)) { throw 'Registration receipt not found.' }
        $shared = $root.OpenSubKey('Software\RegisteredApplications')
        if ($shared.GetValue('Other') -ne 'Preserve' -or $shared.GetValueNames() -contains 'UltraPXL' -or
            $existing.GetValue('') -ne 'Existing.Photo' -or $existing.SubKeyCount -or
            $root.OpenSubKey($class) -or $root.OpenSubKey($capabilities) -or
            (Test-Path -LiteralPath $exe) -or !(Test-Path -LiteralPath $sentinel)) {
            throw 'Uninstall failed to preserve unrelated data or remove owned data.'
        }
        $shared.Dispose()
        $existing.Dispose()
        Remove-Item -LiteralPath $sentinel
        [IO.Directory]::Delete($destination, $false)
        Write-Output "Isolated install and uninstall passed for $($extensions.Count) extensions."
    } finally {
        $root.Dispose()
        [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($branch, $false)
        # Leave a failed test directory for diagnosis. Never recursively remove it.
        if (!(Get-ChildItem -LiteralPath $scratch -Force)) { [IO.Directory]::Delete($scratch, $false) }
    }
}

if (!$Source) {
    $Source = if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'UltraPXL.exe')) {
        $PSScriptRoot
    } else {
        Join-Path $PSScriptRoot '..\target\release'
    }
}
if (!$Uninstall) { $Source = (Get-Item -LiteralPath $Source).FullName }
if ($Test) {
    Test-Installer
    return
}
$destination = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\UltraPXL'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'UltraPXL.lnk'
$manifest = Join-Path $destination 'install.json'
if ($Uninstall) {
    $notify = Remove-Viewer
    Write-Output 'UltraPXL removed. Personal preferences are preserved.'
} else {
    Install-Viewer $Register.IsPresent
    $notify = $Register
    Write-Output "Installed UltraPXL in $destination."
}
if ($notify) {
    Add-Type -Namespace UltraPXL -Name Shell -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("shell32.dll")]
public static extern void SHChangeNotify(int eventId, uint flags, System.IntPtr item1, System.IntPtr item2);
'@
    [UltraPXL.Shell]::SHChangeNotify(0x08000000,0,[IntPtr]::Zero,[IntPtr]::Zero)
}
