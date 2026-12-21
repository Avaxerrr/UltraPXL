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
    [switch]$FitOnly,
    # Optional limit on each route step's increase in median wait + Fit.
    [ValidateRange(0,[double]::MaxValue)][double]$MaxFitIncreaseMs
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
        $build = @('Baseline', 'Candidate')[$index]
        Write-Host "Trial $trial - $build - $($app.Name)"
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
        # One record per visit. Never mix first open, forward and reverse timings.
        if ($trial -eq 1 -and $index -eq 0) {
            if ($Roundtrip -and $frames.Count % 2 -eq 0) { throw 'Incomplete round trip.' }
            $route = @(foreach ($frame in $frames) {
                [pscustomobject]@{
                    Position = [int]$frame.position
                    Width = [int]$frame.width
                    Height = [int]$frame.height
                    Baseline = [double[]]::new($Trials)
                    Candidate = [double[]]::new($Trials)
                }
            })
        }
        if ($frames.Count -ne $route.Count) { throw "Frame count changed in $csv." }
        $ms = @(for ($i = 0; $i -lt $frames.Count; $i++) {
            $frame = $frames[$i]
            $step = $route[$i]
            # A single-file run can start at any index in its containing folder.
            $position = if (!$source.PSIsContainer) { $step.Position }
                        elseif ($Roundtrip) { [math]::Min($i + 1, $frames.Count - $i) }
                        else { $i + 1 }
            $expected = if ($source.PSIsContainer) { $route[$position - 1] } else { $step }
            if ($position -ne $frame.position -or $expected.Width -ne $frame.width -or
                $expected.Height -ne $frame.height -or $expected.Width -le 0 -or $expected.Height -le 0) {
                throw "Unexpected position or dimensions at step $($i + 1) in $csv."
            }
            if ($frame.wait_us -notmatch '^\d+$' -or $frame.fit_draw_us -notmatch '^\d+$') {
                throw "Invalid timing at step $($i + 1) in $csv."
            }
            $fitUs = [double]$frame.wait_us + [double]$frame.fit_draw_us
            $step.$build[$trial - 1] = $fitUs
            if ($i -gt 0 -or $frames.Count -eq 1) { $fitUs / 1000 }
        })
        $timed = $frames
        if ($frames.Count -gt 1) { $timed = $frames[1..($frames.Count-1)] }
        $orderedMs = @($ms | Sort-Object)
        $p95 = $orderedMs[[int][math]::Ceiling(0.95 * $ms.Count) - 1]
        $private = @($timed | Where-Object private_ws_bytes | ForEach-Object { [double]$_.private_ws_bytes / 1MB })
        $wait = @($timed | ForEach-Object { [double]$_.wait_us / 1000 })
        $memory = $rows[-1]
        [pscustomobject]@{
            Trial = $trial
            Build = $build
            Version = $frames[0].version
            Frames = $frames.Count
            MedianFitMs = [math]::Round((Get-UltraPxlMedian $ms),2)
            P95FitMs = [math]::Round($p95,2)
            WorstFitMs = [math]::Round($orderedMs[-1],2)
            MedianWaitMs = [math]::Round((Get-UltraPxlMedian $wait),3)
            MedianPrivateMiB = $(if ($private.Count) { [math]::Round((Get-UltraPxlMedian $private),2) })
            LastPrivateMiB = $(if ($memory.private_ws_bytes) { [math]::Round([double]$memory.private_ws_bytes / 1MB,2) })
            PeakTotalMiB = $(if ($memory.peak_total_ws_bytes) { [math]::Round([double]$memory.peak_total_ws_bytes / 1MB,2) })
        }
    }
}
$csvOptions = @{ LiteralPath = (Join-Path $directory 'Summary.csv'); Encoding = 'UTF8' }
if ($PSVersionTable.PSVersion.Major -lt 6) { $csvOptions.NoTypeInformation = $true }
$summary | Export-Csv @csvOptions
$summary | Format-Table -AutoSize
$steps = @(for ($i = 0; $i -lt $route.Count; $i++) {
    $step = $route[$i]
    $before = Get-UltraPxlMedian $step.Baseline
    $after = Get-UltraPxlMedian $step.Candidate
    [pscustomobject]@{
        Step = $i + 1
        Position = $step.Position
        Width = $step.Width
        Height = $step.Height
        BaselineMedianFitMs = $before / 1000
        CandidateMedianFitMs = $after / 1000
        DeltaFitMs = ($after - $before) / 1000
        BaselineWorstFitMs = ($step.Baseline | Measure-Object -Maximum).Maximum / 1000
        CandidateWorstFitMs = ($step.Candidate | Measure-Object -Maximum).Maximum / 1000
    }
})
$csvOptions.LiteralPath = Join-Path $directory 'Steps.csv'
$steps | Export-Csv @csvOptions
Write-Host 'Median Fit by step (candidate minus baseline, five highest deltas including first open)'
$steps | Sort-Object DeltaFitMs -Descending | Select-Object -First 5 | Format-Table -AutoSize
Write-Host "Results saved to $directory"
if ($PSBoundParameters.ContainsKey('MaxFitIncreaseMs')) {
    $over = @($steps | Where-Object DeltaFitMs -gt $MaxFitIncreaseMs)
    if ($over.Count) { throw "Median Fit increased by more than $MaxFitIncreaseMs ms at $($over.Count) step(s). See Steps.csv." }
}
