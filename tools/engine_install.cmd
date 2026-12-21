:: # /llm_harness.swarm-readme-intro-integrate/tools/engine_install.cmd
:: Puts this checkout's launcher in as the installed harness.py (the harness itself, harness_core.py, stays) and switches the install to the Rust engine; 'tools\engine_install.cmd python' switches back to harness.py; a second argument --build first builds the engine with rust\build.cmd --engine-only.
@echo off
setlocal
set "INST=%USERPROFILE%\.llm_harness"
set "WANT=%~1"
if "%WANT%"=="" set "WANT=rust"
if not exist "%INST%\harness_core.py" (
    echo [ERROR] no installed harness at %INST%: run run.cmd --install-only first
    exit /b 1
)
if /I "%~2"=="--build" (
    call "%~dp0..\rust\build.cmd" --engine-only --no-pause || exit /b 1
)
:: Comment (decision): a broken or placeholder engine stops every chat on the machine, so the switch to rust happens only after the installed engine passes the smoke test
if /I "%WANT%"=="rust" (
    call "%~dp0engine_smoke.cmd" || (
        echo [ERROR] the installed engine failed the smoke test, so the install stays on harness.py
        python "%INST%\harness.py" --engine python
        exit /b 1
    )
)
copy /Y "%~dp0..\harness_launcher.py" "%INST%\harness.py" >nul || exit /b 1
echo [engine] launcher installed: %INST%\harness.py
python "%INST%\harness.py" --engine %WANT%
