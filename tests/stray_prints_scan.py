# /llm_harness/tests/stray_prints_scan.py
"""Inventory of 'if -> print' lines in harness.py, to move them onto the layered engine: every print() under an if, with its function, line, condition and text, sorted into guidance (tells the AI what to do: a rule in all but name), state (a === footer line with no instruction) and outcome (reports what a directive just did). python3 tests/stray_prints_scan.py [harness.py] [--list guidance|state|outcome]."""
import ast, collections, os, re, sys

GUIDE = re.compile(r"send @|@L1_REFRESH|for the AI|-> |tell the user|ask the user|\bnever\b|do not|don't|must|should|instead|first:|then send|reply in|answer the user", re.I)


def segment(lines, node):
    """ast.get_source_segment splits the whole file on every call (minutes on harness.py); this slices the pre-split lines, whose ast offsets count UTF-8 bytes."""
    a, b = node.lineno - 1, node.end_lineno - 1
    first, last = lines[a].encode("utf-8"), lines[b].encode("utf-8")
    if a == b:
        return first[node.col_offset:node.end_col_offset].decode("utf-8", "replace")
    return first[node.col_offset:].decode("utf-8", "replace") + "".join(lines[a + 1:b]) + last[:node.end_col_offset].decode("utf-8", "replace")


def text_of(node, lines):
    seg = segment(lines, node)
    m = re.search(r"\"((?:[^\"\\]|\\.)*)\"|'((?:[^'\\]|\\.)*)'", seg)
    return (m.group(1) or m.group(2) or "") if m else seg[:120]


# prints that are not standing state, so they stay where they are: a directive's own output, a one-time event, or an engine that already prints rules
EXEMPT_FUNCTIONS = {
    "execute_rule_op": "the output of @RULES, @RULE_EXPAND and @RULE_DISCARD",
    "layer_rule_go": "the outcome of @RULE_GO",
    "touch_session": "one-time claim, handoff and merge events, printed as the registry changes",
    "print_footer_notes": "notes, layered rules already, printed by their own engine",
    "footer_rules_print": "the footer rule engine itself",
    "handshake": "the output of @HANDSHAKE",
    "desk_cli": "the output of the user's --desk command",
    "skills_cli": "the output of the user's --skills command",
    "desk_deliver_done_runs": "a script the user ran in the desk tab, delivered once (an event)",
    "user_runs_line": "the user's words from their terminal, delivered once (an event)",
    "checkpoint_highlight": "the prompt-start notice the host hook prints, not the footer",
    "print_auto_line": "the AUTO protocol line that ends a run",
}
EXEMPT_TEXT = {
    "=== llm_harness v": "the run's header",
    "=== goal, notes and standing rules": "the standing rules engine (print_footer_body)",
    "=== L1 CONTRACT": "the standing rules engine (print_footer_body)",
    "=== WAITS THIS RUN": "the waits this run ended (an event)",
    "=== PART %d of %d": "where a split output continues (an event of this run)",
}


def kind(text, fn=""):
    t = text.strip()
    if fn in EXEMPT_FUNCTIONS or any(t.startswith(p) for p in EXEMPT_TEXT):
        return "exempt"
    # Comment (decision): owner 2026-12-12, sorting the guidance: a === line is a footer line whatever it says, so it belongs in a footer rule (state); a line beginning '->' or '[TAG]' is printed with an event of this run (a refusal, a result) and its advice belongs beside that event (guidance, listed but not limited)
    if t.startswith("==="):
        return "state"
    if GUIDE.search(t):
        return "guidance"
    return "outcome"


def scan(path):
    src = open(path, encoding="utf-8").read()
    tree, lines = ast.parse(src), src.splitlines(True)
    parent = {}
    for p in ast.walk(tree):
        for c in ast.iter_child_nodes(p):
            parent[c] = p
    out = []
    for n in ast.walk(tree):
        if not (isinstance(n, ast.Call) and isinstance(n.func, ast.Name) and n.func.id == "print" and n.args):
            continue
        cond, fn, fnode, p = None, "(module)", None, parent.get(n)
        while p is not None:
            if cond is None and isinstance(p, ast.If):
                cond = segment(lines, p.test) or "?"
            if isinstance(p, (ast.FunctionDef, ast.AsyncFunctionDef)):
                fn, fnode = p.name, p
                break
            p = parent.get(p)
        # Comment (decision): a line printed after 'if ...: return' is as conditional as one under an if (TRUST NOT CARRIED OVER hid that way), so an earlier guarded return in the same function counts as its condition
        if cond is None and fnode is not None:
            guard = next((g for g in ast.walk(fnode) if isinstance(g, ast.If) and g.lineno < n.lineno and any(isinstance(r, ast.Return) for b in g.body for r in ast.walk(b))), None)
            if guard is not None:
                cond = "not (%s), returned before" % (segment(lines, guard.test) or "?")
        if cond is None:
            continue
        text = text_of(n.args[0], lines)
        out.append({"line": n.lineno, "fn": fn, "cond": " ".join(cond.split())[:90], "text": text[:140], "kind": kind(text, fn)})
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    path = args[0] if args else os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
    rows = scan(path)
    want = sys.argv[sys.argv.index("--list") + 1] if "--list" in sys.argv else None
    if want:
        for r in rows:
            if r["kind"] == want:
                print("%6d %-28s if %s\n        %s" % (r["line"], r["fn"][:28], r["cond"], r["text"]))
        return
    by = collections.Counter(r["kind"] for r in rows)
    print("conditional prints: %d (guidance %d, state %d, outcome %d, exempt %d)" % (len(rows), by["guidance"], by["state"], by["outcome"], by["exempt"]))
    fns = collections.Counter(r["fn"] for r in rows if r["kind"] in ("guidance", "state"))
    print("functions holding the most guidance and state prints:")
    for fn, n in fns.most_common(25):
        print("  %4d  %s" % (n, fn))


if __name__ == "__main__":
    main()
