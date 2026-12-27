// /llm_harness/tools/seed_ui_sandbox.js
// Sandbox seeder: creates/resets an isolated git workspace at
// E:\Work\Me\llm_harness_ui_sandbox with a parent leader, 4 child workers,
// sibling sessions, and dense parent<->child + child<->child unread messages.
const fs = require('fs');
const os = require('os');
const path = require('path');
const { execFileSync } = require('child_process');

const preset = (process.argv[2] || 'dense').toLowerCase();
const sandboxDir = process.argv[3]
  ? path.resolve(process.argv[3])
  : path.resolve(process.cwd(), '..', 'llm_harness_ui_sandbox');

fs.mkdirSync(path.join(sandboxDir, 'src'), { recursive: true });
fs.mkdirSync(path.join(sandboxDir, 'docs'), { recursive: true });

if (!fs.existsSync(path.join(sandboxDir, '.git'))) {
  execFileSync('git', ['init'], { cwd: sandboxDir, stdio: 'pipe' });
  execFileSync('git', ['config', 'user.name', 'Sandbox Tester'], { cwd: sandboxDir, stdio: 'pipe' });
  execFileSync('git', ['config', 'user.email', 'sandbox@example.local'], { cwd: sandboxDir, stdio: 'pipe' });
}

const trackedFiles = {
  'src/lib.rs': 'pub mod parser;\npub mod planner;\npub mod exec;\npub mod storage;\n',
  'src/parser.rs': 'pub fn parse_sql(input: &str) -> usize { input.len() }\n',
  'src/planner.rs': 'pub fn build_plan(tokens: usize) -> usize { tokens * 2 }\n',
  'src/exec.rs': 'pub fn execute_batch(plan: usize) -> usize { plan + 64 }\n',
  'src/storage.rs': 'pub fn checkpoint_wal() -> bool { true }\n',
  'docs/contracts.md': '# Sandbox Contracts\nZero-copy slice views across parser and planner.\n'
};

for (const [rel, body] of Object.entries(trackedFiles)) {
  fs.writeFileSync(path.join(sandboxDir, rel), body, 'utf8');
}

try {
  execFileSync('git', ['add', '.'], { cwd: sandboxDir, stdio: 'pipe' });
  execFileSync('git', ['commit', '-m', 'chore: seed baseline sandbox files'], { cwd: sandboxDir, stdio: 'pipe' });
} catch (_) {
  execFileSync('git', ['checkout', '--', '.'], { cwd: sandboxDir, stdio: 'pipe' });
}

fs.appendFileSync(path.join(sandboxDir, 'src/parser.rs'), '// dirty: span offset lock\n', 'utf8');
fs.appendFileSync(path.join(sandboxDir, 'src/planner.rs'), '// dirty: lateral join lowering\n', 'utf8');
fs.appendFileSync(path.join(sandboxDir, 'src/exec.rs'), '// dirty: vectorized filter batch\n', 'utf8');
fs.appendFileSync(path.join(sandboxDir, 'docs/contracts.md'), '\n- Active check: C001\n', 'utf8');

// Comment (invariant): both names of a project's memory folder, new first, as harness_core::storage::MEMORY_DIRS has them (tests/memory_dir_names_test.py keeps them in step); a fresh sandbox gets the old name, as storage does while the move is off
const MEMORY_DIRS = ['.terminal-only', '.llm_harness'];
const lhDir = path.join(sandboxDir, MEMORY_DIRS.find((n) => fs.existsSync(path.join(sandboxDir, n))) || '.llm_harness');
const gitLhDir = path.join(sandboxDir, '.git', 'terminal-only');
fs.mkdirSync(lhDir, { recursive: true });
fs.mkdirSync(gitLhDir, { recursive: true });

const portSessDir = path.join(lhDir, 'sessions');
if (fs.existsSync(portSessDir)) {
  fs.rmSync(portSessDir, { recursive: true, force: true });
}
for (const f of fs.readdirSync(gitLhDir)) {
  if (f.startsWith('messages') || f.startsWith('sessions')) {
    fs.rmSync(path.join(gitLhDir, f), { force: true });
  }
}

