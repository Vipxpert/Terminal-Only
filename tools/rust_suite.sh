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
# Comment (constraint): cargo build -p harness-cli makes rust/target/debug/llm_harness and no llm_harness_engine any more, so the old default named a missing file and every suite failed on the shim's exec, which read as engine faults; a missing binary stops the run here instead
export LLM_RUST_REF="$ROOT/harness.py" LLM_RUST_BIN="${LLM_RUST_BIN:-$ROOT/rust/target/debug/llm_harness}"
if [ ! -x "$LLM_RUST_BIN" ]; then echo "rust_suite.sh: no engine at $LLM_RUST_BIN: run 'cargo build -p harness-cli' in rust/, or set LLM_RUST_BIN" >&2; exit 2; fi
# Comment (decision): tests/rust_cli_test.py tests the installed program, which is the same binary; without this it looked for a program beside the engine and skipped itself when none stood there
export LLM_HARNESS_BIN="${LLM_HARNESS_BIN:-$LLM_RUST_BIN}"
# --strict: a suite may not load harness.py as a module in the engine's place, so only what the Rust engine does counts
if [ "$1" = "--strict" ]; then export LLM_RUST_STRICT=1; shift; fi
cd "$ROOT"
python3 tests/run_all.py "$T/rust_harness.py" "$@"
