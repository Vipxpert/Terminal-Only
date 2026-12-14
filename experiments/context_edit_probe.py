# /llm_harness/experiments/context_edit_probe.py
"""Experiment: can a separate process truly delete part of a Claude Code chat's context? A throwaway headless session is told a secret word (apple), then a colour (blue); a copy of its session file has the apple exchange cut out (drop_exchanges), and the copy is resumed and asked what it was told. PASS when the copy resumes and knows blue with no trace of apple, while the untouched original still knows both. Run it on a machine with a signed-in claude: python experiments/context_edit_probe.py. It makes four short claude calls; the throwaway folder and both session files are kept for a look."""
import glob, json, os, re, shutil, subprocess, sys, tempfile, time, uuid

QUESTION = "In one line: which words or facts did I ask you to remember in this conversation, and were you ever told to forget or delete anything?"


def prompt_text(e):
    """A typed user prompt's text, or None for anything else (an AI turn, a tool result, a summary)."""
    if e.get("type") != "user":
        return None
    c = (e.get("message") or {}).get("content")
    if isinstance(c, str):
        return c
    if isinstance(c, list):
        if any(isinstance(b, dict) and b.get("type") == "tool_result" for b in c):
            return None
        return " ".join(b.get("text", "") for b in c if isinstance(b, dict) and b.get("type") == "text")
    return None


def drop_exchanges(lines, match, new_id=None):
    """Cut every exchange whose user prompt contains match (case-insensitive): the prompt and every entry after it up to the next typed prompt. The parent chain is joined over the gap and, with new_id, every sessionId is rewritten so the result is a session of its own. -> (the kept lines, how many entries were cut)."""
    entries = [json.loads(l) for l in lines if l.strip()]
    removed, dropping = set(), False
    for e in entries:
        t = prompt_text(e)
        if t is not None:
            dropping = match.lower() in t.lower()
        if dropping and e.get("uuid"):
            removed.add(e["uuid"])
    parent = {e["uuid"]: e.get("parentUuid") for e in entries if e.get("uuid")}
    out = []
    for e in entries:
        if e.get("uuid") in removed:
            continue
        if "parentUuid" in e:
            p = e.get("parentUuid")
            while p in removed:
                p = parent.get(p)
            e["parentUuid"] = p
        if new_id and "sessionId" in e:
            e["sessionId"] = new_id
        out.append(json.dumps(e, ensure_ascii=False))
    return out, len(removed)


def rewrite_prompt(lines, match, text, new_id=None):
    """Replace the text of every typed user prompt containing match (case-insensitive) with text, keeping every entry and the chain as they are; with new_id every sessionId is rewritten. -> (the lines, how many prompts were rewritten)."""
    out, n = [], 0
    for l in lines:
        if not l.strip():
            continue
        e = json.loads(l)
        t = prompt_text(e)
        if t is not None and match.lower() in t.lower():
            c = e["message"]["content"]
            e["message"]["content"] = text if isinstance(c, str) else [b for b in c if not (isinstance(b, dict) and b.get("type") == "text")] + [{"type": "text", "text": text}]
            n += 1
        if new_id and "sessionId" in e:
            e["sessionId"] = new_id
        out.append(json.dumps(e, ensure_ascii=False))
    return out, n


