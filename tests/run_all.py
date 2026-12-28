# /llm_harness/tests/run_all.py
"""Runs every suite in this folder (the *_test.py files) one after another and prints one summary line per suite and a total.

Usage: python tests/run_all.py [path to harness.py]
Without an argument each suite tests the installed copy (~/.llm_harness/harness.py); with one, every suite tests that file, which is what the GitHub Actions workflow does. Exit code 0 only when every suite passed.
"""
from concurrent.futures import ThreadPoolExecutor, as_completed
import glob, os, re, subprocess, sys, tempfile, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
KINDS = ("PASS", "FAIL", "SKIP")
RUST_TEST = re.compile(r"the Rust test ([A-Za-z_]\w*)::([A-Za-z_]\w*)")


def in_rust(out):
    """The Rust tests a skip-only suite names for its checks, and which of them the crate does not hold, found by name: module file <module>.rs or <module>/mod.rs, holding 'fn <name>('."""
    named, missing = [], []
    for line in (l for l in out.splitlines() if l.startswith("SKIP ")):
        m = RUST_TEST.search(line)
        if not m:
            return [], ["(a skip names no Rust test) " + line[5:90]]
        named.append("%s::%s" % m.groups())
        files = glob.glob(os.path.join(HERE, "..", "rust", "crates", "*", "src", "**", m.group(1) + ".rs"), recursive=True) + glob.glob(os.path.join(HERE, "..", "rust", "crates", "*", "src", "**", m.group(1), "mod.rs"), recursive=True)
        if not any(re.search(r"\bfn %s\s*\(" % m.group(2), open(f, encoding="utf-8", errors="replace").read()) for f in files):
            missing.append(named[-1])
    return named, missing






HOST_VARS = ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")
# Comment (decision): seen 2026-12-14: a suite run from the desk tab inherited its LLM_HARNESS_COLOR and desk session, so 240 checks read coloured output and failed; every LLM_HARNESS_ variable of the caller is dropped, and LLM_SUITE_RUN (outside that prefix) survives tests that drop the prefix themselves, so no real tab opens
# Comment (decision): LLM_HARNESS_BIN names the program under test (set by tools/rust_suite.sh), not the caller's chat state, so it survives; dropping it made tests/rust_cli_test.py skip itself
SUITE_ENV = dict({k: v for k, v in os.environ.items() if k not in HOST_VARS and (k == "LLM_HARNESS_BIN" or not k.startswith("LLM_HARNESS_"))}, LLM_SUITE_RUN="1", LLM_HARNESS_AUTO_WAIT_SECS="3", LLM_SKIP_DOCKER="1", LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="harness-suite-home-"), LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_WORK_MODE="collab", LLM_HARNESS_ROLE="developer")


import json, tempfile, shutil

# Comment (workaround): suites write '@RUN python ...' as a Windows user would; a Linux box or sandbox with only python3 failed seven run suites with exit 127 (2026-12-19), so a 'python' link to this interpreter is put first on their PATH there
if not shutil.which("python"):
    _shim = tempfile.mkdtemp(prefix="harness-suite-python-")
    try:
        os.symlink(sys.executable, os.path.join(_shim, "python"))
        SUITE_ENV["PATH"] = _shim + os.pathsep + SUITE_ENV.get("PATH", "")
    except OSError:
        pass

# Comment (decision): the slowest suites decide the wall time, so they start first; their last durations are kept in the temp folder, outside the repository, and a suite never timed counts as slow so a new one is not left for last
TIMES_PATH = os.path.join(tempfile.gettempdir(), "llm_harness_suite_times.json")


