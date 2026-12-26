#!/bin/sh
# /llm_harness/run.sh
# Comment (decision): one launcher installs, updates and opens the menu. The copy in the install folder hands over to the installed harness, which updates itself from the harness folder it came from (unless a chat is trusted there or trusted work waits for review) and opens the menu; run from the harness folder it hands over the same way, so that check runs from code no chat can change. Only a first install, or the installed harness's own call (LLM_HARNESS_INSTALLING), installs from here
set -eu
PY=$(command -v python3 || command -v python || echo python3)
SELF_DIR=$(CDPATH= cd "$(dirname "$0")" && pwd)
INSTALLED_DIR=$(CDPATH= cd "$HOME/.llm_harness" 2>/dev/null && pwd || true)
case "${1:-}" in --install-only) LLM_INSTALL_ONLY=1; export LLM_INSTALL_ONLY; shift ;; esac
if [ "${LLM_INSTALL_ONLY:-0}" = "1" ]; then set -- --install-only "$@"; fi
RUST_BIN=""
if [ -x "$SELF_DIR/bin/llm_harness" ]; then
    RUST_BIN="$SELF_DIR/bin/llm_harness"
elif [ -x "$HOME/.llm_harness/bin/llm_harness" ]; then
    RUST_BIN="$HOME/.llm_harness/bin/llm_harness"
elif [ -x "$SELF_DIR/rust/dist/linux-x86_64/llm_harness" ]; then
    RUST_BIN="$SELF_DIR/rust/dist/linux-x86_64/llm_harness"
fi
# Comment (constraint): the installed harness runs this file to install (LLM_HARNESS_INSTALLING); without that test a keep's install opened the installed menu instead and reported success (2026-12-22)
if [ -n "$RUST_BIN" ] && [ "${LLM_INSTALL_ONLY:-0}" != "1" ] && [ "${LLM_HARNESS_INSTALLING:-0}" != "1" ]; then
    if [ "$#" -eq 0 ]; then
        exec "$RUST_BIN" --menu
    else
        exec "$RUST_BIN" "$@"
    fi
fi
ENGINE_BIN=""
if [ -x "$SELF_DIR/bin/llm_harness_engine" ]; then
    ENGINE_BIN="$SELF_DIR/bin/llm_harness_engine"
elif [ -x "$HOME/.llm_harness/bin/llm_harness_engine" ]; then
    ENGINE_BIN="$HOME/.llm_harness/bin/llm_harness_engine"
elif [ -x "$SELF_DIR/rust/dist/linux-x86_64/llm_harness_engine" ]; then
    ENGINE_BIN="$SELF_DIR/rust/dist/linux-x86_64/llm_harness_engine"
elif [ -x "$SELF_DIR/rust/target/release/llm_harness_engine" ]; then
    ENGINE_BIN="$SELF_DIR/rust/target/release/llm_harness_engine"
elif [ -x "$SELF_DIR/rust/target/debug/llm_harness_engine" ]; then
    ENGINE_BIN="$SELF_DIR/rust/target/debug/llm_harness_engine"
fi
if [ -n "$INSTALLED_DIR" ] && [ "$SELF_DIR" = "$INSTALLED_DIR" ]; then
    if [ -x "$SELF_DIR/bin/llm_harness_engine" ]; then
        exec "$SELF_DIR/bin/llm_harness_engine" --launch "$@"
    fi
    exec "$PY" "$SELF_DIR/harness.py" --launch "$@"
fi
if [ "${LLM_HARNESS_INSTALLING:-0}" != "1" ] && [ -f "$HOME/.llm_harness/run.sh" ]; then
    if [ -x "$HOME/.llm_harness/bin/llm_harness_engine" ]; then
        LLM_HARNESS_SOURCE="$SELF_DIR" exec "$HOME/.llm_harness/bin/llm_harness_engine" --launch "$@"
    elif [ -f "$HOME/.llm_harness/harness.py" ]; then
        LLM_HARNESS_SOURCE="$SELF_DIR" exec "$PY" "$HOME/.llm_harness/harness.py" --launch "$@"
    fi
