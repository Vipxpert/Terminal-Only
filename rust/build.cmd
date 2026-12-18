:: # /llm_harness/rust/build.cmd
@echo off
setlocal
set "ROOT=%~dp0.."
set "NO_PAUSE="
if /I "%~1"=="--no-pause" set "NO_PAUSE=1"

set "DEST=%USERPROFILE%\.llm_harness\bin"
if not exist "%DEST%" mkdir "%DEST%"

where cargo >nul 2>&1
if not errorlevel 1 (
    echo Building llm_harness ^(release, native Windows cargo^)...
    cargo build --release --manifest-path "%ROOT%\rust\Cargo.toml"
    if errorlevel 1 (
        echo [ERROR] cargo build failed with exit code %errorlevel%.
        if not defined NO_PAUSE pause
        exit /b %errorlevel%
    )
    copy /Y "%ROOT%\rust\target\release\llm_harness.exe" "%DEST%\llm_harness.exe" >nul
    goto :done
)

where docker >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Neither cargo nor docker was found on PATH.
    echo Install Rust from https://rustup.rs  ^(or start Docker Desktop^), then re-run rust\build.cmd.
    if not defined NO_PAUSE pause
    exit /b 1
)

echo cargo not found on Windows PATH -- falling back to cached Docker cross-compile ^(x86_64-pc-windows-gnu^)...
docker image inspect llm-harness-rust-dev >nul 2>&1
if errorlevel 1 (
    docker build -t llm-harness-rust-dev -f "%ROOT%\rust\Dockerfile.dev" "%ROOT%\rust"
    if errorlevel 1 (
        echo [ERROR] docker build of llm-harness-rust-dev failed.
        if not defined NO_PAUSE pause
        exit /b 1
    )
)
docker run --rm -v "%ROOT%:/work" -v llm-harness-cargo-registry:/usr/local/cargo/registry -v llm-harness-cargo-target:/tmp/cargo-target llm-harness-rust-dev sh -c "cargo build --release --manifest-path rust/Cargo.toml --target x86_64-pc-windows-gnu --target-dir /tmp/cargo-target && mkdir -p rust/dist/windows-x86_64 && cp /tmp/cargo-target/x86_64-pc-windows-gnu/release/llm_harness.exe rust/dist/windows-x86_64/llm_harness.exe && x86_64-w64-mingw32-strip rust/dist/windows-x86_64/llm_harness.exe"
if errorlevel 1 (
    echo [ERROR] Docker cross-compile failed with exit code %errorlevel%.
    if not defined NO_PAUSE pause
    exit /b 1
)
copy /Y "%ROOT%\rust\dist\windows-x86_64\llm_harness.exe" "%DEST%\llm_harness.exe" >nul

:done
if errorlevel 1 (
    echo [ERROR] Failed to copy llm_harness.exe to %DEST%.
    if not defined NO_PAUSE pause
    exit /b 1
)

echo.
echo Installed native Rust binary: %DEST%\llm_harness.exe
echo Launch Web UI with: "%DEST%\llm_harness.exe" --ui
if not defined NO_PAUSE pause
