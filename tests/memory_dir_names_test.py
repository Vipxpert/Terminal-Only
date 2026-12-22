# /llm_harness/tests/memory_dir_names_test.py
"""The code that cannot call the Rust program (hooks, the OpenCode plugin, run.cmd, run.sh, tools) keeps its own copy of the two names of a project's memory folder: each copy names both, the new one first, exactly as harness_core::storage has them; and the hooks' project finder takes a project under either name."""
import os, re, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "adapters", "claude-code"))
import harness_project  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-600:])


def read(rel):
    with open(os.path.join(ROOT, rel), encoding="utf-8") as f:
        return f.read()


def storage_names():
    src = read("rust/crates/harness-core/src/storage.rs")
    new = re.search(r'pub const NEW_DIR: &str = "([^"]+)";', src).group(1)
    old = re.search(r'pub const OLD_DIR: &str = "([^"]+)";', src).group(1)
    order = re.search(r"pub const MEMORY_DIRS: \[&str; 2\] = \[(\w+), (\w+)\];", src).groups()
    return (new, old) if order == ("NEW_DIR", "OLD_DIR") else (old, new)


def main():
    names = storage_names()
    new, old = names
    check("storage lists the new name first", names[0] == new and new != old)
    check("the hooks' Python list is storage's list", tuple(harness_project.MEMORY_DIRS) == names, harness_project.MEMORY_DIRS)
    ps = "@('%s', '%s')" % names
    expect = {
        "adapters/claude-code/auto_shell_hook.ps1": [ps],
        "adapters/claude-code/unblock_auto_shell.ps1": [ps],
        "adapters/opencode/terminal-only/index.ts": ['const MEMORY_DIRS = ["%s", "%s"];' % names],
        "tools/seed_ui_sandbox.js": ["const MEMORY_DIRS = ['%s', '%s'];" % names],
        "tools/rust_suite.sh": ["|%s|%s|" % names],
        "adapters/claude-code/auto_shell_hook.cmd": ['if exist "%%DIR%%\\%s\\" goto :hand' % new, 'if exist "%%DIR%%\\%s\\" goto :hand' % old],
        "run.cmd": ['set "MEM=%s"' % old, 'if exist "%%~dp0%s\\" set "MEM=%s"' % (new, new), 'git -C "%~dp0." pull --ff-only', "for %%%%M in (%s %s) do" % names],
        "run.sh": ["MEM=%s" % old, 'if [ -d "$SOURCE_DIR/%s" ]; then MEM=%s; fi' % (new, new), 'git -C "$SOURCE_DIR" pull --ff-only', "            pick_mem"],
    }
    for rel, parts in sorted(expect.items()):
        text = read(rel)
        at = [text.find(p) for p in parts]
        check("%s names both, the new one first (or as the override)" % rel, all(i >= 0 for i in at) and at == sorted(at), list(zip(parts, at)))
    base = tempfile.mkdtemp(prefix="harness-names-")
    for n in names:
        proj = os.path.join(base, n.strip(".") + "-proj")
        os.makedirs(os.path.join(proj, n, "sub"))
        os.makedirs(os.path.join(proj, "src", "deep"))
        check("a project whose memory folder is %s is found from a folder inside it" % n, harness_project.harness_root(os.path.join(proj, "src", "deep")) == proj)
        inst = os.path.join(base, n.strip(".") + "-inst")
        os.makedirs(os.path.join(inst, n))
        open(os.path.join(inst, n, "harness.py"), "w").close()
        check("a %s folder that holds harness.py is the install, not a project" % n, harness_project.harness_root(inst) is None)
    print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