fi
if [ "${1:-}" = "--install-only" ]; then shift; fi
# Comment (invariant): a first install runs this folder's own files with the user's rights, so it too refuses while a chat is trusted here or its trusted work waits for review (exit code 3 from install_refusal)
if [ "${LLM_HARNESS_INSTALLING:-0}" != "1" ]; then
    GATE=0
    if [ -n "$ENGINE_BIN" ]; then
        "$ENGINE_BIN" --install-step refusal "$SELF_DIR" || GATE=$?
    elif [ -f "$SELF_DIR/harness.py" ]; then
        "$PY" -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); w=m.install_refusal(sys.argv[2]); w and print(w); sys.exit(3 if w else 0)" "$SELF_DIR/harness.py" "$SELF_DIR" 2>/dev/null || GATE=$?
    fi
    if [ "$GATE" = "3" ]; then exit 1; fi
fi

TEMP_DIR=""

# Always end with a status line, and keep the window open when run in a terminal (NO_PAUSE=1 skips the pause).
finish() {
    status=$?
    [ -z "$TEMP_DIR" ] || rm -rf "$TEMP_DIR"
    if [ "$status" -ne 0 ]; then
        echo ""
        echo "ERROR: Harness setup stopped (exit code $status). Read the messages above."
    elif [ "${PULL_FAILED:-0}" = "1" ]; then
        echo "To get the newest harness: if this is your own copy of the harness, run run.sh again and answer y when it offers to set your local changes aside on a backup branch; if you develop the harness, see why with git status -sb in $SOURCE_DIR and settle the branch with git."
    fi
    if [ -t 0 ] && [ -t 1 ] && [ "${NO_PAUSE:-0}" != "1" ]; then
        printf '\nPress Enter to close...'
        read -r _ || true
    fi
}
trap finish EXIT
trap 'exit 130' HUP INT TERM
# Comment (decision): after an install, or when it is already up to date, the installed harness's own call and --install-only stop here; a run by hand opens the menu
after_install() {
    NO_PAUSE=1
    if [ "${LLM_HARNESS_INSTALLING:-0}" = "1" ] || [ "${LLM_INSTALL_ONLY:-0}" = "1" ]; then exit 0; fi
    if [ -x "$TARGET_DIR/bin/llm_harness" ]; then
        exec "$TARGET_DIR/bin/llm_harness" --menu "$@"
    fi
    "$PY" "$TARGET_DIR/harness.py" --menu "$@"
    exit $?
}

# Comment (decision): harness.py is frozen (N035), so Rust-only commits leave Python files unchanged and hit the up-to-date shortcut; check both bin/llm_harness and bin/llm_harness_engine (plus embedded .txt/.html assets and Cargo.lock) from both paths so --install-only never leaves stale Rust binaries
sync_rust_bin() {
    if [ -f "$SOURCE_DIR/rust/build.sh" ]; then
        if { [ -x "$TARGET_DIR/bin/llm_harness_engine" ] && ! "$TARGET_DIR/bin/llm_harness_engine" --install-step same-source "$SOURCE_DIR" >/dev/null 2>&1; } || "$PY" -c "import os,sys; s,b1,b2=sys.argv[1:4]; bm=min(os.path.getmtime(b) if os.path.isfile(b) else 0 for b in (b1,b2)); extra=[os.path.getmtime(p) for p in (os.path.join(s,'rust','Cargo.toml'),os.path.join(s,'rust','Cargo.lock')) if os.path.isfile(p)]; latest=max([os.path.getmtime(os.path.join(r,f)) for r,_,fs in os.walk(os.path.join(s,'rust','crates')) for f in fs if f.endswith(('.rs','.toml','.txt','.html'))]+extra,default=0); sys.exit(0 if latest>bm else 1)" "$SOURCE_DIR" "$TARGET_DIR/bin/llm_harness" "$TARGET_DIR/bin/llm_harness_engine" 2>/dev/null; then
            echo "Updating native Rust binaries (rust/ sources changed)..."
            sh "$SOURCE_DIR/rust/build.sh" || echo "WARNING: native Rust binary rebuild failed (run rust/build.sh by hand to retry)."
        fi
    fi
}

SOURCE_DIR=$(CDPATH= cd "$(dirname "$0")" && pwd)
# Comment (order): pull before anything is staged, then start this script again from the top, because the pull may have replaced this very file and a shell reads a script as it runs; LLM_SETUP_PULLED stops the second run from pulling again
# Comment (decision): a chat's or a keep's install from a work branch asked to switch to main and then called a good install NOT updated (2026-12-22); it installs that branch as it is, and only the menu's u asks and pulls there
AS_IS=0
if [ "${LLM_INSTALL_ONLY:-0}" = "1" ] && command -v git >/dev/null 2>&1; then
    AS_BRANCH=$(git -C "$SOURCE_DIR" rev-parse --abbrev-ref HEAD 2>/dev/null || true)
    case "$AS_BRANCH" in ""|main|master) ;; *) AS_IS=1; echo "Installing branch $AS_BRANCH as it is, without a pull." ;; esac
