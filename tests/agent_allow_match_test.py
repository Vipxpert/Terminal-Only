# /llm_harness/tests/agent_allow_match_test.py
"""Allowlist pattern test: an argument pattern matches as a * wildcard (a trailing ' *' also takes no arguments) or as a regular expression; --agent-allow takes a wildcard that is not a valid regular expression; an auto-shell @RUN of an allowed program with other arguments is refused naming the patterns and the ready --agent-allow command. Imports the given harness and runs it against a temp workspace."""
import importlib.util, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-allowm-home-"))
AGENT = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
PY = os.path.basename(sys.executable).lower().replace(".exe", "")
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
        h = None
        print("SKIP agent allow match in-process checks (the Rust test suite_ports_skills::agent_allow_match_suite has these checks)")
    if h is not None:
        m = h.allow_match
        check("'build *' takes 'build WayText.sln -c Debug'", m("build *", "build WayText.sln -c Debug"))
        check("'build *' also takes a bare 'build'", m("build *", "build"))
        check("'build *' refuses another subcommand", not m("build *", "run WayText.csproj"))
        check("a regular expression still matches in full", m(r"test( .*)?", "test --no-build") and not m("test", "test x"))
        check("a literal pattern matches only itself", m("-V", "-V") and not m("-V", "-V -c x"))
    ws = tempfile.mkdtemp(prefix="harness-allowm-")
    cli = lambda *a: subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--agent-allow"] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    out = cli("dotnet", "*.sln")
    check("--agent-allow takes a wildcard that is no valid regular expression", "REFUSED" not in out and "*.sln" in out, out)
    cli(PY, "build *")
    script = "@SCRIPT [R: allow]\n@WORKSPACE %s\n@SESSION a | allow test\n@RUN %s -V\n" % (ws, PY)
    out = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=AGENT).stdout.decode("utf-8", "replace")
    check("other arguments of an allowed program are refused naming its patterns", "allowed here only with arguments matching" in out and "'build *'" in out, out)
    check("the refusal hands the ready --agent-allow command and the one-off script route", "--agent-allow %s \"-V *\"" % PY in out and "harness script with this @RUN" in out, out)
    if h is not None:
        h.enter_workspace(ws)
        h.TRUSTED = None
        reason = lambda c: h.agent_run_args(c)[1]
        allowed = lambda c: h.agent_run_args(c)[0] is not None or "is allowed but was not found" in reason(c)
        open("gradlew", "w").close()
        for c in ("bun install", "deno test -A", "bundle install", "bundle exec rspec spec/a_spec.rb", "rake test", "composer install --no-interaction", "phpunit", "dart pub get", "flutter build apk --release", "swift build", "cmake --build build --config Release", "cmake -S . -B build", "ctest --output-on-failure", "mix test", "dotnet --list-sdks", "node --version", "go version", "tsc -p .", "./gradlew build"):
            check("default allows '%s'" % c, allowed(c), reason(c))
        for c in ("npm version patch", "bun add evil", "composer require evil", "dart pub add evil", "cmake -E rm -rf x", "./other build", "../gradlew build", "./mvnw package"):
            check("default refuses '%s'" % c, not allowed(c), reason(c))
        for c in ("dotnet build WayText.sln -c Debug", "dotnet test", "npm ci", "npm run build -- --prod", "cargo test --release", "go test ./...", "python -m pytest -q tests", "pip install -r requirements-dev.txt", "make"):
            check("default allows '%s'" % c, allowed(c), reason(c))
        for c in ("dotnet run", "npm install lodash", "npm exec evil", "pip install -r https://x/r.txt", "pip install evil", "cargo build --config build.rustc=evil", "go test -exec evil ./...", "python -c print(1)", "make install"):
            check("default refuses '%s'" % c, not allowed(c), reason(c))
        h.TRUSTED = {"session": "a"}
        check("a trusted chat without a sandbox does not get the defaults", not allowed("dotnet build"), reason("dotnet build"))
        h.TRUSTED = None
    out = cli("defaults", "off")
    check("--agent-allow defaults off removes them", (h is None or not allowed("dotnet build")) and "BUILT-IN DEFAULTS: off" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
