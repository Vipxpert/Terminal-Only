# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_retry_quoting_test.py
r"""Desk retry and quoting test: a failed ssh run is offered the instant retry only when it failed like a missed password or a dropped connection, not when its remote command failed; and a run that Windows PowerShell would mangle (\$ inside double quotes) is named."""
import importlib.util
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="drq-home-")
try:
    spec = importlib.util.spec_from_file_location("hh_drq", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP desk retry quoting (in-process; the Rust test suite_ports_desk::desk_retry_quoting has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


item = {"script": "@RUN_BLOCK\nssh -t pi@10.0.0.2 \"make\"\n@END_RUN_BLOCK"}
check("the test item counts as a console run", any(h.desk_needs_console(l) for l in item["script"].splitlines()))
# Comment (decision): commit 2672e06701 added 'Connection closed by' to DESK_RETRY_RE so logins closed by sshd get the retry; OpenSSH -t prints 'Connection to <host> closed.' after a remote command exits with its own failure
check("the remote command's own failure gets no retry", not h.desk_retry_fits(item, ["Connection to 10.0.0.2 closed.", "[exit 1 | 420.4s]", "-> exited with code 1"]))
check("a login the server closed gets the retry", h.desk_retry_fits(item, ["Connection closed by 10.0.0.2 port 22", "[exit 255 | 120.0s]"]))
check("ssh's own exit 255 gets the retry", h.desk_retry_fits(item, ["[exit 255 | 2.2s]", "-> exited with code 255"]))
check("a rejected password gets the retry", h.desk_retry_fits(item, ["pi@10.0.0.2: Permission denied (publickey,password).", "[exit 255 | 30s]"]))
check("a wrong sudo password gets the retry", h.desk_retry_fits(item, ["Sorry, try again.", "[exit 1 | 40s]"]))
check("a refusal never gets it", not h.desk_retry_fits(item, ["[REFUSED] nope", "[exit 255 | 0s]"]))
bad = 'ssh -t pi@h "cd x && for f in *.so; do [ -f ../bin/\\$(basename \\$f) ] && cp \\$f ../bin/; done"'
check("bash escaping inside double quotes is named", h.ps_quote_problem(bad) is not None)
check("single quotes are left alone", h.ps_quote_problem("ssh pi@h 'echo \\$HOME'") is None)
check("a plain command is left alone", h.ps_quote_problem('ssh pi@h "make && echo done"') is None)
print("desk retry and quoting: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
