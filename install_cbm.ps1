# /llm_harness/install_cbm.ps1
# Comment (decision): the Codebase Memory (CBM) check talks to GitHub and may download an installer, the slowest step of setup, so run.cmd starts this in the background and waits for it at the end; it writes its messages to cbm.log and then cbm.done in the setup's temporary folder
param([string]$TempDir)
try {
    & {
        $ErrorActionPreference = 'Stop'
        $cbm = (Get-Command 'codebase-memory-mcp.exe' -ErrorAction SilentlyContinue).Source
        if (-not $cbm) {
            $candidate = Join-Path $env:LOCALAPPDATA 'Programs\codebase-memory-mcp\codebase-memory-mcp.exe'
            if (Test-Path $candidate) { $cbm = $candidate }
        }
        try {
            $release = Invoke-RestMethod -Uri 'https://api.github.com/repos/DeusData/codebase-memory-mcp/releases/latest' -TimeoutSec 8
            $latest = ([string]$release.tag_name -replace '^v', '')
        } catch {
            if ($cbm) { Write-Host 'CBM: GitHub unavailable or offline. Keeping the installed version.' } else { Write-Host 'CBM: GitHub unavailable or offline. Skipping CBM installation.' }
            return
        }
        if ($latest -notmatch '^\d+\.\d+\.\d+$') { Write-Host 'CBM: Latest version could not be identified. Leaving CBM unchanged.'; return }
        if ($cbm) {
            $output = (& $cbm --version 2>&1 | Out-String)
            $match = [regex]::Match($output, '\d+\.\d+\.\d+')
            if (-not $match.Success) { Write-Host 'CBM: Installed version could not be read safely. Leaving it unchanged.'; return }
            $installed = $match.Value
            if ([version]$installed -ge [version]$latest) { Write-Host ('CBM: Installed version ' + $installed + ' is already at least latest ' + $latest + '. Skipping.'); return }
            Write-Host ('CBM: Updating ' + $installed + ' to latest release ' + $latest + '...')
        } else {
            Write-Host ('CBM: Not installed. Installing latest release ' + $latest + '...')
        }
        try {
            $installer = Join-Path $TempDir 'cbm-install.ps1'
            Invoke-WebRequest -Uri 'https://raw.githubusercontent.com/DeusData/codebase-memory-mcp/main/install.ps1' -OutFile $installer -TimeoutSec 60
            # Comment (constraint): the CBM installer runs in its own PowerShell, so an exit inside it cannot end this script before cbm.done is written
            & powershell -NoProfile -ExecutionPolicy Bypass -File $installer --skip-config
            if ($LASTEXITCODE -ne 0) { Write-Warning 'CBM installer returned a failure code. Continuing with the existing CBM state.' }
        } catch {
            Write-Warning ('CBM installation/update failed: ' + $_ + '. Continuing with harness setup.')
        }
    } *> (Join-Path $TempDir 'cbm.log')
} finally {
    New-Item -ItemType File -Path (Join-Path $TempDir 'cbm.done') -Force | Out-Null
}
