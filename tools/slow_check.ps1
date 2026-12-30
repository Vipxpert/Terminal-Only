# /llm_harness/tools/slow_check.ps1
# Read-only look at a slow Windows machine: processor, memory, disks, the busiest programs and how long git and small reads take.
# It changes nothing and ends no program; the result goes to rust/target/slow-check/out.txt. Program names only, never command lines.
$ErrorActionPreference = 'SilentlyContinue'
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'rust\target\slow-check'
New-Item -ItemType Directory -Force $dir | Out-Null
$out = Join-Path $dir 'out.txt'
$lines = New-Object System.Collections.ArrayList
function Add-Line([string]$text) { [void]$lines.Add($text); Write-Host $text; $lines | Set-Content -Path $out -Encoding utf8 }
function Measure-Step([string]$name, [scriptblock]$step) {
    $w = [Diagnostics.Stopwatch]::StartNew(); & $step | Out-Null; $w.Stop()
    Add-Line ("{0}: {1} ms" -f $name, $w.ElapsedMilliseconds)
}
Add-Line ("start " + (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'))
$os = Get-CimInstance Win32_OperatingSystem
Add-Line ("memory: {0:N1} of {1:N1} GB free; commit free {2:N1} GB; up since {3}" -f ($os.FreePhysicalMemory/1MB), ($os.TotalVisibleMemorySize/1MB), ($os.FreeVirtualMemory/1MB), $os.LastBootUpTime)
Get-PhysicalDisk | ForEach-Object { Add-Line ("disk {0}: {1}, {2}" -f $_.DeviceId, $_.MediaType, $_.FriendlyName) }
foreach ($n in 1..3) {
    $c = Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'"
    $m = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
    Add-Line ("sample {0}: cpu {1}%, pages/s {2}" -f $n, $c.PercentProcessorTime, $m.PagesPersec)
    Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk | Where-Object { $_.Name -ne '_Total' } | ForEach-Object {
        Add-Line ("  disk {0}: busy {1}%, queue {2}, {3:N1} MB/s, {4} transfers/s" -f $_.Name, (100 - $_.PercentIdleTime), $_.CurrentDiskQueueLength, ($_.DiskBytesPersec/1MB), $_.DiskTransfersPersec)
    }
    Start-Sleep -Milliseconds 700
}
$cores = [Environment]::ProcessorCount
$procs = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $_.Name -notin '_Total', 'Idle' }
Add-Line "busiest by processor (percent of the whole machine):"
$procs | Sort-Object PercentProcessorTime -Descending | Select-Object -First 8 | ForEach-Object { Add-Line ("  {0} ({1}): {2:N1}%, {3:N0} MB" -f $_.Name, $_.IDProcess, ($_.PercentProcessorTime/$cores), ($_.WorkingSetPrivate/1MB)) }
Add-Line "busiest by reads and writes:"
$procs | Sort-Object IODataBytesPersec -Descending | Select-Object -First 8 | ForEach-Object { Add-Line ("  {0} ({1}): {2:N2} MB/s, {3} operations/s" -f $_.Name, $_.IDProcess, ($_.IODataBytesPersec/1MB), $_.IODataOperationsPersec) }
Add-Line "most memory:"
$procs | Sort-Object WorkingSetPrivate -Descending | Select-Object -First 6 | ForEach-Object { Add-Line ("  {0} ({1}): {2:N0} MB" -f $_.Name, $_.IDProcess, ($_.WorkingSetPrivate/1MB)) }
Add-Line ("counts: " + (($procs | Group-Object { $_.Name -replace '#\d+$', '' } | Where-Object { $_.Name -match '^(git|bash|sh|llm_harness|llm_harness_engine|python|node|docker|claude|conhost|powershell)$' } | ForEach-Object { "$($_.Name)=$($_.Count)" }) -join ', '))
Add-Line "programs holding the Git for Windows runtime (msys-2.0.dll):"
tasklist /m msys-2.0.dll /fo csv /nh | ForEach-Object { Add-Line ("  " + $_) }
foreach ($n in 1..3) {
    Measure-Step "git log -1, round $n" { git -C $root log -1 --format=%h }
    Measure-Step "start git --version, round $n" { git --version }
    Measure-Step "start cmd.exe, round $n" { cmd.exe /c exit }
}
Measure-Step "git status" { git -C $root --no-optional-locks status --porcelain }
Measure-Step "read 200 small files on this drive" { Get-ChildItem (Join-Path $root 'tests') -File | Select-Object -First 200 | ForEach-Object { [IO.File]::ReadAllBytes($_.FullName) } }
Add-Line ("end " + (Get-Date -Format 'HH:mm:ss'))
