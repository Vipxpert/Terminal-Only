#!/bin/sh
# /llm_harness/llm-harness.sh
# Opens the harness menu, the same as a bare harness.py call at a terminal; setup installs it next to harness.py.
DIR=$(cd "$(dirname "$0")" && pwd)
if command -v python3 >/dev/null 2>&1; then
    exec python3 "$DIR/harness.py" --menu "$@"
fi
exec python "$DIR/harness.py" --menu "$@"
