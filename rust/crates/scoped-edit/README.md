# /llm_harness/rust/crates/scoped-edit/README.md
# scoped-edit

Standalone, stateless scope-aware text-editing engine extracted from Terminal-Only.
Zero harness, git, session, or UI dependencies -- only `regex` and `serde_json`.

## What it provides

- **Multi-language scope resolution** (`scope`): `Class.method`, `Parent > # Stage`, `Anchor +N..+M`, cross-layer ranges (`A.f .. B.h`), CSS/Vue/HTML blocks, and tree node paths.
- **Scope-first hunk matching** (`matching`): exact, indentation-agnostic fuzzy (with automatic re-indentation), whitespace-blind, and elided (`=== ... ===`) matching, plus `copy_range`.
- **Line edits, text replace, and atomic writes** (`hunk`): `=== LINE EDITS ===` (`0+`, `N:`, `N-`, `N+`), unique `@TEXT_REPLACE`, `<<U+hex>>` unescaping, and Windows-safe atomic file writes.
- **CPython-compatible diff opcodes** (`difflib`): `get_matching_blocks` and `get_opcodes`.
- **Stateless JSON stdio bridge** (`bridge` / `scoped-edit --stream`): drop-in subprocess bridge for Python, Go, TypeScript, C#, or any other host language.

## Rust library usage

    use scoped_edit::matching::apply_match;

    let (updated, status, detail) = apply_match(
        "mod.py",
        src,
        Some("B.f"),
        "        return 1",
        "        return 2",
    );

## JSON stdio bridge (`--stream`)

Start `scoped-edit --stream` and send one JSON object per line:

    {"op":"resolve_scope","path":"mod.py","content":"...","scope":"B.f"}
    {"op":"apply_match","path":"mod.py","content":"...","scope":"B.f","old":"...","new":"..."}
    {"op":"apply_elided","content":"...","old":"head\n=== ... ===\ntail","new":"..."}
    {"op":"apply_line_edits","old_lines":["a","b"],"instructions":["2: B"]}
    {"op":"apply_text_replace","content":"hello world","old":"world","new":"rust"}
    {"op":"copy_range","content":"...","first":"def f","stop":"def g"}
    {"op":"diff_opcodes","a":["x","y"],"b":["x","z"]}
