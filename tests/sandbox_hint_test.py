# /llm_harness.swarm-readme-intro-integrate/tests/sandbox_hint_test.py
"""Sandbox hint test: the --trust command a refusal hands carries the Docker image that fits the project's build files (first match wins, one folder down), and for a WPF, Windows Forms, -windows or Visual C++ project says no container can build it. Imports the given harness."""
import importlib.util, os, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-sbhint-home-"))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1200:].replace("\n", "\n    "))


def project(files):
    root = tempfile.mkdtemp(prefix="harness-sbhint-")
    for rel, text in files.items():
        path = os.path.join(root, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
    return root


def main():
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    h = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(h)
    except ImportError:
        print("SKIP sandbox_hint (in-process; the Rust test suite_ports::sandbox_hint has these checks)")
        sys.exit(0)
    hint = lambda files: h.sandbox_hint(project(files))
    check("package.json gets node", hint({"package.json": "{}"}) == ("node:22", None), hint({"package.json": "{}"}))
    check("a solution with web assets gets the .NET SDK", hint({"App.sln": "", "web/package.json": "{}"})[0] == "mcr.microsoft.com/dotnet/sdk:10.0")
    check("Cargo.toml gets rust", hint({"Cargo.toml": ""})[0] == "rust:1")
    check("a project one folder down is found", hint({"src/App.csproj": "<Project><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup></Project>"})[0] == "mcr.microsoft.com/dotnet/sdk:10.0")
    wpf = hint({"WayText/WayText.csproj": "<Project><PropertyGroup><TargetFramework>net10.0-windows</TargetFramework><UseWPF>true</UseWPF></PropertyGroup></Project>"})
    check("a WPF project gets no image and says why", wpf[0] is None and "Windows" in (wpf[1] or ""), wpf)
    check("a Visual C++ project gets no image", hint({"Game.vcxproj": ""})[0] is None and "Windows" in (hint({"Game.vcxproj": ""})[1] or ""))
    check("build output folders are skipped", hint({"node_modules/package.json": "{}"}) == (None, None))
    check("an empty project gets nothing", hint({}) == (None, None))
    here = os.getcwd()
    try:
        os.chdir(project({"package.json": "{}"}))
        offer = h.trust_offer("s1")
        check("the ready command carries the fitting image", "--trust s1 --sandbox node:22" in offer, offer)
        os.chdir(project({"WayText/WayText.csproj": "<UseWindowsForms>true</UseWindowsForms>"}))
        offer = h.trust_offer("s1")
        check("for a Windows-only build it says no sandbox can build it", "no --sandbox for this project" in offer and "--agent-allow" in offer, offer)
    finally:
        os.chdir(here)
    print("RESULT: %d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
