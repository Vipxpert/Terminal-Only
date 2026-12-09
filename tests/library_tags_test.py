# /llm_harness/tests/library_tags_test.py
"""Library tags test (docs/plan-library.md milestone 1): '| tags:' on @SESSION resolves to official names and says which words were other names, unknown words only get suggestions, a session in a project with several stacks sees only the knowledge its tags fit, two entries with the same tags both stay listed, the tags stay across a later @SESSION line without them, a changed entry is announced again and nothing else repeats, an untagged session gets tags proposed, an empty '| tags:' clears them, a fresh rules window lists everything again, a file naming only areas or workflows is never gated by a stack word, and a missing tag list degrades to nothing. Runs the given harness."""
import importlib.util, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
TAGS = "stack unity = unity3d\nstack csharp = c#, c-sharp\nstack vue = vuejs\nstack python = py\narea gamedev\narea frontend = front-end\nworkflow debugging = debug\n"
ENTRY = "tags: %s\nsymptom: %s\ntrap: t\nfix: f\nverified: v\n"
KB = {
    "unity.txt": "# tech: unity\n# detect: *.cs\n\n## u-one\n" + ENTRY % ("unity, physics", "s1") + "\n## u-two\n" + ENTRY % ("unity, physics", "s2"),
    "vue.txt": "# tech: vue\n# detect: *.vue\n\n## v-one\n" + ENTRY % ("vue, router", "s"),
    "py.txt": "# tech: python-core\n# detect: *.py\n# stack: python\n\n## p-one\n" + ENTRY % ("python", "s"),
    "general.txt": "# tech: general\n# detect: *\n# workflow: debugging\n\n## g-debug\n" + ENTRY % ("bisect", "s"),
    "hosting.txt": "# tech: hosting\n# detect: *\n# area: frontend\n\n## g-front\n" + ENTRY % ("hosting", "s"),
}


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, env, session, aim, tags, extra=""):
    line = "@SESSION %s | %s" % (session, aim) + ("" if tags is None else " | tags: " + tags)
    text = "@SCRIPT [C: library %d]\n@WORKSPACE %s\n%s\n%s@LIST_DIR /\n" % (len(RESULTS), ws, line, extra)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120).stdout.decode("utf-8", "replace")


def lib(out):
    return "\n".join(l for l in out.splitlines() if l.startswith("[LIBRARY]"))


def load(name, knowledge):
    os.environ["LLM_HARNESS_KNOWLEDGE"] = knowledge
    spec = importlib.util.spec_from_file_location(name, HARNESS)
    hh = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(hh)
    return hh


def main():
    base = tempfile.mkdtemp(prefix="harness-library-")
    kdir, ws, home, inbox = (os.path.join(base, n) for n in ("knowledge", "ws", "home", "inbox"))
    for d in (kdir, ws, home, inbox):
        os.makedirs(d)
    open(os.path.join(kdir, "tags.list"), "w").write(TAGS)
    for n, body in KB.items():
        open(os.path.join(kdir, n), "w").write(body)
    for n in ("game.cs", "app.vue", "tool.py"):
        open(os.path.join(ws, n), "w").write("x\n")
    subprocess.run(["git", "init", "-q", ws])
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_"))}
    env.update(LLM_HARNESS_KNOWLEDGE=kdir, LLM_HARNESS_HOME=home, LLM_HARNESS_KB_INBOX=inbox)
    out = run(ws, env, "s1", "fix enemy movement", "unity3d, c#, gamedev, debug")
    check("other names land on the official names", "[TAGS] this session's tags: stack: unity, csharp | area: gamedev | workflow: debugging" in out, out)
    check("the reply names each other name and asks for the official one", "unity3d -> unity" in out and "c# -> csharp" in out and "debug -> debugging" in out and "write the official name" in out, out)
    got = lib(out)
    check("a one-stack session in a several-stack project sees its stack and the general debugging entry", all(i in got for i in ("u-one", "u-two", "g-debug")), out)
    check("entries of other stacks and other areas stay out", not any(i in got for i in ("v-one", "p-one", "g-front")), got)
    out = run(ws, env, "s1", "fix enemy movement", None)
    check("nothing new: no library line and no tags line", "[LIBRARY]" not in out and "[TAGS]" not in out, out)
    open(os.path.join(kdir, "unity.txt"), "w").write(KB["unity.txt"].replace("s1", "s1 changed"))
    out = run(ws, env, "s1", "fix enemy movement", None)
    got = lib(out)
    check("the tags stay across a line without them, and a changed entry is announced again alone", "u-one (unity, updated)" in got and "u-two" not in got and "g-debug" not in got, out)
    out = run(ws, env, "s1", "fix enemy movement", None, "@L1_REFRESH context was compacted | High\n")
    got = lib(out)
    check("a fresh rules window (a compaction) lists everything relevant again", all(i in got for i in ("u-one", "u-two", "g-debug")) and "updated" not in got, out)
    out = run(ws, env, "s2", "look around", "debuggin")
    check("a misspelt tag is not set and only gets suggestions", "[TAG UNKNOWN] debuggin (nearest: debugging" in out and "this session's tags: none" in out, out)
    out = run(ws, env, "s3", "fix the vue router", None)
    prop = "\n".join(l for l in out.splitlines() if "has no tags yet" in l)
    check("an untagged session gets tags proposed from the project and its aim", "stack:" in prop and "vue" in prop and "unity" in prop and "python" in prop, out)
    out = run(ws, env, "s1", "fix enemy movement", "")
    check("an empty tags part clears the tags", "[TAGS] this session's tags: none" in out, out)
    empty = os.path.join(base, "empty")
    os.makedirs(empty)
    hh = load("harness_no_tags", empty)
    check("a missing tag list resolves nothing and does not fail", hh.tag_registry() == ({}, {}) and hh.tag_resolve("unity") == (None, None, []), hh.tag_registry())
    hh = load("harness_real_tags", os.path.join(os.path.dirname(HARNESS), "knowledge"))
    check("the shipped list maps spellings to one official name", hh.tag_resolve("C#")[0] == "csharp" and hh.tag_resolve("PostgreSQL")[0] == "postgres" and hh.tag_resolve("node.js")[0] == "nodejs", [hh.tag_resolve(w) for w in ("C#", "PostgreSQL", "node.js")])
    check("related ideas are not other names", hh.tag_resolve("psql")[0] is None and hh.tag_resolve("ui")[0] is None, [hh.tag_resolve(w) for w in ("psql", "ui")])
    check("a kind qualifier keeps a word to that kind", hh.tag_resolve("area:frontend")[0] == "frontend" and hh.tag_resolve("area:python")[0] is None, hh.tag_resolve("area:python"))
    gen = hh.item_tags({"tech": "google-oauth", "cls": {"area": ["auth"]}, "tags": "python, docker, debugging"})
    stk = hh.item_tags({"tech": "vue", "cls": {}, "tags": "router, python"})
    check("a file naming only areas or workflows stays general; a stack file keeps its technology and stack words", gen == {"stack": set(), "area": {"auth"}, "workflow": {"debugging"}} and stk["stack"] == {"vue", "python"}, (gen, stk))
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
