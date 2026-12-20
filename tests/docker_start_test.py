# /llm_harness/tests/docker_start_test.py
"""Docker start test: Docker Desktop's program is found three folders above docker.exe or under Program Files; when Docker does not answer, docker_up launches Docker Desktop and waits until it answers, and without an installed Docker Desktop it reports at once; switching trust on with Docker down says what to do. Setup's ensure_docker installs Docker Desktop when docker is missing (winget on Windows, Homebrew on macOS) and starts it when it does not answer, and LLM_SKIP_DOCKER=1 skips it, while the installed harness's own setup call does not. Docker itself is faked; the real launch is for the user to see on Windows. Imports the given harness."""
import importlib.util, os, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:1500])


def touch(path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w").close()
    return path


def main():
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        h = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(h)
    except (ImportError, FileNotFoundError):
        print("SKIP docker start (in-process; the Rust test suite_ports_sandbox::docker_start has these checks)")
        sys.exit(0)
    root = tempfile.mkdtemp(prefix="harness-docker-")
    app = touch(os.path.join(root, "Docker", "Docker", "Docker Desktop.exe"))
    cli = touch(os.path.join(root, "Docker", "Docker", "resources", "bin", "docker.exe"))
    check("Docker Desktop is found three folders above docker.exe", h.docker_desktop_exe(lambda n: cli, {}) == app, h.docker_desktop_exe(lambda n: cli, {}))
    check("else under Program Files", h.docker_desktop_exe(lambda n: None, {"ProgramFiles": root}) == app)
    check("and None when it is not installed", h.docker_desktop_exe(lambda n: None, {}) is None)
    answers = [(1, "error during connect"), (1, "starting"), (0, "27.0")]
    launched = []
    real = (h.docker_run, h.docker_desktop_launch, h.time.sleep, h.docker_installed, h.docker_up, h.shutil.which, h.subprocess.run)
    saved_env = {k: os.environ.pop(k, None) for k in ("LLM_SKIP_DOCKER", "LLM_HARNESS_INSTALLING", "LLM_HARNESS_HOME")}
    os.environ["LLM_HARNESS_HOME"] = root
    h.setup_interactive = lambda: True
    h.docker_disk_free = lambda: 100 * 2**30
    try:
        h.docker_run = lambda args, timeout=60: answers.pop(0) if answers else (0, "27.0")
        h.docker_desktop_launch = lambda: launched.append(1) or True
        h.time.sleep = lambda s: None
        up, why = h.docker_up(30)
        check("Docker down: Docker Desktop is launched and waited for until it answers", up and launched and not answers, (up, why, launched, answers))
        h.docker_installed = lambda: True
        h.docker_run = lambda args, timeout=60: (1, "error during connect")
        h.docker_desktop_launch = lambda: False
        up, why = h.docker_up(30)
        check("without an installed Docker Desktop it reports at once", not up and "error during connect" in why, why)
        err = h.sandbox_start("python:3.12")
        check("switching trust on with Docker down says what to do", err and "start Docker Desktop" in err, err)
        h.docker_installed = lambda: False
        err = h.sandbox_start("python:3.12")
        check("switching trust on without Docker says it is not installed", err and "Docker is not installed" in err, err)
        h.docker_installed = lambda: True
        h.docker_up = lambda wait: (True, "")
        check("setup: Docker installed and running needs nothing", h.ensure_docker() is None)
        waits = []
        h.docker_up = lambda wait: waits.append(wait) or (False, "did not come up")
        w = h.ensure_docker()
        check("setup: Docker installed but stopped is started and waited for, else a warning says how", waits and waits[0] > 0 and w and "not running" in w and "did not come up" in w, (waits, w))
        waits[:] = []
        os.environ["LLM_SKIP_DOCKER"] = "1"
        check("setup: LLM_SKIP_DOCKER=1 skips Docker", h.ensure_docker() is None and not waits, waits)
        del os.environ["LLM_SKIP_DOCKER"]
        os.environ["LLM_HARNESS_INSTALLING"] = "1"
        h.ensure_docker()
        check("setup: the installed harness's own setup call (how run.cmd runs on an installed machine) still starts Docker", waits, waits)
        del os.environ["LLM_HARNESS_INSTALLING"]
        state, ran = {"installed": False}, []
        h.docker_installed = lambda: state["installed"]
        h.docker_up = lambda wait: (True, "")
        h.shutil.which = lambda n: None
        w = h.ensure_docker()
        check("setup: no Docker and no installer gives a warning that says how", w and "Docker is not installed" in w and not ran, w)
        if os.name == "nt" or sys.platform == "darwin":
            tool = "winget" if os.name == "nt" else "brew"
            h.shutil.which = lambda n: ("/fake/" + n) if n == tool else None
            h.subprocess.run = lambda cmd, *a, **k: ran.append(cmd) or type("P", (), {"returncode": 8})()
            h.setup_interactive = lambda: False
            w = h.ensure_docker()
            check("setup: with no one at the terminal (--install-only, a chat's install) Docker is left alone", w is None and not ran, (w, ran))
            h.setup_interactive = lambda: True
            if os.name == "nt":
                h.docker_disk_free = lambda: 1 * 2**30
                w = h.ensure_docker()
                check("setup: too little disk space is said before the download, which is skipped", w and "GB free" in w and not ran, (w, ran))
                h.docker_disk_free = lambda: 100 * 2**30
            w = h.ensure_docker()
            check("setup: a failed install says the installer's exit code", w and "exit code 8" in w and len(ran) == 1, (w, ran))
            h.input = lambda *a: "n"
            w = h.ensure_docker()
            check("setup: after a failed install the next run asks first, and a no leaves Docker alone", w and "last install failed" in w and len(ran) == 1, (w, ran))
            h.input = lambda *a: "y"
            h.ensure_docker()
            check("setup: and a yes tries the install again", len(ran) == 2, ran)
            os.remove(os.path.join(root, "docker_install_failed.json"))
            del ran[:]
            h.subprocess.run = lambda cmd, *a, **k: ran.append(cmd) or state.update(installed=True) or type("P", (), {"returncode": 0})()
            left = touch(os.path.join(root, "WinGet", "Docker.DockerDesktop.4.101.0", "installer.exe"))
            old_temp = os.environ.get("TEMP")
            os.environ["TEMP"] = root
            out, n_waits = __import__("io").StringIO(), len(waits)
            with __import__("contextlib").redirect_stdout(out):
                w = h.ensure_docker()
            os.environ["TEMP"] = old_temp or ""
            if os.name == "nt":
                check("setup: winget's downloaded Docker installer is deleted afterwards", not os.path.exists(os.path.dirname(left)), left)
                check("setup: on Windows it says first to close the installer's restart offer, then asks for the restart and does not start Docker before it", "choose Close" in out.getvalue() and "RESTART NEEDED" in out.getvalue() and len(waits) == n_waits, (out.getvalue(), waits))
            check("setup: missing Docker is installed with %s (and started where no restart is needed)" % tool, w is None and ran and ran[0][0] == tool and ("Docker.DockerDesktop" in ran[0] or "docker" in ran[0]), (w, ran))
            if os.name == "nt":
                check("setup: winget opens Docker's own setup window, never a silent install", "--interactive" in ran[0] and "--silent" not in ran[0], ran)
    finally:
        h.docker_run, h.docker_desktop_launch, h.time.sleep, h.docker_installed, h.docker_up, h.shutil.which, h.subprocess.run = real
        for k, v in saved_env.items():
            os.environ.pop(k, None)
            if v is not None:
                os.environ[k] = v
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
