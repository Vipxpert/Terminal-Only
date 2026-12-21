# /llm_harness.swarm-readme-intro-integrate/tools/cargo_errs.py
"""Compact list of rustc errors from `cargo ... --message-format json` on stdin.

Usage: cargo check --message-format json 2>/dev/null | python3 tools/cargo_errs.py [file-substring] [--max N]
Each error: file:line:col message, the code line, then labels and the 'defined here' spans (one line each).
"""
import json
import sys


def main():
    filt = [a for a in sys.argv[1:] if not a.startswith("--") and not a.isdigit()]
    mx = int(sys.argv[sys.argv.index("--max") + 1]) if "--max" in sys.argv else 10 ** 6
    n = 0
    for line in sys.stdin:
        try:
            m = json.loads(line)
        except ValueError:
            continue
        msg = m.get("message") if m.get("reason") == "compiler-message" else None
        if not msg or msg.get("level") != "error" or not msg.get("spans"):
            continue
        prim = [s for s in msg["spans"] if s.get("is_primary")] or msg["spans"]
        p = prim[0]
        if filt and not any(f in p["file_name"] for f in filt):
            continue
        n += 1
        if n > mx:
            continue
        code = (p.get("text") or [{}])[0].get("text", "").strip()
        print("%s:%d:%d %s" % (p["file_name"].split("src/engine/")[-1], p["line_start"], p["column_start"], msg["message"]))
        print("    | " + code[:220])
        for s in msg["spans"]:
            if s.get("label") and s is not p:
                print("    > %s:%d %s" % (s["file_name"].split("src/engine/")[-1], s["line_start"], s["label"][:160]))
        if p.get("label"):
            print("    ^ " + p["label"][:200])
        seen = set()
        for c in msg.get("children", []):
            for s in c.get("spans", []):
                t = (s.get("text") or [{}])[0].get("text", "").strip()
                if (s["file_name"], s["line_start"], c["message"][:40]) in seen:
                    continue
                seen.add((s["file_name"], s["line_start"], c["message"][:40]))
                if c["message"].startswith("function defined here") or c["message"].startswith("method defined here") or c["message"].startswith("associated function defined here"):
                    print("    def %s:%d %s" % (s["file_name"].split("src/engine/")[-1], s["line_start"], t[:220]))
                elif s.get("suggested_replacement") is not None:
                    print("    fix: %s -> %r" % (c["message"][:80], s["suggested_replacement"][:120]))
            if not c.get("spans") and c["message"].startswith(("expected", "found")):
                print("    note: " + c["message"][:200])
    print("errors: %d" % n)


if __name__ == "__main__":
    main()
