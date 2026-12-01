# /llm_harness/tests/resource_claim_test.py
"""Resource-claim test: a scope entry that is a name, not a path (resource:test-db), is claimed like a path: a second session claiming the same name is refused and a different name is accepted. Temp folder, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
COUNT = [0]


def run(ws, session, body):
    COUNT[0] += 1
    text = "@SCRIPT [P: resource %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-res-")
    ok = []
    run(ws, "beta", "@LIST_DIR /")
    first = run(ws, "alpha", "@SCOPE test database | resource:test-db")
    clash = run(ws, "beta", "@SCOPE same database | resource:test-db")
    other = run(ws, "beta", "@SCOPE other database | resource:other-db")
    a = "[SCOPE] alpha scope set" in first and "[SCOPE REFUSED]" in clash and "resource:test-db" in clash
    print("%s the same resource name cannot be claimed twice" % ("PASS" if a else "FAIL"))
    if not a:
        print("    ..." + (first + clash)[-1000:].replace("\n", "\n    "))
    ok.append(a)
    b = "[SCOPE] beta scope set" in other and "[SCOPE REFUSED]" not in other
    print("%s a different resource name is accepted" % ("PASS" if b else "FAIL"))
    if not b:
        print("    ..." + other[-1000:].replace("\n", "\n    "))
    ok.append(b)
    sys.exit(0 if all(ok) else 1)


if __name__ == "__main__":
    main()
