# /llm_harness.swarm-readme-intro-integrate/tests/redo_markers_test.py
"""2026-12-19: two chats guessed @REDO's closing marker, since the refusals offering @REDO named only its first two. The documented markers still work, a guessed '=== [END REDO] ===' closes a correction too, the hunk's own '=== END ===' inside corrected text never does, and a broken correction shows the whole shape. Imports the given harness."""
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="redo-markers-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
try:
    import harness as hh  # noqa: E402
except ImportError:
    print("SKIP redo markers (in-process; the Rust test suite_ports::redo_markers has these checks)")
    sys.exit(0)

g = hh.run_git.__globals__
SAVED = "@FILE /a.py\n@HUNK f | x\n=== OLD ===\n    a = 1\n=== NEW ===\n    a = 2\n=== END ===\n@RUN python3 a.py"
g["find_run"] = lambda n: {"payload": SAVED}
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def redo(*corr):
    return g["expand_redo"]("@REDO 7\n" + "\n".join(corr))


txt, err = redo("--- [OLD TEXT] ---", "    a = 2", "+++ [NEW TEXT] +++", "    a = 3", "=== [END TEXT] ===")
check("the documented markers correct the saved script", err is None and "    a = 3" in txt and "    a = 2" not in txt, (txt, err))
txt, err = redo("--- [OLD TEXT] ---", "    a = 2", "+++ [NEW TEXT] +++", "    a = 3", "=== [END REDO] ===")
check("a guessed '=== [END REDO] ===' closes a correction too", err is None and "    a = 3" in txt, (txt, err))
txt, err = redo("--- [OLD TEXT] ---", "    a = 1", "=== NEW ===", "    a = 2", "=== END ===", "+++ [NEW TEXT] +++", "    a = 5", "=== NEW ===", "    a = 2", "=== END ===", "=== [END TEXT] ===")
check("a hunk's own markers inside the corrected text stay text", err is None and "    a = 5" in txt and txt.count("=== END ===") == 1, (txt, err))
txt, err = redo("--- [OLD TEXT] ---", "    a = 2", "=== NEW ===", "    a = 3", "=== END ===")
check("a correction with no NEW TEXT marker is refused with the whole shape", err is not None and "=== [END TEXT] ===" in err and "the new text" in err, err)
print("redo markers: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
