# /llm_harness/adapters/claude-code/pretooluse_hook.py
"""Claude Code PreToolUse hook (matcher *) for Terminal-Only auto-shell. In a Terminal-Only project it allows only the harness call through the PowerShell tool (one single-quoted here-string piped into python and the installed harness.py, or into the installed Rust program as & '<path>' --engine) and denies every other tool call with the reason and the way to do it through the harness; in any other project it says nothing, so Claude Code behaves as usual. Inside a project, anything unexpected blocks (exit 2) rather than letting a tool through."""
import json, os, re, sys, tempfile, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from harness_project import harness_root
from host_payload import ANTIGRAVITY_SHELL, call_form, fields, program_path, tool_decision

HARNESS = os.environ.get("LLM_HARNESS_PATH") or os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
AGENT = (sys.argv[1] if len(sys.argv) > 1 else "") or "claude-code"
# Comment (decision): Codex names every shell call Bash (its classic shell and unified exec alike), though on Windows it runs PowerShell, so the harness call arrives as a Bash call there
# Comment (decision): Antigravity's shell tool is run_command with the command in CommandLine (from its hook docs; seen in a live Antigravity chat on Windows)
SHELL_TOOL = {"codex": "Bash", "antigravity": ANTIGRAVITY_SHELL}.get(AGENT, "PowerShell")


LAST = {}
# Comment (invariant): Windows caps a whole command line at 32,767 characters, and the host passes the script inside it as one argument (each double quote escaped, so it counts twice); a longer call fails in the host's own spawn (ENAMETOOLONG) after this hook allowed it, so it is refused here with the way out; 1,000 characters are left for the shell's own words
WINDOWS_CMD_MAX = 32767 - 1000


def decide(kind, reason):
    # Comment (decision): the swarm's conformance check (harness.py --conformance) needs proof that this hook itself ran, beyond what the model chooses to repeat; with LLM_HARNESS_HOOK_LOG set by that check each decision is appended there, and without it nothing is written
    log = os.environ.get("LLM_HARNESS_HOOK_LOG")
    if log:
        try:
            with open(log, "a", encoding="utf-8") as f:
                f.write(json.dumps({"time": time.time(), "host": AGENT, "decision": kind, "tool": LAST.get("tool", ""), "session_id": LAST.get("session_id", "")}) + "\n")
        except OSError:
            pass
    json.dump(tool_decision(AGENT, kind, reason), sys.stdout)
    return 0


def allowed_command(cmd, prefix=""):
    if prefix:
        if not cmd.lstrip().startswith(prefix):
            return "the command does not open with %s, which tells the harness that this Antigravity chat runs it" % prefix.strip()
        cmd = cmd.lstrip()[len(prefix):]
    if os.name == "nt" and len(cmd) + cmd.count('"') > WINDOWS_CMD_MAX:
        return "the script is %d characters, too long for one Windows command line (the host cannot start a call past about %d): split it into scripts sent one after another, each under about 30,000 characters; their edits apply in order, and only the last needs the @RUN checks and the @GIT_COMMIT" % (len(cmd), WINDOWS_CMD_MAX)
    m = re.fullmatch(r"\s*@'\r?\n(.*?)\r?\n'@[ \t]*\|[ \t]*([^\r\n]*?)\s*", cmd, re.S)
    if not m:
        return "the command is not one here-string piped into the harness"
    body, runner = m.groups()
    # Comment (invariant): a line starting with '@ ends a PowerShell here-string early, and whatever follows would run as a second command
    if any(line.lstrip("\r").startswith("'@") for line in body.split("\n")):
        return "a line inside the script starts with '@, which would end the here-string early (for a here-string the script writes or runs, write @@HSEND@@ at that line's start: the harness turns it back into '@)"
    # Comment (decision): owner 2026-12-22: exactly two forms follow the pipe: the installed Rust program with --engine as its one argument, and python with the installed harness.py, which stays accepted for good since running chats and saved notes use it
    rs = re.fullmatch(r"&[ \t]+'([^'\r\n]+)'[ \t]+--engine", runner)
    if rs:
        if os.path.normcase(os.path.abspath(rs.group(1))) != os.path.normcase(os.path.abspath(program_path(HARNESS))):
            return "that is not the installed harness program"
        return ""
    if re.search(r"llm_harness(\.exe)?'?(?:[ \t]|$)", runner, re.I):
        return "the Rust program takes a script only as  & '<its installed path>' --engine  (a pipe into it without --engine reaches a separate runner that keeps its own state)"
    py = re.fullmatch(r"(\S+)[ \t]+'([^'\r\n]+)'", runner)
    if not py:
        return "the command is not one here-string piped into the harness"
    exe, path = py.groups()
    if exe.lower() not in ("python", "python3"):
        return "Python must be named python (found on the PATH), not given by path"
    if os.path.normcase(os.path.abspath(path)) != os.path.normcase(os.path.abspath(HARNESS)):
        return "that is not the installed harness"
    return ""