def load_times():
    try:
        with open(TIMES_PATH, "r", encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def save_times(times):
    try:
        merged = load_times()
        merged.update(times)
        with open(TIMES_PATH, "w", encoding="utf-8") as f:
            json.dump(merged, f)
    except OSError:
        pass


def main():
    harness = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else None
    if harness and not os.path.isfile(harness):
        print("no such file: " + harness)
        return 2
    suites = [s for s in sorted(glob.glob(os.path.join(HERE, "*_test.py"))) if not sys.argv[2:] or any(w in os.path.basename(s) for w in sys.argv[2:])]
    known, times = load_times(), {}
    suites.sort(key=lambda p: -float(known.get(os.path.basename(p)[:-len("_test.py")], 999)))
    total = dict.fromkeys(KINDS, 0)
    failed, skipped, ported = [], [], []
    lock = threading.Lock()
    started = time.time()

    # Comment (constraint): agent_restrict runs its sandbox tests in real Docker containers once Docker is up, and in the full suite it passed the 180 s limit (2026-12-06), so it gets a longer one
    # Comment (constraint): role_gate took 227 s and storage_move 180 s with every check passing while the computer was busy (2026-12-28)
    SLOW = {"agent_restrict": 600, "trust_review": 600, "role_gate": 480, "storage_move": 480}

    # Comment (workaround): a suite that sends @MESSAGE without handling the sender's reply wait would block until its own timeout; LLM_HARNESS_AUTO_WAIT_SECS caps that wait at a few seconds. Suites that test the wait set their own value.
    def run_suite(path):
        name = os.path.basename(path)[:-len("_test.py")]
        begun = time.time()
        try:
            p = subprocess.run([sys.executable, path] + ([harness] if harness else []), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=SLOW.get(name, 180), env=SUITE_ENV)
            out, code = p.stdout.decode("utf-8", "replace").replace("\r", ""), p.returncode
        except subprocess.TimeoutExpired:
            out, code = "timed out after %d s\n" % SLOW.get(name, 180), 1
        counts = dict((k, len(re.findall(r"(?m)^%s " % k, out))) for k in KINDS)
        bad = code != 0 or counts["FAIL"] > 0 or (counts["PASS"] == 0 and counts["SKIP"] == 0)
        return name, time.time() - begun, out, counts, bad

    workers = min(len(suites) or 1, max(8, 2 * (os.cpu_count() or 4)))
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = [pool.submit(run_suite, p) for p in suites]
        for fut in as_completed(futures):
            name, elapsed, out, counts, bad = fut.result(); times[name] = elapsed
            with lock:
                for k in KINDS:
                    total[k] += counts[k]
                # Comment (decision): a suite that skipped every check and passed none used to print 'ok' and count toward ALL SUITES PASSED, so a suite that never ran (rust_cli without its binary) hid among green ones; it shows as SKIP with its reason and is named at the end
                none_ran = not bad and counts["PASS"] == 0
                print("%s %-16s PASS %-3d FAIL %-3d SKIP %-3d (%.1fs)" % ("FAIL" if bad else ("SKIP" if none_ran else "ok  "), name, counts["PASS"], counts["FAIL"], counts["SKIP"], elapsed))
                sys.stdout.flush()
                if bad:
                    failed.append(name)
                    print("    " + out.rstrip().replace("\n", "\n    "))
                elif none_ran:
                    # Comment (decision): cli-redesign (PM-362, 2026-12-24): a suite whose checks moved into Rust tests skips them all by design; it counts only when every skip names a Rust test the crate holds by that name, so a renamed or deleted test makes it not passed again
                    named, missing = in_rust(out)
                    if named and not missing:
                        ported.append(name)
                        continue
                    skipped.append(name)
                    print("    " + "\n    ".join(l for l in out.splitlines() if l.startswith("SKIP ")))
                    if missing and named:
                        print("    not in the Rust crate: " + ", ".join(missing))
    save_times(times)
    print("")
    print("%d suite(s), %d check(s) passed, %d failed, %d skipped, %.0fs" % (len(suites), total["PASS"], total["FAIL"], total["SKIP"], time.time() - started))
    if ported:
        print("IN RUST (every check is a Rust test the crate holds by the name the suite gives): " + ", ".join(sorted(ported)))
    if skipped:
        print("SKIPPED (no check ran): " + ", ".join(skipped))
    if failed:
        print("FAILED: " + ", ".join(failed))
        return 1
    # Comment (decision): cli-redesign (PM-294, 2026-12-24): desk_friction skipped itself under tools/rust_suite.sh for want of an engine and the run still read as passed; a suite that ran no check is not a pass
    if skipped:
        print("NOT PASSED: no check ran in " + ", ".join(skipped))
        return 1
    print("ALL SUITES PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
