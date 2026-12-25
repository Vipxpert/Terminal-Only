:: # /llm_harness/rust/build.cmd
@echo off
setlocal
set "ROOT=%~dp0.."
set "NO_PAUSE="
if /I "%~1"=="--no-pause" set "NO_PAUSE=1"
if /I "%~2"=="--no-pause" set "NO_PAUSE=1"
:: Comment (decision): --engine-only builds and installs llm_harness_engine.exe alone, so trying the Rust engine never replaces the llm_harness.exe that run.cmd --ui uses
set "ENGINE_ONLY="
if /I "%~1"=="--engine-only" set "ENGINE_ONLY=1"
if /I "%~2"=="--engine-only" set "ENGINE_ONLY=1"
set "CARGO_PKG="
if defined ENGINE_ONLY set "CARGO_PKG=-p harness-core --bin llm_harness_engine"

:: Comment (decision): the owner's install scrolled hundreds of lines of compiler warnings past instead of the step it was on (2026-12-22); warnings are for the developer's own cargo runs, and errors still print here
set "RUSTFLAGS=%RUSTFLAGS% -Awarnings"

set "DEST=%USERPROFILE%\.llm_harness\bin"
if not exist "%DEST%" mkdir "%DEST%"

where cargo >nul 2>&1
if not errorlevel 1 (
    echo Building llm_harness ^(release, native Windows cargo^)...
    cargo build --release --manifest-path "%ROOT%\rust\Cargo.toml" %CARGO_PKG%
    if errorlevel 1 (
        echo [ERROR] cargo build failed with exit code %errorlevel%.
        if not defined NO_PAUSE pause
        exit /b %errorlevel%
    )
    if not defined ENGINE_ONLY (
        call :cli_aside
        copy /Y "%ROOT%\rust\target\release\llm_harness.exe" "%DEST%\llm_harness.exe" >nul
    )
    if errorlevel 1 goto :done
    call :engine_aside
    copy /Y "%ROOT%\rust\target\release\llm_harness_engine.exe" "%DEST%\llm_harness_engine.exe" >nul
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
:: Comment (decision): every checkout is mounted at /work, so a build folder shared between checkouts (the old llm-harness-cargo-target volume) let cargo take another checkout's newer binary as up to date; a main-branch placeholder engine was installed that way on 2026-12-21 and stopped every chat, so each checkout builds in its own rust\target\docker-windows
:: Comment (decision): building on the Windows bind mount (rust\target\docker-windows) took ~10-12m on Docker Desktop (2026-12-25); a per-checkout named Linux volume keeps checkouts isolated while compiling/linking at native Linux speed
for %%I in ("%ROOT%") do set "CHECKOUT_SLUG=%%~nxI"
set "CHECKOUT_SLUG=%CHECKOUT_SLUG: =-%"
if "%CHECKOUT_SLUG%"=="" set "CHECKOUT_SLUG=default"
set "TARGET_VOL=llm-harness-target-%CHECKOUT_SLUG%"
docker image inspect llm-harness-rust-dev >nul 2>&1
if errorlevel 1 (
    docker build -t llm-harness-rust-dev -f "%ROOT%\rust\Dockerfile.dev" "%ROOT%\rust"
    if errorlevel 1 (
        echo [ERROR] docker build of llm-harness-rust-dev failed.
        if not defined NO_PAUSE pause
        exit /b 1
    )
)
docker run --rm -e RUSTFLAGS -v "%ROOT%:/work" -v llm-harness-cargo-registry:/usr/local/cargo/registry -v "%TARGET_VOL%:/cargo-target" llm-harness-rust-dev sh -c "cargo build --release --manifest-path rust/Cargo.toml --target x86_64-pc-windows-gnu --target-dir /cargo-target %CARGO_PKG% && mkdir -p rust/dist/windows-x86_64 && for f in llm_harness.exe llm_harness_engine.exe; do if [ -f /cargo-target/x86_64-pc-windows-gnu/release/$f ]; then cp /cargo-target/x86_64-pc-windows-gnu/release/$f rust/dist/windows-x86_64/$f && x86_64-w64-mingw32-strip rust/dist/windows-x86_64/$f; fi; done"
if errorlevel 1 (
    echo [ERROR] Docker cross-compile failed with exit code %errorlevel%.
    if not defined NO_PAUSE pause
    exit /b 1
)
if not defined ENGINE_ONLY (
    call :cli_aside
    copy /Y "%ROOT%\rust\dist\windows-x86_64\llm_harness.exe" "%DEST%\llm_harness.exe" >nul
)
if errorlevel 1 goto :done
call :engine_aside
copy /Y "%ROOT%\rust\dist\windows-x86_64\llm_harness_engine.exe" "%DEST%\llm_harness_engine.exe" >nul

:done
if errorlevel 1 (
    echo [ERROR] Failed to copy llm_harness.exe to %DEST%.
    if not defined NO_PAUSE pause
    exit /b 1
)

echo.
"%DEST%\llm_harness_engine.exe" --install-step record "%ROOT%"
if defined ENGINE_ONLY (echo Installed the Rust engine: %DEST%\llm_harness_engine.exe) else echo Installed native Rust binary: %DEST%\llm_harness.exe
echo Launch Web UI with: "%DEST%\llm_harness.exe" --ui
if not defined NO_PAUSE pause
exit /b 0

:: Comment (workaround): Windows refuses to overwrite a running .exe but lets it be renamed, and the harness script that asked for this build is itself running the engine; so the old engine moves aside, and copies left from earlier builds are removed once nothing runs them
:cli_aside
del /q "%DEST%\llm_harness.*.old.exe" >nul 2>&1
if exist "%DEST%\llm_harness.exe" move /Y "%DEST%\llm_harness.exe" "%DEST%\llm_harness.%RANDOM%.old.exe" >nul
exit /b 0

:engine_aside
del /q "%DEST%\llm_harness_engine.*.old.exe" >nul 2>&1
if exist "%DEST%\llm_harness_engine.exe" move /Y "%DEST%\llm_harness_engine.exe" "%DEST%\llm_harness_engine.%RANDOM%.old.exe" >nul
exit /b 0
