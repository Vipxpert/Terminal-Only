# /llm_harness/tests/layer_rest_test.py
"""Layered resting text test: one check for every layered kind keeps the text shown before anything opens a rule short; a chat's note that is long and flat is refused with the ' || ' template, a briefed one is kept, a stray pipe after a note id is dropped, a skill rule with a long first layer is a problem, and standing rules and knowledge are left out."""
import os
from harness_source import project_dir
MEMORY_DIR = project_dir()
import subprocess
import sys
import tempfile
import importlib.util

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="rest-home-")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-700:]))


ws = tempfile.mkdtemp(prefix="rest-")
os.chdir(ws)
spec = importlib.util.spec_from_file_location("hh_rest", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except ImportError:
    h = None
    print("SKIP layer_rest in-process checks (the Rust test suite_ports::layer_rest has them)")
long_text = "Todo: " + "x" * 200
if h is not None:
    check("a long flat note is a problem, with the ' || ' template", h.layer_rest_problem(h.note_rule({"id": "N001", "text": long_text})) and "||" in h.layer_rest_problem(h.note_rule({"id": "N001", "text": long_text}))[0])
    check("a briefed note is not", h.layer_rest_problem(h.note_rule({"id": "N001", "text": "Todo || " + "x" * 200})) == [])
    check("a note behind a condition shows nothing until it holds, so it is not", h.layer_rest_problem(h.note_rule({"id": "N001", "text": "(when: failed) " + "x" * 200})) == [])
    skill = {"id": "sk", "rules": [{"id": "r1", "kind": "skill", "layers": [{"id": "a", "text": "y" * 200}]}]}
    check("a skill rule with a long first layer is a problem", any("at most" in p for p in h.layer_skill_check(skill)), h.layer_skill_check(skill))
    check("standing rules and knowledge are left out", h.layer_rest_problem({"id": "L1-X", "kind": "rule", "layers": [{"id": "full", "text": "z" * 500}]}) == [] and h.layer_rest_problem({"id": "k", "kind": "knowledge", "layers": [{"id": "title", "text": "z" * 500}]}) == [])
env = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1", LLM_HARNESS_WORK_MODE="collab")


def run(body):
    return subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION alpha | alpha\n%s\n" % (ws, body), capture_output=True, text=True, env=env).stdout


out = run("@NOTE_ADD own | " + long_text)
check("a chat's long flat note is refused and not added", "[NOTE REFUSED]" in out and "N001" not in open(os.path.join(ws, MEMORY_DIR, "notes.md")).read() if os.path.exists(os.path.join(ws, MEMORY_DIR, "notes.md")) else "[NOTE REFUSED]" in out, out[-1500:])
out = run("@NOTE_ADD own | Todo (test) || " + "x" * 200)
check("a briefed one is added", "[NOTE ADDED]" in out, out[-1500:])
nid = out.split("[NOTE ADDED] ")[1].split()[0]
out = run("@NOTE_EDIT %s | Todo (test) || done soon" % nid)
text = open(os.path.join(ws, MEMORY_DIR, "notes.md")).read()
check("a pipe right after the note id is dropped", "[NOTE EDITED]" in out and "| Todo (test)" not in text and "Todo (test) || done soon" in text, (out[-800:], text[-400:]))
out = run("@NOTE_EDIT %s %s" % (nid, long_text))
check("an edit to a long flat text is refused and the note is unchanged", "[NOTE REFUSED]" in out and "done soon" in open(os.path.join(ws, MEMORY_DIR, "notes.md")).read(), out[-1500:])
print("layer rest: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
