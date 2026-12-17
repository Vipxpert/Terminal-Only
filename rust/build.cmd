:: # /llm_harness/rust/build.cmd
@echo off
setlocal
set "ROOT=%~dp0.."
cargo build --release --manifest-path "%ROOT%\rust\Cargo.toml"
if errorlevel 1 exit /b %errorlevel%
set "DEST=%USERPROFILE%\.llm_harness\bin"
if not exist "%DEST%" mkdir "%DEST%"
copy /Y "%ROOT%\rust\target\release\llm_harness.exe" "%DEST%\llm_harness.exe" >nul
echo Installed native Rust binary: %DEST%\llm_harness.exe
