# /llm_harness/tests/swarm_hosts_test.py
"""Swarm hosts set up in one pass (--swarm-hosts, and setup's step): a missing program is installed when the user agrees, a host whose check says NOT SIGNED IN gets its sign-in opened and is checked again, a host that passed before is left alone, a host with no known install says so, an npm install without npm is not tried, and the verdicts are saved where the swarm gate reads them. The host programs and checks are stand-ins, so nothing real is installed or run."""
import os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-hosts-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:])


def main():
    # Comment (constraint): the recipe table is chosen by os.name when the harness loads (PowerShell installers on Windows); these checks are about an npm install and a host with no recipe, so they pin those recipes on every system
    hh.SWARM_HOST_SETUP["codex"]["install"] = ["npm", "install", "-g", "@openai/codex"]
    hh.SWARM_HOST_SETUP["antigravity"]["install"] = None
    installed = {"claude": "/bin/claude", "opencode": "/bin/opencode"}
    ran, asked, checks = [], [], {"claude-code": ["NOT SIGNED IN", "PASS"], "codex": ["PASS"]}

    class Done:
        returncode = 0

    def fake_run(cmd, *a, **k):
        ran.append(cmd)
        if cmd[1:3] == ["install", "-g"] and cmd[3] == "@openai/codex":
            installed["codex"] = "/bin/codex"
        return Done()

    hh.host_cli_path = lambda name: installed.get(name)
    hh.setup_ask = lambda q: asked.append(q) or True
    hh.conformance_host = lambda host, t: {"verdict": checks[host].pop(0), "version": "1"}
    hh.subprocess.run = fake_run
    hh.shutil.which = lambda name: "/bin/npm" if name == "npm" else installed.get(name)
    hh.save_json(hh.conformance_path(), {"opencode": {"verdict": "PASS", "version": "0.9"}})
    out = hh.swarm_hosts_setup()
    saved = hh.load_json(hh.conformance_path(), {})
    check("a host whose check says NOT SIGNED IN gets its sign-in opened, then passes", out["claude-code"] == "PASS" and ["/bin/claude"] in ran and any("not signed in" in q for q in asked), (out, ran))
    check("a missing npm program is installed when the user agrees, then checked", out["codex"] == "PASS" and any(c[1:4] == ["install", "-g", "@openai/codex"] for c in ran), (out, ran))
    check("a host that passed before is left alone", out["opencode"] == "PASS" and saved["opencode"]["version"] == "0.9", saved)
    check("a host with no install known for this system says so and is not tried", out["antigravity"] == "NOT INSTALLED" and not any("antigravity.google" in " ".join(map(str, c)) for c in ran), ran)
    check("the verdicts are saved where the swarm gate reads them", saved["claude-code"]["verdict"] == "PASS" and saved["codex"]["verdict"] == "PASS", saved)
    hh.shutil.which = lambda name: None
    installed.pop("codex")
    ran.clear()
    out = hh.swarm_hosts_setup(["codex"])
    check("without npm an npm install is not tried", out["codex"] == "NOT INSTALLED" and not ran, (out, ran))
    class Fail:
        returncode = 1
        stdout, stderr = "", "The system cannot find the path specified."

    hh.shutil.which = lambda name: "/bin/npm" if name == "npm" else installed.get(name)
    hh.docker_disk_free = lambda: 5 * 10 ** 8
    ran.clear()
    out = hh.swarm_hosts_setup(["codex"])
    check("with too little disk space no install is tried", out["codex"] == "NOT INSTALLED" and not ran, (out, ran))
    hh.docker_disk_free = lambda: 50 * 10 ** 9

    def leaves_shim(cmd, *a, **k):
        ran.append(cmd)
        if cmd[1:3] == ["install", "-g"]:
            installed["codex"] = "/bin/codex.cmd"
            return Fail()
        return Fail() if cmd[0] == "/bin/codex.cmd" else Done()

    hh.subprocess.run = leaves_shim
    hh.conformance_host = lambda host, t: ran.append(["conformance", host]) or {"verdict": "INCONCLUSIVE"}
    out = hh.swarm_hosts_setup(["codex"])
    check("a failed install that leaves a shim is not installed, and not checked", out["codex"] == "NOT INSTALLED" and ["conformance", "codex"] not in ran, (out, ran))
    ran.clear()
    out = hh.swarm_hosts_setup(["codex"])
    check("a program that does not start is offered for install again", any(c[1:3] == ["install", "-g"] for c in ran), ran)
    hh.subprocess.run = fake_run
    hh.setup_interactive = lambda: True
    setups, answers = [], []
    hh.swarm_hosts_setup = lambda hosts=None, recheck=False: setups.append(hosts)
    hh.setup_ask = lambda q: answers.pop(0) if answers else False
    hh.save_json(hh.conformance_path(), {"claude-code": {"verdict": "PASS"}, "codex": {"verdict": "NOT SIGNED IN"}})
    answers[:] = [True]
    hh.offer_swarm_hosts()
    check("an update offers the hosts not ready and sets up only those", setups == [["codex", "opencode", "antigravity"]], setups)
    answers[:] = [False]
    hh.offer_swarm_hosts()
    answers[:] = [True]
    hh.offer_swarm_hosts()
    check("a declined set is not offered again", len(setups) == 1, setups)
    hh.save_json(hh.conformance_path(), {"claude-code": {"verdict": "PASS"}, "codex": {"verdict": "PASS"}})
    hh.offer_swarm_hosts()
    check("a changed set is offered again", setups[-1] == ["opencode", "antigravity"], setups)
    answers[:] = [False]
    hh.offer_swarm_hosts()
    hh.ask_line = lambda prompt: "m"
    hh.setup_ask = lambda q: True
    hh.setup_tools_menu()
    prof = hh.load_json(os.path.join(hh.home_dir(), "setup_profile.json"), {})
    check("the menu's o switches the install profile and offers the declined hosts again", prof.get("profile") == "minimal" and setups[-1] == ["opencode", "antigravity"] and len(setups) == 3, (prof, setups))
    agy = hh.SWARM_RESUME["antigravity"]
    check("agy's resume gives -p the prompt as its value", agy[agy.index("-p") + 1] == "{prompt}" and "--conversation" in agy, agy)
    check("codex runs and resumes able to write, never stopping for an approval", all("sandbox_mode=workspace-write" in t and "approval_policy=never" in t and t.index("-c") < t.index("exec") for t in (hh.CONFORMANCE_HOSTS["codex"], hh.SWARM_RESUME["codex"])), hh.SWARM_RESUME["codex"])
    check("opencode runs and resumes with --auto, from its V2 package", "--auto" in hh.CONFORMANCE_HOSTS["opencode"] and "--auto" in hh.SWARM_RESUME["opencode"] and "@opencode/cli" in hh.SWARM_HOST_SETUP["opencode"]["install"], hh.SWARM_HOST_SETUP["opencode"])
    check("no Claude tool that newer versions lack is denied", "MultiEdit" not in hh.CLAUDE_TOOLS_DENY, hh.CLAUDE_TOOLS_DENY)
    home = tempfile.mkdtemp(prefix="harness-agy-home-")
    os.environ["HOME"] = os.environ["USERPROFILE"] = home
    note = hh.agy_allow_harness()
    cli = hh.load_json(os.path.join(home, ".gemini", "antigravity-cli", "settings.json"), {})
    check("agy's sandbox gets the Allow rule for the harness folder, its folder made when missing", ("write_file(%s/.llm_harness)" % home.replace("\\", "/")) in ((cli.get("permissions") or {}).get("allow") or []), (note, cli))
    hh.agy_allow_harness([os.path.join(home, "proj", ".git")])
    cli = hh.load_json(os.path.join(home, ".gemini", "antigravity-cli", "settings.json"), {})
    allow = (cli.get("permissions") or {}).get("allow") or []
    check("a project's git folder gets its own rule, the harness folder's kept once", ("write_file(%s/proj/.git)" % home.replace("\\", "/")) in allow and len(allow) == 2, allow)
    hh.agy_allow_harness([os.path.join(home, "tmp", "tonly-conformance-antigravity-abc", ".git"), os.path.join(home, "tmp", "tonly-conformance-antigravity-def", ".git")])
    gone = hh.agy_conformance_rules_drop()
    allow = (hh.load_json(os.path.join(home, ".gemini", "antigravity-cli", "settings.json"), {}).get("permissions") or {}).get("allow") or []
    check("a check's throwaway rules are taken out, the harness's and a worker's kept", gone == 2 and len(allow) == 2 and not any("tonly-conformance-" in r for r in allow), (gone, allow))
    print("swarm hosts: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
