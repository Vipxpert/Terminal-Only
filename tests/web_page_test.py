# /llm_harness/tests/web_page_test.py
"""The web page's own script, run without a browser: web_page_steps.js stands in for the page and the server, opens Settings and the unfinished-work drawer, and clicks each control. Needs Node, or any engine named in WEB_PAGE_JS (the suite runner drops LLM_HARNESS names) that runs a file and prints the global OUT list."""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def main():
    engine = os.environ.get("WEB_PAGE_JS") or shutil.which("node")
    if not engine:
        print("SKIP needs node, or WEB_PAGE_JS")
        return 0
    with open(os.path.join(HERE, "..", "rust", "crates", "harness-desk", "src", "ui.html"), encoding="utf-8") as f:
        page = f.read()
    with open(os.path.join(HERE, "web_page_steps.js"), encoding="utf-8") as f:
        steps = f.read()
    script = page[page.rindex("<script>") + len("<script>"):page.rindex("</script>")]
    path = os.path.join(tempfile.mkdtemp(prefix="web-page-"), "page.js")
    with open(path, "w", encoding="utf-8") as f:
        f.write(steps.replace("\nPAGE\n", "\n" + script + "\n"))
    r = subprocess.run([engine, path], capture_output=True, text=True, encoding="utf-8", timeout=60)
    out = r.stdout + r.stderr
    print(out.strip())
    passed = sum(1 for line in out.splitlines() if line.startswith("PASS "))
    ok = r.returncode == 0 and "FAIL " not in out and passed >= 13
    if not ok:
        print("FAIL the page script: exit %s, %d checks passed" % (r.returncode, passed))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
