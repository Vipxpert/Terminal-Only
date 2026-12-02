:: # /llm_harness/llm-harness.cmd
@echo off
title llm_harness
python "%~dp0harness.py" --menu %*
echo %cmdcmdline% | find /i "/c" >nul && pause
