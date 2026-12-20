#!/bin/sh
# /llm_harness.swarm-readme-intro-integrate/tools/rust_suite.sh
# Runs the test suites against the Rust engine: sh tools/rust_suite.sh [suite name words] (no words = every suite). The shim stands in a folder that mirrors this repository without harness.py, since suites find knowledge/, playbooks/, experiments/ and workflow_commands.txt next to the harness they are given, while 'import harness' must still fail there, so a suite that tests Python in-process never passes as a Rust result.
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
for f in "$ROOT"/* "$ROOT"/.[!.]*; do
  n=$(basename "$f")
  case "$n" in harness.py|.git|.llm_harness|rust) continue ;; esac
  ln -s "$f" "$T/$n"
done
rm -f "$T/tools"
mkdir "$T/tools"
for f in "$ROOT"/tools/*; do ln -s "$f" "$T/tools/$(basename "$f")"; done
cp "$ROOT/tools/rust_harness_shim.py" "$T/rust_harness_shim.py"
export LLM_RUST_REF="$ROOT/harness.py" LLM_RUST_BIN="${LLM_RUST_BIN:-$ROOT/rust/target/debug/llm_harness_engine}"
cd "$ROOT"
python3 tests/run_all.py "$T/rust_harness_shim.py" "$@"
