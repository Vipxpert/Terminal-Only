#!/usr/bin/env sh
# /llm_harness/rust/dev.sh
set -eu
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
ACTION="${1:-test}"

case "$ACTION" in
  test)
    if command -v cargo >/dev/null 2>&1; then
      cargo test --manifest-path "$ROOT/rust/Cargo.toml"
    else
      docker run --rm -v "$ROOT:/work" -v llm-harness-cargo-registry:/usr/local/cargo/registry -v llm-harness-cargo-target:/tmp/cargo-target llm-harness-rust-dev cargo test --manifest-path rust/Cargo.toml --target-dir /tmp/cargo-target
    fi
    ;;
  build)
    sh "$ROOT/rust/build.sh"
    ;;
  *)
    echo "Usage: rust/dev.sh [test | build]" >&2
    exit 2
    ;;
esac
