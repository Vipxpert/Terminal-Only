// /llm_harness/rust/crates/harness-core/src/engine/r4b/mod.rs
//! harness.py lines 24107-26514 (l1_cases ... main and after), ported by worker port-r2 (readme-intro PM-048); port-r1 keeps r4 lines 21534-24106 in engine/r4.
//!
//! Module globals Python reassigns at run time, first assigned in this range: _JUST_INSTALLED, PUSH_PENDING, _LAUNCH_WATCH, _UNREACHABLE (Mutex statics in their modules).

// Comment (decision): readme-intro PM-030: harness.py swaps sys.stdout at run time, so no ported code may write to the real stdout; these macros shadow std's println!/print! in every r4b module (macro_rules scope is textual, so they must stay above the mod lines) and route them to the print / write_out stand-ins
macro_rules! println {
    () => {
        $crate::engine::common::print("")
    };
    ($($t:tt)*) => {
        $crate::engine::common::print(&format!($($t)*))
    };
}
#[allow(unused_macros)]
macro_rules! print {
    ($($t:tt)*) => {
        $crate::engine::common::write_out(&format!($($t)*))
    };
}
pub mod stubs;

pub mod cases;
pub use cases::*;
pub mod card;
pub use card::*;
pub mod install;
pub use install::*;
pub mod home;
pub use home::*;
pub mod menus;
pub use menus::*;
pub mod attached;
pub use attached::*;
pub mod merges;
pub use merges::*;
pub mod conform;
pub use conform::*;
pub mod steps;
pub mod mainrun;
pub use mainrun::*;
