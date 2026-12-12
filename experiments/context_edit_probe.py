# /llm_harness/experiments/context_edit_probe.py
"""Experiment: can a separate process truly delete part of a Claude Code chat's context? A throwaway headless session is told a secret word (apple), then a colour (blue); a copy of its session file has the apple exchange cut out (drop_exchanges), and the copy is resumed and asked what it was told. PASS when the copy resumes and knows blue with no trace of apple, while the untouched original still knows both. Run it on a machine with a signed-in claude: python experiments/context_edit_probe.py. It makes four short claude calls; the throwaway folder and both session files are kept for a look."""
import glob, json, os, shutil, subprocess, sys, tempfile, uuid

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
    return data.get("session_id"), str(data.get("result") or r.stdout or r.stderr).strip(), r.returncode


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
