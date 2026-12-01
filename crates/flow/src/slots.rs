//! A repo's pool of slots in a task's flow (`workspace.pool`, the folders and pins: crates/core/src/pool.rs). One part
//! per file in slots/: claiming a free slot when a queued task gets its turn, putting the task's branch in it when its
//! agent starts, and handing it back when the task is done, cleared or archived. More: docs/pool.md.
pub mod claim;
pub mod open;
pub mod release;
pub use claim::{claim_for, wants, Claim};
pub use crate::pool::{held, said};
