# /llm_harness/tests/launcher_engine_test.py
"""Launcher engine switch test: an installed launcher runs harness.py until '--engine rust' switches it to bin/llm_harness_engine, passes the arguments, stdin and its own path (LLM_HARNESS_SELF) on, and '--engine python' switches back; the switch refuses an engine that is not installed."""
import os, shutil, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


def main():
    if os.name == "nt":
        print("SKIP the stand-in engine is a shell script; the switch is checked on Linux and macOS")
        sys.exit(0)
    inst = tempfile.mkdtemp(prefix="harness-engine-")
    pick = lambda n: os.path.join(ROOT, n) if os.path.isfile(os.path.join(ROOT, n)) else os.path.join(ROOT, "archive", n)
    shutil.copy(pick("harness.py"), os.path.join(inst, "harness_core.py"))
    shutil.copy(pick("harness_launcher.py"), os.path.join(inst, "harness.py"))
    shutil.copy(os.path.join(ROOT, "workflow_commands.txt"), os.path.join(inst, "workflow_commands.txt"))
    env = {k: v for k, v in os.environ.items() if not k.startswith("LLM_HARNESS_")}
    env["LLM_HARNESS_HOME"] = os.path.join(inst, "home")
    launcher = os.path.join(inst, "harness.py")

    def run(*args, data=b""):
        p = subprocess.run([sys.executable, launcher] + list(args), input=data, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, cwd=inst, timeout=120)
        return p.returncode, p.stdout.decode("utf-8", "replace")

    code, out = run("--engine")
    check("with no switch the install runs python and says the engine is not installed", code == 0 and "engine: python" in out and "not installed" in out, out)
    code, out = run("--engine", "rust")
    check("switching to an engine that is not installed is refused", code == 1 and "build.cmd" in out and not os.path.exists(os.path.join(inst, "engine.txt")), out)
    os.makedirs(os.path.join(inst, "bin"))
    fake = os.path.join(inst, "bin", "llm_harness_engine")
    with open(fake, "w") as f:
        f.write('#!/bin/sh\necho "FAKE ENGINE self=$LLM_HARNESS_SELF code=$LLM_HARNESS_CODE args=$*"\ncat\nexit 7\n')
    os.chmod(fake, 0o755)
    code, out = run(data=b"")
    check("installed but not switched on, the launcher still runs harness.py", "FAKE ENGINE" not in out and "EMPTY SCRIPT" in out, out)
    code, out = run("--engine", "rust")
    check("--engine rust switches the install", code == 0 and "now rust" in out, out)
    code, out = run(data=b"piped-in")
    check("a script goes to the engine with stdin, the launcher's own path and the harness code beside it, and its exit code comes back", code == 7 and ("self=%s code=%s args=" % (launcher, os.path.join(inst, "harness_core.py"))) in out and "piped-in" in out, out)
    code, out = run("--engine")
    check("a run with arguments stays on harness.py for now", "FAKE ENGINE" not in out and "engine: rust" in out, out)
    code, out = run("--new-turn", "x")
    check("a run with arguments goes to the engine too", code == 7 and "args=--new-turn x" in out, out)
    env["LLM_HARNESS_ENGINE_ARGS"] = "0"
    code, out = run("--new-turn", "x")
    check("LLM_HARNESS_ENGINE_ARGS=0 keeps a run with arguments on harness.py", "FAKE ENGINE" not in out, out)
    del env["LLM_HARNESS_ENGINE_ARGS"]
    env["LLM_HARNESS_ENGINE"] = "python"
    code, out = run(data=b"")
    check("LLM_HARNESS_ENGINE=python overrides the switch for one run", "FAKE ENGINE" not in out and "EMPTY SCRIPT" in out, out)
    del env["LLM_HARNESS_ENGINE"]
    code, out = run("--engine", "python")
    code2, out2 = run(data=b"")
    check("--engine python switches back", code == 0 and "now python" in out and "FAKE ENGINE" not in out2, (out, out2))
    real = os.path.join(ROOT, "rust", "target", "debug", "llm_harness_engine")
    if os.path.isfile(real):
        shutil.copy(real, fake)
        run("--engine", "rust")
        code, out = run(data=b"")
        check("the real engine runs behind the launcher and answers an empty script", "EMPTY SCRIPT" in out, out)
    else:
        print("SKIP no debug engine built at %s" % real)
    shutil.rmtree(inst, ignore_errors=True)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
