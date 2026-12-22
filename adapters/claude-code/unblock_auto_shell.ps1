# /llm_harness/adapters/claude-code/unblock_auto_shell.ps1
# Terminal-Only emergency exit: removes only Terminal-Only's auto-shell hooks from Claude Code's user settings, with a backup, without needing Python. Run run.cmd again to put them back.
param([string]$Settings = (Join-Path $env:USERPROFILE '.claude\settings.json'))
$utf8 = New-Object System.Text.UTF8Encoding $false
$marks = 'auto_shell_hook.cmd', 'auto_shell_hook.ps1', 'new_turn_hook.py', 'pretooluse_hook.py'
function Test-Ours($hook) {
    $parts = @([string]$hook.command) + @($hook.args | ForEach-Object { [string]$_ })
    $text = $parts -join ' '
    foreach ($m in $marks) { if ($text -like "*$m*") { return $true } }
    return $false
}
function Remove-OursFrom($s) {
    $n = 0
    if (($s.PSObject.Properties.Name -contains 'hooks') -and $s.hooks) {
        foreach ($ev in @($s.hooks.PSObject.Properties.Name)) {
            $kept = @()
            foreach ($g in @($s.hooks.$ev)) {
                if ($g.PSObject.Properties.Name -contains 'hooks') {
                    $hs = @()
                    foreach ($h in @($g.hooks)) { if (Test-Ours $h) { $n++ } else { $hs += $h } }
                    if ($hs.Count -eq 0) { continue }
                    $g.hooks = $hs
                }
                $kept += $g
            }
            if ($kept.Count -eq 0) { $s.hooks.PSObject.Properties.Remove($ev) } else { $s.hooks.$ev = $kept }
        }
    }
    return $n
}
# Comment (decision): Codex and Antigravity start the same launcher from their own hook files, so the emergency exit clears those too; a file that cannot be read is left as it is
$codexHome = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $env:USERPROFILE '.codex' }
$codexHooks = Join-Path $codexHome 'hooks.json'
if (Test-Path -LiteralPath $codexHooks) {
    try {
        $c = [IO.File]::ReadAllText($codexHooks, $utf8) | ConvertFrom-Json
        $n = Remove-OursFrom $c
        if ($n -gt 0) {
            Copy-Item -LiteralPath $codexHooks -Destination ($codexHooks + '.llm_harness-unblock-backup') -Force
            [IO.File]::WriteAllText($codexHooks, (ConvertTo-Json -InputObject $c -Depth 32), $utf8)
            Write-Output "Codex: removed $n Terminal-Only hook(s) from $codexHooks. Restart Codex. Run run.cmd again to reinstall them."
        }
    } catch { Write-Output "Codex: $codexHooks could not be read, so it was left untouched." }
}
$agHooks = Join-Path $env:USERPROFILE '.gemini\config\hooks.json'
if (Test-Path -LiteralPath $agHooks) {
    try {
        $a = [IO.File]::ReadAllText($agHooks, $utf8) | ConvertFrom-Json
        if ($a.PSObject.Properties.Name -contains 'llm-harness') {
            Copy-Item -LiteralPath $agHooks -Destination ($agHooks + '.llm_harness-unblock-backup') -Force
            $a.PSObject.Properties.Remove('llm-harness')
            [IO.File]::WriteAllText($agHooks, (ConvertTo-Json -InputObject $a -Depth 32), $utf8)
            Write-Output "Antigravity: removed the llm-harness hooks from $agHooks. Restart Antigravity. Run run.cmd again to reinstall them."
        }
    } catch { Write-Output "Antigravity: $agHooks could not be read, so it was left untouched." }
}
$ocBase = if ($env:XDG_CONFIG_HOME) { $env:XDG_CONFIG_HOME } else { Join-Path $env:USERPROFILE '.config' }
$ocPlugin = Join-Path $ocBase 'opencode\plugins\terminal-only\index.ts'
if (Test-Path -LiteralPath $ocPlugin) {
    Move-Item -LiteralPath $ocPlugin -Destination ($ocPlugin + '.disabled') -Force
    Write-Output "OpenCode: the Terminal-Only plugin was switched off ($ocPlugin renamed to .disabled). Restart OpenCode. Run run.cmd again to switch it back on."
}
# Comment (decision): in a Terminal-Only project the harness denies Claude Code's built-in tools other than the shell in .claude/settings.local.json (host trim), so their definitions stay out of the chat's context; once the hooks are gone those denies would leave Claude Code there without Read, Edit or Bash, so the ones the harness added, recorded in each listed project's memory folder (host_trim.json), are taken back
$hHome = if ($env:LLM_HARNESS_HOME) { $env:LLM_HARNESS_HOME } else { Join-Path $env:USERPROFILE '.llm_harness' }
$pList = Join-Path $hHome 'projects.json'
$projs = @()
if (Test-Path -LiteralPath $pList) {
    try { $projs = @(([IO.File]::ReadAllText($pList, $utf8) | ConvertFrom-Json).projects.PSObject.Properties.Name) } catch { $projs = @() }
}
foreach ($p in $projs) {
    $rec = $null
    # Comment (invariant): both names of a project's memory folder, new first, as harness_core::storage::MEMORY_DIRS has them (tests/memory_dir_names_test.py keeps them in step)
    foreach ($n in @('.terminal-only', '.llm_harness')) {
        $c = Join-Path $p "$n\host_trim.json"
        if (Test-Path -LiteralPath $c) { $rec = $c; break }
    }
    if (-not $rec) { continue }
    try { $r = [IO.File]::ReadAllText($rec, $utf8) | ConvertFrom-Json } catch { continue }
    foreach ($k in @($r.PSObject.Properties.Name)) {
        if ($k -notlike '*settings.local.json') { continue }
        $mine = $r.$k
        if (-not $mine -or -not ($mine.PSObject.Properties.Name -contains 'lists') -or -not $mine.lists) { continue }
        $deny = @($mine.lists.'permissions.deny')
        if ($deny.Count -eq 0 -or -not (Test-Path -LiteralPath $k)) { continue }
        try {
            $s2 = [IO.File]::ReadAllText($k, $utf8) | ConvertFrom-Json
            if ($s2.permissions -and ($s2.permissions.PSObject.Properties.Name -contains 'deny')) {
                $s2.permissions.deny = @($s2.permissions.deny | Where-Object { $deny -notcontains $_ })
                [IO.File]::WriteAllText($k, (ConvertTo-Json -InputObject $s2 -Depth 32), $utf8)
            }
            $mine.lists.PSObject.Properties.Remove('permissions.deny')
            [IO.File]::WriteAllText($rec, (ConvertTo-Json -InputObject $r -Depth 32), $utf8)
            Write-Output "Claude Code: took back the tool denies Terminal-Only added in $k."
        } catch { Write-Output "Claude Code: $k could not be updated, so it was left untouched." }
    }
}
if (-not (Test-Path -LiteralPath $Settings)) {
    Write-Output "No Claude Code user settings at $Settings, so there was nothing to remove."
    exit 0
}
try { $s = [IO.File]::ReadAllText($Settings, $utf8) | ConvertFrom-Json }
catch {
    Write-Output "Claude Code's settings at $Settings could not be read, so they were left untouched. Fallback for one run: claude --settings '{""disableAllHooks"": true}'"
    exit 1
}
Copy-Item -LiteralPath $Settings -Destination ($Settings + '.llm_harness-unblock-backup') -Force
$removed = Remove-OursFrom $s
$json = ConvertTo-Json -InputObject $s -Depth 32
[IO.File]::WriteAllText($Settings, $json, $utf8)
Write-Output "Removed $removed Terminal-Only hook(s) from $Settings (backup: $Settings.llm_harness-unblock-backup). Restart Claude Code. Run run.cmd again to reinstall them."
exit 0