fi
if [ "$AS_IS" = "0" ] && [ "${LLM_SETUP_PULLED:-0}" != "1" ] && [ -e "$SOURCE_DIR/.git" ] && command -v git >/dev/null 2>&1; then
    if [ -f "$SOURCE_DIR/.git/MERGE_HEAD" ]; then
        echo "WARNING: a git merge is in progress in $SOURCE_DIR. Skipping git pull; finish it with @GIT_MERGE --continue or undo with @GIT_MERGE --abort."
        PULL_FAILED=1
    else
        # Comment (decision): tokens.json is dirtied locally by paste counts and never committed alone, so park it before --update-guard and git pull --ff-only and 3-way merge it back afterward
        # Comment (invariant): both names of a project's memory folder, new first, as harness_core::storage::MEMORY_DIRS has them (tests/memory_dir_names_test.py keeps them in step)
        pick_mem() { MEM=.llm_harness; if [ -d "$SOURCE_DIR/.terminal-only" ]; then MEM=.terminal-only; fi; }
        pick_mem
        TOK_STATUS=$(git -C "$SOURCE_DIR" status --porcelain -- $MEM/tokens.json 2>/dev/null || true)
        TOK_LOCAL=""
        TOK_BASE=""
        if [ -n "$TOK_STATUS" ] && [ -f "$SOURCE_DIR/$MEM/tokens.json" ]; then
            TOK_LOCAL=$(mktemp "${TMPDIR:-/tmp}/llm_harness_tok_local.XXXXXX")
            TOK_BASE=$(mktemp "${TMPDIR:-/tmp}/llm_harness_tok_base.XXXXXX")
            cp "$SOURCE_DIR/$MEM/tokens.json" "$TOK_LOCAL"
            git -C "$SOURCE_DIR" show HEAD:$MEM/tokens.json > "$TOK_BASE" 2>/dev/null || : > "$TOK_BASE"
            case "$TOK_STATUS" in
                '??'*) rm -f "$SOURCE_DIR/$MEM/tokens.json" ;;
                *) git -C "$SOURCE_DIR" checkout -- $MEM/tokens.json >/dev/null 2>&1 || true ;;
            esac
        fi
        # Comment (decision): --update-guard runs before the upstream check so an empty leftover branch (with or without an upstream) is switched back to main first; in a user's clone it also offers to set aside local edits/commits (exit 3 skips the update)
        UPDATE_SKIPPED=0
        if [ -n "$ENGINE_BIN" ]; then
            "$ENGINE_BIN" --update-guard "$SOURCE_DIR" || { [ $? -eq 3 ] && UPDATE_SKIPPED=1; }
        else
            GUARD_PY=$(command -v python3 || command -v python || true)
            if [ -n "$GUARD_PY" ] && [ -f "$SOURCE_DIR/harness.py" ]; then
                "$GUARD_PY" "$SOURCE_DIR/harness.py" --update-guard "$SOURCE_DIR" || { [ $? -eq 3 ] && UPDATE_SKIPPED=1; }
            fi
        fi
        NO_UPSTREAM=0
        if [ "$UPDATE_SKIPPED" = "0" ] && ! git -C "$SOURCE_DIR" rev-parse --abbrev-ref --symbolic-full-name '@{u}' >/dev/null 2>&1; then
            NO_UPSTREAM=1
        fi
        PULL_RC=0
        if [ "$UPDATE_SKIPPED" = "1" ]; then
            PULL_RC=1
        elif [ "$NO_UPSTREAM" = "0" ]; then
            CUR_BRANCH=$(git -C "$SOURCE_DIR" rev-parse --abbrev-ref HEAD 2>/dev/null || true)
            echo "Pulling the latest harness (${CUR_BRANCH:-HEAD}) from its repository..."
            git -C "$SOURCE_DIR" pull --ff-only || PULL_RC=$?
        fi
        if [ -n "$TOK_LOCAL" ]; then
            # Comment (invariant): chosen again after the pull, so a pull that brings the folder's rename never writes tokens.json back under the old name
            pick_mem
            if [ "$NO_UPSTREAM" = "0" ] && [ "$PULL_RC" -eq 0 ] && [ -f "$SOURCE_DIR/$MEM/tokens.json" ] && [ -n "$ENGINE_BIN" ]; then
                "$ENGINE_BIN" --install-step merge-tokens "$TOK_BASE" "$TOK_LOCAL" "$SOURCE_DIR/$MEM/tokens.json" >/dev/null 2>&1 || cp "$TOK_LOCAL" "$SOURCE_DIR/$MEM/tokens.json"
            elif [ "$NO_UPSTREAM" = "0" ] && [ "$PULL_RC" -eq 0 ] && [ -f "$SOURCE_DIR/$MEM/tokens.json" ] && [ -f "$SOURCE_DIR/harness.py" ] && command -v python3 >/dev/null 2>&1; then
                python3 -c "import importlib.util,os,sys; h,bp,lp,tp=sys.argv[1:5]; s=importlib.util.spec_from_file_location('lh',h); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); r=lambda p: open(p,encoding='utf-8').read() if os.path.isfile(p) else ''; out=m.merge_tokens_text(r(bp),r(lp),r(tp)); open(tp,'w',encoding='utf-8',newline='\n').write(out)" "$SOURCE_DIR/harness.py" "$TOK_BASE" "$TOK_LOCAL" "$SOURCE_DIR/$MEM/tokens.json" >/dev/null 2>&1 || cp "$TOK_LOCAL" "$SOURCE_DIR/$MEM/tokens.json"
            else
                mkdir -p "$SOURCE_DIR/$MEM"
                cp "$TOK_LOCAL" "$SOURCE_DIR/$MEM/tokens.json"
            fi
            rm -f "$TOK_LOCAL" "$TOK_BASE"
        fi
        if [ "$NO_UPSTREAM" = "0" ]; then
            if [ "$PULL_RC" -eq 0 ]; then
                LLM_SETUP_PULLED=1 exec sh "$0" "$@"
            fi
            echo "WARNING: git pull did not complete. Installing the files that are already here."
            PULL_FAILED=1
        fi
    fi
