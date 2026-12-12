# /llm_harness/tests/signal_map.py
"""The signal map, read from the code itself so it never goes stale: each group of the signal table with its signals, their meaning, the line of each check (_sig_<name>) and the footer lines each one drives (@footer_rule, _foot_ functions), with their lines. Not a test: python3 tests/signal_map.py [harness.py]."""
import importlib.util, os, sys, tempfile


def load(path):
    os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-signalmap-home-"))
    spec = importlib.util.spec_from_file_location("lh_signal_map", path)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def where(fn):
    return "harness.py:%d %s" % (fn.__code__.co_firstlineno, fn.__name__)


def signal_map(m):
    """-> [(group, about, [(name, meaning, check, [(footer tag, its function)])])], in table order."""
    users = {}
    for tag, (sigs, fn) in m.FOOTER_RULES.items():
        for s in sigs:
            users.setdefault(s, []).append((tag, where(fn)))
    out = []
    for group, about in m.SIGNAL_SECTIONS.items():
        rows = [(n, m.LAYER_SIGNALS[n], where(m.SIGNAL_CHECKS[n]), users.get(n, [])) for n in m.LAYER_SIGNALS if m.SIGNAL_GROUP.get(n) == group]
        out.append((group, about, rows))
    return out


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
    m = load(path)
    for group, about, rows in signal_map(m):
        print("[%s] %s" % (group, about))
        for name, meaning, check, foot in rows:
            print("  %-18s %s" % (name, meaning))
            print("  %-18s check: %s" % ("", check))
            for tag, fn in foot:
                print("  %-18s footer %s: %s" % ("", tag, fn))
    print("tag:<official tag> holds while this session carries that tag; rules and skills name signals in workflow_commands.txt and layers.json, notes in '(when: ...)'")


if __name__ == "__main__":
    main()
