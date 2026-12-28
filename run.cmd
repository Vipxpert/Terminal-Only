:: # /llm_harness/run.cmd
@echo off
setlocal EnableExtensions

title llm_harness
echo Starting llm_harness...
:: Comment (decision): one launcher installs, updates and opens the menu. The copy in the install folder hands over to the installed harness, which opens the menu (its u pulls and installs from the harness folder it came from, unless a chat is trusted there or trusted work waits for review) or, with --install-only, installs from that folder; run from the harness folder it hands over the same way, so that check runs from code no chat can change. Only a first install, or the installed harness's own call (LLM_HARNESS_INSTALLING), installs from here
set "LLM_HARNESS_PAUSE="
echo %cmdcmdline% | "%SystemRoot%\System32\find.exe" /i "/c" >nul && set "LLM_HARNESS_PAUSE=1"
if /i "%~1"=="--install-only" set "LLM_INSTALL_ONLY=1"
set "RUST_BIN="
if exist "%~dp0bin\llm_harness.exe" set "RUST_BIN=%~dp0bin\llm_harness.exe"
if not defined RUST_BIN if exist "%USERPROFILE%\.llm_harness\bin\llm_harness.exe" set "RUST_BIN=%USERPROFILE%\.llm_harness\bin\llm_harness.exe"
if not defined RUST_BIN if exist "%~dp0rust\dist\windows-x86_64\llm_harness.exe" set "RUST_BIN=%~dp0rust\dist\windows-x86_64\llm_harness.exe"
:: Comment (constraint): the installed harness runs this file to install (LLM_HARNESS_INSTALLING); without that test a keep's install opened the installed menu instead and reported success (2026-12-22)
if defined RUST_BIN if not defined LLM_INSTALL_ONLY if not defined LLM_HARNESS_INSTALLING (
    if "%~1"=="" (
        "%RUST_BIN%" --menu
    ) else (
        "%RUST_BIN%" %*
    )
    if errorlevel 1 if defined LLM_HARNESS_PAUSE pause
    exit /b %errorlevel%
)
set "ENGINE_BIN="
if exist "%~dp0bin\llm_harness_engine.exe" set "ENGINE_BIN=%~dp0bin\llm_harness_engine.exe"
if not defined ENGINE_BIN if exist "%USERPROFILE%\.llm_harness\bin\llm_harness_engine.exe" set "ENGINE_BIN=%USERPROFILE%\.llm_harness\bin\llm_harness_engine.exe"
if not defined ENGINE_BIN if exist "%~dp0rust\dist\windows-x86_64\llm_harness_engine.exe" set "ENGINE_BIN=%~dp0rust\dist\windows-x86_64\llm_harness_engine.exe"
if not defined ENGINE_BIN if exist "%~dp0rust\target\release\llm_harness_engine.exe" set "ENGINE_BIN=%~dp0rust\target\release\llm_harness_engine.exe"
if not defined ENGINE_BIN if exist "%~dp0rust\target\debug\llm_harness_engine.exe" set "ENGINE_BIN=%~dp0rust\target\debug\llm_harness_engine.exe"
:: Comment (constraint): when no Rust engine binary is present yet, the legacy steps below run python, and a double-clicked window closes the moment cmd exits, so a missing python, or the Store stub that answers to the name while no real Python is installed, must stop here with a message and a pause; without it the window vanished at once (seen 2026-12-05 on a PC part-way through moving to a machine-wide Python)
if not defined ENGINE_BIN (
    python -c "import sys" >nul 2>&1
    if errorlevel 1 (
        echo ERROR: Python could not be started: python is missing from PATH, or it is the Microsoft Store stub.
        echo Install Python from python.org, but do NOT click the big highlighted Download button: it gets the Installer MSIX, the Python install manager. Take Windows installer 64-bit, the .exe, or the .msi instead, tick Install for all users and Add Python to environment variables, turn off the python.exe and python3.exe App execution aliases, then run this again.
        if defined LLM_HARNESS_PAUSE pause
        exit /b 1
    )
)
:: Comment (constraint): an install replaces the copy in the install folder while it runs, and cmd reads a batch file as it runs, so each hand-over and its exit /b stay on one line
:: Comment (constraint): a hand-over that fails (a traceback in the installed harness) must also wait for a key in a double-clicked window, or its message vanishes with the window
if /i "%~dp0"=="%USERPROFILE%\.llm_harness\" if exist "%~dp0bin\llm_harness_engine.exe" "%~dp0bin\llm_harness_engine.exe" --launch %* && exit /b 0 || ((if defined LLM_HARNESS_PAUSE pause) & exit /b 1)
if /i "%~dp0"=="%USERPROFILE%\.llm_harness\" python "%~dp0harness.py" --launch %* && exit /b 0 || ((if defined LLM_HARNESS_PAUSE pause) & exit /b 1)
if not defined LLM_HARNESS_INSTALLING if exist "%USERPROFILE%\.llm_harness\run.cmd" if exist "%USERPROFILE%\.llm_harness\bin\llm_harness_engine.exe" set "LLM_HARNESS_SOURCE=%~dp0" & "%USERPROFILE%\.llm_harness\bin\llm_harness_engine.exe" --launch %* && exit /b 0 || ((if defined LLM_HARNESS_PAUSE pause) & exit /b 1)
if not defined LLM_HARNESS_INSTALLING if exist "%USERPROFILE%\.llm_harness\run.cmd" if exist "%USERPROFILE%\.llm_harness\harness.py" set "LLM_HARNESS_SOURCE=%~dp0" & python "%USERPROFILE%\.llm_harness\harness.py" --launch %* && exit /b 0 || ((if defined LLM_HARNESS_PAUSE pause) & exit /b 1)
:: Comment (invariant): a first install runs this folder's own files with the user's rights, so it too refuses while a chat is trusted here or its trusted work waits for review (exit code 3 from install_refusal)
:: Comment (invariant): the check fails closed: any other non-zero exit (a traceback in this folder's harness.py) stops the install too, and its error stays visible; it used to be hidden and only exit code 3 or more stopped, so a crashing check installed anyway
if not defined LLM_HARNESS_INSTALLING (
    if defined ENGINE_BIN (
        "%ENGINE_BIN%" --install-step refusal "%~dp0."
    ) else (
        python -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); w=m.install_refusal(sys.argv[2]); w and print(w); sys.exit(3 if w else 0)" "%~dp0harness.py" "%~dp0."
    )
    if errorlevel 1 (
        if not errorlevel 3 echo ERROR: the check whether a chat is trusted here failed ^(its error is above^), so nothing was installed.
        if defined LLM_HARNESS_PAUSE pause
        exit /b 1
    )
)
:: Comment (order): pull before anything is staged, then start this script again from the top, because the pull may replace this very file and cmd reads a batch file as it runs; LLM_SETUP_PULLED stops the second run from pulling again
if defined LLM_SETUP_PULLED goto :start
if not exist "%~dp0.git" goto :start
where git >nul 2>&1
if errorlevel 1 goto :start
:: Comment (decision): a chat's or a keep's install from a work branch asked to switch to main and then called a good install NOT updated (2026-12-22); it installs that branch as it is, and only the menu's u asks and pulls there
set "CUR_BRANCH="
for /f "delims=" %%B in ('git -C "%~dp0." rev-parse --abbrev-ref HEAD 2^>nul') do set "CUR_BRANCH=%%B"
if defined LLM_INSTALL_ONLY if defined CUR_BRANCH if /i not "%CUR_BRANCH%"=="main" if /i not "%CUR_BRANCH%"=="master" (
    echo Installing branch %CUR_BRANCH% as it is, without a pull.
    goto :start
)
if exist "%~dp0.git\MERGE_HEAD" (
    echo WARNING: a git merge is in progress in %~dp0. Skipping git pull; finish it with @GIT_MERGE --continue or undo with @GIT_MERGE --abort.
    set "PULL_FAILED=1"
    goto :start
)
:: Comment (decision): tokens.json is dirtied locally by paste counts and never committed alone, so park it before --update-guard and git pull --ff-only and 3-way merge it back afterward
:: Comment (invariant): both names of a project's memory folder, new first, as harness_core::storage::MEMORY_DIRS has them (tests/memory_dir_names_test.py keeps them in step); MEM is set before the pull block below, which reads it when the block is read
set "MEM=.llm_harness"
if exist "%~dp0.terminal-only\" set "MEM=.terminal-only"
set "TOK_STATUS="
for /f "delims=" %%S in ('git -C "%~dp0." status --porcelain -- %MEM%/tokens.json 2^>nul') do set "TOK_STATUS=%%S"
set "TOK_LOCAL=%TEMP%\llm_harness_tok_local_%RANDOM%_%RANDOM%.json"
set "TOK_BASE=%TEMP%\llm_harness_tok_base_%RANDOM%_%RANDOM%.json"
if defined TOK_STATUS (
    copy /y "%~dp0%MEM%\tokens.json" "%TOK_LOCAL%" >nul 2>&1
    git -C "%~dp0." show HEAD:%MEM%/tokens.json > "%TOK_BASE%" 2>nul
    if "%TOK_STATUS:~0,2%"=="??" (
        del /q "%~dp0%MEM%\tokens.json" >nul 2>&1
    ) else (
        git -C "%~dp0." checkout -- %MEM%/tokens.json >nul 2>&1
    )
)
:: Comment (decision): --update-guard runs before the upstream check so an empty leftover branch (with or without an upstream) is switched back to main first; in a user's clone it also offers to set aside local edits/commits (exit 3 skips the update)
set "UPDATE_SKIPPED="
if defined ENGINE_BIN (
    "%ENGINE_BIN%" --update-guard "%~dp0."
    if errorlevel 3 set "UPDATE_SKIPPED=1"
) else (
    where python >nul 2>&1
    if not errorlevel 1 if exist "%~dp0harness.py" (
        python "%~dp0harness.py" --update-guard "%~dp0."
        if errorlevel 3 set "UPDATE_SKIPPED=1"
    )
)
set "NO_UPSTREAM="
if not defined UPDATE_SKIPPED (
    git -C "%~dp0." rev-parse --abbrev-ref --symbolic-full-name @{u} >nul 2>&1
    if errorlevel 1 set "NO_UPSTREAM=1"
)
set "CUR_BRANCH="
for /f "delims=" %%B in ('git -C "%~dp0." rev-parse --abbrev-ref HEAD 2^>nul') do set "CUR_BRANCH=%%B"
if not defined UPDATE_SKIPPED if not defined NO_UPSTREAM (
    echo Pulling the latest harness ^(%CUR_BRANCH%^) from its repository...
)
:: Comment (constraint): the pull may replace this very file, and cmd reads a batch file by byte offset as it runs, so everything from the pull to the restart is one parenthesized block that cmd reads whole before the pull; inside it only runtime tests work (if errorlevel, if defined), since %VAR% is expanded when the block is read
(
    if defined UPDATE_SKIPPED (
        set "PULL_FAILED=1"
    ) else if not defined NO_UPSTREAM (
        git -C "%~dp0." pull --ff-only
        if errorlevel 1 (set "PULL_FAILED=1") else (set "LLM_SETUP_PULLED=1")
    )
    if defined TOK_STATUS (
        set "TOK_MERGED="
        set "TOK_PICKED="
        rem Comment (invariant): the folder is chosen again after the pull, so a pull that brings the folder's rename never writes tokens.json back under the old name; a for variable is expanded when its line runs, while MEM in this block was read before the pull, and a called label would be looked up in the file the pull may have replaced
        for %%M in (.terminal-only .llm_harness) do if not defined TOK_PICKED if exist "%~dp0%%M\" (
            set "TOK_PICKED=1"
            if defined LLM_SETUP_PULLED if exist "%~dp0%%M\tokens.json" (
                if defined ENGINE_BIN (
                    "%ENGINE_BIN%" --install-step merge-tokens "%TOK_BASE%" "%TOK_LOCAL%" "%~dp0%%M\tokens.json" >nul 2>&1 && set "TOK_MERGED=1"
                ) else if exist "%~dp0harness.py" (
                    python -c "import importlib.util,os,sys; h,bp,lp,tp=sys.argv[1:5]; s=importlib.util.spec_from_file_location('lh',h); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); r=lambda p: open(p,encoding='utf-8').read() if os.path.isfile(p) else ''; out=m.merge_tokens_text(r(bp),r(lp),r(tp)); open(tp,'w',encoding='utf-8',newline='\n').write(out)" "%~dp0harness.py" "%TOK_BASE%" "%TOK_LOCAL%" "%~dp0%%M\tokens.json" >nul 2>&1 && set "TOK_MERGED=1"
                )
            )
            if not defined TOK_MERGED copy /y "%TOK_LOCAL%" "%~dp0%%M\tokens.json" >nul 2>&1
        )
        del /q "%TOK_LOCAL%" "%TOK_BASE%" >nul 2>&1
    )
    if defined NO_UPSTREAM goto :start
    if defined PULL_FAILED (
        echo WARNING: git pull did not complete. Installing the files that are already here.
        goto :start
    )
    call "%~f0" %* & exit /b
)
:start
set "SOURCE_DIR=%~dp0"
set "TARGET_DIR=%USERPROFILE%\.llm_harness"
set "TEMP_DIR="
set "EXIT_CODE=0"

