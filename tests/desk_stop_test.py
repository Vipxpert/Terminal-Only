# /llm_harness/tests/desk_stop_test.py
"""The desk's e key stops a run the user started with y: the runner's process ends, the chat gets a result (ran, exit "stopped") with the output so far, and the script is not offered again; a run still starting is left alone."""
import os, subprocess, sys, tempfile, time, json

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="deskstop-home-")
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:1500])


tmp = tempfile.mkdtemp(prefix="deskstop-")
hh.desk_dir = lambda: tmp
runs = os.path.join(tmp, "user_runs.json")
hh.user_runs_path = lambda: runs
item = {"id": "123-abcdef", "session": "s1", "ws": tmp, "script": "@LIST_DIR /"}
json.dump(item, open(hh.desk_item_path(item), "w"))

note = hh.desk_stop_run(item)
check("a run with no claim yet is left alone, with no result written", "still starting" in note and not os.path.exists(hh.desk_result_path(item)), note)

kw = {"start_new_session": True} if os.name != "nt" else {}
p = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"], **kw)
open(hh.desk_result_path(item) + ".claim", "w").write(str(p.pid))
open(hh.desk_live_path(item), "w").write("line one\nline two\n")
note = hh.desk_stop_run(item)
for _ in range(50):
    if p.poll() is not None:
        break
    time.sleep(0.1)
check("e ends the runner's process", p.poll() is not None, note)
res = hh.load_json(hh.desk_result_path(item), {}) or {}
check("the chat gets a result: ran, exit stopped, with the output so far", res.get("state") == "ran" and res.get("exit") == "stopped" and "line two" in res.get("output", []) and res["output"][0].startswith("[STOPPED]"), res)
check("the claim is gone and the tab says so", not os.path.exists(hh.desk_result_path(item) + ".claim") and note.startswith("stopped 123-abcdef"), note)
recs = [r for v in (hh.load_json(runs, {}) or {}).values() for r in v]
check("the stop reaches the chat's footer record", any("stopped by the user" in r.get("what", "") and "[STOPPED]" in r["lines"][0] for r in recs), recs)
check("a second e finds nothing to stop", "already ended" in hh.desk_stop_run(item))

# a run whose runner died: its claim names an ended process and its live file has output
item2 = {"id": "456-abcdef", "session": "s1", "ws": tmp, "script": "@LIST_DIR /"}
json.dump(item2, open(hh.desk_item_path(item2), "w"))
dead = subprocess.Popen([sys.executable, "-c", "pass"])
dead.wait()
open(hh.desk_result_path(item2) + ".claim", "w").write(str(dead.pid))
open(hh.desk_live_path(item2), "w").write("half way\n")
hh.desk_items = lambda session: [dict(hh.load_json(hh.desk_item_path(item2), {}), _result=hh.load_json(hh.desk_result_path(item2), None))]
hh.desk_feed_path = lambda session: os.path.join(tmp, "feed.json")
entries = hh.desk_entries("s1", tmp, {})
res2 = hh.load_json(hh.desk_result_path(item2), {}) or {}
check("a died run is recorded as interrupted, not offered again for y", res2.get("exit") == "interrupted" and not any(e["waiting"] for e in entries) and res2["output"][0].startswith("[INTERRUPTED]"), (res2, [(e["title"], e["waiting"]) for e in entries]))
check("its stale claim is dropped", not os.path.exists(hh.desk_result_path(item2) + ".claim"))

# a run with no claim and no output (never started, or Ctrl+C dropped its claim) still waits for y
item3 = {"id": "789-abcdef", "session": "s1", "ws": tmp, "script": "@LIST_DIR /"}
json.dump(item3, open(hh.desk_item_path(item3), "w"))
hh.desk_items = lambda session: [dict(item3, _result=None)]
entries = hh.desk_entries("s1", tmp, {})
check("a run with no claim still waits for y", any(e["waiting"] for e in entries) and not os.path.exists(hh.desk_result_path(item3)))
print("desk stop: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
