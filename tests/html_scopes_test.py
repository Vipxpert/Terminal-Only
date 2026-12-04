# /llm_harness/tests/html_scopes_test.py
"""HTML scopes test for llm_harness: in an HTML file a CSS rule, an @media block and a data constant (const GAMES = [ ... ]) resolve as scopes ending at their own closing bracket, a hunk scoped to a constant applies, and the TOC lists them while a JS file's if-blocks stay out of it."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
WS = tempfile.mkdtemp(prefix="harness-html-")
RESULTS = []
PAGE = """<!DOCTYPE html>
<html>
<head>
<style>
  .card, .tile:hover {
    color: red;
  }
  #modal .banner {
    aspect-ratio: 16 / 10;
  }
  @media (max-width: 600px) {
    .card {
      color: blue;
    }
  }
</style>
</head>
<body>
<div id="modal" class="card">
  <p>hi</p>
</div>
<script>
  const GAMES = [
    { id: 1 },
  ];
  const state = {
    open: false,
  };
  function openDetail(id) {
    return GAMES[id];
  }
</script>
</body>
</html>
"""


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(*lines):
    env = {k: v for k, v in os.environ.items() if not (k.startswith("CLAUDE_CODE") or k.startswith("CODEX_") or k.startswith("LLM_HARNESS_AGENT") or k == "LLM_HARNESS_HOST_SESSION")}
    env["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-html-home-")
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(["@SCRIPT [G: html]", "@WORKSPACE " + WS] + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== THIS SESSION")[0].split("=== RUN TIME")[0]


def main():
    with open(os.path.join(WS, "page.html"), "w") as f:
        f.write(PAGE)
    with open(os.path.join(WS, "app.js"), "w") as f:
        f.write("function go(x) {\n  if (x) {\n    return 1;\n  }\n}\n")
    out = run("@PROBE /page.html | Scope | #modal .banner")
    check("a CSS rule ends at its own closing brace", "aspect-ratio" in out and "@media" not in out and "color: blue" not in out, out)
    out = run("@PROBE /page.html | Scope | .tile:hover")
    check("a rule with several selectors ends at its own closing brace", "color: red" in out and "aspect-ratio" not in out, out)
    out = run("@PROBE /page.html | Scope | @media (max-width: 600px) > .card")
    check("a rule inside @media resolves through it", "color: blue" in out and "color: red" not in out and "SCOPE NOT RESOLVED" not in out, out)
    out = run("@PROBE /page.html | Scope | GAMES")
    check("a data constant array resolves by name to its closing bracket", "{ id: 1 }" in out and "const state" not in out and "SCOPE NOT RESOLVED" not in out, out)
    out = run("@PROBE /page.html | Scope | state")
    check("a data constant object resolves by name", "open: false" in out and "openDetail" not in out, out)
    out = run("@PROBE /page.html | TOC")
    check("the TOC lists CSS rules and data constants", all(s in out for s in (".card, .tile:hover {", "#modal .banner {", "@media (max-width: 600px) {", "const GAMES = [", "const state = {", "function openDetail")) and "color: red" not in out and "<p>hi</p>" not in out, out)
    out = run("@PROBE /app.js | TOC")
    check("a JS file's if-blocks stay out of the TOC", "function go" in out and "if (x)" not in out, out)
    out = run("@FILE /page.html", "@HUNK GAMES | add a game", "=== OLD ===", "    { id: 1 },", "=== NEW ===", "    { id: 1 },", "    { id: 2 },", "=== END ===")
    with open(os.path.join(WS, "page.html")) as f:
        text = f.read()
    check("a hunk scoped to a data constant applies inside it", "[OK]" in out and "{ id: 2 }" in text, out)
    out = run("@FILE /page.html", "@HUNK TOP | wrong ratio", "=== OLD ===", "  #modal .banner {", "    aspect-ratio: 16 / 9;", "  }", "=== NEW ===", "  #modal .banner {", "    aspect-ratio: 4 / 3;", "  }", "=== END ===")
    check("a TOP hunk that misses names the CSS rule around the closest match", "[MISMATCH]" in out and "[SCOPE HINT] the closest match sits in #modal .banner" in out and "@HUNK #modal .banner |" in out, out)
    out = run("@FILE /page.html", "@HUNK TOP | wrong body", "=== OLD ===", "  function openDetail(id) {", "    return GAMES[id + 1];", "  }", "=== NEW ===", "  function openDetail(id) {", "    return null;", "  }", "=== END ===")
    check("a TOP hunk that misses inside a function names the function", "[SCOPE HINT] the closest match sits in openDetail" in out, out)
    print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
