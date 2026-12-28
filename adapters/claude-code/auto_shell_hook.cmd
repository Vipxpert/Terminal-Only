:: # /llm_harness/adapters/claude-code/auto_shell_hook.cmd
rem Terminal-Only auto-shell hook front for Claude Code, run as: cmd /d /q /c auto_shell_hook.cmd prompt^|pretool
rem It looks for a Terminal-Only project from the working folder and every parent (never the install or home folder). Outside a project it exits at once, so ordinary projects never start PowerShell or Python. Inside one, or when the working folder is home or temp (where Claude Code falls back when the real folder is gone), it hands the untouched input to auto_shell_hook.ps1, which reads the real cwd and decides.
setlocal EnableExtensions
set "MODE=%~1"
if /i "%CD%"=="%USERPROFILE%" goto :hand
if /i "%CD%"=="%TEMP%" goto :hand
if /i "%CD%"=="%TMP%" goto :hand
rem Comment (decision): Antigravity runs its hooks in the folder that holds hooks.json (~\.gemini\config, per its hook docs as relayed) and names the chat's folder only in the input, so the walk from there never met a project and every Antigravity hook exited silently; from that folder the input goes to auto_shell_hook.ps1, which reads cwd or workspacePaths
if /i "%~2"=="antigravity" if /i "%CD%"=="%USERPROFILE%\.gemini\config" goto :hand
if /i "%~2"=="antigravity" if /i "%CD%"=="%USERPROFILE%\.gemini" goto :hand
set "DIR=%CD%"
:walk
if exist "%DIR%\.llm_harness\harness.py" goto :up
if exist "%DIR%\.llm_harness\bin\llm_harness_engine.exe" goto :up
if exist "%DIR%\.llm_harness\bin\llm_harness.exe" goto :up
if /i "%DIR%"=="%USERPROFILE%" goto :up
rem Comment (invariant): both names of a project's memory folder, new first, as harness_core::storage::MEMORY_DIRS has them (tests/memory_dir_names_test.py keeps them in step)
if exist "%DIR%\.terminal-only\" goto :hand
if exist "%DIR%\.llm_harness\" goto :hand
if exist "%DIR%\.git\terminal-only\" goto :hand
if exist "%DIR%\.git\llm_harness\" goto :hand
:up
for %%I in ("%DIR%\..") do set "PARENT=%%~fI"
if /i "%PARENT%"=="%DIR%" exit /b 0
set "DIR=%PARENT%"
goto :walk
:hand
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0auto_shell_hook.ps1" %MODE% %2
exit /b %ERRORLEVEL%
