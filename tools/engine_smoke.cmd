:: # /llm_harness.swarm-readme-intro-integrate/tools/engine_smoke.cmd
:: Runs the installed Rust engine (%USERPROFILE%\.llm_harness\bin\llm_harness_engine.exe) once on Windows against a throwaway folder: a session, a scope, a new file, a @RUN and a listing, so a Windows build is tried before any chat is switched to it.
@echo off
setlocal
set "ENGINE=%USERPROFILE%\.llm_harness\bin\llm_harness_engine.exe"
if not exist "%ENGINE%" (
    echo [ERROR] no engine at %ENGINE%: build it with rust\build.cmd --engine-only
    exit /b 1
)
set "WS=%TEMP%\llm-engine-smoke-%RANDOM%"
mkdir "%WS%"
set "LLM_HARNESS_HOME=%WS%\home"
set "LLM_HARNESS_SELF=%USERPROFILE%\.llm_harness\harness.py"
set "LLM_HARNESS_FETCH=off"
set "LLM_HARNESS_NO_COPY=1"
set "LLM_HARNESS_NO_PROMPT=1"
set "LLM_HARNESS_AGENT="
set "CLAUDE_CODE_SESSION_ID="
(
echo @SCRIPT [CRP: engine smoke]
echo @WORKSPACE %WS%
echo @SESSION smoke ^| Windows engine smoke test
echo @SCOPE smoke ^| a.txt
echo @NEW_FILE /a.txt
echo hello from the Rust engine
echo @END_NEW_FILE
echo @RUN cmd.exe /c type a.txt
echo @LIST_DIR /
) > "%WS%\script.txt"
"%ENGINE%" < "%WS%\script.txt"
echo [smoke] engine exit code %errorlevel%
set "SMOKE_OK="
if exist "%WS%\a.txt" (echo [smoke] a.txt was written:& type "%WS%\a.txt" & set "SMOKE_OK=1") else echo [smoke] FAIL: a.txt was not written
rmdir /s /q "%WS%"
if not defined SMOKE_OK exit /b 1
exit /b 0
