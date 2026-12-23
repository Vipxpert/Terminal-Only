# /llm_harness/tests/run_block_banner_test.py
"""Multi-line @RUN_BLOCK === RUN: ... === banner collapses to first non-empty line + (+N lines) instead of echoing the full script."""
import os
import re
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")

ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def main():
    def banner(*lines):
        """The text of the run's '=== RUN: ... ===' header for a manual chat's script."""
        ws_b = tempfile.mkdtemp(prefix="harness-run-banner-")
        text = "\n".join(["@WORKSPACE " + ws_b, "@SESSION banner-test | check run block banner"] + list(lines)) + "\n"
        got = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
        m = re.search(r"^=== RUN: (.*) ===$", got, re.M)
        return m.group(1) if m else got[-1200:]

    b_short = banner("@RUN echo short_cmd")
    check("short single-line command stays intact", b_short == "echo short_cmd", b_short)
    b_long = banner("@RUN echo " + ("x" * 150))
    check("long single-line command truncates at 120 chars", len(b_long) == 120 and b_long.endswith("..."), b_long)
    b_multi = banner("@RUN_BLOCK", "echo line_one", "echo SECRET_SECOND_LINE", "echo line_three", "@END_RUN_BLOCK")
    check("multi-line @RUN_BLOCK banner shows first line + (+2 lines) and omits body", b_multi == "echo line_one (+2 lines)" and "SECRET_SECOND_LINE" not in b_multi, b_multi)

    # End-to-end @RUN_BLOCK in a real harness run (manual chat mode)
    ws = tempfile.mkdtemp(prefix="harness-run-banner-")
    script = "\n".join([
        "@WORKSPACE " + ws,
        "@SESSION banner-test | check run block banner",
        "@RUN_BLOCK",
        "echo FIRST_CMD",
        "echo HIDDEN_SECOND_LINE_IN_HEADER",
        "@END_RUN_BLOCK",
    ]) + "\n"
    out = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    check("end-to-end @RUN_BLOCK prints collapsed === RUN: echo FIRST_CMD (+1 lines) ===",
          "=== RUN: echo FIRST_CMD (+1 lines) ===" in out and "HIDDEN_SECOND_LINE_IN_HEADER" in out, out[:1500])

    print("run block banner: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
