# /llm_harness/tests/docker_start_test.py
"""Docker start test: Docker Desktop's program is found three folders above docker.exe or under Program Files; when Docker does not answer, docker_up launches Docker Desktop and waits until it answers, and without an installed Docker Desktop it reports at once; switching trust on with Docker down says what to do. Docker itself is faked; the real launch is for the user to see on Windows. Imports the given harness."""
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
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
    root = tempfile.mkdtemp(prefix="harness-docker-")
    app = touch(os.path.join(root, "Docker", "Docker", "Docker Desktop.exe"))
    cli = touch(os.path.join(root, "Docker", "Docker", "resources", "bin", "docker.exe"))
    check("Docker Desktop is found three folders above docker.exe", h.docker_desktop_exe(lambda n: cli, {}) == app, h.docker_desktop_exe(lambda n: cli, {}))
    check("else under Program Files", h.docker_desktop_exe(lambda n: None, {"ProgramFiles": root}) == app)
    check("and None when it is not installed", h.docker_desktop_exe(lambda n: None, {}) is None)
    answers = [(1, "error during connect"), (1, "starting"), (0, "27.0")]
    launched = []
    real = (h.docker_run, h.docker_desktop_launch, h.time.sleep)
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
    finally:
        h.docker_run, h.docker_desktop_launch, h.time.sleep = real
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
