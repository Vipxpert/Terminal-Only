# /llm_harness/tests/install_launch_test.py
"""Launcher test (Linux and macOS): run.sh installs when nothing is installed, says up to date when nothing changed, installs a change, and the installed run.sh updates from the harness folder it recorded; while a chat is trusted in that folder, or its trusted work waits for review, the installed harness refuses the update and hands the --trust review command. Real harness.py, a temporary HOME, and fake curl, wget and xclip first on PATH, so nothing is downloaded or installed."""
import json, os, shutil, stat, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def get(path):
    with open(path, "rb") as f:
        return f.read()


def put(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


def main():
    if os.name == "nt" or not shutil.which("sh"):
        print("SKIP run.sh is tested on Linux and macOS; the Windows suite checks run.cmd's parts")
        sys.exit(0)
    base = tempfile.mkdtemp(prefix="harness-launch-")
    src, home, fake = (os.path.join(base, n) for n in ("src", "home", "fakebin"))
    target = os.path.join(home, ".llm_harness")
    for name in ("harness.py", "harness_launcher.py", "workflow_commands.txt", "run.sh"):
        p = os.path.join(ROOT, name) if os.path.isfile(os.path.join(ROOT, name)) else os.path.join(ROOT, "archive", name)
        put(os.path.join(src, name), get(p).replace(b"\r\n", b"\n"))
    put(os.path.join(src, "knowledge", "a.txt"), b"knowledge v1\n")
    os.makedirs(fake)
    for name, code in (("curl", 1), ("wget", 1), ("xclip", 0)):
        put(os.path.join(fake, name), b"#!/bin/sh\nexit %d\n" % code)
        os.chmod(os.path.join(fake, name), 0o755)
    env = dict(os.environ, HOME=home, LLM_HARNESS_HOME=target, NO_PAUSE="1", LLM_SKIP_DOCKER="1", PATH=fake + os.pathsep + os.environ.get("PATH", ""))
    for k in ("LLM_HARNESS_INSTALLING", "LLM_SETUP_PULLED", "LLM_INSTALL_ONLY", "LLM_HARNESS_SOURCE"):
        env.pop(k, None)

    def run(script):
        p = subprocess.run(["sh", script, "--install-only"], cwd=base, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
        return p.returncode, p.stdout.decode("utf-8", "replace")

    put(os.path.join(target, "trust.json"), json.dumps({os.path.normcase(os.path.realpath(src)): {"checkpoint": {"branch": "trust/s-0"}}}).encode())
    code, out = run(os.path.join(src, "run.sh"))
    check("a first install is refused too while trusted work waits for review, and installs nothing", code != 0 and "[NOT UPDATED]" in out and not os.path.exists(os.path.join(target, "harness.py")), out)
    os.remove(os.path.join(target, "trust.json"))
    code, out = run(os.path.join(src, "run.sh"))
    recorded = get(os.path.join(target, "source_dir.txt")).decode().strip() if os.path.isfile(os.path.join(target, "source_dir.txt")) else ""
    check("with nothing installed, run.sh installs the harness, the launcher and where it came from", code == 0 and get(os.path.join(target, "harness.py")) == get(os.path.join(src, "harness_launcher.py")) and get(os.path.join(target, "harness_core.py")) == get(os.path.join(src, "harness.py")) and os.path.isfile(os.path.join(target, "run.sh")) and os.path.realpath(recorded) == os.path.realpath(src), out)
    code, out = run(os.path.join(src, "run.sh"))
    check("with nothing changed it says up to date and installs nothing", code == 0 and "up to date" in out and "Installed version now" not in out, out)
    put(os.path.join(src, "workflow_commands.txt"), get(os.path.join(src, "workflow_commands.txt")) + b"one more rule\n")
    code, out = run(os.path.join(src, "run.sh"))
    check("a changed file in the harness folder is installed", code == 0 and get(os.path.join(target, "workflow_commands.txt")).endswith(b"one more rule\n"), out)
    put(os.path.join(src, "knowledge", "a.txt"), b"knowledge v2\n")
    code, out = run(os.path.join(target, "run.sh"))
    check("the installed run.sh updates from the harness folder it recorded", code == 0 and get(os.path.join(target, "knowledge", "a.txt")) == b"knowledge v2\n", out)
    key = os.path.normcase(os.path.realpath(src))
    put(os.path.join(src, "workflow_commands.txt"), get(os.path.join(src, "workflow_commands.txt")) + b"trusted change\n")
    for label, record, script in (("trusted work waiting for review", {"checkpoint": {"branch": "trust/s-1", "base_branch": "main"}}, os.path.join(src, "run.sh")), ("a chat trusted right now", {"session": "s", "until": None, "checkpoint": {"branch": "trust/s-1"}}, os.path.join(target, "run.sh"))):
        put(os.path.join(target, "trust.json"), json.dumps({key: record}).encode())
        code, out = run(script)
        check("with %s the update is refused and the review command handed" % label, code != 0 and "[NOT UPDATED]" in out and "--trust review" in out and not get(os.path.join(target, "workflow_commands.txt")).endswith(b"trusted change\n"), out)
    os.remove(os.path.join(target, "trust.json"))
    code, out = run(os.path.join(src, "run.sh"))
    check("after the review it installs again", code == 0 and get(os.path.join(target, "workflow_commands.txt")).endswith(b"trusted change\n"), out)
    engine_real = next((p for p in (os.path.join(ROOT, "rust", "target", "debug", "llm_harness_engine"), os.path.join(ROOT, "rust", "target", "release", "llm_harness_engine")) if os.path.isfile(p)), None)
    if engine_real:
        ebase = os.path.realpath(tempfile.mkdtemp(prefix="harness-engine-only-"))
        esrc, ehome = os.path.join(ebase, "src"), os.path.join(ebase, "home")
        etarget = os.path.join(ehome, ".llm_harness")
        os.makedirs(os.path.join(esrc, "bin"), exist_ok=True)
        os.makedirs(os.path.join(esrc, "knowledge"), exist_ok=True)
        shutil.copy(engine_real, os.path.join(esrc, "bin", "llm_harness_engine"))
        os.chmod(os.path.join(esrc, "bin", "llm_harness_engine"), 0o755)
        put(os.path.join(esrc, "workflow_commands.txt"), b"engine-only rules\n")
        put(os.path.join(esrc, "rust", "Cargo.toml"), b"[workspace]\n")
        put(os.path.join(esrc, "knowledge", "a.txt"), b"ek v1\n")
        put(os.path.join(esrc, "run.sh"), get(os.path.join(ROOT, "run.sh")).replace(b"\r\n", b"\n"))
        eenv = dict(env, HOME=ehome, LLM_HARNESS_HOME=etarget)

        def erun(script):
            p = subprocess.run(["sh", script, "--install-only"], cwd=ebase, env=eenv, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
            return p.returncode, p.stdout.decode("utf-8", "replace")

        put(os.path.join(etarget, "trust.json"), json.dumps({os.path.normcase(os.path.realpath(esrc)): {"checkpoint": {"branch": "trust/e-0"}}}).encode())
        code, out = erun(os.path.join(esrc, "run.sh"))
        check("engine-only (no harness.py) refuses first install while trusted work waits", code != 0 and "[NOT UPDATED]" in out and not os.path.exists(os.path.join(etarget, "workflow_commands.txt")), out)
        os.remove(os.path.join(etarget, "trust.json"))
        code, out = erun(os.path.join(esrc, "run.sh"))
        check("engine-only (no harness.py) installs workflow_commands.txt and engine binary", code == 0 and get(os.path.join(etarget, "workflow_commands.txt")) == b"engine-only rules\n" and os.path.isfile(os.path.join(etarget, "bin", "llm_harness_engine")) and not os.path.exists(os.path.join(etarget, "harness.py")), out)
        code, out = erun(os.path.join(esrc, "run.sh"))
        check("engine-only second run reports up to date via --install-step changes", code == 0 and "up to date" in out, out)
        put(os.path.join(esrc, "workflow_commands.txt"), b"engine-only rules v2\n")
        code, out = erun(os.path.join(etarget, "run.sh"))
        check("engine-only installed run.sh updates via llm_harness_engine --launch", code == 0 and get(os.path.join(etarget, "workflow_commands.txt")) == b"engine-only rules v2\n", out)
        shutil.rmtree(ebase, ignore_errors=True)
    print("test workspace: " + base)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