echo llm_harness setup
echo   source: %SOURCE_DIR%
echo   target: %TARGET_DIR%
echo.

if not exist "%SOURCE_DIR%workflow_commands.txt" (
    echo ERROR: workflow_commands.txt is missing. Put it in the same folder as this setup file: %SOURCE_DIR%
    goto :failed
)
if not defined ENGINE_BIN if not exist "%SOURCE_DIR%harness.py" (
    echo ERROR: harness.py is missing. Put it in the same folder as this setup file: %SOURCE_DIR%
    goto :failed
)

:: Comment (invariant): an unfinished merge or a marker at the start of a line means the checkout may hold broken or half-merged files; installing it would replace a working harness with a broken one, so nothing is installed
if exist "%SOURCE_DIR%.git\MERGE_HEAD" (
    echo ERROR: an unfinished git merge is in progress in %SOURCE_DIR%, so nothing was installed. Finish it with @GIT_MERGE --continue or undo with @GIT_MERGE --abort.
    goto :failed
)
for %%F in (harness.py workflow_commands.txt harness_launcher.py) do (
    findstr /b /r /c:"<<<<<<< " /c:">>>>>>> " "%SOURCE_DIR%%%F" >nul 2>&1
    if not errorlevel 1 (
        echo ERROR: %%F has unresolved merge conflict markers, so nothing was installed. Finish the merge first.
        goto :failed
    )
)
call :getver "%SOURCE_DIR%harness.py" AVAILABLE
if exist "%TARGET_DIR%\harness_core.py" (call :getver "%TARGET_DIR%\harness_core.py" INSTALLED_BEFORE) else call :getver "%TARGET_DIR%\harness.py" INSTALLED_BEFORE
echo Harness version: %INSTALLED_BEFORE% -^> %AVAILABLE%
set "PYTHON_UP_TO_DATE="
if defined ENGINE_BIN (
    if exist "%TARGET_DIR%\bin\llm_harness_engine.exe" (
        "%ENGINE_BIN%" --install-step changes "%SOURCE_DIR%." "%TARGET_DIR%" >nul 2>&1 && set "PYTHON_UP_TO_DATE=1"
    ) else if exist "%TARGET_DIR%\harness.py" (
        "%ENGINE_BIN%" --install-step changes "%SOURCE_DIR%." "%TARGET_DIR%" >nul 2>&1 && set "PYTHON_UP_TO_DATE=1"
    )
) else if exist "%TARGET_DIR%\harness.py" if exist "%SOURCE_DIR%harness.py" (
    python -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); sys.exit(1 if m.install_changes(sys.argv[2],sys.argv[3]) else 0)" "%SOURCE_DIR%harness.py" "%SOURCE_DIR%." "%TARGET_DIR%" 2>nul && set "PYTHON_UP_TO_DATE=1"
)
if defined PYTHON_UP_TO_DATE (
    echo The installed harness is up to date with %SOURCE_DIR%
    rem Comment (decision): a run by hand with nothing to install still gets the Docker step and the optional Claude Code step, or they ran only in installs, and those are --install-only runs that skip them (seen 2026-12-06); the same call follows the git check below
    if defined ENGINE_BIN (
        "%ENGINE_BIN%" --install-step setup-extras 2>nul
    ) else if exist "%SOURCE_DIR%harness.py" (
        python -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); m.setup_extras()" "%SOURCE_DIR%harness.py" 2>nul
    )
    call :sync_rust_bin
    goto :end
)
set "STAMP="
for /f %%I in ('powershell -NoProfile -Command "Get-Date -Format yyyyMMdd-HHmmss" 2^>nul') do set "STAMP=%%I"
if not defined STAMP for /f %%I in ('python -c "import time; print(time.strftime('%%Y%%m%%d-%%H%%M%%S'))" 2^>nul') do set "STAMP=%%I"
if not defined STAMP (
    echo ERROR: Could not read the date for setup temp folder.
    goto :failed
)
set "TEMP_DIR=%TARGET_DIR%\.setup-tmp-%STAMP%"
set "BACKUP_DIR=%TARGET_DIR%\.backups\%STAMP%"