def task_output(path):
    """Whether path is one of Claude Code's own background-task output files: <temp>/claude/.../tasks/<id>.output, resolved through any links, so nothing else under the temp folder is readable."""
    if not path:
        return False
    full = os.path.normcase(os.path.realpath(path))
    temp = os.path.normcase(os.path.realpath(tempfile.gettempdir()))
    parts = full.replace("\\", "/").split("/")
    return full.startswith(temp + os.sep) and full.endswith(".output") and len(parts) > 2 and parts[-2] == "tasks" and "claude" in parts[len(temp.replace("\\", "/").split("/")):]


PATH_KEYS = ("file_path", "path", "notebook_path", "cwd", "directory", "absolutepath", "targetfile", "directorypath", "searchpath")
STEP_OUTPUT = re.compile(r"(^|[\\/])\.system_generated[\\/]steps[\\/]\d+[\\/]output\.txt$", re.I)


def step_output_read(tool, tool_input):
    """Whether an Antigravity call only reads the file where Antigravity saved a run output it clipped in the middle: a viewing tool whose every path is a .system_generated/steps/<N>/output.txt under ~/.gemini, resolved through any links."""
    name = str(tool or "").lower()
    if not ("view" in name or "read" in name) or any(w in name for w in ("write", "edit", "replace", "delete", "run")):
        return False
    tin = tool_input if isinstance(tool_input, dict) else {}
    paths = [v for k, v in tin.items() if str(k).lower() in PATH_KEYS and isinstance(v, str) and v.strip()]
    gem = os.path.normcase(os.path.realpath(os.path.join(os.path.expanduser("~"), ".gemini")))
    for p in paths:
        full = os.path.normcase(os.path.realpath(p))
        if not (full.startswith(gem + os.sep) and STEP_OUTPUT.search(full)):
            return False
    return bool(paths)


def strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for v in value.values():
            yield from strings(v)
    elif isinstance(value, (list, tuple)):
        for v in value:
            yield from strings(v)


def known_projects():
    """Terminal-Only projects the harness has worked in (its project list), each still a project root."""
    home = os.environ.get("LLM_HARNESS_HOME") or os.path.join(os.path.expanduser("~"), ".llm_harness")
    try:
        with open(os.path.join(home, "projects.json"), encoding="utf-8") as f:
            listed = (json.load(f) or {}).get("projects") or {}
    except (OSError, ValueError, AttributeError):
        return []
    found = []
    for p in listed:
        r = harness_root(p) if isinstance(p, str) and os.path.isdir(p) else None
        if r and os.path.normcase(os.path.abspath(r)) == os.path.normcase(os.path.abspath(p)):
            found.append(r)
    return found


def unreachable_project(cwd):
    """The listed project cwd lies in when its drive cannot be reached now, or None; auto_shell_hook.ps1 Find-ListedRoot decides the same."""
    # Comment (decision): a network drive that is away for a moment must not switch the guard off or leave a call without an answer, which makes Antigravity ask the user itself (2026-12-28)
    full = os.path.normcase(os.path.abspath(cwd)).rstrip("\\/")
    drive = os.path.splitdrive(full)[0]
    if not drive or os.path.isdir(drive + os.sep):
        return None
    home = os.environ.get("LLM_HARNESS_HOME") or os.path.join(os.path.expanduser("~"), ".llm_harness")
    try:
        with open(os.path.join(home, "projects.json"), encoding="utf-8") as f:
            listed = list((json.load(f) or {}).get("projects") or {})
    except (OSError, ValueError, AttributeError):
        return None
    for p in listed:
        one = os.path.normcase(os.path.abspath(p)).rstrip("\\/")
        if full == one or full.startswith(one + os.sep):
            return p
    return None


def reached_project(cwd, tool_input):
    """The Terminal-Only project a tool call from outside every project reaches into, or None: a path argument inside one, or a known project's folder named in any argument (as an absolute path, or relative to the chat's folder when that has a folder separator)."""
    tin = tool_input if isinstance(tool_input, dict) else {}
    for k, v in tin.items():
        if str(k).lower() in PATH_KEYS and isinstance(v, str) and v.strip():
            r = harness_root(v if os.path.isabs(v) else os.path.join(cwd, v))
            if r:
                return r
    text = "\n".join(strings(tin)).replace("\\", "/").lower()
    if not text:
        return None
    for p in known_projects():
        forms = [os.path.abspath(p)]
        try:
            rel = os.path.relpath(p, cwd)
            if not rel.startswith("..") and os.sep in rel:
                forms.append(rel)
        except ValueError:
            pass
        if any(f.replace("\\", "/").lower().rstrip("/") in text for f in forms):
            return p
    return None


