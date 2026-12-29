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
        call :swap_exe "%ROOT%\rust\target\release\llm_harness.exe" llm_harness
    )
    if errorlevel 1 goto :done
    call :swap_exe "%ROOT%\rust\target\release\llm_harness_engine.exe" llm_harness_engine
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
:: Comment (decision): cargo read every source over the Windows bind mount, whose files answer in 1 ms or in over 1 s, so an install took 10 to 15 minutes while the same build from the container's own disk took 65 s from nothing (2026-12-28); the sources now go in as one stream that Windows reads, unpacked at /work so the cached build still fits. Without tar.exe, or when the stream fails, the bind mount is used as before; exit 101 is cargo's own compile error, which a second try would only repeat
for %%I in ("%ROOT%") do set "ROOT_ABS=%%~fI"
set "OUT_DIR=%ROOT_ABS%\rust\dist\windows-x86_64"
set "WIN_TAR=%SystemRoot%\System32\tar.exe"
if not exist "%WIN_TAR%" goto :mounted_build
if not exist "%OUT_DIR%" mkdir "%OUT_DIR%"
echo [%TIME%] sending the sources to Docker and compiling
if defined LLM_HARNESS_STEPS >>"%LLM_HARNESS_STEPS%" echo [%TIME%] sending the sources to Docker and compiling
"%WIN_TAR%" -C "%ROOT_ABS%" --exclude=./.git --exclude=./rust/target --exclude=./rust/dist --exclude=./.terminal-only -cf - . | docker run --rm -i -e RUSTFLAGS -v llm-harness-cargo-registry:/usr/local/cargo/registry -v "%TARGET_VOL%:/cargo-target" -v "%OUT_DIR%:/out" llm-harness-rust-dev sh -c "echo in Docker, UTC $(date +%%T): container started > /out/steps.txt && mkdir -p /work && cd /work && tar -xf - --no-same-owner --warning=no-unknown-keyword && echo in Docker, UTC $(date +%%T): sources are in >> /out/steps.txt && cargo build --release --manifest-path rust/Cargo.toml --target x86_64-pc-windows-gnu --target-dir /cargo-target %CARGO_PKG% && echo in Docker, UTC $(date +%%T): compiled >> /out/steps.txt && for f in llm_harness.exe llm_harness_engine.exe; do if [ -f /cargo-target/x86_64-pc-windows-gnu/release/$f ]; then x86_64-w64-mingw32-strip -o /tmp/$f /cargo-target/x86_64-pc-windows-gnu/release/$f && cp /tmp/$f /out/$f || exit 1; fi; done && echo in Docker, UTC $(date +%%T): programs written >> /out/steps.txt"
:: Comment (constraint): set and a failed redirection both change the exit code, so the build's own is kept aside and put back for the check at :docker_built
set "BUILD_RC=%errorlevel%"
:: Comment (decision): this step took 421 s of a 429 s install while the compile alone takes 65 s (2026-12-28), so the container notes when it started, had the sources and had compiled
if defined LLM_HARNESS_STEPS if exist "%OUT_DIR%\steps.txt" type "%OUT_DIR%\steps.txt" >>"%LLM_HARNESS_STEPS%"
if exist "%OUT_DIR%\steps.txt" del /q "%OUT_DIR%\steps.txt"
echo [%TIME%] the build ended with exit code %BUILD_RC%
if defined LLM_HARNESS_STEPS >>"%LLM_HARNESS_STEPS%" echo [%TIME%] the build ended with exit code %BUILD_RC%
cmd /d /c exit %BUILD_RC%
if %BUILD_RC%==0 goto :docker_built
if %BUILD_RC%==101 goto :docker_built
echo Sending the sources to Docker as a stream failed; building from the mounted folder instead ^(slower^)...
:mounted_build
docker run --rm -e RUSTFLAGS -v "%ROOT%:/work" -v llm-harness-cargo-registry:/usr/local/cargo/registry -v "%TARGET_VOL%:/cargo-target" llm-harness-rust-dev sh -c "cargo build --release --manifest-path rust/Cargo.toml --target x86_64-pc-windows-gnu --target-dir /cargo-target %CARGO_PKG% && mkdir -p rust/dist/windows-x86_64 && for f in llm_harness.exe llm_harness_engine.exe; do if [ -f /cargo-target/x86_64-pc-windows-gnu/release/$f ]; then cp /cargo-target/x86_64-pc-windows-gnu/release/$f rust/dist/windows-x86_64/$f && x86_64-w64-mingw32-strip rust/dist/windows-x86_64/$f; fi; done"
:docker_built
if errorlevel 1 (
    echo [ERROR] Docker cross-compile failed with exit code %errorlevel%.
    if not defined NO_PAUSE pause
    exit /b 1
)
if not defined ENGINE_ONLY (
    call :swap_exe "%ROOT%\rust\dist\windows-x86_64\llm_harness.exe" llm_harness
)
if errorlevel 1 goto :done
call :swap_exe "%ROOT%\rust\dist\windows-x86_64\llm_harness_engine.exe" llm_harness_engine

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

:: Comment (workaround): Windows refuses to overwrite a running .exe but lets it be renamed, and direct hooks start llm_harness.exe on every prompt and tool call; copy the new exe beside the old one first, then move the old one aside and rename the staged copy into place so the gap without an exe is a single rename instead of a file copy
:swap_exe
set "STAGE=%DEST%\%~2.%RANDOM%.new.exe"
set "ASIDE=%DEST%\%~2.%RANDOM%.old.exe"
del /q "%DEST%\%~2.*.new.exe" "%DEST%\%~2.*.old.exe" >nul 2>&1
copy /Y "%~1" "%STAGE%" >nul || goto :swap_failed
if not exist "%DEST%\%~2.exe" goto :swap_in
move /Y "%DEST%\%~2.exe" "%ASIDE%" >nul || goto :swap_failed
:swap_in
move /Y "%STAGE%" "%DEST%\%~2.exe" >nul && exit /b 0
:: Comment (invariant): the hooks block every prompt and tool call while this program is missing, so a failed swap puts the old one back
:swap_failed
if not exist "%DEST%\%~2.exe" if exist "%ASIDE%" move /Y "%ASIDE%" "%DEST%\%~2.exe" >nul
del /q "%STAGE%" >nul 2>&1
exit /b 1
