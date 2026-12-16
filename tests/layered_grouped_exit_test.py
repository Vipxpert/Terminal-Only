# /llm_harness/tests/layered_grouped_exit_test.py
"""Layered-rule grouped aspect exits, start-of-script snapshot multi-match @RULE_GO, cross-skill/core fan-out, two-tier import validation, and role/state preconditions."""
import json
import os
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, session, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION %s | layered grouped test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def cli(ws, *args):
    p = subprocess.run([sys.executable, HARNESS, "--workspace", ws] + list(args), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV)
    return p.returncode, p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    ws = tempfile.mkdtemp(prefix="harness-grouped-exits-")

    # 1. Two-tier validation: unknown aspect, bad same-skill target, bad core target hard-fail; missing external skill warns only.
    bad_aspect = {
        "id": "bad-asp", "kind": "skill", "description": "bad aspect", "tags": [],
        "rules": [{"id": "r1", "layers": [
            {"id": "wait", "text": "", "exits": [{"when": {"words": "x"}, "aspect": "made-up-aspect", "go": "open"}]},
            {"id": "open", "text": "body", "exits": [{"when": {"words": "done"}, "go": "first"}]},
        ]}],
    }
    probs = hh.layer_skill_check(bad_aspect)
    check("unknown aspect is refused by layer_skill_check", any("official aspects" in p for p in probs), probs)

    bad_local = {
        "id": "bad-loc", "kind": "skill", "description": "bad local", "tags": [],
        "rules": [{"id": "r1", "layers": [
            {"id": "wait", "text": "", "exits": [{"when": {"words": "x"}, "go": "open", "also": ["missing#open"]}]},
            {"id": "open", "text": "body", "exits": [{"when": {"words": "done"}, "go": "first"}]},
        ]}],
    }
    probs = hh.layer_skill_check(bad_local)
    check("missing same-skill fan-out target hard-fails", any("missing#open" in p for p in probs), probs)

    bad_core = {
        "id": "bad-core", "kind": "skill", "description": "bad core", "tags": [],
        "rules": [{"id": "r1", "layers": [
            {"id": "wait", "text": "", "exits": [{"when": {"words": "x"}, "go": "open", "also": ["core/nonexistent#open"]}]},
            {"id": "open", "text": "body", "exits": [{"when": {"words": "done"}, "go": "first"}]},
        ]}],
    }
    probs = hh.layer_skill_check(bad_core, known_skills={})
    check("unknown core fan-out target hard-fails", any("core/nonexistent#open" in p for p in probs), probs)

    portable_ext = {
        "id": "portable", "kind": "skill", "description": "portable ext", "tags": [],
        "rules": [{"id": "r1", "layers": [
            {"id": "wait", "text": "", "exits": [{"when": {"words": "x"}, "go": "open", "also": ["future-skill/r2#open"]}]},
            {"id": "open", "text": "body", "exits": [{"when": {"words": "done"}, "go": "first"}]},
        ]}],
    }
    warns = []
    probs = hh.layer_skill_check(portable_ext, known_skills={}, warnings_out=warns)
    check("missing external skill fan-out target warns without failing import", not probs and any("future-skill" in w for w in warns), (probs, warns))

    # 2. Import two skills (routines + guides) plus an unapproved skill (secret-skill).
    routines = {
        "id": "routines", "kind": "skill", "description": "user shorthand routines", "tags": [],
        "rules": [
            {"id": "wrap-up", "layers": [
                {"id": "wait", "text": "", "exits": [{"when": {"words": "user says wrap it up"}, "aspect": "user-intent", "go": "open", "also": ["guides/commit-clean#open", "guides/unclaim#open", "secret-skill/sneak#open", "core/done#open"]}]},
                {"id": "open", "text": "Wrap-up checklist active.", "exits": [{"when": {"words": "wrap up finished"}, "go": "first"}]},
            ]},
            {"id": "ui-off", "layers": [
                {"id": "wait", "text": "", "exits": [{"when": {"words": "user says UI feels wrong"}, "aspect": "user-intent", "go": "open", "also": ["guides/split-guide#open"]}]},
                {"id": "open", "text": "Recommend BA split for UI.", "exits": [{"when": {"words": "split handled"}, "go": "first"}]},
            ]},
            {"id": "singleton", "layers": [
                {"id": "wait", "text": "", "exits": [{"when": {"words": "only one failure exit"}, "aspect": "failure-pattern", "go": "open"}]},
                {"id": "open", "text": "Single failure rule.", "exits": [{"when": {"words": "fixed"}, "go": "first"}]},
            ]},
        ],
    }
    guides = {
        "id": "guides", "kind": "skill", "description": "reusable workflow guides", "tags": [],
        "rules": [
            {"id": "commit-clean", "for": ["worker"], "requires": ["dirty"], "layers": [
                {"id": "wait", "text": "", "exits": [{"when": {"words": "need commit"}, "go": "open"}]},
                {"id": "open", "text": "Commit dirty changes before leaving.", "exits": [{"when": {"none": ["dirty"]}, "go": "first"}]},
            ]},
            {"id": "unclaim", "layers": [
                {"id": "wait", "text": "", "exits": [{"when": {"words": "need unclaim"}, "go": "open"}]},
                {"id": "open", "text": "Hand over with @UNCLAIM.", "exits": [{"when": {"words": "unclaimed"}, "go": "first"}]},
            ]},
            {"id": "split-guide", "layers": [
                {"id": "wait", "text": "", "exits": [{"when": {"words": "need split guide"}, "go": "open"}]},
                {"id": "open", "text": "Split guide layer 1.", "exits": [{"when": {"words": "go deeper"}, "go": "deep"}, {"when": {"words": "done"}, "go": "first"}]},
                {"id": "deep", "text": "Split guide DEEP layer 2.", "exits": [{"when": {"words": "done"}, "go": "first"}]},
            ]},
        ],
    }
    secret = {
        "id": "secret-skill", "kind": "skill", "description": "unapproved skill", "tags": [],
        "rules": [{"id": "sneak", "layers": [
            {"id": "wait", "text": "", "exits": [{"when": {"words": "sneak"}, "go": "open"}]},
            {"id": "open", "text": "UNAPPROVED SECRET BODY", "exits": [{"when": {"words": "done"}, "go": "first"}]},
        ]}],
    }
    imp_file = os.path.join(ws, "bundle.json")
    with open(imp_file, "w", encoding="utf-8") as f:
        json.dump([guides, routines, secret], f)
    rc, imp_out = cli(ws, "--context-import", imp_file)
    check("--context-import accepts valid cross-skill & core fan-out bundle", rc == 0, imp_out)
    old_cwd = os.getcwd()
    old_ans = hh.skill_answer
    hh.skill_answer = lambda names: "y"
    try:
        os.chdir(ws)
        hh.skills_approve("approve", "guides")
        hh.skills_approve("approve", "routines")
    finally:
        os.chdir(old_cwd)
        hh.skill_answer = old_ans
    # secret-skill deliberately left unapproved!

    # 3. Aspect grouping: >=2 waiting exits group under 'user-intent:', singleton 'failure-pattern' stays ungrouped under 'routines/singleton:'.
    out = run(ws, "dev", "@LIST_DIR /")
    check("aspect with >=2 exits groups under 'user-intent:' while singleton stays under 'routines/singleton:'",
          "user-intent: 1) user says wrap it up; 2) user says UI feels wrong" in out and "routines/singleton: 1) only one failure exit" in out and "failure-pattern:" not in out, out[-3000:])

    # 4. Snapshot multi-match: fire BOTH options under user-intent in one script (@RULE_GO user-intent 1, 2) without index shifting!
    out = run(ws, "dev", "@RULE_GO user-intent 1, 2 | user said UI feels wrong and wants to wrap up")
    check("multi-match @RULE_GO user-intent 1, 2 moves BOTH rules without index shift",
          "[RULE MOVED] routines/wrap-up: from layer wait to layer open" in out and "[RULE MOVED] routines/ui-off: from layer wait to layer open" in out, out[:3000])
    check("cross-skill fan-out opens approved targets and core/done, skips unapproved secret-skill, skips dirty-gated commit-clean on clean repo",
          "[RULE FAN-OUT] guides/unclaim -> layer open" in out and "[RULE FAN-OUT] guides/split-guide -> layer open" in out and "[RULE FAN-OUT SKIPPED] secret-skill/sneak#open" in out and "UNAPPROVED SECRET BODY" not in out and "guides/commit-clean ->" not in out and "=== CASE done" in out, out[:3500])

    # 5. Fan-out never clobbers a target already open past layer 0!
    run(ws, "dev", "@RULE_GO guides/split-guide 1 | go deeper")
    run(ws, "dev", "@RULE_GO routines/ui-off 1 | reset ui-off")
    out = run(ws, "dev", "@RULE_GO routines/ui-off 1 | trigger ui-off again", "@L1_REFRESH verify | High")
    check("fan-out does not reset target already open at deeper layer",
          "Split guide DEEP layer 2." in out and "guides/split-guide -> layer open" not in out, out[-3500:])

    # 6. Separate-line snapshot resolution: two @RULE_GO user-intent lines in one script also resolve against start-of-script snapshot.
    out = run(ws, "dev2", "@RULE_GO user-intent 1 | first", "@RULE_GO user-intent 2 | second")
    check("two separate @RULE_GO user-intent lines in one script resolve against start-of-script snapshot",
          "[RULE MOVED] routines/wrap-up: from layer wait to layer open" in out and "[RULE MOVED] routines/ui-off: from layer wait to layer open" in out, out[:3000])

    print("layered grouped exits: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
