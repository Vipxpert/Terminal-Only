#!/bin/sh
# /llm_harness.swarm-readme-intro-integrate/tools/repro_engine.sh
# Runs harness scripts in order against the Rust engine, then Python harness.py, each in a fresh git project whose origin is one commit ahead, and prints each run's output up to its rules print, to compare the two: sh tools/repro_engine.sh '<script 1 lines>' ['<script 2 lines>' ...] (a script without @SESSION runs with no session)
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN=${LLM_RUST_BIN:-$ROOT/rust/target/debug/llm_harness_engine}
for which in rust python; do
  T=$(mktemp -d)
  export LLM_HARNESS_HOME=$T/home LLM_SUITE_RUN=1 LLM_SKIP_DOCKER=1 LLM_HARNESS_NO_REAL_TABS=1 LLM_HARNESS_WORK_MODE=collab LLM_HARNESS_FETCH=0 GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
  mkdir -p $T/home
  git init -q --bare -b main $T/origin.git
  git clone -q $T/origin.git $T/proj 2>/dev/null
  (cd $T/proj && printf 'line one\nline two\n' > a.txt && git add a.txt && git commit -qm "feat: a" && git push -q origin main)
  git clone -q $T/origin.git $T/other
  (cd $T/other && printf 'line one\nREMOTE two\n' > a.txt && echo d > d.txt && git add -A && git commit -qm "feat: remote" && git push -q origin main)
  echo "=================== $which"
  n=0
  for s in "$@"; do
    n=$((n+1))
    printf '@SCRIPT [C: step %s]\n%b\n@WORKSPACE %s\n' "$n" "$s" "$T/proj" > $T/script.txt
    echo "----- step $n"
    # Comment (decision): the rules print is cut off by default, since it is long and the same on both sides; REPRO_FULL=1 keeps it, for differences inside the rules themselves
    cut_at=${REPRO_FULL:+/^NEVER MATCHES$/q}
    if [ $which = rust ]; then LLM_HARNESS_PY=/nonexistent "$BIN" < $T/script.txt 2>&1 | sed "${cut_at:-/=== L1 CONTRACT/q}" || true; else python3 "$ROOT/harness.py" < $T/script.txt 2>&1 | sed "${cut_at:-/=== L1 CONTRACT/q}" || true; fi
  done
  rm -rf $T
done
