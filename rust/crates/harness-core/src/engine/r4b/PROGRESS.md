# r4b progress (harness.py 24107-26514), worker port-r2 (readme-intro PM-048)

Read this first after a restart. Test: `cargo test --manifest-path rust/Cargo.toml -p harness-core --offline -j 2 engine::r`.

Layout: r4b/stubs.rs re-exports r3's stand-ins (and through them r2's) and adds r4b-pending and r1 / r4 ones; modules import `super::stubs::*`, `crate::engine::r3::*`, `crate::engine::r2::*` and pyutil. When an r4b function that r2 or r3 stubs gets ported, that stub becomes `pub use crate::engine::r4b::<name>;`. engine/mod.rs has `pub mod r4b; pub use r4b::*;`.

Range note: port-r1 keeps r4 to L24106 and PM-048 gave this range from L24132; l1_cases, case_signals and case_index (L24107-24131) sat in that gap, so they are ported here; drop them at merge if port-r1 ported them too.
Merge note: the binary still calls engine::r4::main (a placeholder); point it at engine::r4b::main once main is ported here.

Done:
- 24107-24303 l1_cases, case_signals (file-order Vec), case_index, SYNTAX_LINE_DIRECTIVES, working_set_get, card_entries (print_card captured; the command-part split's lookahead by hand), help_lines, print_named_syntax, print_case, cases_auto_open, print_help (cases.rs)
- 24304-24445 print_card (its two long literals live verbatim in card_directives.txt / card_tail.txt, decoded at run time; a test checks the length), print_rules_file, rules_for_mode (card.rs)
- 24446-24710 INSTALL_FOLDERS, install_shipped, install_changes, checkpoint_unreviewed, install_blocked, install_refusal, install_source, install_run, update_install, install_after_keep, INSTALL_CMD (install_cmd()), _JUST_INSTALLED (JUST_INSTALLED), PUSH_PENDING, push_after_keep, push_kept_cli, _LAUNCH_WATCH (AtomicBool; no faulthandler, the watch thread only says the menu has not asked yet), launch_cli (returns the code), home_dir (install.rs); r3's install stubs and r2's home_dir stub now re-export these
- 24712-24903 projects_path, merge_project_entries, record_project, ask_line, ago_text (r2's stubs re-export both), clipboard_text, clipboard_script, run_clipboard_script and pipeline_adapter_cli (the script runs in the Rust binary itself), pipeline_adapter_scripts, PIPELINE_ADAPTER_READ_RE (+ pipeline_adapter_read for the KB lookahead), pipeline_adapter_asks, _UNREACHABLE, dirs_reachable (home.rs); next: 24904 menu_page