fi
# Comment (invariant): an unfinished merge or a marker at the start of a line means the checkout may hold broken or half-merged files; installing it would replace a working harness with a broken one, so nothing is installed
if [ -f "$SOURCE_DIR/.git/MERGE_HEAD" ]; then
    echo "ERROR: an unfinished git merge is in progress in $SOURCE_DIR, so nothing was installed. Finish it with @GIT_MERGE --continue or undo with @GIT_MERGE --abort."
    exit 1
fi
for f in harness.py workflow_commands.txt harness_launcher.py; do
    if [ -f "$SOURCE_DIR/$f" ] && grep -Eq '^(<<<<<<<|>>>>>>>) ' "$SOURCE_DIR/$f"; then
        echo "ERROR: $f has unresolved merge conflict markers, so nothing was installed. Finish the merge first."
        exit 1
    fi
done
TARGET_DIR="$HOME/.llm_harness"

if [ ! -f "$SOURCE_DIR/workflow_commands.txt" ]; then
    echo "ERROR: Missing workflow_commands.txt in $SOURCE_DIR"
    exit 1
fi
if [ -z "$ENGINE_BIN" ] && [ ! -f "$SOURCE_DIR/harness.py" ]; then
    echo "ERROR: Missing harness.py in $SOURCE_DIR"
    exit 1
fi

# Comment (decision): the version is read as text from the VERSION line of harness.py (or Rust consts.rs when harness.py is absent), so it needs neither Python nor a working install, and the installed one is read before the files are replaced
version_of() { sed -n 's/^VERSION = "\(.*\)".*/\1/p' "$1" 2>/dev/null | head -n 1; }
rust_version_of() { sed -n 's/^pub const VERSION: &str = "\(.*\)".*/\1/p' "$1" 2>/dev/null | head -n 1; }
# Comment (decision): an install with the launcher keeps the version line in harness_core.py, and harness.py is the launcher; pure-Rust installs report from bin/llm_harness --version
installed_version() {
    v=$(version_of "$TARGET_DIR/harness_core.py")
    [ -n "$v" ] || v=$(version_of "$TARGET_DIR/harness.py")
    if [ -z "$v" ] && [ -x "$TARGET_DIR/bin/llm_harness" ]; then
        v=$("$TARGET_DIR/bin/llm_harness" --version 2>/dev/null | head -n 1 || true)
    fi
    printf '%s' "$v"
}
AVAILABLE=$(version_of "$SOURCE_DIR/harness.py")
[ -n "$AVAILABLE" ] || AVAILABLE=$(rust_version_of "$SOURCE_DIR/rust/crates/harness-core/src/engine/r1/consts.rs")
INSTALLED_BEFORE=$(installed_version)
echo "Harness version: ${INSTALLED_BEFORE:-none} -> ${AVAILABLE:-unknown}"
UP_TO_DATE=0
if [ -n "$ENGINE_BIN" ] && { [ -x "$TARGET_DIR/bin/llm_harness_engine" ] || [ -f "$TARGET_DIR/harness.py" ]; }; then
    "$ENGINE_BIN" --install-step changes "$SOURCE_DIR" "$TARGET_DIR" >/dev/null 2>&1 && UP_TO_DATE=1 || true
