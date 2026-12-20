# /llm_harness/tools/disk_report.ps1
# Reports free space per drive and the size of the folders on C: that coding tools and the harness fill (Docker, caches, chat logs, temp), largest first. Read-only: it deletes nothing.
$ErrorActionPreference = 'SilentlyContinue'
Get-PSDrive -PSProvider FileSystem | Where-Object { $_.Used -ne $null } | ForEach-Object {
    '{0}:  used {1,7:N1} GB   free {2,7:N1} GB' -f $_.Name, ($_.Used / 1GB), ($_.Free / 1GB)
}
''
$paths = @(
    "$env:LOCALAPPDATA\Docker",
    "$env:LOCALAPPDATA\Temp",
    "$env:TEMP",
    "$env:USERPROFILE\.claude",
    "$env:USERPROFILE\.gemini",
    "$env:USERPROFILE\.codex",
    "$env:USERPROFILE\.cargo",
    "$env:USERPROFILE\.rustup",
    "$env:USERPROFILE\.llm_harness",
    "$env:USERPROFILE\.vscode",
    "$env:LOCALAPPDATA\pip",
    "$env:LOCALAPPDATA\npm-cache",
    "$env:APPDATA\npm-cache",
    "$env:LOCALAPPDATA\Packages",
    "$env:LOCALAPPDATA\AnthropicClaude",
    "$env:APPDATA\Claude",
    "$env:USERPROFILE\Downloads"
) | Select-Object -Unique
$rows = foreach ($p in $paths) {
    if (Test-Path -LiteralPath $p) {
        $sum = (Get-ChildItem -LiteralPath $p -Recurse -Force -File | Measure-Object -Property Length -Sum).Sum
        [pscustomobject]@{ GB = [math]::Round($sum / 1GB, 2); Path = $p }
    }
}
$rows | Sort-Object GB -Descending | ForEach-Object { '{0,8:N2} GB  {1}' -f $_.GB, $_.Path }
''
'--- docker system df ---'
docker system df
'--- WSL disks (ext4.vhdx) ---'
Get-ChildItem -Path "$env:LOCALAPPDATA" -Recurse -Force -Filter 'ext4.vhdx' | ForEach-Object { '{0,8:N2} GB  {1}' -f ($_.Length / 1GB), $_.FullName }
