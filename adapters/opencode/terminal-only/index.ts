// /llm_harness/adapters/opencode/terminal-only/index.ts
// Terminal-Only (llm_harness) adapter for OpenCode V2 (written for v2.4.1). On every admitted prompt it starts a harness prompt turn and appends the briefing to the prompt; it fails closed (a throw keeps the prompt from being admitted). It also sets the agent-mode environment for the AI's shell commands.
import { Plugin } from "@opencode/plugin";
import { spawn } from "node:child_process";
import * as os from "node:os";
import * as path from "node:path";
import * as fs from "node:fs";

const PYTHON = process.env.LLM_HARNESS_PYTHON || "python";
const HARNESS = process.env.LLM_HARNESS_PATH || path.join(os.homedir(), ".llm_harness", "harness.py");
const PROGRAM = path.join(path.dirname(HARNESS), "bin", process.platform === "win32" ? "llm_harness.exe" : "llm_harness");

// Comment (invariant): the switch the launcher reads (harness_launcher.py _engine_switch): LLM_HARNESS_ENGINE, then engine.txt beside harness.py, default python
function engineSwitch(): string {
  const want = (process.env.LLM_HARNESS_ENGINE || "").trim().toLowerCase();
  if (want) return want;
  try {
    return fs.readFileSync(path.join(path.dirname(HARNESS), "engine.txt"), "utf8").trim().toLowerCase() || "python";
  } catch {
    return "python";
  }
}

// Comment (constraint): the shell allow rule matches the exact command string, written with forward slashes, so the command the AI is told to use is built the same way
// Comment (decision): owner 2026-12-22: once the Rust program is installed and switched on, the call names it with --engine, since harness.py is only a launcher for it; without --engine a piped script reaches its separate native runner, with its own state
const HARNESS_CMD = engineSwitch() === "rust" && fs.existsSync(PROGRAM)
  ? "& '" + PROGRAM.replace(/\\/g, "/") + "' --engine"
  : PYTHON + " '" + HARNESS.replace(/\\/g, "/") + "'";

function runTurn(cwd: string, sessionID: string, messageID: string): Promise<string> {
  return new Promise((resolve, reject) => {
    // Comment (decision): a direct child process with an argument list and no shell; the turn is keyed by OpenCode's messageID, so a duplicate submission does not start a second turn
    const child = spawn(PYTHON, [HARNESS, "--workspace", cwd, "--new-turn", messageID], {
      cwd,
      env: { ...process.env, LLM_HARNESS_AGENT: "1", LLM_HARNESS_HOST: "opencode", LLM_HARNESS_HOST_SESSION: sessionID },
      stdio: ["ignore", "pipe", "pipe"],
      windowsHide: true,
    });
    let out = "";
    let err = "";
    const timer = setTimeout(() => { child.kill(); reject(new Error("llm_harness: the prompt turn timed out")); }, 25000);
    child.stdout.on("data", (d) => { out += d; });
    child.stderr.on("data", (d) => { err += d; });
    child.on("error", (e) => { clearTimeout(timer); reject(e); });
    child.on("close", (code) => {
      clearTimeout(timer);
      if (code === 0 && out.includes("AGENT TURN")) resolve(out.trim());
      else reject(new Error("llm_harness: the prompt turn could not start (exit " + code + "): " + (err || out).slice(-500)));
    });
  });
}

const HOME = path.resolve(os.homedir()).toLowerCase();

// Comment (invariant): the same as the Claude Code adapter's git_state: in a git worktree .git is a file naming its git folder, and that folder's state folder (STATE_DIRS, new name first) or the main repository's (commondir) counts, or a swarm worker's worktree went unguarded
const STATE_DIRS = ["terminal-only", "llm_harness"];
const hasState = (gitDir: string) => STATE_DIRS.some((n) => fs.existsSync(path.join(gitDir, n)));

function gitState(cur: string): boolean {
  const g = path.join(cur, ".git");
  try {
    if (fs.statSync(g).isDirectory()) return hasState(g);
    const line = fs.readFileSync(g, "utf8").trim();
    if (!line.startsWith("gitdir:")) return false;
    const gd = path.resolve(cur, line.slice(7).trim());
    if (hasState(gd)) return true;
    const common = path.resolve(gd, fs.readFileSync(path.join(gd, "commondir"), "utf8").trim());
    return hasState(common);
  } catch {
    return false;
  }
}

// Comment (invariant): both names of a project's memory folder, new first, as harness_core::storage::MEMORY_DIRS has them (tests/memory_dir_names_test.py keeps them in step)
const MEMORY_DIRS = [".terminal-only", ".llm_harness"];

// Comment (decision): the same rule as the Claude Code adapter: the nearest folder with a memory folder under either name (not the install folder, which holds harness.py) or the harness's git state (gitState), never the home folder
function harnessRoot(start: string): string | null {
  let cur = path.resolve(start);
  while (true) {
    const isMem = MEMORY_DIRS.some((n) => {
      const mem = path.join(cur, n);
      return fs.existsSync(mem) && fs.statSync(mem).isDirectory() && !fs.existsSync(path.join(mem, "harness.py"));
    });
    const isState = gitState(cur);
    if ((isMem || isState) && cur.toLowerCase() !== HOME) return cur;
    const parent = path.dirname(cur);
    if (parent === cur) return null;
    cur = parent;
  }
}

// Comment (decision): when the session's folder cannot be read, nothing is blocked, so a lookup failure never locks the user out of unrelated projects
async function sessionFolder(ctx: any, sessionID: string): Promise<string | null> {
  try {
    const session: any = await ctx.session.get({ sessionID });
    const loc: any = session?.location ?? {};
    const sub = loc.subpath ?? session?.subpath;
    if (!loc.directory) return null;
    return sub ? path.join(loc.directory, sub) : loc.directory;
  } catch (e) {
    return null;
  }
}

