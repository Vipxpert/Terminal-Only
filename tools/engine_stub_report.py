# /llm_harness.swarm-readme-intro-integrate/tools/engine_stub_report.py
"""Lists every stand-in in rust/crates/harness-core/src/engine/*/stubs.rs and where its real definition lives, if anywhere.

Usage: python3 tools/engine_stub_report.py [--sigs]
Each line: <range> <kind> <name> -> <real module path or MISSING> ; --sigs adds the stub's and the real signature.
"""
import os
import re
import sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "rust", "crates", "harness-core", "src", "engine")
ITEM = re.compile(r"^\s*pub\s+(?:\(crate\)\s+)?(fn|static|const|struct|enum|type)\s+([A-Za-z_][A-Za-z0-9_]*)")
USE = re.compile(r"^\s*pub\s+use\s+([^;]+);")


def defs_in(path):
    out = []
    with open(path, encoding="utf-8") as fh:
        lines = fh.readlines()
    for i, line in enumerate(lines):
        m = ITEM.match(line)
        if m:
            sig = line.strip()
            j = i
            while "{" not in sig and ";" not in sig and j + 1 < len(lines) and j - i < 8:
                j += 1
                sig += " " + lines[j].strip()
            out.append((m.group(1), m.group(2), sig.split("{")[0].strip(), i + 1))
    return out


def module_path(path):
    rel = os.path.relpath(path, ROOT).replace(os.sep, "/")[:-3]
    parts = [p for p in rel.split("/") if p != "mod"]
    return "crate::engine::" + "::".join(parts)


# Comment (decision): readme-intro's brief: one copy of l1_cases/case_signals/case_index (r4b) and of merge_tokens_text (crate::state)
PREFER = {
    "l1_cases": "crate::engine::r4b::cases",
    "case_signals": "crate::engine::r4b::cases",
    "case_index": "crate::engine::r4b::cases",
    "merge_tokens_text": "crate::state",
}


def item_span(lines, i):
    """(first line, last line) of the stub item starting at line i, with the comment and attribute lines right above it."""
    depth = 0
    j = i
    seen = False
    while j < len(lines):
        for ch in lines[j]:
            if ch == "{" or ch == "(":
                depth += 1
                seen = True
            elif ch == "}" or ch == ")":
                depth -= 1
        stripped = lines[j].rstrip()
        if depth <= 0 and (stripped.endswith(";") or (seen and stripped.endswith("}"))):
            break
        j += 1
    k = i
    while k > 0 and lines[k - 1].strip().startswith(("//", "#[")) and not lines[k - 1].strip().startswith(("//!", "#![")):
        k -= 1
    return k, j


def emit(real, stubs, outdir):
    os.makedirs(outdir, exist_ok=True)
    for p in sorted(stubs):
        rng = os.path.basename(os.path.dirname(p))
        with open(p, encoding="utf-8") as fh:
            lines = fh.readlines()
        drop = {}
        uses = []
        for kind, name, _sig, line in defs_in(p):
            hits = [h[0] for h in real.get(name, []) if not h[0].startswith("crate::engine::" + rng + "::stubs")]
            if name in PREFER:
                hits = [PREFER[name]]
            if not hits:
                continue
            k, j = item_span(lines, line - 1)
            for n in range(k, j + 1):
                drop[n] = True
            uses.append("pub use %s::%s;\n" % (hits[0], name))
        body = [ln for n, ln in enumerate(lines) if n not in drop]
        # keep the header (comments and inner attributes and use lines) first, then the re-exports
        head = 0
        while head < len(body) and (body[head].strip() == "" or body[head].lstrip().startswith(("//", "#!", "use ", "pub use "))):
            head += 1
        out = body[:head] + ["\n// Re-exports of the real definitions (the ranges are merged)\n"] + uses + ["\n"] + body[head:]
        text = re.sub(r"\n{3,}", "\n\n", "".join(out))
        with open(os.path.join(outdir, rng + "_stubs.rs"), "w", encoding="utf-8") as fh:
            fh.write(text)
        print("%s: %d re-exported, %d lines left" % (rng, len(uses), text.count("\n")))


def dups(real):
    for name, hits in sorted(real.items()):
        mods = sorted(set(h[0] for h in hits))
        if len(mods) > 1 and name != "tests" and not name.startswith("test_"):
            print("DUP %s: %s" % (name, ", ".join("%s:%d" % (h[0], h[2]) for h in hits)))


def main():
    sigs = "--sigs" in sys.argv
    real = {}
    stubs = []
    for dirpath, _dirs, files in os.walk(ROOT):
        for f in sorted(files):
            if not f.endswith(".rs"):
                continue
            p = os.path.join(dirpath, f)
            if f == "stubs.rs":
                stubs.append(p)
                continue
            for kind, name, sig, line in defs_in(p):
                real.setdefault(name, []).append((module_path(p), sig, line))
    if "--dups" in sys.argv:
        dups(real)
        return
    if "--emit" in sys.argv:
        emit(real, stubs, sys.argv[sys.argv.index("--emit") + 1])
        return
    found = missing = 0
    for p in sorted(stubs):
        rng = os.path.basename(os.path.dirname(p))
        for kind, name, sig, line in defs_in(p):
            hits = [h for h in real.get(name, []) if not h[0].startswith("crate::engine::" + rng + "::stubs")]
            if hits:
                found += 1
                where = ", ".join("%s:%d" % (h[0], h[2]) for h in hits)
            else:
                missing += 1
                where = "MISSING"
            print("%s %s %s L%d -> %s" % (rng, kind, name, line, where))
            if sigs:
                print("    stub: " + sig)
                for h in hits:
                    print("    real: " + h[1])
    print("stubs with a real definition: %d, without: %d" % (found, missing))


if __name__ == "__main__":
    main()