elif [ -f "$TARGET_DIR/harness.py" ] && [ -f "$SOURCE_DIR/harness.py" ]; then
    "$PY" -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); sys.exit(1 if m.install_changes(sys.argv[2],sys.argv[3]) else 0)" "$SOURCE_DIR/harness.py" "$SOURCE_DIR" "$TARGET_DIR" 2>/dev/null && UP_TO_DATE=1 || true
fi
if [ "$UP_TO_DATE" = "1" ]; then
    echo "The installed harness is up to date with $SOURCE_DIR"
    # Comment (decision): a run by hand with nothing to install still gets the Docker step and the optional Claude Code step, or they ran only in installs, and those are --install-only runs that skip them (seen 2026-12-06); the same call follows the git check below
    if [ -n "$ENGINE_BIN" ]; then
        "$ENGINE_BIN" --install-step setup-extras 2>/dev/null || true
    elif [ -f "$SOURCE_DIR/harness.py" ]; then
        "$PY" -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); m.setup_extras()" "$SOURCE_DIR/harness.py" 2>/dev/null || true
    fi
    sync_rust_bin
    after_install "$@"
fi
STAMP=$(date '+%Y%m%d-%H%M%S')
TEMP_DIR="$TARGET_DIR/.setup-tmp-$STAMP"
BACKUP_DIR="$TARGET_DIR/.backups/$STAMP"
mkdir -p "$TARGET_DIR" "$TEMP_DIR"

# Stage harness files before replacing the current installation.
# Comment (decision): with harness_launcher.py here, the harness goes in as harness_core.py and the launcher as harness.py, so each run loads the compiled harness from its cache instead of compiling it (harness_launcher.py says how); when harness.py is absent (engine-only bundle), skip Python staging
LAUNCHER=0
if [ -f "$SOURCE_DIR/harness.py" ]; then
    if [ -f "$SOURCE_DIR/harness_launcher.py" ]; then
        LAUNCHER=1
        cp "$SOURCE_DIR/harness.py" "$TEMP_DIR/harness_core.py"
        cp "$SOURCE_DIR/harness_launcher.py" "$TEMP_DIR/harness.py"
    else
        cp "$SOURCE_DIR/harness.py" "$TEMP_DIR/harness.py"
    fi
fi
cp "$SOURCE_DIR/workflow_commands.txt" "$TEMP_DIR/workflow_commands.txt"
if [ -d "$SOURCE_DIR/knowledge" ]; then
    cp -R "$SOURCE_DIR/knowledge" "$TEMP_DIR/knowledge"
else
    echo "WARNING: the knowledge folder is missing next to this setup file; the knowledge library will not be installed."
fi
if [ -d "$SOURCE_DIR/playbooks" ]; then
    cp -R "$SOURCE_DIR/playbooks" "$TEMP_DIR/playbooks"
else
    echo "WARNING: the playbooks folder is missing next to this setup file; the playbooks will not be installed."
fi

install_cbm() {
    INSTALLER="$TEMP_DIR/cbm-install.sh"
    if command -v curl >/dev/null 2>&1; then
        if ! curl -fsSL --connect-timeout 5 --max-time 60 \
            https://raw.githubusercontent.com/DeusData/codebase-memory-mcp/main/install.sh \
            -o "$INSTALLER"; then
            echo "WARNING: Could not download the CBM installer. Continuing without changing CBM."
            return 0
        fi
    elif command -v wget >/dev/null 2>&1; then
        if ! wget -qO "$INSTALLER" --timeout=60 \
            https://raw.githubusercontent.com/DeusData/codebase-memory-mcp/main/install.sh; then
            echo "WARNING: Could not download the CBM installer. Continuing without changing CBM."
            return 0
        fi
    else
        echo "WARNING: Neither curl nor wget is available. Skipping CBM installation/update."
        return 0
    fi

    if ! bash "$INSTALLER" --skip-config; then
        echo "WARNING: CBM installer failed. Continuing with the existing CBM state."
        return 0
    fi
    rm -f "$INSTALLER"
}

