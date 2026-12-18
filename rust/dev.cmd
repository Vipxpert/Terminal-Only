:: # /llm_harness/rust/dev.cmd
@echo off
setlocal
set "ROOT=%~dp0.."
set "ACTION=%~1"
if "%ACTION%"=="" set "ACTION=test"

if /I "%ACTION%"=="test" (
    where cargo >nul 2>&1 && (
        cargo test --manifest-path "%ROOT%\rust\Cargo.toml"
        exit /b %errorlevel%
    )
    docker run --rm -v "%ROOT%:/work" -v llm-harness-cargo-registry:/usr/local/cargo/registry -v llm-harness-cargo-target:/tmp/cargo-target llm-harness-rust-dev cargo test --manifest-path rust/Cargo.toml --target-dir /tmp/cargo-target
    exit /b %errorlevel%
)
if /I "%ACTION%"=="build" (
    call "%~dp0build.cmd" --no-pause
    exit /b %errorlevel%
)
if /I "%ACTION%"=="build-linux" (
    docker run --rm -v "%ROOT%:/work" -v llm-harness-cargo-registry:/usr/local/cargo/registry -v llm-harness-cargo-target:/tmp/cargo-target llm-harness-rust-dev sh -c "cargo build --release --manifest-path rust/Cargo.toml --target-dir /tmp/cargo-target && mkdir -p rust/dist/linux-x86_64 && cp /tmp/cargo-target/release/llm_harness rust/dist/linux-x86_64/llm_harness && strip rust/dist/linux-x86_64/llm_harness"
    exit /b %errorlevel%
)
echo Usage: rust\dev.cmd [test ^| build ^| build-linux]
exit /b 2
