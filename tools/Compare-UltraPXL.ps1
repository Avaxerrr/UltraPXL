# Compare two instrumented release builds in separate processes.
# Use a local folder of test photos or a single file. Never edit the input.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true, Position=0)][string]$InputPath,
    [string]$Baseline = (Join-Path $PSScriptRoot 'UltraPXL-0.1.1-Benchmark.exe'),
    [string]$Candidate = (Join-Path $PSScriptRoot 'UltraPXL.exe'),
    [ValidateRange(1,20)][int]$Trials = 1,
    [string]$OutputDirectory = $PSScriptRoot,
    [ValidateRange(0,60000)][int]$DwellMs = 100,
    [switch]$Roundtrip,
    [switch]$FitOnly
)
$ErrorActionPreference = 'Stop'
$source = Get-Item -LiteralPath $InputPath
if (!$source.PSIsContainer -and ($Roundtrip -or $PSBoundParameters.ContainsKey('DwellMs'))) {
    throw 'Custom dwell and roundtrip require a folder.'
}
$apps = @((Get-Item -LiteralPath $Baseline), (Get-Item -LiteralPath $Candidate))
$directory = Join-Path $OutputDirectory ('Results-' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
New-Item -ItemType Directory -Path $directory -ErrorAction Stop | Out-Null

function Get-UltraPxlMedian([double[]]$Values) {
    $ordered = @($Values | Sort-Object)
    $middle = [int][math]::Floor($ordered.Count / 2)
    if ($ordered.Count % 2) { return $ordered[$middle] }
    return ($ordered[$middle - 1] + $ordered[$middle]) / 2
}

$summary = foreach ($trial in 1..$Trials) {
    $order = if ($trial % 2) { 0,1 } else { 1,0 }
    foreach ($index in $order) {
        $app = $apps[$index]
        Write-Host "Trial $trial - $($app.Name)"
        $csv = Join-Path $directory "trial-$trial-build-$index.csv"
        $arguments = '--benchmark "{0}" "{1}"' -f $source.FullName,$csv
        if ($PSBoundParameters.ContainsKey('DwellMs')) { $arguments += " $DwellMs" }
        if ($Roundtrip) { $arguments += ' roundtrip' }
        if ($FitOnly) { $arguments += ' --fit-only' }
        $child = Start-Process -FilePath $app.FullName -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
        if ($child.ExitCode -ne 0) { throw "Benchmark failed for $($app.Name). Check the input and output paths." }
        $rows = @(Import-Csv -LiteralPath $csv)
        $frames = @($rows | Where-Object phase -eq 'frame')
        if (!$frames.Count) { throw 'Missing frame measurements.' }
        $shape = ($frames | ForEach-Object { "$($_.position)/$($_.width)x$($_.height)" }) -join ','
        if ($trial -eq 1 -and $index -eq 0) { $expected = $shape }
        if ($shape -ne $expected) { throw 'Frame order or dimensions changed between runs.' }
        $timed = $frames
        if ($frames.Count -gt 1) { $timed = $frames[1..($frames.Count-1)] }
        $ms = @($timed | ForEach-Object { ([double]$_.wait_us + [double]$_.fit_draw_us) / 1000 })
        $orderedMs = @($ms | Sort-Object)
        $p95 = $orderedMs[[int][math]::Ceiling(0.95 * $ms.Count) - 1]
        $private = @($timed | Where-Object private_ws_bytes | ForEach-Object { [double]$_.private_ws_bytes / 1MB })
        $wait = @($timed | ForEach-Object { [double]$_.wait_us / 1000 })
        $memory = $rows[-1]
        [pscustomobject]@{
            Trial = $trial
            Version = $frames[0].version
            Frames = $frames.Count
            MedianFitMs = [math]::Round((Get-UltraPxlMedian $ms),2)
            P95FitMs = [math]::Round($p95,2)
            WorstFitMs = [math]::Round($orderedMs[-1],2)
            MedianWaitMs = [math]::Round((Get-UltraPxlMedian $wait),3)
            MedianPrivateMiB = if ($private.Count) { [math]::Round((Get-UltraPxlMedian $private),2) }
            LastPrivateMiB = if ($memory.private_ws_bytes) { [math]::Round([double]$memory.private_ws_bytes / 1MB,2) }
            PeakTotalMiB = if ($memory.peak_total_ws_bytes) { [math]::Round([double]$memory.peak_total_ws_bytes / 1MB,2) }
        }
    }
}
$csvOptions = @{ LiteralPath = (Join-Path $directory 'Summary.csv'); Encoding = 'UTF8' }
if ($PSVersionTable.PSVersion.Major -lt 6) { $csvOptions.NoTypeInformation = $true }
$summary | Export-Csv @csvOptions
$summary | Format-Table -AutoSize
Write-Host "Results saved to $directory"