cbm_step() {
# Find CBM without assuming the current shell's PATH has been refreshed.
CBM_BIN=""
if command -v codebase-memory-mcp >/dev/null 2>&1; then
    CBM_BIN=$(command -v codebase-memory-mcp)
elif [ -x "$HOME/.local/bin/codebase-memory-mcp" ]; then
    CBM_BIN="$HOME/.local/bin/codebase-memory-mcp"
elif [ -x "$HOME/.local/bin/codebase-memory-mcp.exe" ]; then
    CBM_BIN="$HOME/.local/bin/codebase-memory-mcp.exe"
fi

# Check GitHub's latest release first. If the network is unavailable, leave
# any existing CBM installation untouched and continue installing the harness.
LATEST=""
if command -v curl >/dev/null 2>&1; then
    RELEASE_JSON=$(curl -fsSL --connect-timeout 4 --max-time 10 \
        https://api.github.com/repos/DeusData/codebase-memory-mcp/releases/latest 2>/dev/null || true)
    LATEST=$(printf '%s' "$RELEASE_JSON" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"v\{0,1\}\([0-9][0-9.]*\)".*/\1/p' | head -n 1)
elif command -v wget >/dev/null 2>&1; then
    RELEASE_JSON=$(wget -qO- --timeout=10 \
        https://api.github.com/repos/DeusData/codebase-memory-mcp/releases/latest 2>/dev/null || true)
    LATEST=$(printf '%s' "$RELEASE_JSON" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"v\{0,1\}\([0-9][0-9.]*\)".*/\1/p' | head -n 1)
fi

if [ -z "$LATEST" ]; then
    if [ -n "$CBM_BIN" ]; then
        echo "CBM: Could not check the latest release (offline or GitHub unavailable). Keeping the installed version."
    else
        echo "CBM: Could not check the latest release (offline or GitHub unavailable). Skipping CBM installation."
    fi
else
    INSTALLED=""
    if [ -n "$CBM_BIN" ]; then
        VERSION_OUTPUT=$("$CBM_BIN" --version 2>&1 || true)
        INSTALLED=$(printf '%s' "$VERSION_OUTPUT" | grep -Eo '[0-9]+\.[0-9]+\.[0-9]+' | head -n 1 || true)
    fi

    if [ -n "$CBM_BIN" ] && [ -n "$INSTALLED" ]; then
        # Return 0 when installed >= latest, 1 when installed < latest.
        if awk -v latest="$LATEST" -v installed="$INSTALLED" 'BEGIN {
            split(latest,a,"."); split(installed,b,".");
            for(i=1;i<=3;i++) {
                if ((b[i]+0) > (a[i]+0)) exit 0;
                if ((b[i]+0) < (a[i]+0)) exit 1;
            }
            exit 0;
        }'; then
            echo "CBM: Installed version $INSTALLED is already at least the latest release $LATEST. Skipping."
        else
            echo "CBM: Updating $INSTALLED to latest release $LATEST..."
            install_cbm
        fi
    elif [ -n "$CBM_BIN" ]; then
        echo "CBM: Installed, but its version could not be read safely. Leaving it untouched."
    else
        echo "CBM: Not installed. Installing latest release $LATEST..."
        install_cbm
    fi
fi
}

# Comment (decision): the CBM check talks to GitHub and may download an installer, the slowest step of setup, so it runs in the background while git is checked and the files are installed, and setup shows its messages once it is done; LLM_SKIP_CBM=1 skips it, for tests and offline installs
CBM_PID=""
if [ -z "${LLM_SKIP_CBM:-}" ]; then
    echo "Checking Codebase Memory (CBM) in the background..."
    cbm_step > "$TEMP_DIR/cbm.log" 2>&1 &
    CBM_PID=$!
fi
# Comment (decision): trusted chats keep their checkpoints in git, so setup installs git when it is missing (Homebrew on macOS; elsewhere it says how); a failure is only a warning, since the harness itself runs without git
if [ -n "$ENGINE_BIN" ]; then
    "$ENGINE_BIN" --install-step ensure-git 2>/dev/null || true
elif [ -f "$SOURCE_DIR/harness.py" ]; then
    "$PY" -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); w=m.ensure_git(); w and print('WARNING: '+w+' (trusted chats need git for their checkpoints)')" "$SOURCE_DIR/harness.py" 2>/dev/null || true
fi
# Comment (decision): the owner wants setup to install Docker Desktop when Docker is missing (Homebrew on macOS; on Linux it says how) and start it when it is stopped, so --sandbox and its tests work; only they need Docker, so a failure is only a warning; LLM_SKIP_DOCKER=1 skips it, for tests and offline installs; then the optional Claude Code step (LLM_SKIP_CLAUDE=1 skips it)
if [ -n "$ENGINE_BIN" ]; then
    "$ENGINE_BIN" --install-step setup-extras 2>/dev/null || true
elif [ -f "$SOURCE_DIR/harness.py" ]; then
    "$PY" -c "import importlib.util,sys; s=importlib.util.spec_from_file_location('lh',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); m.setup_extras()" "$SOURCE_DIR/harness.py" 2>/dev/null || true
fi

# Back up existing files when upgrading.
if [ -f "$TARGET_DIR/harness.py" ] || [ -f "$TARGET_DIR/workflow_commands.txt" ]; then
    mkdir -p "$BACKUP_DIR"
    for file in harness.py harness_core.py workflow_commands.txt; do
        if [ -f "$TARGET_DIR/$file" ]; then cp "$TARGET_DIR/$file" "$BACKUP_DIR/$file"; fi
    done
    echo "Existing harness installation detected. Upgrading..."
else
    echo "No existing harness installation detected. Installing..."
fi

# Comment (order): the harness goes in before the launcher, so a launcher never starts without it; an install without the launcher removes a harness_core.py left from before only once its own harness.py is in place
if [ -f "$TEMP_DIR/harness.py" ]; then
    if [ "$LAUNCHER" = "1" ]; then mv "$TEMP_DIR/harness_core.py" "$TARGET_DIR/harness_core.py"; fi
    mv "$TEMP_DIR/harness.py" "$TARGET_DIR/harness.py"
    if [ "$LAUNCHER" != "1" ]; then rm -f "$TARGET_DIR/harness_core.py"; fi
fi
mv "$TEMP_DIR/workflow_commands.txt" "$TARGET_DIR/workflow_commands.txt"
if [ -x "$SOURCE_DIR/bin/llm_harness_engine" ] && [ ! -f "$SOURCE_DIR/rust/build.sh" ]; then
    mkdir -p "$TARGET_DIR/bin"
    cp "$SOURCE_DIR/bin/llm_harness_engine" "$TARGET_DIR/bin/llm_harness_engine.new"
    chmod 755 "$TARGET_DIR/bin/llm_harness_engine.new"
    mv -f "$TARGET_DIR/bin/llm_harness_engine.new" "$TARGET_DIR/bin/llm_harness_engine"
fi
if [ -d "$TEMP_DIR/knowledge" ]; then
    if [ -d "$TARGET_DIR/knowledge" ]; then
        mkdir -p "$BACKUP_DIR"
        cp -R "$TARGET_DIR/knowledge" "$BACKUP_DIR/knowledge"
        rm -rf "$TARGET_DIR/knowledge"
    fi
    mv "$TEMP_DIR/knowledge" "$TARGET_DIR/knowledge"
fi
if [ -d "$TEMP_DIR/playbooks" ]; then
    if [ -d "$TARGET_DIR/playbooks" ]; then
        mkdir -p "$BACKUP_DIR"
        cp -R "$TARGET_DIR/playbooks" "$BACKUP_DIR/playbooks"
        rm -rf "$TARGET_DIR/playbooks"
    fi
    mv "$TEMP_DIR/playbooks" "$TARGET_DIR/playbooks"
fi
if [ -d "$SOURCE_DIR/adapters/claude-code" ]; then
    cp "$SOURCE_DIR"/adapters/claude-code/*.py "$TARGET_DIR/"
    python3 "$TARGET_DIR/install_hooks.py" || python "$TARGET_DIR/install_hooks.py" || echo "WARNING: the Claude Code auto-shell hooks could not be installed."
fi
if [ -n "$CBM_PID" ]; then
    wait "$CBM_PID" || true
    cat "$TEMP_DIR/cbm.log" 2>/dev/null || true
fi
chmod 644 "$TARGET_DIR/workflow_commands.txt"
[ ! -f "$TARGET_DIR/harness.py" ] || chmod 644 "$TARGET_DIR/harness.py"
[ ! -f "$TARGET_DIR/harness_core.py" ] || chmod 644 "$TARGET_DIR/harness_core.py"
cp "$SOURCE_DIR/run.sh" "$TARGET_DIR/run.sh" && chmod 755 "$TARGET_DIR/run.sh"
printf '%s\n' "$SOURCE_DIR" > "$TARGET_DIR/source_dir.txt"
sync_rust_bin
if [ -z "$ENGINE_BIN" ] && [ -x "$TARGET_DIR/bin/llm_harness_engine" ]; then
    ENGINE_BIN="$TARGET_DIR/bin/llm_harness_engine"
    "$ENGINE_BIN" --install-step ensure-git 2>/dev/null || true
    "$ENGINE_BIN" --install-step setup-extras 2>/dev/null || true
fi
if [ ! -x "$TARGET_DIR/bin/llm_harness" ] && [ ! -x "$TARGET_DIR/bin/llm_harness_engine" ] && [ ! -f "$TARGET_DIR/harness.py" ]; then
    echo "ERROR: No native Terminal-Only binary was installed (and no archived harness.py is in $TARGET_DIR)."
    echo "Install Rust (https://rustup.rs), reopen your terminal, and re-run run.sh."
    exit 1
fi
rm -f "$TARGET_DIR/llm-harness.sh"
echo "Start the menu with: $TARGET_DIR/run.sh (it keeps the harness up to date with $SOURCE_DIR)"
# Comment (decision): keep the five newest backups, since every update after an edit makes one
if [ -d "$TARGET_DIR/.backups" ]; then ls -1 "$TARGET_DIR/.backups" | sort -r | tail -n +6 | while read -r old; do rm -rf "$TARGET_DIR/.backups/$old"; done; fi

# Comment (workaround): Linux terminal output copy needs wl-copy, xclip, or xsel; install one best-effort without aborting setup under set -eu
if [ "$(uname -s 2>/dev/null || true)" != "Darwin" ] && ! command -v pbcopy >/dev/null 2>&1 && ! command -v wl-copy >/dev/null 2>&1 && ! command -v xclip >/dev/null 2>&1 && ! command -v xsel >/dev/null 2>&1; then
    CLIP_PKG="xclip"
    if [ "${XDG_SESSION_TYPE:-}" = "wayland" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; then CLIP_PKG="wl-clipboard"; fi
    SUDO=""
    if [ "$(id -u 2>/dev/null || echo 1)" -ne 0 ] && command -v sudo >/dev/null 2>&1; then SUDO="sudo"; fi
    CLIP_OK=0
    if command -v apt-get >/dev/null 2>&1; then
        $SUDO apt-get update -qq >/dev/null 2>&1 || true
        if $SUDO apt-get install -y -qq "$CLIP_PKG" >/dev/null 2>&1; then CLIP_OK=1; fi
    elif command -v dnf >/dev/null 2>&1; then
        if $SUDO dnf install -y -q "$CLIP_PKG" >/dev/null 2>&1; then CLIP_OK=1; fi
    elif command -v pacman >/dev/null 2>&1; then
        if $SUDO pacman -S --noconfirm --needed "$CLIP_PKG" >/dev/null 2>&1; then CLIP_OK=1; fi
    elif command -v zypper >/dev/null 2>&1; then
        if $SUDO zypper --non-interactive install "$CLIP_PKG" >/dev/null 2>&1; then CLIP_OK=1; fi
    elif command -v apk >/dev/null 2>&1; then
        if $SUDO apk add --no-cache "$CLIP_PKG" >/dev/null 2>&1; then CLIP_OK=1; fi
    fi
    if [ "$CLIP_OK" -eq 1 ]; then echo "Clipboard: Installed $CLIP_PKG."; else echo "WARNING: Could not install $CLIP_PKG automatically. Install xclip, xsel or wl-copy by hand if needed."; fi
fi

echo ""
if [ "${PULL_FAILED:-0}" = "1" ]; then echo "Setup finished, but the harness was NOT updated: git pull failed, so the files already in this folder were installed."; else echo "Setup successful."; fi
echo "Harness installed at: $TARGET_DIR"
echo "Installed version now: $(installed_version)"
[ ! -d "$BACKUP_DIR" ] || echo "Harness backup at: $BACKUP_DIR"
after_install "$@"