def main():
    root = None
    try:
        try:
            data = json.load(sys.stdin)
            if not isinstance(data, dict):
                data = {}
        except ValueError:
            data = {}
        f = fields(AGENT, data)
        cwd = str(f["cwd"] or os.getcwd())
        root = harness_root(cwd) or harness_root(os.getcwd()) or unreachable_project(cwd)
        tool = str(f["tool_name"] or "")
        sid = str(f["session_id"] or "")
        LAST.update(tool=tool, session_id=sid)
        call = call_form(AGENT, sid, HARNESS.replace("\\", "/"))
        if not root:
            # Comment (decision): a chat started in the home folder is outside every project, so the guard never applied and it could edit a Terminal-Only project by its path; such a call is denied, and everything else there stays normal Claude Code
            hit = reached_project(cwd, f["tool_input"])
            if hit:
                return decide("deny", "Terminal-Only auto-shell: this chat runs in %s, outside the Terminal-Only project %s, so the project's guard does not cover it and the %s call into that project is refused. Open the chat in %s itself (start Claude Code in that folder), where it works through the harness." % (cwd, hit, tool or "requested", hit))
            return 0
        if AGENT == "claude-code" and tool == "Read" and task_output(str((data.get("tool_input") or {}).get("file_path") or "")):
            # Comment (decision): a background harness run prints only when it ends, into Claude Code's own task output file; denying that read made the chat rerun minutes-long suites just to see a result
            return decide("allow", "Terminal-Only auto-shell: Claude Code's own background-task output")
        # Comment (decision): owner 2026-12-16: host-internal checklists like Antigravity's update_steps do not transfer across chats or tools; redirect to Terminal-Only's own Todo note instead
        if AGENT == "antigravity" and tool == "update_steps":
            return decide("deny", "Terminal-Only auto-shell: update_steps is not used in a Terminal-Only project (%s) because host-internal checklists do not transfer across chats; keep to-do lists in Terminal-Only with '@NOTE_ADD own | Todo: <brief> || <details>. Done when: <check>' in your harness script" % root)
        # Comment (decision): Antigravity keeps only the head and tail of an output over about 10 KB and saves the whole under .system_generated, which the guard refused to read, so the middle of a long harness output was lost (Gemini, 2026-12-12)
        if AGENT == "antigravity" and step_output_read(tool, f["tool_input"]):
            return decide("allow", "Terminal-Only auto-shell: Antigravity's saved copy of a clipped output")
        if tool == SHELL_TOOL:
            prefix = ""
            if AGENT == "antigravity":
                if not re.fullmatch(r"[A-Za-z0-9._:-]{1,128}", sid):
                    return decide("deny", "Terminal-Only auto-shell: Antigravity sent no usable conversation id, so the harness call cannot name its chat and is refused")
                prefix = call.split("@'", 1)[0]
            why = allowed_command(str(f["command"] or ""), prefix)
            if not why:
                # Comment (decision): in Antigravity's hook docs (relayed 2026-12-07) allow only means not blocked and still leaves the approval prompt of the default mode, so every harness call waited for a click unless the user ran Turbo, which also drops the sandbox; auto_approve skips that prompt and still honours the user's own Ask and Deny rules, and only a call that passed every check above gets it
                return decide("auto_approve" if AGENT == "antigravity" else "allow", "Terminal-Only auto-shell: the harness call")
            return decide("deny", "Terminal-Only auto-shell: %s. Send the terminal work as ONE harness script, exactly as  %s" % (why, call))
        extra = " (allowed besides: view_file on the .system_generated/steps/<N>/output.txt that holds a clipped output in full)" if AGENT == "antigravity" else ""
        return decide("deny", "Terminal-Only auto-shell: the %s tool is not used in a Terminal-Only project (%s); do this through a harness script (read with '@PROBE /<file> | Lines | 1-200' or '@GREP /<regex>/ | in /<folder>', edit with @FILE hunks; the first run prints the full syntax card), sent exactly as  %s%s" % (tool or "requested", root, call, extra))
    except Exception as e:
        if root:
            # Comment (decision): Antigravity ignores a failing hook exit (it fails open), so there a failed check answers deny
            if AGENT == "antigravity":
                return decide("deny", "llm_harness: the tool check failed in a Terminal-Only project, so the call is blocked: %s" % e)
            sys.stderr.write("llm_harness: the tool check failed in a Terminal-Only project, so the call is blocked: %s\n" % e)
            return 2
        return 0


if __name__ == "__main__":
    sys.exit(main())
