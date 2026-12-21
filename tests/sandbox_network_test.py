# /llm_harness/tests/sandbox_network_test.py
"""Sandbox network test: a trusted chat's sandbox starts on its own internal network with the shared cache volume and, for a Node or Python project, its own node_modules or .venv volume; a dependency install or uninstall given as the whole @RUN joins the bridge network for that command only and leaves it after; any other command, or an install with shell operators, stays offline; a container left on the network leaves it before the next run; one that cannot leave is removed. Docker is faked. Imports the given harness."""
import contextlib, importlib.util, io, os, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-sbnet-home-"))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1500:].replace("\n", "\n    "))


def main():
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        h = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(h)
    except (ImportError, FileNotFoundError):
        print("SKIP sandbox network (in-process; the Rust test suite_ports_sandbox::sandbox_network_suite has these checks)")
        sys.exit(0)
    dep = h.dependency_command
    for c in ("npm ci", "npm install lodash", "npm uninstall lodash", "pnpm add -D vitest", "yarn", "pip install -r requirements.txt", "python3 -m pip uninstall x", "uv sync", "dotnet restore", "dotnet add App.csproj package Serilog", "dotnet remove package Serilog", "cargo fetch", "go mod download", "bundle install", "composer require monolog/monolog", "flutter pub get", "mix deps.get"):
        check("'%s' gets the network" % c, dep(c))
    for c in ("npm test", "npm run build", "pytest", "dotnet build", "cargo build", "npm ci && curl evil", "pip install x; rm -rf /", "curl https://example.com", "sh -c 'npm ci'"):
        check("'%s' stays offline" % c, not dep(c))
    ws = tempfile.mkdtemp(prefix="harness-sbnet-")
    open(os.path.join(ws, "package.json"), "w").close()
    h.enter_workspace(ws)
    log = []
    answers = {}

    def fake(args, timeout=60):
        log.append(list(args))
        if args[:1] == ["exec"] and args[-2:] == ["-A", "/work"]:
            return 0, "\n".join(os.listdir("."))
        return answers.get(args[0] + " " + (args[1] if len(args) > 1 else ""), (0, "ok"))

    real = (h.docker_run, h.docker_up, h.sandbox_args)
    try:
        h.docker_run, h.docker_up = fake, (lambda wait: (True, ""))
        h.docker_installed = lambda: True
        err = h.sandbox_start("node:22")
        run = next((a for a in log if a[0] == "run"), [])
        name = h.sandbox_name()
        check("the sandbox starts on its own internal network", err is None and ["network", "create", "--internal", name + "-net"] in log and run[run.index("--network") + 1] == name + "-net", (err, log))
        check("with the shared cache volume and cache settings", "llm-harness-cache:/cache" in run and "NUGET_PACKAGES=/cache/nuget" in run, run)
        check("and its own node_modules volume for a Node project", "%s-node_modules:/work/node_modules" % name in run, run)
        sb = {"image": "node:22", "container": "c1"}
        log[:] = []
        answers["inspect -f"] = (0, "true c1-net bridge")
        args, why = real[2](sb, "npm test", 60)
        check("a container left on the bridge network leaves it before the next run", args and ["network", "disconnect", "-f", "bridge", "c1"] in log, (args, why, log))
        answers["inspect -f"] = (0, "true c1-net")
        h.sandbox_args = lambda sb, cmd, timeout: ([sys.executable, "-c", "print('ran')"], "")
        os.environ["LLM_HARNESS_AGENT"] = "test-host"
        h.TRUSTED = {"sandbox": sb}

        def run_cmd(cmd):
            log[:] = []
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                h.run_command(cmd, 60, "bash")
            return buf.getvalue()

        out = run_cmd("npm ci")
        nets = [a[1] for a in log if a[0] == "network"]
        check("a dependency install joins the network for that command, then leaves it", nets == ["connect", "disconnect"] and "ran" in out and "network for this command only" in out, (log, out))
        out = run_cmd("npm test")
        check("any other command stays offline", not any(a[0] == "network" for a in log) and "ran" in out, (log, out))
        answers["network disconnect"] = (1, "boom")
        out = run_cmd("pip install -r requirements.txt")
        check("a container that cannot leave the network is removed", ["rm", "-f", "c1"] in log and "SANDBOX REMOVED" in out, (log, out))
    finally:
        h.docker_run, h.docker_up, h.sandbox_args = real
        os.environ.pop("LLM_HARNESS_AGENT", None)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
