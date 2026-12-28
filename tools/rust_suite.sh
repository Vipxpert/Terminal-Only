#!/bin/sh
# /llm_harness/tools/rust_suite.sh
# Runs the test suites against the Rust engine: sh tools/rust_suite.sh [suite name words] (no words = every suite). The shim stands in a folder that mirrors this repository without harness.py, since suites find knowledge/, playbooks/, experiments/ and workflow_commands.txt next to the harness they are given, while 'import harness' must still fail there, so a suite that tests Python in-process never passes as a Rust result.
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
for f in "$ROOT"/* "$ROOT"/.[!.]*; do
  n=$(basename "$f")
  case "$n" in harness.py|.git|.terminal-only|.llm_harness|rust) continue ;; esac
  ln -s "$f" "$T/$n"
done
rm -f "$T/tools"
mkdir "$T/tools"
for f in "$ROOT"/tools/*; do ln -s "$f" "$T/tools/$(basename "$f")"; done
# Comment (decision): the copy is named rust_harness.py, since the engine knows a call of the harness by a path ending in harness.py (a script running --release inside @RUN is refused only then), while 'import harness' still finds nothing here
cp "$ROOT/tools/rust_harness_shim.py" "$T/rust_harness.py"
# Comment (constraint): the suites test the engine, rust/target/debug/llm_harness_engine, which 'cargo build -p harness-core' makes; llm_harness (harness-cli) is the menu program, which reads its own options first, so suites run on it failed by the dozen (the handshake, --help, the menu) and read as engine faults; a missing engine stops the run here instead
export LLM_RUST_REF="$ROOT/archive/harness.py" LLM_RUST_BIN="${LLM_RUST_BIN:-$ROOT/rust/target/debug/llm_harness_engine}"
if [ ! -x "$LLM_RUST_BIN" ]; then echo "rust_suite.sh: no engine at $LLM_RUST_BIN: run 'cargo build -p harness-cli -p harness-core' in rust/, or set LLM_RUST_BIN" >&2; exit 2; fi
# Comment (decision): tests/rust_cli_test.py tests the installed program, llm_harness beside the engine; without this it skipped itself when it found none, and run_all.py names a suite that ran no check
export LLM_HARNESS_BIN="${LLM_HARNESS_BIN:-$ROOT/rust/target/debug/llm_harness}"
# Comment (decision): 2026-12-28: a suite may not load the frozen harness.py as a module in the engine's place, so only what the Rust engine does counts. This was asked for with --strict; without it nine suites failed on main for what the old Python does with the folder names of today, and others passed without testing the engine
# --with-python brings the old way back, for a look at the reference; --strict is still accepted
export LLM_RUST_STRICT=1
case "$1" in --strict) shift ;; --with-python) unset LLM_RUST_STRICT; shift ;; esac
cd "$ROOT"
python3 tests/run_all.py "$T/rust_harness.py" "$@"
