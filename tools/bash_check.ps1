# /llm_harness/tools/bash_check.ps1
# Finds why Git's bash.exe hangs: which part hangs, who else uses Git's runtime, and whether a fresh copy of it works.
# -Repair ends the git merge stuck in THIS folder and the abandoned bash version checks, so nothing holds the runtime any more, then tests again.
param([switch]$Repair)
$ErrorActionPreference = 'Continue'

function Test-Start([string]$label, [string]$exe, [string]$arguments, [hashtable]$extra = @{}) {
    if (-not (Test-Path $exe)) { "  not there      $label"; return }
    $info = New-Object System.Diagnostics.ProcessStartInfo $exe, $arguments
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($k in $extra.Keys) { $info.EnvironmentVariables[$k] = $extra[$k] }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $p = [Diagnostics.Process]::Start($info)
    $p.StandardInput.Close()
    if ($p.WaitForExit(5000)) {
        "  {0,6} ms exit {1}  {2}" -f $clock.ElapsedMilliseconds, $p.ExitCode, $label
    } else {
        "  STUCK at 5 s, {0:n1} s of CPU  {1}" -f $p.TotalProcessorTime.TotalSeconds, $label
        & taskkill.exe /T /F /PID $p.Id | Out-Null
    }
}

$git = Split-Path (Split-Path (Get-Command git.exe).Source)
if ((Split-Path $git -Leaf) -like 'mingw*') { $git = Split-Path $git }
$bin = Join-Path $git 'usr\bin'
$dll = Join-Path $bin 'msys-2.0.dll'
"--- Git: $(& git.exe --version) in $git"
Get-Item $dll | ForEach-Object { "  runtime $($_.VersionInfo.FileVersion), dated $($_.LastWriteTime)" }

"--- programs using Git's runtime now"
$users = @(& tasklist.exe /m msys-2.0.dll /fo csv /nh | ConvertFrom-Csv -Header Name, Id, Modules | Where-Object { $_.Id -match '^\d+$' })
$all = Get-CimInstance Win32_Process
foreach ($u in $users) {
    $p = $all | Where-Object { $_.ProcessId -eq [int]$u.Id } | Select-Object -First 1
    if (-not $p) { continue }
    $parent = $all | Where-Object { $_.ProcessId -eq $p.ParentProcessId } | Select-Object -First 1
    $from = if ($parent) { $parent.Name } else { 'a program that is gone' }
    $line = [string]$p.CommandLine
    if ($line.Length -gt 150) { $line = $line.Substring(0, 150) + '...' }
    "  {0} {1} since {2:HH:mm:ss}, started by {3}: {4}" -f $p.Name, $p.ProcessId, $p.CreationDate, $from, $line
}
"  $($users.Count) in all"

"--- which part hangs"
Test-Start 'true.exe (runtime only, no shell)' (Join-Path $bin 'true.exe') ''
Test-Start 'usr\bin\bash.exe without start files' (Join-Path $bin 'bash.exe') '--norc --noprofile -c "exit 0"'
Test-Start 'usr\bin\sh.exe (what git starts)' (Join-Path $bin 'sh.exe') '-c "exit 0"'
Test-Start 'bin\bash.exe (what Claude Code starts)' (Join-Path $git 'bin\bash.exe') '-c "exit 0"'

"--- the same programs from a fresh copy: first without, then with Git's own settings (etc)"
$copy = Join-Path $env:TEMP ('bash_check_' + $PID)
New-Item -ItemType Directory -Path (Join-Path $copy 'usr\bin') -Force | Out-Null
Copy-Item (Join-Path $bin 'msys-*.dll'), (Join-Path $bin 'true.exe'), (Join-Path $bin 'bash.exe') (Join-Path $copy 'usr\bin')
Test-Start 'copy: true.exe' (Join-Path $copy 'usr\bin\true.exe') ''
Copy-Item (Join-Path $git 'etc') $copy -Recurse
Test-Start 'copy with etc: true.exe' (Join-Path $copy 'usr\bin\true.exe') ''

if ($Repair) {
    "--- repair"
    $all = Get-CimInstance Win32_Process
    # the merge: its helper names temporary files that lie in this folder, so a merge of another folder is never touched
    foreach ($p in @($all | Where-Object { $_.Name -eq 'sh.exe' -and $_.CommandLine -like '*--merge-memory*' })) {
        $files = @([regex]::Matches($p.CommandLine, '\.merge_file_\w+') | ForEach-Object { $_.Value })
        if ($files.Count -eq 0 -or @($files | Where-Object { -not (Test-Path (Join-Path (Get-Location) $_)) }).Count) { continue }
        $top = $p
        while ($up = $all | Where-Object { $_.ProcessId -eq $top.ParentProcessId -and $_.Name -eq 'git.exe' } | Select-Object -First 1) { $top = $up }
        "  ending this folder's merge: $($top.Name) $($top.ProcessId) and what it started"
        & taskkill.exe /T /F /PID $top.ProcessId | Out-Null
    }
    # the abandoned checks: a bash that only asks for git's version and whose starter is gone
    foreach ($p in @($all | Where-Object { $_.Name -eq 'bash.exe' -and $_.CommandLine -like '*export -p*git --version*' })) {
        if ($all | Where-Object { $_.ProcessId -eq $p.ParentProcessId }) { continue }
        "  ending abandoned bash.exe $($p.ProcessId), started $($p.CreationDate)"
        & taskkill.exe /T /F /PID $p.ProcessId | Out-Null
    }
    Start-Sleep -Seconds 1
    $left = @(& tasklist.exe /m msys-2.0.dll /fo csv /nh | ConvertFrom-Csv -Header Name, Id, Modules | Where-Object { $_.Id -match '^\d+$' })
    "  still using Git's runtime: $($left.Count) $(($left | ForEach-Object { $_.Name + ' ' + $_.Id }) -join ', ')"
    1..3 | ForEach-Object { Test-Start "true.exe after the repair, try $_" (Join-Path $bin 'true.exe') '' }
    Test-Start 'sh.exe after the repair' (Join-Path $bin 'sh.exe') '-c "exit 0"'
    Test-Start 'bin\bash.exe after the repair' (Join-Path $git 'bin\bash.exe') '-c "exit 0"'
}
Start-Sleep -Milliseconds 300
Remove-Item $copy -Recurse -Force -Confirm:$false
