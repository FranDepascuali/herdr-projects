//! A repo's pool of slots (`workspace.pool`): checkouts made once, worktrees of the repo with their installs and builds
//! in them, that its tasks work in one at a time instead of a fresh worktree each. One part per file in pool/: which
//! folders they are and which one a task holds, and checking out a branch in one with its local pins kept. Claiming a
//! slot, opening it and handing it back are the flow's (crates/flow/src/slots.rs). More: docs/pool.md.
pub mod dirs;
pub mod pins;
pub use dirs::{dirs_in, expand, held, in_any_pool, is_slot, numbers, of_repo, of_task, real, said, unusable, FULL, POOL};
pub use pins::{keeping, pinned, switch_keeping};
