# /llm_harness/tools/slow_check2.ps1
# Second part of slow_check.ps1, read-only as well: which harness programs run, since when and for whom, who starts tasklist, and whether a file is slow only the first time.
# The result goes to rust/target/slow-check/out2.txt. Of the harness's own programs it shows the options, of all others only the name.
$ErrorActionPreference = 'SilentlyContinue'
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'rust\target\slow-check'
New-Item -ItemType Directory -Force $dir | Out-Null
$out = Join-Path $dir 'out2.txt'
$lines = New-Object System.Collections.ArrayList
function Add-Line([string]$text) { [void]$lines.Add($text); Write-Host $text; $lines | Set-Content -Path $out -Encoding utf8 }
function Measure-Read([string]$name, $files) {
    $w = [Diagnostics.Stopwatch]::StartNew(); foreach ($f in $files) { [void][IO.File]::ReadAllBytes($f.FullName) }; $w.Stop()
    Add-Line ("{0}: {1} files, {2} ms" -f $name, @($files).Count, $w.ElapsedMilliseconds)
}
function Read-Cpu([string]$name) { $s = 0; Get-CimInstance Win32_Process -Filter "Name='$name'" | ForEach-Object { $s += ($_.KernelModeTime + $_.UserModeTime) / 1e7 }; $s }
Add-Line ("start " + (Get-Date -Format 'HH:mm:ss') + ", cores " + [Environment]::ProcessorCount)
$all = Get-CimInstance Win32_Process
$byId = @{}; foreach ($p in $all) { $byId[[int]$p.ProcessId] = $p }
$mine = $all | Where-Object { $_.Name -like 'llm_harness*' } | Sort-Object CreationDate
Add-Line ("harness programs: " + @($mine).Count)
$mine | ForEach-Object {
    $par = $byId[[int]$_.ParentProcessId]
    $pn = 'gone'; if ($par -and $par.CreationDate -le $_.CreationDate) { $pn = $par.Name }
    $arg = ($_.CommandLine -replace '^("[^"]*"|\S+)\s*', '')
    if ($arg.Length -gt 90) { $arg = $arg.Substring(0, 90) }
    [pscustomobject]@{ Key = "$($_.Name) | parent $pn | $arg"; Start = $_.CreationDate; Cpu = ($_.KernelModeTime + $_.UserModeTime) / 1e7 }
} | Group-Object Key | Sort-Object Count -Descending | ForEach-Object {
    $g = $_.Group | Sort-Object Start
    Add-Line ("  {0} x {1} | oldest {2:MM-dd HH:mm:ss}, newest {3:MM-dd HH:mm:ss} | {4:N0} s processor" -f $_.Count, $_.Name, $g[0].Start, $g[-1].Start, ($g | Measure-Object Cpu -Sum).Sum)
}
$d0 = Read-Cpu 'MsMpEng.exe'; $w0 = Read-Cpu 'WmiPrvSE.exe'; $sw = [Diagnostics.Stopwatch]::StartNew()
$seen = @{}
while ($sw.ElapsedMilliseconds -lt 12000) {
    foreach ($t in [Diagnostics.Process]::GetProcessesByName('tasklist')) { $seen[$t.Id] = 1 }
    Start-Sleep -Milliseconds 100
}
$secs = $sw.ElapsedMilliseconds / 1000
Add-Line ("in {0:N0} s without any check of mine running: Defender used {1:N1} s of processor, WmiPrvSE {2:N1} s, {3} different tasklist programs were seen" -f $secs, ((Read-Cpu 'MsMpEng.exe') - $d0), ((Read-Cpu 'WmiPrvSE.exe') - $w0), $seen.Count)
$tl = Get-CimInstance Win32_Process -Filter "Name='tasklist.exe'"
$now = @{}; Get-CimInstance Win32_Process | ForEach-Object { $now[[int]$_.ProcessId] = $_.Name }
Add-Line ("who starts tasklist now: " + (($tl | ForEach-Object { $now[[int]$_.ParentProcessId] } | Group-Object | ForEach-Object { "$($_.Name)=$($_.Count)" }) -join ', '))
$files = Get-ChildItem (Join-Path $root 'rust\crates') -Recurse -File -Filter *.rs | Select-Object -First 60
$b0 = Read-Cpu 'MsMpEng.exe'
Measure-Read 'source files, first read' $files
Add-Line ("  Defender used {0:N1} s of processor during it" -f ((Read-Cpu 'MsMpEng.exe') - $b0))
Measure-Read 'the same files again' $files
$tmp = Join-Path $dir 'probe'; New-Item -ItemType Directory -Force $tmp | Out-Null
$w = [Diagnostics.Stopwatch]::StartNew(); foreach ($i in 1..20) { [IO.File]::WriteAllText((Join-Path $tmp "p$i.txt"), "probe $i") }; $w.Stop()
Add-Line ("write 20 tiny files of this check: {0} ms" -f $w.ElapsedMilliseconds)
$s = Get-MpComputerStatus
Add-Line ("Defender: real-time {0}, quick scan started {1} ended {2}, full scan started {3} ended {4}" -f $s.RealTimeProtectionEnabled, $s.QuickScanStartTime, $s.QuickScanEndTime, $s.FullScanStartTime, $s.FullScanEndTime)
Add-Line ("end " + (Get-Date -Format 'HH:mm:ss'))