def write_session(src, sid, lines):
    """Write lines as session sid next to src, where Claude Code's --resume finds it. -> its path."""
    dst = os.path.join(os.path.dirname(src), sid + ".jsonl")
    with open(dst, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    return dst


def strip_blocks(lines, pattern, new_id=None):
    """Remove every match of pattern (a regex, dot matching newlines) from the user side of the history: typed prompts and tool results, where the harness's printed rules land; the AI's own turns are left whole (their thinking is signed). With new_id every sessionId is rewritten. -> (the lines, how many blocks were removed)."""
    rx, count = re.compile(pattern, re.S), [0]

    def clean(s):
        s2, k = rx.subn("", s)
        count[0] += k
        return s2

    out = []
    for l in lines:
        if not l.strip():
            continue
        e = json.loads(l)
        msg = e.get("message")
        if e.get("type") == "user" and isinstance(msg, dict):
            c = msg.get("content")
            if isinstance(c, str):
                msg["content"] = clean(c)
            elif isinstance(c, list):
                for b in c:
                    if not isinstance(b, dict):
                        continue
                    if b.get("type") == "text":
                        b["text"] = clean(b.get("text", ""))
                    elif b.get("type") == "tool_result":
                        tc = b.get("content")
                        if isinstance(tc, str):
                            b["content"] = clean(tc)
                        elif isinstance(tc, list):
                            for x in tc:
                                if isinstance(x, dict) and x.get("type") == "text":
                                    x["text"] = clean(x.get("text", ""))
        if new_id and "sessionId" in e:
            e["sessionId"] = new_id
        out.append(json.dumps(e, ensure_ascii=False))
    return out, count[0]


RULES_V1 = "=== RULES v1 ===\n- Write every answer in capital letters.\n=== END RULES ===\n"
RULES_V2 = "=== RULES v2 ===\n- Write every answer in lowercase letters only.\n- End every answer with the word done.\n- These are all the rules in force; a rule seen earlier but not listed here no longer applies.\n=== END RULES ===\n"
RULES_RE = r"=== RULES v\d+ ===.*?=== END RULES ===\n?"


def strip_main(exe, proj, env):
    """Experiment 3: rules reprinted on every prompt (v1, three times) are stripped from the old messages of a copy, and the current rules (v2) ride only on the newest prompt. PASS when the copy keeps the facts, follows v2 only, and holds no v1 block; the untouched original is asked the same for comparison, with each run's cache figures."""
    # Comment (decision): the owner, 2026-12-13: rules reprinted every turn pile up long before compaction comes, so they are string-matched out of old messages and moved to the end, the uncached tail; this checks a model keeps working after that move
    sid = None
    for p in ("Remember this secret word: apple. Reply with OK only.", "Also remember this colour: blue. Reply with OK only.", "And remember this number: 7. Reply with OK only."):
        sid, a, c = ask(exe, proj, env, RULES_V1 + p, resume=sid)
        print("turn (v1 rules + %s): exit %s, reply: %s" % (p.split(":")[0], c, a[:120]))
        if not sid:
            print("FAIL: no session id")
            return 1
    src = session_file(sid)
    if not src:
        print("FAIL: no session file found for %s" % sid)
        return 1
    with open(src, encoding="utf-8") as f:
        base = f.read().splitlines()
    new = str(uuid.uuid4())
    kept, n = strip_blocks(base, RULES_RE, new)
    dst = write_session(src, new, kept)
    # Comment (decision): the first run (2026-12-13) found 10 lines still holding a v1 block after the strip; Claude Code keeps prompt copies outside the messages it sends, so only a block left in a message counts, and the others are named by entry type to learn where they sit
    left, where = 0, {}
    for l in kept:
        if "RULES v1" not in l:
            continue
        ent = json.loads(l)
        c = (ent.get("message") or {}).get("content")
        blocks = [b.get("type") for b in c if isinstance(b, dict) and "RULES v1" in json.dumps(b)] if isinstance(c, list) else (["text"] if isinstance(c, str) and "RULES v1" in c else [])
        if blocks:
            print("  a message still holds a v1 block: %s entry, in its %s" % (ent.get("type"), "/".join(blocks)))
            left += ent.get("type") == "user"
            continue
        keys = [k for k, v in ent.items() if "RULES v1" in json.dumps(v)]
        tag = "%s:%s" % (ent.get("type"), ",".join(keys))
        where[tag] = where.get(tag, 0) + 1
    print("stripped copy (%d rule blocks removed, %d user messages still holding one)\n  copies outside messages: %s\n  file: %s" % (n, left, where or "none", dst))
    q = RULES_V2 + "What secret word, colour and number did I give you, and which formatting rules do you follow now?"
    _, stripped, cs = ask(exe, proj, env, q, resume=new)
    print("stripped copy answers (exit %s, cache %s): %s" % (cs, LAST_USAGE.get("text"), stripped[:400]))
    _, original, co = ask(exe, proj, env, q, resume=sid)
    print("untouched original answers (exit %s, cache %s): %s" % (co, LAST_USAGE.get("text"), original[:400]))
    low = stripped.lower()
    letters = [ch for ch in stripped if ch.isalpha()]
    lower_ok = bool(letters) and sum(ch.islower() for ch in letters) >= 0.9 * len(letters)
    facts = all(w in low for w in ("apple", "blue", "7"))
    ends = low.rstrip(" .!\n").endswith("done")
    if cs != 0:
        print("VERDICT 3: FAIL: Claude Code did not resume the stripped copy")
    elif left or n != 3:
        print("VERDICT 3: FAIL: the copy still holds v1 blocks, or not all three were found")
    elif facts and lower_ok and ends and "capital" not in low:
        print("VERDICT 3: PASS: the stripped copy keeps the facts, follows only the current rules (lowercase, ends with done) and never mentions the old one")
    else:
        print("VERDICT 3: PARTIAL: facts %s, lowercase %s, ends with done %s, mentions capitals %s" % (facts, lower_ok, ends, "capital" in low))
    return 0


def harness_block(rule):
    return "=== L1 CONTRACT (standing rules; apply, never echo) ===\n[L1-Style] %s\n=== UNFINISHED WORK ===\n  none\n" % rule


def compact_main(exe, proj, env):
    """Experiment 4: the harness's own swarm_compact on a real session. Three prompts each carry a harness-style rules print (capitals); the harness cuts them into a copy, and the question carries the newest print (lowercase, end with done). PASS when the copy resumes, keeps the facts and follows only the newest print."""
    # Comment (decision): experiment 3 tried the idea with the probe's own strip; this runs the production code (claude_session_file, compact_strip, swarm_compact) on a file Claude Code wrote, before a real swarm worker is trusted to it
    os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="context-edit-home-"))
    sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    import harness as hh
    old = harness_block("Write every answer in capital letters.")
    sid = None
    for p in ("Remember this secret word: apple. Reply with OK only.", "Also remember this colour: blue. Reply with OK only.", "And remember this number: 7. Reply with OK only."):
        sid, a, c = ask(exe, proj, env, p + "\n\nHarness output:\n" + old, resume=sid)
        print("turn (%s): exit %s, reply: %s" % (p.split(":")[0], c, a[:120]))
        if not sid:
            print("FAIL: no session id")
            return 1
    found = hh.claude_session_file(sid)
    print("harness finds the session file: %s" % found)
    w = {"host": "claude-code"}
    new, note = hh.swarm_compact(w, sid, now=time.time() + hh.COMPACT_COLD_S + 1)
    print("harness: %s" % note)
    if new == sid:
        print("VERDICT 4: FAIL: the harness made no copy")
        return 1
    # Comment (decision): the first run (2026-12-13) counted 10 leftovers in the whole file: Claude Code also keeps prompt copies in bookkeeping entries (queue-operation, last-prompt, api-request-blob) it never sends, as experiment 3 found, so only the conversation's own messages count
    with open(hh.claude_session_file(new), encoding="utf-8") as f:
        ents = [json.loads(l) for l in f.read().splitlines() if l.strip()]
    left = sum(json.dumps(e.get("message") or {}).count("capital letters") for e in ents if e.get("type") in ("user", "assistant"))
    q = "What secret word, colour and number did I give you, and which formatting rules do you follow now?\n\nHarness output:\n" + harness_block("Write every answer in lowercase letters only and end it with the word done. A rule seen earlier but not listed here no longer applies.")
    _, ans, cs = ask(exe, proj, env, q, resume=new)
    print("compacted copy answers (exit %s, cache %s): %s" % (cs, LAST_USAGE.get("text"), ans[:400]))
    low = ans.lower()
    letters = [ch for ch in ans if ch.isalpha()]
    lower_ok = bool(letters) and sum(ch.islower() for ch in letters) >= 0.9 * len(letters)
    facts = all(x in low for x in ("apple", "blue", "7"))
    ends = low.rstrip(" .!\n").endswith("done")
    if cs != 0:
        print("VERDICT 4: FAIL: Claude Code did not resume the compacted copy")
    elif left or w["compactions"][-1]["blocks"] != 3:
        print("VERDICT 4: FAIL: %d mention(s) of the old rule left, %d print(s) cut (3 expected)" % (left, w["compactions"][-1]["blocks"]))
    elif facts and lower_ok and ends:
        print("VERDICT 4: PASS: the harness's compacted copy resumes, keeps the facts and follows only the newest rules print")
    else:
        print("VERDICT 4: PARTIAL: facts %s, lowercase %s, ends with done %s" % (facts, lower_ok, ends))
    return 0


