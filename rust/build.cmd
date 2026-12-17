:: # /llm_harness/rust/build.cmd
@echo off
setlocal
set "ROOT=%~dp0.."
set "NO_PAUSE="
if /I "%~1"=="--no-pause" set "NO_PAUSE=1"

where cargo >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Rust toolchain ^(cargo^) was not found on PATH.
    echo Install Rust on Windows from https://rustup.rs  or run:  winget install Rustlang.Rustup
    echo Then open a new terminal and run rust\build.cmd again.
    if not defined NO_PAUSE pause
    exit /b 1
)

echo Building llm_harness ^(release^)...
cargo build --release --manifest-path "%ROOT%\rust\Cargo.toml"
if errorlevel 1 (
    echo [ERROR] cargo build failed with exit code %errorlevel%.
    if not defined NO_PAUSE pause
    exit /b %errorlevel%
)

set "DEST=%USERPROFILE%\.llm_harness\bin"
if not exist "%DEST%" mkdir "%DEST%"
copy /Y "%ROOT%\rust\target\release\llm_harness.exe" "%DEST%\llm_harness.exe" >nul
if errorlevel 1 (
    echo [ERROR] Failed to copy llm_harness.exe to %DEST%.
    if not defined NO_PAUSE pause
    exit /b 1
)

echo.
echo Installed native Rust binary: %DEST%\llm_harness.exe
echo Launch Web UI with: "%DEST%\llm_harness.exe" --ui
if not defined NO_PAUSE pause