function harnessCallProblem(cmd: string): string {
  // Comment (invariant): Windows caps a whole command line at 32,767 characters (each double quote escaped, so it counts twice); a longer call fails in the spawn after this check, so it is refused here with the way out, as the Claude Code hook does
  const capped = cmd.length + (cmd.match(/"/g) || []).length;
  if (process.platform === "win32" && capped > 32767 - 1000) return "the script is " + cmd.length + " characters, too long for one Windows command line: split it into scripts sent one after another, each under about 30,000 characters; their edits apply in order, and only the last needs the @RUN checks and the @GIT_COMMIT";
  const m = /^\s*@'\r?\n([\s\S]*?)\r?\n'@[ \t]*\|[ \t]*([^\r\n]*?)\s*$/.exec(cmd);
  if (!m) return "the command is not one here-string piped into the harness";
  const body = m[1], runner = m[2];
  // Comment (invariant): a line starting with '@ ends a PowerShell here-string early, and whatever follows would run as a second command
  if (body.split("\n").some((l) => l.replace(/\r$/, "").startsWith("'@"))) return "a line inside the script starts with '@, which would end the here-string early (for a here-string the script writes or runs, write @@HSEND@@ at that line's start: the harness turns it back into '@)";
  // Comment (decision): owner 2026-12-22: exactly two forms follow the pipe: the installed Rust program with --engine as its one argument, and python with the installed harness.py, which stays accepted for good
  const rs = /^&[ \t]+'([^'\r\n]+)'[ \t]+--engine$/.exec(runner);
  if (rs) {
    if (path.resolve(rs[1]).toLowerCase() !== path.resolve(PROGRAM).toLowerCase()) return "that is not the installed harness program";
  } else {
    if (/llm_harness(\.exe)?'?(?:[ \t]|$)/i.test(runner)) return "the Rust program takes a script only as  & '<its installed path>' --engine  (a pipe into it without --engine reaches a separate runner that keeps its own state)";
    const py = /^(\S+)[ \t]+'([^'\r\n]+)'$/.exec(runner);
    if (!py) return "the command is not one here-string piped into the harness";
    if (["python", "python3"].indexOf(py[1].toLowerCase()) < 0) return "Python must be named python (found on the PATH), not given by path";
    if (path.resolve(py[2]).toLowerCase() !== path.resolve(HARNESS).toLowerCase()) return "that is not the installed harness";
  }
  // Comment (invariant): mirror harness.py's agent_mode session-op block at the plugin boundary so blocked directives fail fast before spawning Python
  // Comment (decision): owner 2026-12-29: an OpenCode chat could not introduce itself to its leader, since this list refused every @MESSAGE and @SESSIONS; the harness itself decides which messages pass in auto-shell (msgsend.rs autoshell_message_allowed) and @SESSIONS only lists, so neither stands here
  const blocked = body.match(/^[ \t]*@(?:SPLIT|BORROW|RECLAIM|UNCLAIM|TAKEOVER|CHAT_LINK|GUIDE|DELEGATE|SCOPE_REQUEST|RETURN|BRAKE|BRAKE_ACK|SIDE)\b/m);
  if (blocked) return "session directive " + blocked[0].trim() + " is not allowed in auto-shell mode";
  return "";
}

export default Plugin.define({
  id: "terminal-only",
  async setup(ctx: any) {
    await ctx.session.hook("prompt", async (event: any) => {
      const folder = await sessionFolder(ctx, event.sessionID);
      const root = folder ? harnessRoot(folder) : null;
      // Comment (decision): not a Terminal-Only project, so OpenCode works as usual there
      if (!root) return;
      const briefing = await runTurn(root, event.sessionID, event.messageID);
      event.prompt.text += "\n\nMODE: auto-shell (this folder is a Terminal-Only project: " + root + ")";
      event.prompt.text += "\n\n--- Terminal-Only briefing ---\n" + briefing +
        "\nWork only through the harness: every terminal action is ONE script piped into it, exactly as  @'<script>'@ | " + HARNESS_CMD +
        "  (the only command allowed: no other command and no $OutputEncoding prefix; keep one under about 30,000 characters, since Windows caps a command line, and send a longer change as several scripts, whose edits apply in order). Its first output in this prompt brings the standing rules this chat needs (unchanged ones stay as one compact line until a compaction); follow them, and answer the user in plain prose.";
    });
    await ctx.shell.hook("create.before", (event: any) => {
      event.env.LLM_HARNESS_AGENT = "1";
      event.env.LLM_HARNESS_HOST = "opencode";
      event.env.LLM_HARNESS_HOST_SESSION = event.env.OPENCODE_SESSION_ID ?? "";
    });
    await ctx.tool.hook("execute.before", async (event: any) => {
      const folder = await sessionFolder(ctx, event.sessionID);
      const root = folder ? harnessRoot(folder) : null;
      if (!root) return;
      const input: any = event.input;
      // Comment (constraint): in OpenCode V2 the shell tool is exactly "shell" and its command is input.command; the event's input is untyped, so it must be an object holding a string command, and anything else is refused; subagents and child sessions run these same hooks
      let why = "";
      if (event.tool !== "shell") why = "the " + String(event.tool) + " tool is not used in a Terminal-Only project";
      else if (!input || typeof input !== "object" || typeof input.command !== "string") why = "the shell call has no command string";
      else why = harnessCallProblem(input.command);
      if (why) throw new Error("Terminal-Only auto-shell (" + root + "): " + why + ". Send the terminal work as ONE harness script, exactly as  @'<script>'@ | " + HARNESS_CMD);
    });
  },
});
