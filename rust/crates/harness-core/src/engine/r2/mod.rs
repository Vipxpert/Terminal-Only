// /llm_harness/rust/crates/harness-core/src/engine/r2/mod.rs
//! harness.py lines 6634-13263 (hold_max_s ... up to swarm_launch), ported by worker port-r2.
//!
//! Module globals Python reassigns at run time, first assigned in this range:
//! CURRENT_SESSION, LOCK_DEPTH, TREE_PENDING, ATEXIT (Python's atexit registry; main must call atexit_run).

use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::Mutex;

pub static CURRENT_SESSION: Mutex<Option<String>> = Mutex::new(None);
pub static SESSIONS_SHOWN: AtomicBool = AtomicBool::new(false);
// Comment (invariant): one global for the whole engine, owned by r1::refs, as CURRENT_RUN; two statics of one name split the writers from the readers
pub use crate::engine::r1::refs::CURRENT_PART;
// Comment: Python sets ENDED_HOST only through globals() in apply_scope_change; it has no module-level definition
pub static ENDED_HOST: AtomicBool = AtomicBool::new(false);
pub static LOCK_DEPTH: AtomicI64 = AtomicI64::new(0);
pub static TREE_PENDING: AtomicBool = AtomicBool::new(false);
/// harness.py 9272: git status answers cached per run (a list of sets of paths).
pub static _DIRTY: Mutex<Vec<std::collections::BTreeSet<String>>> = Mutex::new(Vec::new());

/// harness.py _FOOT_CTX: which session, registry and state the footer's session lines read (None = not set).
pub struct FootCtx {
    pub session: Option<Option<String>>,
    pub reg: Option<serde_json::Value>,
    pub state: Option<serde_json::Value>,
    pub full: bool,
}
pub static _FOOT_CTX: Mutex<FootCtx> = Mutex::new(FootCtx { session: None, reg: None, state: None, full: false });

// Comment (decision): readme-intro PM-030: harness.py swaps sys.stdout at run time, so no ported code may write to the real stdout; these macros shadow std's println!/print! in every r2 module (macro_rules scope is textual, so they must stay above the mod lines) and route them to print / write_out
macro_rules! println {
    () => {
        $crate::engine::common::print("")
    };
    ($($t:tt)*) => {
        $crate::engine::common::print(&format!($($t)*))
    };
}
macro_rules! print {
    ($($t:tt)*) => {
        $crate::engine::common::write_out(&format!($($t)*))
    };
}
pub mod pyutil;
pub mod stubs;

pub mod output;
pub use output::*;
pub mod state;
pub use state::*;
pub mod sessions;
pub use sessions::*;
pub mod checks;
pub use checks::*;
pub mod unfinished;
pub use unfinished::*;
pub mod githolder;
pub mod gitrestore;
pub mod serves;
pub mod crossclaim;
pub mod advisors;
pub use advisors::*;
pub mod contracts;
pub use contracts::*;
pub mod footlines;
pub use footlines::*;
pub mod sessiontree;
pub use sessiontree::*;
pub mod treepage;
pub use treepage::*;
pub mod scopes;
pub use scopes::*;
pub mod scopechange;
pub use scopechange::*;
pub mod guard;
pub use guard::*;
pub mod events;
pub mod filecache;
pub use events::*;
pub mod delegate;
pub use delegate::*;
pub mod names;
pub mod deviceline;
pub mod installsteps;
pub mod hookreach;
pub mod hookturn;
pub mod hookpretool;
pub mod swarm;
pub use swarm::*;
pub mod team;
pub use team::*; pub mod carry; pub mod reuse;
pub mod swarmwatch;
pub use swarmwatch::*;
pub mod desk;
pub use desk::*;
pub mod deskproxy;
pub use deskproxy::*;
pub mod deskopen;
pub use deskopen::*;
pub mod deskreview;
pub use deskreview::*;
pub mod deskguard;
pub use deskguard::*;
pub mod deskview;
pub use deskview::*;
pub mod deskact;
pub use deskact::*;
pub mod deskchannel;
pub use deskchannel::*;
pub mod deskfeed;
pub use deskfeed::*;
pub mod deskwin;
pub use deskwin::*;
pub mod deskalert;
pub use deskalert::*;
pub mod deskscreen;
pub use deskscreen::*;
pub mod desktui;
pub use desktui::*;
pub mod deskcli;
pub use deskcli::*;
pub mod deskwatch;
pub use deskwatch::*;
pub mod deskweb;
pub use deskweb::*;
