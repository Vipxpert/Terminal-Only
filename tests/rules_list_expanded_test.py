# /llm_harness/tests/rules_list_expanded_test.py
"""Tests that @RULES agrees with expanded_rules() for harness-expanded rules (e.g. R-output-limit in Claude Code)."""
import io
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import shutil
import sys
import tempfile
from contextlib import redirect_stdout

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh


def run():
    tmp = tempfile.mkdtemp(prefix="rules_exp_")
    ws = os.path.join(tmp, "ws")
    os.makedirs(os.path.join(ws, MEMORY_DIR), exist_ok=True)
    old_cwd = os.getcwd()
    old_env = dict(os.environ)
    try:
        os.environ["LLM_HARNESS_HOME"] = os.path.join(tmp, "home")
        os.environ["LLM_HARNESS_AGENT"] = "claude-code"
        os.environ["LLM_HARNESS_HOST_SESSION"] = "cc-1"
        os.chdir(ws)
        hh.enter_workspace(ws)
        hh.CURRENT_SESSION = "s1"
        hh.save_json(hh.sessions_path(), {"s1": {"host": "claude-code"}})

        buf = io.StringIO()
        with redirect_stdout(buf):
            hh.execute_rule_op({"action": "rules"})
        out = buf.getvalue()
        line = next((l for l in out.splitlines() if "[R-output-limit]" in l), "")
        assert line, "R-output-limit missing from @RULES output: %r" % (out,)
        assert "expanded by the harness:" in line and "not expanded" not in line, "wrong status: %r" % (line,)
        print("PASS @RULES reports R-output-limit as expanded by the harness in Claude Code")

        os.environ.pop("LLM_HARNESS_AGENT", None)
        hh.save_json(hh.sessions_path(), {"s1": {"host": "antigravity"}})
        buf = io.StringIO()
        with redirect_stdout(buf):
            hh.execute_rule_op({"action": "rules"})
        out2 = buf.getvalue()
        line2 = next((l for l in out2.splitlines() if "[R-output-limit]" in l), "")
        assert "not expanded" in line2, "should be not expanded outside Claude Code: %r" % (line2,)
        print("PASS @RULES reports R-output-limit as not expanded outside Claude Code")
        print("rules list expanded: 2/2 checks passed")
    finally:
        os.environ.clear()
        os.environ.update(old_env)
        os.chdir(old_cwd)
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    run()