if not exist "%TARGET_DIR%" mkdir "%TARGET_DIR%"
if not exist "%TARGET_DIR%" (
    echo ERROR: Could not create %TARGET_DIR%
    goto :failed
)
mkdir "%TEMP_DIR%" 2>nul
if not exist "%TEMP_DIR%" (
    echo ERROR: Could not create the temporary folder %TEMP_DIR%
    goto :failed
)

:: Comment (decision): with harness_launcher.py here, the harness goes in as harness_core.py and the launcher as harness.py, so each run loads the compiled harness from its cache instead of compiling it (harness_launcher.py says how); when harness.py is absent, skip Python staging
if exist "%SOURCE_DIR%harness.py" (
    if exist "%SOURCE_DIR%harness_launcher.py" (
        copy /y "%SOURCE_DIR%harness.py" "%TEMP_DIR%\harness_core.py" >nul || goto :failed
        copy /y "%SOURCE_DIR%harness_launcher.py" "%TEMP_DIR%\harness.py" >nul || goto :failed
    ) else (
        copy /y "%SOURCE_DIR%harness.py" "%TEMP_DIR%\harness.py" >nul || goto :failed
    )
)
copy /y "%SOURCE_DIR%workflow_commands.txt" "%TEMP_DIR%\workflow_commands.txt" >nul
if errorlevel 1 goto :failed
if exist "%SOURCE_DIR%knowledge\" (
    xcopy "%SOURCE_DIR%knowledge" "%TEMP_DIR%\knowledge\" /e /i /y /q >nul
    if errorlevel 1 goto :failed
) else (
    echo WARNING: the knowledge folder is missing next to this setup file; the knowledge library will not be installed.
)
if exist "%SOURCE_DIR%playbooks\" (
    xcopy "%SOURCE_DIR%playbooks" "%TEMP_DIR%\playbooks\" /e /i /y /q >nul
    if errorlevel 1 goto :failed
) else (
    echo WARNING: the playbooks folder is missing next to this setup file; the playbooks will not be installed.
)

