# /llm_harness/tests/antigravity_frictions_test.py
"""Antigravity's first-turn frictions (Gemini, 2026-12-12): setup writes the sandbox Allow rule for the harness folder into the Antigravity CLI's settings.json (once, keeping the rest, removed on uninstall); the tool guard lets update_steps through, and a viewing tool on a clipped output's saved copy under ~/.gemini, but no other read and no write there; the turn briefing names the Errno 13 fix."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "harness.py"))
INSTALLER = os.path.join(ROOT, "adapters", "antigravity", "install_antigravity_hooks.py")
HOOKS = os.path.join(ROOT, "adapters", "claude-code")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def env(**extra):
    e = {k: v for k, v in os.environ.items() if not (k.startswith("CLAUDE_CODE") or k.startswith("CODEX_") or k.startswith("LLM_HARNESS_"))}
    e["LLM_HARNESS_PATH"] = HARNESS
    e.update(extra)
    return e


def hook(name, payload, cwd, **extra):
    p = subprocess.run([sys.executable, os.path.join(HOOKS, name), "antigravity"], input=json.dumps(payload).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=cwd, env=env(**extra), timeout=90)
    try:
        return json.loads(p.stdout.decode("utf-8", "replace"))
    except ValueError:
        return {"raw": p.stdout.decode("utf-8", "replace") + p.stderr.decode("utf-8", "replace")}


def main():
    base = tempfile.mkdtemp(prefix="harness-agf-")
    gemini = os.path.join(base, ".gemini")
    os.makedirs(os.path.join(gemini, "antigravity-cli"))
    settings = os.path.join(gemini, "antigravity-cli", "settings.json")
    with open(settings, "w", encoding="utf-8") as f:
        json.dump({"theme": "dark", "permissions": {"allow": ["read_file(/x)"]}}, f)
    hf = os.path.join(gemini, "config", "hooks.json")
    run = lambda *a: subprocess.run([sys.executable, INSTALLER, "--any-os", "--hooks-file", hf] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    out = run()
    s = json.load(open(settings, encoding="utf-8"))
    allow = s.get("permissions", {}).get("allow", [])
    check("setup adds the harness folder's Allow rule to the Antigravity CLI's settings, keeping the rest", s.get("theme") == "dark" and "read_file(/x)" in allow and any(r.startswith("write_file(") and r.endswith("/.llm_harness)") for r in allow) and "was added" in out, (out, s))
    run()
    s2 = json.load(open(settings, encoding="utf-8"))
    check("a second setup does not add it twice", s2.get("permissions", {}).get("allow") == allow, s2)
    run("--uninstall")
    s3 = json.load(open(settings, encoding="utf-8"))
    check("uninstall takes only that rule out", s3.get("permissions", {}).get("allow") == ["read_file(/x)"] and s3.get("theme") == "dark", s3)
    proj = os.path.join(base, "proj")
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    home = {"HOME": base, "USERPROFILE": base}
    tool = lambda name, args: hook("pretooluse_hook.py", {"conversationId": "ag1", "cwd": proj, "toolCall": {"name": name, "args": args}}, proj, **home)
    up = tool("update_steps", {"Steps": ["a"]})
    check("update_steps is denied and redirects to Terminal-Only Todo notes", up.get("decision") == "deny" and "@NOTE_ADD own | Todo:" in up.get("reason", ""), up)
    saved = os.path.join(gemini, "antigravity", "brain", "c1", ".system_generated", "steps", "12", "output.txt")
    os.makedirs(os.path.dirname(saved))
    open(saved, "w").close()
    check("view_file on a clipped output's saved copy is allowed", tool("view_file", {"AbsolutePath": saved}).get("decision") == "allow")
    vf = tool("view_file", {"AbsolutePath": os.path.join(proj, "a.py")})
    check("view_file on a project file is still denied, and the reason names output.txt without update_steps", vf.get("decision") == "deny" and "output.txt" in vf.get("reason", "") and "update_steps" not in vf.get("reason", ""), vf)
    other = os.path.join(base, "elsewhere", ".system_generated", "steps", "3", "output.txt")
    check("the same name outside ~/.gemini is denied", tool("view_file", {"AbsolutePath": other}).get("decision") == "deny")
    check("writing to the saved copy is denied", tool("write_to_file", {"TargetFile": saved, "CodeContent": "x"}).get("decision") == "deny")
    a = hook("new_turn_hook.py", {"conversationId": "ag1", "lastUserInput": "hello", "cwd": proj, "workspacePaths": [proj]}, proj)
    msg = (((a.get("injectSteps") or [{}])[0] or {}).get("systemMessage") or {}).get("systemMessage", "")
    check("the turn briefing names the Errno 13 fix, output.txt, and redirects todos from update_steps to Terminal-Only", "Errno 13" in msg and "write_file(" in msg and "output.txt" in msg and "@NOTE_ADD own | Todo:" in msg and "update_steps (your checklist) is allowed" not in msg, msg[-800:] or a)
    gproj = os.path.join(base, "gproj")
    os.makedirs(os.path.join(gproj, MEMORY_DIR))
    subprocess.run(["git", "init", "-q", gproj], timeout=60)
    with open(os.path.join(gemini, "config", "config.json"), "w", encoding="utf-8") as f:
        json.dump({"userSettings": {}}, f)
    said = []
    for chat in ("ag2", "ag3"):
        a = hook("new_turn_hook.py", {"conversationId": chat, "lastUserInput": "hello", "cwd": gproj, "workspacePaths": [gproj]}, gproj, PYTHONPATH=os.path.dirname(INSTALLER), **home)  # setup puts both adapters' files in one folder
        said.append((((a.get("injectSteps") or [{}])[0] or {}).get("systemMessage") or {}).get("systemMessage", "") or str(a))
    check("the chat a state folder's rule is added for is told only a new chat is needed, and the next one is not", "was added just now" in said[0] and "Errno 13" in said[1] and "was added just now" not in said[1], [s[-1500:] for s in said])
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
