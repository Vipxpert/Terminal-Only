# /llm_harness/tests/agent_allow_match_test.py
"""Allowlist pattern test: an argument pattern matches as a * wildcard (a trailing ' *' also takes no arguments) or as a regular expression; --agent-allow takes a wildcard that is not a valid regular expression; an auto-shell @RUN of an allowed program with other arguments is refused naming the patterns and the ready --agent-allow command. Runs the given harness as an auto-shell chat sends it scripts, against temp workspaces."""
import os, re, shutil, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-allowm-home-"))
AGENT = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
PY = os.path.basename(sys.executable).lower().replace(".exe", "")
# Comment (decision): the allowlist is checked by running @RUN lines; with PATH on an empty folder no allowed program is found, so an allowed command reports 'is allowed but was not found' and nothing outside the test runs (a real build, install or test of the default list would)
EMPTY = tempfile.mkdtemp(prefix="harness-allowm-path-")
# Comment (constraint): trust keeps its work on a git checkpoint, and a run that cannot find git takes the project for one without git, where trust does not apply; so git alone stays on PATH (no default entry names git)
GIT = shutil.which("git")
if GIT and os.name != "nt":
    os.symlink(GIT, os.path.join(EMPTY, "git"))
# Comment (constraint): a symlink on Windows needs developer mode or admin rights, so there git's own folder (Git\cmd: git, gitk, scalar; no program the default list names) goes on PATH instead
FENCED = dict(AGENT, PATH=EMPTY + (os.pathsep + os.path.dirname(GIT) if GIT and os.name == "nt" else ""))
REFUSED = "[REFUSED] auto-shell runs only commands on this project's allowlist"
RESULTS = []
LAST = [""]


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1200:].replace("\n", "\n    "))


def runs(ws, cmds, env=FENCED):
    """Send the commands as @RUN lines of one auto-shell script; for each, whether the allowlist took it (it ran, or its program is allowed but not found) and what the run said."""
    script = "@SCRIPT [R: allow]\n@WORKSPACE %s\n@SESSION a | allow test\n" % ws + "".join("@RUN %s\n" % c for c in cmds)
    out = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env, cwd=ws).stdout.decode("utf-8", "replace").replace("\r", "")
    LAST[0] = out
    said = dict((m.group(1), m.group(2)) for m in re.finditer(r"=== RUN: (.*?) ===\n(.*?)(?==== RUN|\Z)", out, re.S))
    took = {}
    for c in cmds:
        body = said.get(c)
        took[c] = (body is not None and (REFUSED not in body or "is allowed but was not found" in body), body if body is not None else out[-1500:])
    return took


