# /llm_harness/tools/start_check.ps1
# Times the first start of program files Windows has never seen, inside the installed bin folder and outside it.
# It adds a few bytes to copies of llm_harness.exe, so each one is new to Windows; it deletes only the copies it made.
$ErrorActionPreference = 'Stop'
$bin = Join-Path $HOME '.llm_harness\bin'
$src = Join-Path $bin 'llm_harness.exe'
$id = [guid]::NewGuid().ToString('N').Substring(0, 8)
$places = [ordered]@{
    'outside' = (Join-Path $env:TEMP "harness_start_check_$id")
    'in bin'  = (Join-Path $bin "_start_check_$id")
}

function Measure-Start([string]$exe) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    & $exe --version | Out-Null
    $code = $LASTEXITCODE
    $watch.Stop()
    if ($code -ne 0) { throw "$exe ended with $code" }
    [math]::Round($watch.Elapsed.TotalSeconds, 2)
}

function Get-DefenderSeconds {
    $p = Get-Process MsMpEng -ErrorAction SilentlyContinue
    if ($p -and $null -ne $p.CPU) { [math]::Round($p.CPU, 1) } else { $null }
}

$total = [Diagnostics.Stopwatch]::StartNew()
$made = @()
try {
    foreach ($dir in $places.Values) { New-Item -ItemType Directory -Path $dir | Out-Null }
    'installed program, 5 starts: ' + ((1..5 | ForEach-Object { Measure-Start $src }) -join ' ') + ' s'
    foreach ($round in 1..3) {
        # Comment: the order changes each round, so that being first does not favour one place
        $order = @($places.Keys)
        if ($round % 2 -eq 0) { [array]::Reverse($order) }
        foreach ($name in $order) {
            if ($total.Elapsed.TotalSeconds -gt 100) { "round $round, ${name}: left out, the check ran too long"; continue }
            $exe = Join-Path $places[$name] "new_$round.exe"
            $made += $exe
            $bytes = [IO.File]::ReadAllBytes($src) + [guid]::NewGuid().ToByteArray()
            [IO.File]::WriteAllBytes($exe, [byte[]]$bytes)
            $before = Get-DefenderSeconds
            $first = Measure-Start $exe
            $after = Get-DefenderSeconds
            $second = Measure-Start $exe
            $used = if ($null -ne $before -and $null -ne $after) { '{0:n1} s' -f ($after - $before) } else { 'not readable' }
            "round $round, ${name}: first $first s, second $second s, Defender's processor time $used"
        }
    }
} finally {
    foreach ($exe in $made) { if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe -Force -Confirm:$false } }
    foreach ($dir in $places.Values) {
        if ((Test-Path -LiteralPath $dir) -and -not (Get-ChildItem -LiteralPath $dir -Force)) { Remove-Item -LiteralPath $dir -Confirm:$false }
        if (Test-Path -LiteralPath $dir) { "left behind: $dir" }
    }
    'whole check: ' + [math]::Round($total.Elapsed.TotalSeconds, 1) + ' s'
}