set "EXISTING=0"
if exist "%TARGET_DIR%\harness.py" set "EXISTING=1"
if exist "%TARGET_DIR%\workflow_commands.txt" set "EXISTING=1"

echo.
:: Comment (decision): the CBM check talks to GitHub and may download an installer, the slowest step of setup, so install_cbm.ps1 runs it in the background while git is checked and the files are installed, and setup waits for it before cleaning up; LLM_SKIP_CBM=1 skips it, for tests and offline installs
if not defined LLM_SKIP_CBM if exist "%SOURCE_DIR%install_cbm.ps1" (
    echo Checking Codebase Memory ^(CBM^) in the background...
    set "CBM_STARTED=1"
    rem Comment (constraint): install_cbm.ps1 writes everything to cbm.log, and a background process holding setup's own output keeps a reader of setup's pipe waiting until it exits, even after setup gave up on it after four minutes
    start "" /b powershell -NoProfile -ExecutionPolicy Bypass -File "%SOURCE_DIR%install_cbm.ps1" "%TEMP_DIR%" >nul 2>&1 <nul
)
:: Comment (decision): an install's slow step could only be guessed at from its total, so each long step prints the time (2026-12-28)
call :step "checking git and Docker"
:: Comment (decision): trusted chats keep their checkpoints in git, so setup installs git when it is missing (winget on Windows); a failure is only a warning, since the harness itself runs without git
if defined ENGINE_BIN (
    "%ENGINE_BIN%" --install-step ensure-git 2>nul
) else if exist "%SOURCE_DIR%harness.py" (
    python -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); w=m.ensure_git(); w and print('WARNING: '+w+' (trusted chats need git for their checkpoints)')" "%SOURCE_DIR%harness.py" 2>nul
)
:: Comment (decision): the owner wants setup to install Docker Desktop when Docker is missing and start it when it is stopped, so --sandbox and its tests work with no step by hand; only they need Docker, so a failure is only a warning; LLM_SKIP_DOCKER=1 skips it, for tests and offline installs; then the optional Claude Code step (LLM_SKIP_CLAUDE=1 skips it)
if defined ENGINE_BIN (
    "%ENGINE_BIN%" --install-step setup-extras 2>nul
) else if exist "%SOURCE_DIR%harness.py" (
    python -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); m.setup_extras()" "%SOURCE_DIR%harness.py" 2>nul
)
call :step "copying files"
if "%EXISTING%"=="1" (
    echo Existing harness installation detected. Upgrading...
    mkdir "%BACKUP_DIR%" 2>nul
    if errorlevel 1 goto :failed
    if exist "%TARGET_DIR%\harness.py" copy /y "%TARGET_DIR%\harness.py" "%BACKUP_DIR%\harness.py" >nul
    if errorlevel 1 goto :failed
    if exist "%TARGET_DIR%\harness_core.py" copy /y "%TARGET_DIR%\harness_core.py" "%BACKUP_DIR%\harness_core.py" >nul || goto :failed
    if exist "%TARGET_DIR%\workflow_commands.txt" copy /y "%TARGET_DIR%\workflow_commands.txt" "%BACKUP_DIR%\workflow_commands.txt" >nul
    if errorlevel 1 goto :failed
    if exist "%TARGET_DIR%\knowledge\" xcopy "%TARGET_DIR%\knowledge" "%BACKUP_DIR%\knowledge\" /e /i /y /q >nul || goto :failed
    if exist "%TARGET_DIR%\playbooks\" xcopy "%TARGET_DIR%\playbooks" "%BACKUP_DIR%\playbooks\" /e /i /y /q >nul || goto :failed
) else (
    echo No existing harness installation detected. Installing...
)
:: Comment (invariant): from here until the hooks, a failure puts the backed-up harness back (see :failed), so a half-moved install never stays; the backup above is complete before this is set
set "INSTALL_STARTED=1"