def main():
    ws = tempfile.mkdtemp(prefix="harness-allowm-")
    cli = lambda *a: subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--agent-allow"] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    # Comment: each pattern is the user's own entry for a program no machine has, so the entry alone decides and nothing is run
    for exe, pattern in (("qa-wild", "build *"), ("qa-re", r"test( .*)?"), ("qa-lit", "-V"), ("qa-lit2", "test")):
        cli(exe, pattern)
    m = runs(ws, ["qa-wild build WayText.sln -c Debug", "qa-wild build", "qa-wild run WayText.csproj", "qa-re test --no-build", "qa-lit2 test x", "qa-lit -V", "qa-lit -V -c x"])
    check("'build *' takes 'build WayText.sln -c Debug'", m["qa-wild build WayText.sln -c Debug"][0], m["qa-wild build WayText.sln -c Debug"][1])
    check("'build *' also takes a bare 'build'", m["qa-wild build"][0], m["qa-wild build"][1])
    check("'build *' refuses another subcommand", not m["qa-wild run WayText.csproj"][0], m["qa-wild run WayText.csproj"][1])
    check("a regular expression still matches in full", m["qa-re test --no-build"][0] and not m["qa-lit2 test x"][0], (m["qa-re test --no-build"][1], m["qa-lit2 test x"][1]))
    check("a literal pattern matches only itself", m["qa-lit -V"][0] and not m["qa-lit -V -c x"][0], (m["qa-lit -V"][1], m["qa-lit -V -c x"][1]))
    out = cli("dotnet", "*.sln")
    check("--agent-allow takes a wildcard that is no valid regular expression", "REFUSED" not in out and "*.sln" in out, out)
    cli(PY, "build *")
    script = "@SCRIPT [R: allow]\n@WORKSPACE %s\n@SESSION a | allow test\n@RUN %s -V\n" % (ws, PY)
    out = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=AGENT).stdout.decode("utf-8", "replace")
    check("other arguments of an allowed program are refused naming its patterns", "allowed here only with arguments matching" in out and "'build *'" in out, out)
    check("the refusal hands the ready --agent-allow command and the one-off script route", "--agent-allow %s \"-V *\"" % PY in out and "harness script with this @RUN" in out, out)
    dws = tempfile.mkdtemp(prefix="harness-allowm-defaults-")
    # Comment (constraint): the project's own build wrapper is the one program run by its path, so ./gradlew needs the file; it is empty, and a start that fails still shows the allowlist took it
    open(os.path.join(dws, "gradlew"), "w").close()
    allow = ["bun install", "deno test -A", "bundle install", "bundle exec rspec spec/a_spec.rb", "rake test", "composer install --no-interaction", "phpunit", "dart pub get", "flutter build apk --release", "swift build", "cmake --build build --config Release", "cmake -S . -B build", "ctest --output-on-failure", "mix test", "dotnet --list-sdks", "node --version", "go version", "tsc -p .", "./gradlew build", "dotnet build WayText.sln -c Debug", "dotnet test", "npm ci", "npm run build -- --prod", "cargo test --release", "go test ./...", "python -m pytest -q tests", "pip install -r requirements-dev.txt", "make"]
    refuse = ["npm version patch", "bun add evil", "composer require evil", "dart pub add evil", "cmake -E rm -rf x", "./other build", "../gradlew build", "./mvnw package", "dotnet run", "npm install lodash", "npm exec evil", "pip install -r https://x/r.txt", "pip install evil", "cargo build --config build.rustc=evil", "go test -exec evil ./...", "python -c print(1)", "make install"]
    d = runs(dws, allow + refuse)
    for c in allow:
        check("default allows '%s'" % c, d[c][0], d[c][1])
    for c in refuse:
        check("default refuses '%s'" % c, not d[c][0], d[c][1])
    # Comment: trust is the user's own --trust command; with no Docker (or LLM_SKIP_DOCKER=1) the trusted chat has no sandbox
    tws = tempfile.mkdtemp(prefix="harness-allowm-trust-")
    # Comment (constraint): trust keeps its work on a git checkpoint; in a folder with no git, --trust sets git up itself, and the session the first run recorded outside git is then not the one the trusted run looks up, so the project is a git repository from its first run
    with open(os.path.join(tws, "a.txt"), "w") as f:
        f.write("one\n")
    for args in (["init", "-q"], ["add", "a.txt"], ["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "one"]):
        subprocess.run(["git"] + args, cwd=tws, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    runs(tws, [PY + " -V"])
    trust = subprocess.run([sys.executable, HARNESS, "--workspace", tws, "--trust", "a"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(os.environ, LLM_SKIP_DOCKER="1")).stdout.decode("utf-8", "replace")
    t = runs(tws, ["dotnet build"])["dotnet build"]
    check("a trusted chat without a sandbox does not get the defaults", "TRUST for" in trust and "session a" in trust and not t[0], (trust[-600:], t[1][:200], [l[:160] for l in LAST[0].splitlines() if l.startswith("=== TRUST") or l.startswith("=== NOT TRUSTED") or "Workspace:" in l][:4]))
    # Comment: the allowlist and its defaults switch are kept per project, so the switch goes to the project the default runs went to
    out = subprocess.run([sys.executable, HARNESS, "--workspace", dws, "--agent-allow", "defaults", "off"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    off = runs(dws, ["dotnet build"])["dotnet build"]
    check("--agent-allow defaults off removes them", not off[0] and "BUILT-IN DEFAULTS: off" in out, (out, off[1]))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
