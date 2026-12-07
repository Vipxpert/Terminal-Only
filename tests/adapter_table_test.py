# /llm_harness/tests/adapter_table_test.py
"""README drift test for llm_harness: the escape-route table in README.md (between the capabilities:begin and capabilities:end markers) must equal the one built from adapters/capabilities.json, so a change to the declarations cannot leave the README claiming other coverage. Run with --write to rewrite the README's table from the file."""
import json, os, re, sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CAPS = os.path.join(REPO, "adapters", "capabilities.json")
README = os.path.join(REPO, "docs", "auto-shell.md")
BEGIN, END = "<!-- capabilities:begin -->", "<!-- capabilities:end -->"
NAMES = {"claude-code": "Claude Code", "codex": "Codex", "antigravity": "Antigravity", "opencode": "OpenCode"}


def cell(caps, route):
    v = caps.get("routes", {}).get(route)
    if v is None:
        return "not declared"
    if v == "hook":
        if route in ((caps.get("live") or {}).get("routes") or []):
            return "hook, live-proven"
        return "hook, offline test" if caps.get("offline") else "hook"
    if v == "outside-hook":
        return "**gap**: outside the hook"
    if v == "none":
        return "no such tool"
    return v


def table():
    with open(CAPS, encoding="utf-8") as f:
        data = json.load(f)
    hosts = [h for h in data if not h.startswith("_")]
    routes = []
    for h in hosts:
        routes += [r for r in data[h].get("routes", {}) if r not in routes]
    lines = ["| Route | " + " | ".join(NAMES.get(h, h) for h in hosts) + " |", "|---|" + "---|" * len(hosts)]
    for r in routes:
        lines.append("| `%s` | " % r + " | ".join(cell(data[h], r) for h in hosts) + " |")
    return "\n".join(lines)


def cells(block):
    """The table rows as lists of cell texts, separator cells as '---', blank lines dropped."""
    rows = []
    for line in block.replace("\r\n", "\n").split("\n"):
        line = line.strip()
        if not line:
            continue
        parts = [c.strip() for c in line.strip("|").split("|")] if line.startswith("|") else [line]
        rows.append(["---" if re.match(r"^:?-+:?$", c) else c for c in parts])
    return rows


def main():
    with open(README, encoding="utf-8") as f:
        text = f.read()
    if BEGIN not in text or END not in text:
        print("FAIL README.md has no %s ... %s block" % (BEGIN, END))
        return 1
    head, rest = text.split(BEGIN, 1)
    old, tail = rest.split(END, 1)
    new = "\n" + table() + "\n"
    if "--write" in sys.argv[1:]:
        with open(README, "w", encoding="utf-8", newline="\n") as f:
            f.write(head + BEGIN + new + END + tail)
        print("WROTE the README's escape-route table from adapters/capabilities.json")
        return 0
    # Comment (constraint): the owner's editor pads Markdown table columns (seen 2026-12-06), so the check compares each cell's text and the shape of the separator row, not the spaces between the bars
    ok = cells(old) == cells(new)
    print("%s the README's escape-route table matches adapters/capabilities.json" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    expected:\n    " + new.strip().replace("\n", "\n    "))
        print("    rerun with --write to update docs/auto-shell.md")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
