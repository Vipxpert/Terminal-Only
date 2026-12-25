# /llm_harness/tests/rules_list_expanded_test.py
"""Tests that @RULES agrees with expanded_rules() for harness-expanded rules (e.g. R-output-limit in Claude Code)."""
import os
import shutil
import subprocess
import sys
import tempfile
from harness_source import project_dir

MEMORY_DIR = project_dir()
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, "harness.py")
CMD = [sys.executable, HARNESS] if HARNESS.endswith(".py") else [HARNESS]


def run():
    tmp = tempfile.mkdtemp(prefix="rules_exp_")
    ws = os.path.join(tmp, "ws")
    home = os.path.join(tmp, "home")
    os.makedirs(os.path.join(ws, MEMORY_DIR), exist_ok=True)
    os.makedirs(home, exist_ok=True)
    base_env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    base_env["LLM_HARNESS_HOME"] = home
    base_env["LLM_HARNESS_NO_REAL_TABS"] = "1"
    try:
        env1 = dict(base_env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="cc-1")
        script1 = "@WORKSPACE %s\n@SESSION s1 | rules check\n@RULES\n" % ws
        out = subprocess.run(CMD, input=script1.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env1, timeout=120).stdout.decode("utf-8", "replace")
        line = next((l for l in out.splitlines() if "[R-output-limit]" in l), "")
        assert line, "R-output-limit missing from @RULES output: %r" % (out,)
        assert "expanded by the harness:" in line and "not expanded" not in line, "wrong status: %r" % (line,)
        print("PASS @RULES reports R-output-limit as expanded by the harness in Claude Code")

        env2 = dict(base_env, LLM_HARNESS_AGENT="antigravity", LLM_HARNESS_HOST_SESSION="ag-1")
        script2 = "@WORKSPACE %s\n@SESSION s2 | rules check\n@RULES\n" % ws
        out2 = subprocess.run(CMD, input=script2.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env2, timeout=120).stdout.decode("utf-8", "replace")
        line2 = next((l for l in out2.splitlines() if "[R-output-limit]" in l), "")
        assert "not expanded" in line2, "should be not expanded outside Claude Code: %r" % (line2,)
        print("PASS @RULES reports R-output-limit as not expanded outside Claude Code")
        print("rules list expanded: 2/2 checks passed")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    run()
