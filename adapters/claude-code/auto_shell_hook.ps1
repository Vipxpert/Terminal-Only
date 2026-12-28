# /llm_harness/adapters/claude-code/auto_shell_hook.ps1
# Terminal-Only auto-shell hook launcher for Claude Code (both hooks run through it). It finds the Terminal-Only project from the hook's working folder without Python: outside such a project it exits at once and says nothing; inside one it hands the hook input to the Python hook, and when Python cannot be found, cannot start or fails, it blocks only that project.
param([string]$Mode = 'pretool', [string]$Agent = 'claude-code')
if ($Agent -notmatch '^[a-z-]+$') { $Agent = 'claude-code' }
$utf8 = New-Object System.Text.UTF8Encoding $false
[Console]::InputEncoding = $utf8
[Console]::OutputEncoding = $utf8
$raw = [Console]::In.ReadToEnd()

function Find-HarnessRoot([string]$start) {
    $homeDir = [IO.Path]::GetFullPath($env:USERPROFILE).TrimEnd('\')
    $cur = [IO.Path]::GetFullPath($start)
    while ($cur) {
        $isMem = $false
        # Comment (invariant): both names of a project's memory folder, new first, as harness_core::storage::MEMORY_DIRS has them (tests/memory_dir_names_test.py keeps them in step)
        foreach ($n in @('.terminal-only', '.llm_harness')) {
            # Comment (constraint): Join-Path and Test-Path know only the drives PowerShell listed at its start, and a mapped network drive can be missing there though Windows reaches it; they failed on x: and the hook left without an answer, so Antigravity asked the user about every harness call and the guard was off (2026-12-28). The .NET calls ask Windows itself
            $mem = [IO.Path]::Combine($cur, $n)
            $isInst = [IO.File]::Exists([IO.Path]::Combine($mem, 'harness.py')) -or [IO.File]::Exists([IO.Path]::Combine($mem, 'bin\llm_harness_engine.exe')) -or [IO.File]::Exists([IO.Path]::Combine($mem, 'bin\llm_harness.exe'))
            if ([IO.Directory]::Exists($mem) -and -not $isInst) { $isMem = $true; break }
        }
        $isState = [IO.Directory]::Exists([IO.Path]::Combine($cur, '.git\terminal-only')) -or [IO.Directory]::Exists([IO.Path]::Combine($cur, '.git\llm_harness'))
        if (($isMem -or $isState) -and ($cur.TrimEnd('\') -ne $homeDir)) { return $cur }
        $parent = [IO.Path]::GetDirectoryName($cur)
        if (-not $parent -or $parent -eq $cur) { return $null }
        $cur = $parent
    }
    return $null
}

# A project the harness has worked in whose drive cannot be reached now: its folder says nothing, so the harness's own list does.
function Find-ListedRoot([string]$start) {
    $full = [IO.Path]::GetFullPath($start).TrimEnd('\')
    if ([IO.Directory]::Exists([IO.Path]::GetPathRoot($full))) { return $null }
    $base = if ($env:LLM_HARNESS_HOME) { $env:LLM_HARNESS_HOME } else { [IO.Path]::Combine($env:USERPROFILE, '.llm_harness') }
    $list = [IO.File]::ReadAllText([IO.Path]::Combine($base, 'projects.json')) | ConvertFrom-Json
    foreach ($p in $list.projects.PSObject.Properties) {
        $one = [IO.Path]::GetFullPath($p.Name).TrimEnd('\')
        if ($full -eq $one -or $full.StartsWith($one + '\', [StringComparison]::OrdinalIgnoreCase)) { return $one }
    }
    return $null
}

$root = $null
# Comment (decision): when the project cannot even be identified, nothing is blocked, so a broken hook never locks the user out of unrelated projects
try {
    $cwd = $null
    try { $cwd = ($raw | ConvertFrom-Json).cwd } catch { }
    # Comment (decision): Antigravity's hooks may send only workspacePaths (not yet validated in Antigravity)
    if (-not $cwd) { try { $cwd = @(($raw | ConvertFrom-Json).workspacePaths)[0] } catch { } }
    if (-not $cwd) { $cwd = (Get-Location).Path }
    $root = Find-HarnessRoot $cwd
    # Comment (invariant): Codex may report a tool call's own working folder as cwd, so a call aimed outside the project would look unguarded; the hook runs in the chat's folder, which is checked too
    if (-not $root) { $root = Find-HarnessRoot (Get-Location).Path }
    if (-not $root -and $Mode -eq 'pretool') { try { $root = Find-ListedRoot $cwd } catch { } }
} catch { exit 0 }
# Comment (decision): the home and temp folders are outside every project, but a chat started there can still name a project's files, so their tool calls go to the Python check, which refuses only calls into a Terminal-Only project; when that check cannot run, nothing is blocked there
$outside = $false
if (-not $root) {
    $homeDir = [IO.Path]::GetFullPath($env:USERPROFILE).TrimEnd('\')
    $here = ''
    try { $here = [IO.Path]::GetFullPath($cwd).TrimEnd('\') } catch { }
    $tempDir = [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\')
    if ($Mode -ne 'pretool' -or ($here -ne $homeDir -and $here -ne $tempDir)) { exit 0 }
    $outside = $true
}

function Block([string]$why) {
    # Comment (decision): the compaction hook only records a note and restores context; a failure there must never stop the session, so it warns and lets it go on
    if ($outside) { exit 0 }
    if ($Mode -eq 'compact') {
        [Console]::Error.WriteLine("llm_harness: $why, so the compaction was not recorded; ask the chat to send @L1_REFRESH.")
        exit 0
    }
    # Comment (constraint): a Stop hook that fails with exit 2 or answers block makes Claude Code go on working, so the end-of-turn mark fails silently
    if ($Mode -eq 'stop') { exit 0 }
    if ($Mode -eq 'prompt') {
        $msg = "llm_harness: $why, so this prompt is held back in the Terminal-Only project $root; other projects are not affected."
        # Comment (decision): Antigravity ignores a failing hook exit (it fails open), so there the prompt is stopped by its terminate answer
        if ($Agent -eq 'antigravity') {
            [Console]::Out.Write((ConvertTo-Json -Compress -Depth 6 -InputObject @{ injectSteps = @(@{ errorMessage = @{ userMessage = $msg } }); terminationBehavior = 'terminate' }))
            exit 0
        }
        [Console]::Error.WriteLine($msg)
        exit 2
    }
    $reason = "Terminal-Only auto-shell: $why, so tools are blocked in this project ($root) until that is fixed; other projects are not affected. Emergency exit: unblock_auto_shell.cmd in the harness folder."
    $answer = if ($Agent -eq 'antigravity') { @{ decision = 'deny'; reason = $reason } } else { @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; permissionDecision = 'deny'; permissionDecisionReason = $reason } } }
    $out = ConvertTo-Json -Compress -Depth 5 -InputObject $answer
    [Console]::Out.Write($out)
    exit 0
}

$hook = Join-Path $PSScriptRoot $(if ($Mode -eq 'prompt') { 'new_turn_hook.py' } elseif ($Mode -eq 'compact') { 'compact_hook.py' } elseif ($Mode -eq 'stop') { 'turn_end_hook.py' } else { 'pretooluse_hook.py' })
$pyName = if ($env:LLM_HARNESS_PYTHON) { $env:LLM_HARNESS_PYTHON } else { 'python' }
$py = Get-Command $pyName -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $py) { Block "Python ($pyName) could not be found" }
if (-not (Test-Path -LiteralPath $hook)) { Block "the hook script $hook is missing" }
try {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $py.Source
    $psi.Arguments = '"' + $hook + '" ' + $Agent
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = $utf8
    $psi.StandardErrorEncoding = $utf8
    $p = [System.Diagnostics.Process]::Start($psi)
    $bytes = $utf8.GetBytes($raw)
    $p.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
    $p.StandardInput.Close()
    $stdout = $p.StandardOutput.ReadToEnd()
    $stderr = $p.StandardError.ReadToEnd()
    $p.WaitForExit()
} catch { Block ("Python could not start: " + $_.Exception.Message) }
# Comment (workaround): Windows may answer 'python' with a Store shortcut that exits with an error instead of running Python; any exit other than 0 or 2 counts as Python failing
# Comment (constraint): 9009 is cmd's 'not found'; seen 2026-12-05 when Codex kept the PATH it started with after a machine-wide Python was installed, so the message names the full quit first and run.cmd (which says what is missing) second
if ($p.ExitCode -eq 9009) { Block "Python was not found (exit 9009). If Python was just installed or its PATH changed, quit this app completely, its tray icon too, and open it again so it reads the new PATH; otherwise double-click run.cmd in the harness folder, which says what is missing" }
if ($p.ExitCode -ne 0 -and $p.ExitCode -ne 2) {
    $last = (($stderr -split "`n") | Where-Object { $_.Trim() } | Select-Object -Last 1)
    Block ("the Python hook failed (exit " + $p.ExitCode + ")" + $(if ($last) { ": " + $last.Trim() } else { "" }))
}
if ($Mode -eq 'pretool' -and -not $outside -and $p.ExitCode -eq 0 -and -not $stdout.Trim()) { Block "the Python hook gave no decision" }
[Console]::Out.Write($stdout)
if ($stderr) { [Console]::Error.Write($stderr) }
exit $p.ExitCode