fs.writeFileSync(
  path.join(lhDir, 'goal.md'),
  'Ship distributed query engine v2 with zero-copy parser->planner slices (UI crowded-message sandbox)\n',
  'utf8'
);
fs.writeFileSync(
  path.join(lhDir, 'git.json'),
  JSON.stringify({ work_mode: 'solo', portable_sessions: 'on', steward: false }, null, 2) + '\n',
  'utf8'
);
fs.writeFileSync(
  path.join(lhDir, 'notes.md'),
  '- [N001] (user): Sandbox playground || Drag cards and message bubbles freely; re-run seed_ui_sandbox.js to reset.\n',
  'utf8'
);

const nowSec = Date.now() / 1000;
const machine = os.hostname();

const sessions = {
  'arch-advisor': {
    aim: 'Guard zero-copy wire & slice invariants across crates',
    brief: 'Review parser->planner slice lifetimes',
    role: 'worker+advisor',
    roles: ['worker', 'advisor'],
    scope: { aim: 'Update architecture contract docs', paths: ['docs/contracts.md'] },
    unclaimed: false,
    last_script: 'CDR-118',
    last_active: nowSec - 180,
    last_machine: machine,
    host: 'gemini'
  },
  'swarm-lead': {
    aim: 'Coordinate 4-worker query-engine v2 port & integration',
    brief: 'Parent coordinator for parser, planner, exec, and storage workers',
    role: 'leader+advisor',
    roles: ['leader', 'advisor'],
    scope: { aim: 'Integrate crate exports in lib.rs', paths: ['src/lib.rs'] },
    unclaimed: false,
    last_script: 'CDR-204',
    last_active: nowSec - 45,
    last_machine: machine,
    host: 'claude-code'
  },
  'qa-gate': {
    aim: 'Audit regression suite & benchmark flamegraphs',
    brief: 'Verify p99 latency under batch size 64',
    role: 'qa',
    roles: ['advisor', 'worker'],
    lens: 'qa',
    unclaimed: false,
    last_script: 'GP-089',
    last_active: nowSec - 2400,
    last_machine: machine,
    host: 'codex'
  },
  'bench-runner': {
    aim: 'Run TPC-H scale-10 memory profile once exec lands',
    brief: 'Claim this session after child-exec merges',
    role: 'worker',
    roles: ['worker'],
    unclaimed: true,
    created_by: 'arch-advisor',
    last_active: nowSec - 600,
    last_machine: machine,
    host: 'claude-code'
  },
  'child-parser': {
    aim: 'Port SQL lexer & zero-copy AST span table',
    brief: 'Split from swarm-lead: owns src/parser.rs',
    role: 'worker',
    roles: ['worker'],
    split_from: 'swarm-lead',
    scope: { aim: 'AST span offset table', paths: ['src/parser.rs'] },
    unclaimed: false,
    last_script: 'CDR-198',
    last_active: nowSec - 60,
    last_machine: machine,
    host: 'claude-code'
  },
  'child-planner': {
    aim: 'Lower AST spans into vectorized physical join plans',
    brief: 'Split from swarm-lead: owns src/planner.rs',
    role: 'worker',
    roles: ['worker'],
    split_from: 'swarm-lead',
    scope: { aim: 'Lateral join & cast lowering', paths: ['src/planner.rs'] },
    unclaimed: false,
    last_script: 'CDR-201',
    last_active: nowSec - 30,
    last_machine: machine,
    host: 'claude-code'
  },
  'child-exec': {
    aim: 'Implement SIMD batch filter & hash-join probe loop',
    brief: 'Split from swarm-lead: owns src/exec.rs',
    role: 'worker',
    roles: ['worker'],
    split_from: 'swarm-lead',
    scope: { aim: 'SIMD batch filter', paths: ['src/exec.rs'] },
    unclaimed: false,
    last_script: 'CDR-203',
    last_active: nowSec - 20,
    last_machine: machine,
    host: 'opencode'
  },
  'child-storage': {
    aim: 'Read-only page latch & WAL checkpoint compaction',
    brief: 'Split from swarm-lead: owns src/storage.rs',
    role: 'worker',
    roles: ['worker'],
    split_from: 'swarm-lead',
    scope: { aim: 'WAL compaction', paths: ['src/storage.rs'] },
    unclaimed: false,
    last_script: 'CDR-195',
    last_active: nowSec - 95,
    last_machine: machine,
    host: 'claude-code'
  }
};

