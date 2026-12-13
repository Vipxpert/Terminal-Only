# /llm_harness/tests/probes/swarm_detached_probe.py
"""Live probe, run by hand (not part of the suite): starts an existing swarm worker's --swarm-run loop detached through the installed harness's own swarm_spawn and swarm_env, exactly as a leader's @SPLIT does, but from this console instead of from the leader's host, so a worker that dies only when its leader's host starts it can be told apart from one that dies anyway.
Usage: python tests/probes/swarm_detached_probe.py <leader workspace> <worker name>"""
import importlib.util
import os
import sys

if __name__ == "__main__":
    path = os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
    spec = importlib.util.spec_from_file_location("harness_probe", path)
    hh = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(hh)
    ws, name = sys.argv[1], sys.argv[2]
    hh.enter_workspace(ws)
    w = (hh.load_json(hh.swarm_path(), {}) or {}).get(name) or {}
    run = hh.load_json(hh.swarm_run_path(name), {}) or {}
    print("worker %s: state %s, leader %s, log %s" % (name, w.get("state"), w.get("leader"), run.get("log")))
    pid, err = hh.swarm_spawn([sys.executable, path, "--workspace", os.path.abspath("."), "--swarm-run", name], os.path.abspath("."), hh.swarm_env(w.get("leader") or "", name), run["log"])
    print("started pid %s%s" % (pid, " (%s)" % err if err else ""))