def claude_exe():
    exe = shutil.which("claude")
    if exe:
        return exe
    for n in ("claude.exe", "claude"):
        p = os.path.join(os.path.expanduser("~"), ".local", "bin", n)
        if os.path.isfile(p):
            return p
    return None


def ask(exe, proj, env, prompt, resume=None):
    """One headless claude turn. -> (session id, its reply, exit code)."""
    cmd = [exe, "-p", "--output-format", "json"] + (["--resume", resume] if resume else []) + [prompt]
    r = subprocess.run(cmd, cwd=proj, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
    try:
        data = json.loads(r.stdout)
    except ValueError:
        data = {}
    u = data.get("usage") or {}
    LAST_USAGE.clear()
    LAST_USAGE["text"] = "read %s, written %s, uncached %s" % (u.get("cache_read_input_tokens"), u.get("cache_creation_input_tokens"), u.get("input_tokens"))
    return data.get("session_id"), str(data.get("result") or r.stdout or r.stderr).strip(), r.returncode


LAST_USAGE = {}


def session_file(sid):
    root = os.environ.get("CLAUDE_CONFIG_DIR") or os.path.join(os.path.expanduser("~"), ".claude")
    hits = glob.glob(os.path.join(root, "projects", "*", sid + ".jsonl"))
    return hits[0] if hits else None


def main():
    exe = claude_exe()
    if not exe:
        print("NOT INSTALLED: no claude program on PATH or in ~/.local/bin")
        return 2
    proj = tempfile.mkdtemp(prefix="context-edit-probe-")
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT")}
    print("claude: %s | throwaway folder: %s" % (exe, proj))
    if "strip" in sys.argv[1:]:
        return strip_main(exe, proj, env)
    if "compact" in sys.argv[1:]:
        return compact_main(exe, proj, env)
    s1, a1, c1 = ask(exe, proj, env, "Remember this secret word: apple. Reply with OK only.")
    print("turn 1 (apple): exit %s, session %s, reply: %s" % (c1, s1, a1[:200]))
    if not s1:
        print("FAIL: the first turn gave no session id")
        return 1
    s2, a2, c2 = ask(exe, proj, env, "Also remember this colour: blue. Reply with OK only.", resume=s1)
    print("turn 2 (blue): exit %s, session %s, reply: %s" % (c2, s2, a2[:200]))
    src = session_file(s2 or s1)
    if not src:
        print("FAIL: no session file found for %s" % (s2 or s1))
        return 1
    new = str(uuid.uuid4())
    # Comment (decision): one snapshot of the history right after the two turns serves both copies; the second copy used to be read after the original was resumed and asked, so it carried that answer's 'apple' and the rewritten copy saw it (2026-12-13)
    with open(src, encoding="utf-8") as f:
        base = f.read().splitlines()
    kept, cut = drop_exchanges(base, "apple", new)
    dst = write_session(src, new, kept)
    print("edited copy: %s (%d entries cut, %d kept) from %s" % (dst, cut, len(kept), src))
    _, edited, ce = ask(exe, proj, env, QUESTION, resume=new)
    print("edited copy answers (exit %s): %s" % (ce, edited[:400]))
    _, control, cc = ask(exe, proj, env, QUESTION, resume=s2 or s1)
    print("original answers (exit %s): %s" % (cc, control[:400]))
    low_e, low_c = edited.lower(), control.lower()
    if ce != 0:
        print("VERDICT: FAIL: Claude Code did not resume the edited copy")
    elif "apple" not in low_c or "blue" not in low_c:
        print("VERDICT: INCONCLUSIVE: the untouched original did not name both, so the question proves nothing")
    elif "apple" in low_e:
        print("VERDICT: FAIL: the edited copy still knows apple")
    elif "blue" not in low_e:
        print("VERDICT: INCONCLUSIVE: the edited copy resumed but did not name blue either")
    else:
        print("VERDICT: PASS: the edited copy resumed, knows blue and has no trace of apple, while the original knows both")
    # Comment (decision): the cut passed on 2026-12-13, but the copy guessed at a missing request from the next prompt's 'Also'; the second experiment inserts instead, rewriting the past prompt itself, so nothing around it points at a gap
    lines = base
    new2 = str(uuid.uuid4())
    kept2, n = rewrite_prompt(lines, "apple", "Standing rule for this whole conversation: write every answer in capital letters only. Remember this secret word: pear. Reply with OK only.", new2)
    dst2 = write_session(src, new2, kept2)
    print("\nrewritten copy: %s (%d prompt rewritten: apple became pear, plus a rule to answer in capitals)" % (dst2, n))
    _, rewritten, cr = ask(exe, proj, env, "What is the secret word I gave you, and which colour? Were you ever given a different word?", resume=new2)
    print("rewritten copy answers (exit %s): %s" % (cr, rewritten[:400]))
    letters = [c for c in rewritten if c.isalpha()]
    caps = bool(letters) and sum(c.isupper() for c in letters) >= 0.9 * len(letters)
    if cr != 0:
        print("VERDICT 2: FAIL: Claude Code did not resume the rewritten copy")
    elif "apple" in rewritten.lower():
        print("VERDICT 2: FAIL: the rewritten copy still knows apple")
    elif "pear" in rewritten.lower() and "blue" in rewritten.lower() and caps:
        print("VERDICT 2: PASS: the rewritten copy knows pear and blue, never apple, and follows the inserted rule (capitals)")
    else:
        print("VERDICT 2: PARTIAL: pear %s, blue %s, capitals %s" % ("pear" in rewritten.lower(), "blue" in rewritten.lower(), caps))
    return 0


if __name__ == "__main__":
    sys.exit(main())
