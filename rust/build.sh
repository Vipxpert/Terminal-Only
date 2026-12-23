#!/usr/bin/env sh
# /llm_harness/rust/build.sh
set -eu
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
RUSTFLAGS="${RUSTFLAGS:-} -Awarnings" cargo build --release --manifest-path "$ROOT/rust/Cargo.toml"
DEST="${HOME}/.llm_harness/bin"
mkdir -p "$DEST"
cp "$ROOT/rust/target/release/llm_harness" "$DEST/llm_harness"
chmod +x "$DEST/llm_harness"
cp "$ROOT/rust/target/release/llm_harness_engine" "$DEST/llm_harness_engine"
chmod +x "$DEST/llm_harness_engine"
"$DEST/llm_harness_engine" --install-step record "$ROOT" || true
echo "Installed native Rust binary: $DEST/llm_harness"
echo "Installed the Rust engine: $DEST/llm_harness_engine (python harness.py --engine rust switches to it)"