fs.writeFileSync(path.join(gitLhDir, 'sessions.json'), JSON.stringify(sessions, null, 2) + '\n', 'utf8');

const allUnread = [
  ['swarm-lead', 'child-parser', 'Lock AST span offsets before child-planner rebases onto main.'],
  ['child-parser', 'swarm-lead', 'AST spans locked at 16B; pushed token cursor fix for nested joins.'],
  ['child-exec', 'swarm-lead', 'Vectorized filter pass hits 1.4M rows/s; ready for integration review.'],
  ['child-storage', 'swarm-lead', 'WAL checkpoint compaction clean (14/14 tests); 0 leaked segments.'],
  ['child-parser', 'child-planner', 'Use SpanId::synthetic() when lowering implicit numeric casts.'],
  ['child-planner', 'child-parser', 'Seeing an alias collision on lateral subqueries -- check parser test #14.'],
  ['child-planner', 'child-exec', 'Physical plan now emits BatchStream(64) on hash-join build nodes.'],
  ['child-exec', 'child-planner', 'Keep nullable bitmap attached on outer-join right projections.'],
  ['child-storage', 'child-exec', 'Read-only scan releases page latch early now; pull latest branch.'],
  ['arch-advisor', 'swarm-lead', 'Contract check: keep zero-copy slice views across parser->planner boundary.'],
  ['swarm-lead', 'child-exec', 'Hold merge until child-planner pushes nullable bitmap projection.'],
  ['child-planner', 'swarm-lead', 'Lateral alias fix verified; rebasing onto child-parser branch now.'],
  ['child-storage', 'child-parser', 'Page header magic bytes moved to src/storage.rs const WAL_MAGIC.'],
  ['qa-gate', 'child-exec', 'p99 spike on empty batch probe -- guard len==0 before SIMD mask.']
];

const count = preset === 'light' ? 4 : preset === 'extreme' ? 14 : 10;
const chosen = allUnread.slice(0, count);

const msgs = [
  {
    id: 1,
    from: 'swarm-lead',
    text: 'Initial swarm kickoff: claim your assigned src/*.rs module scope.',
    key: 'seed|1',
    time: nowSec - 3600,
    broadcast: false,
    receipts: { 'child-planner': { state: 'acked', note: 'claimed', time: nowSec - 3500 } }
  },
  {
    id: 2,
    from: 'child-planner',
    text: 're M-001: Claimed src/planner.rs and synced baseline tests.',
    key: 'seed|2',
    time: nowSec - 3490,
    broadcast: false,
    receipts: { 'swarm-lead': { state: 'acked', note: 'ok', time: nowSec - 3400 } }
  }
];

chosen.forEach((item, idx) => {
  const id = idx + 3;
  const [from, to, text] = item;
  const t = nowSec - (chosen.length - idx) * 25;
  msgs.push({
    id,
    from,
    text,
    key: `seed|${id}|${from}|${to}`,
    time: t,
    broadcast: false,
    receipts: {
      [to]: { state: 'queued', note: '', time: t }
    }
  });
});

fs.writeFileSync(
  path.join(gitLhDir, 'messages.json'),
  JSON.stringify({ seq: msgs.length, msgs }, null, 2) + '\n',
  'utf8'
);

const homeProjectsPath = path.join(os.homedir(), '.llm_harness', 'projects.json');
let homeDoc = { projects: {} };
if (fs.existsSync(homeProjectsPath)) {
  try {
    homeDoc = JSON.parse(fs.readFileSync(homeProjectsPath, 'utf8'));
  } catch (_) {}
}
if (!homeDoc || typeof homeDoc !== 'object') homeDoc = { projects: {} };
if (!homeDoc.projects || typeof homeDoc.projects !== 'object') homeDoc.projects = {};
homeDoc.projects[sandboxDir] = {
  name: path.basename(sandboxDir),
  last_used: nowSec
};
fs.mkdirSync(path.dirname(homeProjectsPath), { recursive: true });
fs.writeFileSync(homeProjectsPath, JSON.stringify(homeDoc, null, 2) + '\n', 'utf8');

console.log(`[SANDBOX SEEDED] ${sandboxDir}`);
console.log(`  Preset: ${preset} | Sessions: ${Object.keys(sessions).length} (swarm-lead + 4 children + 3 peers) | Unread messages: ${chosen.length}`);
