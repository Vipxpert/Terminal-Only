# /llm_harness/tools/mcp_windows_tests.ps1
# Runs the test programs of harness-mcp on Windows, against the installed harness.
# They are built in Docker first (cargo test --no-run --target x86_64-pc-windows-gnu) and lie in rust/target/win-tests.
# Stops only the programs it started itself.
param([int]$LimitSeconds = 240)
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'rust\target\win-tests'
$bin = Join-Path $HOME '.llm_harness\bin\llm_harness.exe'
if (-not (Test-Path $bin)) { Write-Output "CHECK FAILED: $bin is not there"; exit 2 }
$tests = @(Get-ChildItem $dir -Filter *.exe -ErrorAction SilentlyContinue)
if ($tests.Count -eq 0) { Write-Output "CHECK FAILED: no test programs in $dir"; exit 2 }
$env:HARNESS_MCP_BIN = $bin
$watch = [Diagnostics.Stopwatch]::StartNew()
$runs = foreach ($t in $tests) {
    $out = Join-Path $dir ($t.BaseName + '.out.txt')
    $err = Join-Path $dir ($t.BaseName + '.err.txt')
    $p = Start-Process -FilePath $t.FullName -ArgumentList '--test-threads=4' -WorkingDirectory (Join-Path $root 'rust\crates\harness-mcp') -NoNewWindow -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
    # Comment (workaround): without reading Handle here, Windows PowerShell 5.1 gives no ExitCode later
    $null = $p.Handle
    [pscustomobject]@{ Name = $t.BaseName; Process = $p; Out = $out; Err = $err }
}
$bad = 0
foreach ($r in $runs) {
    $left = [int][Math]::Max(1, $LimitSeconds * 1000 - $watch.ElapsedMilliseconds)
    if (-not $r.Process.WaitForExit($left)) {
        $r.Process.Kill()
        Write-Output "$($r.Name): STOPPED at the limit of $LimitSeconds s"
        $bad++
    } else {
        $sum = (Select-String -Path $r.Out -Pattern '^test result:' | Select-Object -Last 1).Line
        Write-Output "$($r.Name): exit $($r.Process.ExitCode) | $sum"
        if ($r.Process.ExitCode -ne 0) { $bad++ }
    }
    if ($r.Process.ExitCode -ne 0) {
        Select-String -Path $r.Out, $r.Err -Pattern 'FAILED|panicked at|SKIPPED|left:|right:|must|expect' | Select-Object -First 25 | ForEach-Object { '    ' + $_.Line.Substring(0, [Math]::Min(300, $_.Line.Length)) }
    } else {
        Select-String -Path $r.Out, $r.Err -Pattern 'SKIPPED' | Select-Object -First 5 | ForEach-Object { '    ' + $_.Line }
    }
}
Write-Output ("{0} program(s), {1} with a failure, {2:N0} s" -f $runs.Count, $bad, $watch.Elapsed.TotalSeconds)
if ($bad -gt 0) { exit 1 }