:: Comment (order): the harness goes in before the launcher, so a launcher never starts without it; an install without the launcher removes a harness_core.py left from before only once its own harness.py is in place
if exist "%TEMP_DIR%\harness.py" (
    if exist "%TEMP_DIR%\harness_core.py" (
        move /y "%TEMP_DIR%\harness_core.py" "%TARGET_DIR%\harness_core.py" >nul || goto :failed
    )
    move /y "%TEMP_DIR%\harness.py" "%TARGET_DIR%\harness.py" >nul
    if errorlevel 1 goto :failed
    if not exist "%SOURCE_DIR%harness_launcher.py" if exist "%TARGET_DIR%\harness_core.py" del /q "%TARGET_DIR%\harness_core.py"
)
move /y "%TEMP_DIR%\workflow_commands.txt" "%TARGET_DIR%\workflow_commands.txt" >nul
if errorlevel 1 goto :failed
if exist "%TEMP_DIR%\knowledge\" (
    if exist "%TARGET_DIR%\knowledge\" rd /s /q "%TARGET_DIR%\knowledge"
    xcopy "%TEMP_DIR%\knowledge" "%TARGET_DIR%\knowledge\" /e /i /y /q >nul
    if errorlevel 1 goto :failed
)
if exist "%TEMP_DIR%\playbooks\" (
    if exist "%TARGET_DIR%\playbooks\" rd /s /q "%TARGET_DIR%\playbooks"
    xcopy "%TEMP_DIR%\playbooks" "%TARGET_DIR%\playbooks\" /e /i /y /q >nul
    if errorlevel 1 goto :failed
)
set "INSTALL_STARTED="
:: Comment (invariant): auto-shell relies on these hooks to keep a chat to harness scripts, so a failed copy or installer fails setup (the installers return 0 when their agent is missing) instead of ending in Setup successful with stale or missing hooks
if exist "%SOURCE_DIR%adapters\claude-code\" (
    copy /y "%SOURCE_DIR%adapters\claude-code\*.py" "%TARGET_DIR%\" >nul || goto :hooksfailed
    copy /y "%SOURCE_DIR%adapters\claude-code\*.ps1" "%TARGET_DIR%\" >nul || goto :hooksfailed
    copy /y "%SOURCE_DIR%adapters\claude-code\*.cmd" "%TARGET_DIR%\" >nul || goto :hooksfailed
    python "%TARGET_DIR%\install_hooks.py" || goto :hooksfailed
)
rem Codex uses the same hook launcher (copied just above) with the agent name codex; its installer writes nothing when Codex is not installed
if exist "%SOURCE_DIR%adapters\codex\" (
    copy /y "%SOURCE_DIR%adapters\codex\*.py" "%TARGET_DIR%\" >nul || goto :hooksfailed
    python "%TARGET_DIR%\install_codex_hooks.py" || goto :hooksfailed
)
rem Antigravity uses the same hook launcher with the agent name antigravity; its installer writes nothing when Antigravity's folder is missing
if exist "%SOURCE_DIR%adapters\antigravity\" (
    copy /y "%SOURCE_DIR%adapters\antigravity\*.py" "%TARGET_DIR%\" >nul || goto :hooksfailed
    python "%TARGET_DIR%\install_antigravity_hooks.py" || goto :hooksfailed
)
set "OC_BASE=%XDG_CONFIG_HOME%"
if not defined OC_BASE set "OC_BASE=%USERPROFILE%\.config"
if exist "%SOURCE_DIR%adapters\opencode\terminal-only\" if exist "%OC_BASE%\opencode\" (
    xcopy "%SOURCE_DIR%adapters\opencode\terminal-only" "%OC_BASE%\opencode\plugins\terminal-only\" /e /i /y /q >nul
    if exist "%OC_BASE%\opencode\plugins\terminal-only\index.ts.disabled" del /q "%OC_BASE%\opencode\plugins\terminal-only\index.ts.disabled"
    echo OpenCode: the Terminal-Only plugin was installed in %OC_BASE%\opencode\plugins\terminal-only
)
call :step "files and hooks are in place"
>"%TARGET_DIR%\source_dir.txt" echo %SOURCE_DIR%
if exist "%TARGET_DIR%\llm-harness.cmd" del /q "%TARGET_DIR%\llm-harness.cmd"
:: Comment (decision): keep the five newest backups, since every update after an edit makes one
for /f "skip=5 delims=" %%B in ('dir /b /ad /o-n "%TARGET_DIR%\.backups" 2^>nul') do rd /s /q "%TARGET_DIR%\.backups\%%B"
:: Comment (decision): a temporary folder stays behind when CBM outlives its four-minute wait or setup failed; keep the two newest (this run's, and one a CBM check may still be writing to) and remove the rest
for /f "skip=2 delims=" %%B in ('dir /b /ad /o-n "%TARGET_DIR%\.setup-tmp-*" 2^>nul') do rd /s /q "%TARGET_DIR%\%%B"
copy /y "%SOURCE_DIR%run.cmd" "%TARGET_DIR%\run.cmd" >nul && echo Start the menu with: %TARGET_DIR%\run.cmd (its u updates the harness from %SOURCE_DIR%)
call :sync_rust_bin
call :step "the programs are up to date"
:: Comment (decision): older chats still pipe into python harness.py, whose launcher runs the frozen Python when engine.txt is missing (2026-12-28); a choice the user made with --engine stays
if not exist "%TARGET_DIR%\engine.txt" if exist "%TARGET_DIR%\bin\llm_harness_engine.exe" >"%TARGET_DIR%\engine.txt" echo rust
:: Comment (order): the CBM check runs beside the build, and only what is left of it is waited for here (2026-12-28: an install took 418 s, a whole build 65 s)
if defined CBM_STARTED call :waitcbm
if not defined CBM_RUNNING rd /s /q "%TEMP_DIR%" 2>nul
call :step "the CBM check is done"
if not defined ENGINE_BIN if exist "%TARGET_DIR%\bin\llm_harness_engine.exe" (
    set "ENGINE_BIN=%TARGET_DIR%\bin\llm_harness_engine.exe"
    "%TARGET_DIR%\bin\llm_harness_engine.exe" --install-step ensure-git 2>nul
    "%TARGET_DIR%\bin\llm_harness_engine.exe" --install-step setup-extras 2>nul
)
if not exist "%TARGET_DIR%\bin\llm_harness.exe" if not exist "%TARGET_DIR%\bin\llm_harness_engine.exe" if not exist "%TARGET_DIR%\harness.py" (
    echo ERROR: No native Terminal-Only binary was installed ^(and no archived harness.py is in %TARGET_DIR%^).
    echo Install Rust ^(winget install Rustlang.Rustup  or  https://rustup.rs^), reopen your terminal, and run run.cmd again.
    goto :failed
)

echo.
if defined PULL_FAILED (
    echo Setup finished, but the harness was NOT updated: git pull failed, so the files already in this folder were installed.
) else (
    echo Setup successful.
)
echo Harness installed at: %TARGET_DIR%
set "INSTALLED_NOW=none"
if exist "%TARGET_DIR%\bin\llm_harness.exe" (
    for /f "tokens=*" %%V in ('"%TARGET_DIR%\bin\llm_harness.exe" --version 2^>nul') do set "INSTALLED_NOW=%%V"
) else if exist "%TARGET_DIR%\harness_core.py" (
    call :getver "%TARGET_DIR%\harness_core.py" INSTALLED_NOW
) else if exist "%TARGET_DIR%\harness.py" (
    call :getver "%TARGET_DIR%\harness.py" INSTALLED_NOW
)
echo Installed version now: %INSTALLED_NOW%
if "%EXISTING%"=="1" echo Harness backup at: %BACKUP_DIR%
if defined PULL_FAILED (
    echo To get the newest harness: if this is your own copy of the harness, run run.cmd again and answer y when it offers to set your local changes aside on a backup branch; if you develop the harness, see why with git status -sb in %SOURCE_DIR% and settle the branch with git.
)
goto :end

:hooksfailed
echo ERROR: an agent's hooks could not be copied or installed ^(the message above says which^), so auto-shell may not restrict that agent's chats. Run run.cmd again once it is fixed.
goto :failed

:failed
set "EXIT_CODE=1"
echo.
if defined INSTALL_STARTED if "%EXISTING%"=="1" (
    echo Putting back the harness that was installed before, from %BACKUP_DIR%
    for %%F in (harness.py harness_core.py workflow_commands.txt) do if exist "%BACKUP_DIR%\%%F" copy /y "%BACKUP_DIR%\%%F" "%TARGET_DIR%\%%F" >nul
    for %%D in (knowledge playbooks) do if exist "%BACKUP_DIR%\%%D\" (
        if exist "%TARGET_DIR%\%%D\" rd /s /q "%TARGET_DIR%\%%D"
        xcopy "%BACKUP_DIR%\%%D" "%TARGET_DIR%\%%D\" /e /i /y /q >nul
    )
)
echo ERROR: Harness setup failed. Read the messages above.
if defined TEMP_DIR if exist "%TEMP_DIR%" echo Temporary files may remain at: %TEMP_DIR%

:end
if defined LLM_HARNESS_INSTALLING exit /b %EXIT_CODE%
if defined LLM_INSTALL_ONLY exit /b %EXIT_CODE%
if not "%EXIT_CODE%"=="0" (
    if defined LLM_HARNESS_PAUSE pause
    exit /b %EXIT_CODE%
)
echo.
if exist "%TARGET_DIR%\bin\llm_harness.exe" (
    "%TARGET_DIR%\bin\llm_harness.exe" --menu %*
) else if exist "%TARGET_DIR%\harness.py" (
    python "%TARGET_DIR%\harness.py" --menu %*
) else (
    echo ERROR: Terminal-Only binary not found at %TARGET_DIR%\bin\llm_harness.exe. Install Rust ^(https://rustup.rs^) and re-run run.cmd.
    set "EXIT_CODE=1"
)
if defined LLM_HARNESS_PAUSE pause
exit /b

:: Comment (decision): the version is read as text from the VERSION line of a harness.py (a dot stands for each quote, so no quote has to be escaped); none means no file, unknown means no version line found
:getver
set "%~2=none"
if not exist "%~1" exit /b 0
set "%~2=unknown"
for /f "delims=" %%V in ('python -c "import re,sys; t=open(sys.argv[1],encoding='utf-8',errors='replace').read(); m=re.search(r'^VERSION = .([0-9.]+).',t,re.M); print(m.group(1) if m else 'unknown')" "%~1"') do set "%~2=%%V"
exit /b 0

:: Comment (decision): setup's own output reaches only the desk tab, so each step also goes to the file the installing keep reads back (LLM_HARNESS_STEPS); before, the chat saw only a total (2026-12-28)
:step
echo [%TIME%] %~1
if defined LLM_HARNESS_STEPS >>"%LLM_HARNESS_STEPS%" echo [%TIME%] %~1
exit /b 0

:: Comment (decision): CBM runs in the background (install_cbm.ps1); its messages are shown once it is done, and after four minutes setup goes on and leaves the temporary folder for it
:waitcbm
set /a CBM_WAIT=0
:waitcbm_loop
if exist "%TEMP_DIR%\cbm.done" goto :waitcbm_show
if %CBM_WAIT% geq 240 (
    echo CBM: still running after four minutes; setup finishes without waiting for it.
    set "CBM_RUNNING=1"
    exit /b 0
)
set /a CBM_WAIT+=1
ping -n 2 127.0.0.1 >nul
goto :waitcbm_loop
:waitcbm_show
type "%TEMP_DIR%\cbm.log" 2>nul
exit /b 0

:: Comment (decision): harness.py is frozen (N035), so Rust-only commits leave Python files unchanged and hit the up-to-date shortcut; check both llm_harness.exe and llm_harness_engine.exe (plus embedded .txt/.html assets) from both paths so --install-only never leaves stale Rust binaries
:sync_rust_bin
if not exist "%SOURCE_DIR%rust\build.cmd" exit /b 0
:: Comment (workaround): SOURCE_DIR ends in a backslash, and "...\" makes Windows read \" as a quote inside the argument, so the binary's path merged into it and the check died with IndexError on every install (2026-12-19); the trailing . keeps the quote closing
python -c "import os,sys; s,b1,b2=sys.argv[1:4]; bm=min(os.path.getmtime(b) if os.path.isfile(b) else 0 for b in (b1,b2)); extra=[os.path.getmtime(p) for p in (os.path.join(s,'rust','Cargo.toml'),os.path.join(s,'rust','Cargo.lock')) if os.path.isfile(p)]; latest=max([os.path.getmtime(os.path.join(r,f)) for r,_,fs in os.walk(os.path.join(s,'rust','crates')) for f in fs if f.endswith(('.rs','.toml','.txt','.html'))]+extra,default=0); sys.exit(0 if latest>bm else 1)" "%SOURCE_DIR%." "%TARGET_DIR%\bin\llm_harness.exe" "%TARGET_DIR%\bin\llm_harness_engine.exe"
set "RUST_STALE="
if not errorlevel 1 set "RUST_STALE=1"
:: Comment (decision): the file times above call a newer build from another branch up to date, so putting this folder's version back did nothing (2026-12-22); the engine knows which commit it was built from, and one too old to say is rebuilt
if exist "%TARGET_DIR%\bin\llm_harness_engine.exe" "%TARGET_DIR%\bin\llm_harness_engine.exe" --install-step same-source "%SOURCE_DIR%." >nul 2>&1 || set "RUST_STALE=1"
if defined RUST_STALE (
    echo Updating native Rust binaries ^(rust/ sources changed^)...
    rem Comment (decision): no taskkill here: it ended every running harness command at the start of the build, other chats' scripts, waits and worker watchers included, with exit 1 and no output (2026-12-22); build.cmd moves a running .exe aside instead
    call "%SOURCE_DIR%rust\build.cmd" --no-pause || echo WARNING: native Rust binary rebuild failed ^(run rust\build.cmd by hand to retry^).
)
exit /b 0
