#Requires -Version 7.2
# Offline release authority. The only repository output of -Initialize is the public key.
[CmdletBinding(DefaultParameterSetName='Sign')]
param(
    [Parameter(Mandatory, ParameterSetName='Init')][switch]$Initialize,
    [Parameter(Mandatory, ParameterSetName='Sign')][string]$Installer,
    [Parameter(Mandatory, ParameterSetName='Sign')][ValidatePattern('^(?-i:\d+\.\d+\.\d+(?:-(?:beta|rc)\.[1-9]\d*)?)$')][string]$Version,
    [Parameter(ParameterSetName='Sign')][switch]$VerifyOnly,
    [string]$PublicKey = (Join-Path $PSScriptRoot 'update-key.hex'),
    [string]$KeyPath = (Join-Path $env:LOCALAPPDATA 'UltraPXL-Release\signing-key.dpapi')
)
$ErrorActionPreference = 'Stop'
$signer = [Security.Cryptography.ECDsa]::Create([Security.Cryptography.ECCurve+NamedCurves]::nistP256)
function Write-NewFile([string]$Name, [byte[]]$Data) {
    $stream = [IO.File]::Open($Name, 'CreateNew', 'Write', 'None')
    try { $stream.Write($Data) } finally { $stream.Dispose() }
}
try {
    if ($Initialize) {
        if ((Test-Path -LiteralPath $PublicKey) -or (Test-Path -LiteralPath $KeyPath)) {
            throw 'Key already exists. Never replace a release key implicitly.'
        }
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($KeyPath))
        $sealed = [Security.Cryptography.ProtectedData]::Protect($signer.ExportPkcs8PrivateKey(), $null, 'CurrentUser')
        Write-NewFile $KeyPath $sealed
        $p = $signer.ExportParameters($false)
        $hex = '04' + [Convert]::ToHexString($p.Q.X) + [Convert]::ToHexString($p.Q.Y)
        Write-NewFile $PublicKey ([Text.Encoding]::ASCII.GetBytes($hex + [Environment]::NewLine))
        return
    }
    $key = [Convert]::FromHexString([IO.File]::ReadAllText($PublicKey).Trim())
    if ($key.Length -ne 65 -or $key[0] -ne 4) { throw 'Invalid update public key' }
    $asset = Get-Item -LiteralPath $Installer
    if ($asset.Name -cne "UltraPXL-$Version-Setup-x64.exe") { throw 'Unexpected installer name' }
    if ($asset.VersionInfo.ProductName -cne 'UltraPXL' -or $asset.VersionInfo.ProductVersion -cne $Version -or
        $asset.VersionInfo.FileDescription -cne 'UltraPXL Setup') { throw 'Unexpected installer identity' }
    $hash = (Get-FileHash -LiteralPath $asset.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $message = "UltraPXL-Windows-x64-v1 $Version $($asset.Length) $hash"
    $bytes = [Text.Encoding]::ASCII.GetBytes($message)
    $sidecar = $asset.FullName + '.sig'
    if (!$VerifyOnly) {
        $secret = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($KeyPath), $null, 'CurrentUser')
        try { $n = 0; $signer.ImportPkcs8PrivateKey($secret,[ref]$n) } finally { [Array]::Clear($secret) }
        $signature = $signer.SignData($bytes, [Security.Cryptography.HashAlgorithmName]::SHA256)
        $text = "$message " + [Convert]::ToHexString($signature)
    } else {
        $text = [IO.File]::ReadAllText($sidecar).Trim()
        if (!$text.StartsWith("$message ",[StringComparison]::Ordinal)) { throw 'Installer differs from signed metadata' }
        $signature = [Convert]::FromHexString($text.Substring($message.Length + 1))
    }
    $params = $signer.ExportParameters($false)
    $point = $params.Q
    $point.X = [byte[]]$key[1..32]
    $point.Y = [byte[]]$key[33..64]
    $params.Q = $point
    $signer.ImportParameters($params)
    if (!$signer.VerifyData($bytes,$signature,[Security.Cryptography.HashAlgorithmName]::SHA256)) { throw 'Invalid update signature' }
    if (!$VerifyOnly) { Write-NewFile $sidecar ([Text.Encoding]::ASCII.GetBytes($text)) }
    "Verified $($asset.Name)"
} finally { $signer.Dispose() }
