# /llm_harness/tests/trust_sandbox_default_test.py
"""Trust sandbox default test: --trust <session> starts the sandbox image that fits the project when Docker answers; --no-sandbox, LLM_SKIP_DOCKER=1 and a project on a network drive keep it off; Docker down or a default container that does not start leave trust on without one; an explicit --sandbox that does not start still refuses. Imports the given harness and fakes Docker."""
import contextlib, importlib.util, io, json, os, sys, tempfile, time

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-sbdef-home-")
for _k in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID"):
    os.environ.pop(_k, None)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1200:].replace("\n", "\n    "))


def main():
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        h = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(h)
    except (ImportError, FileNotFoundError):
        print("SKIP trust sandbox default (in-process; the Rust test suite_ports_sandbox::trust_sandbox_default has these checks)")
        sys.exit(0)
    tw = tempfile.mkdtemp(prefix="harness-sbdef-")
    with open(os.path.join(tw, "app.py"), "w", encoding="utf-8") as f:
        f.write("print(1)\n")
    fake_pf = tempfile.mkdtemp(prefix="harness-sbdef-pf-")
    bin_dir = os.path.join(fake_pf, "Docker", "Docker", "resources", "bin")
    os.makedirs(bin_dir)
    open(os.path.join(bin_dir, "docker.exe"), "w").close()
    check("Docker Desktop's own folder is found under Program Files, and only there", h.docker_bin_dir({"ProgramFiles": fake_pf}) == bin_dir and h.docker_bin_dir({"ProgramFiles": tw}) is None, h.docker_bin_dir({"ProgramFiles": fake_pf}))
    if os.name == "nt":
        saved_which, saved_bin, saved_path = h.shutil.which, h.docker_bin_dir, os.environ.get("PATH", "")
        try:
            h.shutil.which = lambda *a, **k: None
            h.docker_bin_dir = lambda env=None: bin_dir
            check("a terminal opened before Docker's install still finds docker and puts its folder on PATH", h.docker_installed() and os.environ["PATH"].startswith(bin_dir + os.pathsep), os.environ["PATH"][:200])
        finally:
            h.shutil.which, h.docker_bin_dir = saved_which, saved_bin
            os.environ["PATH"] = saved_path
    calls, state = {"up": 0, "start": []}, {"up": True, "err": None}

    def fake_up(wait):
        calls["up"] += 1
        return (True, "") if state["up"] else (False, "docker did not answer")

    def fake_start(image):
        calls["start"].append(image)
        return state["err"]

    h.docker_installed = lambda: True
    h.docker_up = fake_up
    h.sandbox_start = fake_start
    h.sandbox_stop = lambda: None
    h.sandbox_name = lambda: "sb-test"
    h.checkpoint_start = lambda *a: (None, None)
    h.trust_git_setup = lambda: None
    saved_argv, saved_skip, here = sys.argv, os.environ.get("LLM_SKIP_DOCKER"), os.getcwd()

    def trust(*a, skip=False):
        calls["up"], calls["start"] = 0, []
        os.environ.pop("LLM_SKIP_DOCKER", None)
        if skip:
            os.environ["LLM_SKIP_DOCKER"] = "1"
        sys.argv = [HARNESS, "--workspace", tw, "--trust"] + list(a)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            h.trust_cli()
        rec = (h.load_json(h.trust_path(), {}) or {}).get(h.trust_key()) or {}
        return out.getvalue(), rec

    try:
        os.chdir(tw)
        h.enter_workspace(tw)
        os.makedirs(os.path.dirname(h.sessions_path()), exist_ok=True)
        with open(h.sessions_path(), "w", encoding="utf-8") as f:
            json.dump({"alpha": {"host_session_id": "h1", "host": "claude-code", "aim": "test", "last_active": time.time()}}, f)
        check("loose .py files get the python image", h.sandbox_hint(tw) == ("python:3.12", None), h.sandbox_hint(tw))
        out, rec = trust("alpha")
        check("Docker up: trust starts the fitting sandbox by default", calls["start"] == ["python:3.12"] and (rec.get("sandbox") or {}).get("image") == "python:3.12" and rec.get("session") == "alpha", out)
        os.environ["LLM_HARNESS_DESK_NETWORK"] = "1"
        try:
            out, rec = trust("alpha")
        finally:
            os.environ.pop("LLM_HARNESS_DESK_NETWORK", None)
        check("a project on a network drive: Docker is not touched and trust goes on without a sandbox", calls["up"] == 0 and calls["start"] == [] and rec.get("sandbox") is None and rec.get("session") == "alpha" and "network drive" in out and out.count("[NO SANDBOX]") == 1, out)
        out, rec = trust("alpha", "--no-sandbox")
        check("--no-sandbox: no Docker check and no sandbox", calls["up"] == 0 and calls["start"] == [] and rec.get("sandbox") is None and rec.get("session") == "alpha", out)
        out, rec = trust("alpha", skip=True)
        check("LLM_SKIP_DOCKER=1: no Docker check and no sandbox", calls["up"] == 0 and calls["start"] == [] and rec.get("sandbox") is None, out)
        state["up"] = False
        out, rec = trust("alpha")
        check("Docker down: trust goes on without a sandbox and says so", calls["start"] == [] and rec.get("session") == "alpha" and rec.get("sandbox") is None and "[NO SANDBOX]" in out and out.count("[NO SANDBOX]") == 1, out)
        state["up"], state["err"] = True, "the image could not be pulled"
        out, rec = trust("alpha")
        check("a default sandbox that does not start leaves trust on without one", calls["start"] == ["python:3.12"] and rec.get("session") == "alpha" and rec.get("sandbox") is None and "did not start" in out and out.count("[NO SANDBOX]") == 1, out)
        out, rec = trust("alpha", "--sandbox", "node:22")
        check("an explicit --sandbox that does not start still refuses", calls["start"] == ["node:22"] and "[REFUSED]" in out and "Trust was not switched on" in out, out)
        state["err"] = None
        out, rec = trust("alpha", "--sandbox", "node:22")
        check("an explicit --sandbox picks that image", calls["start"] == ["node:22"] and (rec.get("sandbox") or {}).get("image") == "node:22", out)
    finally:
        os.chdir(here)
        sys.argv = saved_argv
        os.environ.pop("LLM_SKIP_DOCKER", None)
        if saved_skip is not None:
            os.environ["LLM_SKIP_DOCKER"] = saved_skip
    print("RESULT: %d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
