// /llm_harness/rust/crates/harness-core/src/engine/r3/mod.rs
//! harness.py lines 13264-19907 (swarm_launch ... up to claude_plugin_ids), ported by worker port-r2 (readme-intro PM-035).
//!
//! Module globals Python reassigns at run time, first assigned in this range: (none yet).

// Comment (decision): readme-intro PM-030: harness.py swaps sys.stdout at run time, so no ported code may write to the real stdout; these macros shadow std's println!/print! in every r3 module (macro_rules scope is textual, so they must stay above the mod lines) and route them to the print / write_out stand-ins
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
pub mod util;

pub mod swarmlife;
pub use swarmlife::*;
pub mod swarmrun;
pub use swarmrun::*;
pub mod split;
pub use split::*;
pub mod peers;
pub use peers::*;
pub mod directives;
pub use directives::*;
pub mod peermsg;
pub use peermsg::*;
pub mod messages;
pub use messages::*;
pub mod waits;
pub use waits::*;
pub mod address;
pub mod chatid;
pub mod msgsend;
pub mod msgtext;
pub use msgsend::*;
pub mod enforce;
pub use enforce::*;
pub mod glossary;
pub use glossary::*;
pub mod swarmext;
pub use swarmext::*;
pub mod switches;
pub use switches::*;
pub mod prefetch;
pub mod fallback;
pub mod ctxview;
pub mod passreads;
pub mod groups;
pub mod loans;
pub use loans::*;
pub mod roles;
pub use roles::*;
pub mod roledirs;
pub use roledirs::*;
pub mod duty;
pub use duty::*;
pub mod mergeclip;
pub use mergeclip::*;
pub mod focus;
pub use focus::*;
pub mod tokens;
pub use tokens::*;
pub mod opsexpand;
pub use opsexpand::*;
pub mod trustbits;
pub use trustbits::*;
pub mod trustgit;
pub use trustgit::*;
pub mod review;
pub use review::*;
pub mod keep;
pub use keep::*;
pub mod sandbox;
pub use sandbox::*;
pub mod hostsetup;
pub use hostsetup::*;
pub mod extras;
pub use extras::*;
pub mod trustui;
pub use trustui::*;
pub mod agentrun;
pub use agentrun::*;
pub mod trustcli;
pub use trustcli::*;
pub mod said;
