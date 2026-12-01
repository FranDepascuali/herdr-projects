//! Handing a slot back: where a worktree would be removed (land/cleanup.rs: done, merged, cleared) or a task is
//! archived, its slot is left on neutral ground instead: detached at the latest commit of the branch the task's work
//! lands on (fetched first), its pins kept, nothing deleted (no `git clean`: its installs and builds stay). A slot
//! with uncommitted changes is kept, and stays the task's, so no work is ever lost.
use crate::err::Res;
use crate::json::*;
use crate::pool::{held, said, switch_keeping};
use crate::store::fetch;
use crate::store::repos::{folder_of, git_out};
use crate::store::tasks::{update_wait, Change, Task};
use std::path::Path;

/// The commit a slot is left at: origin's copy of the branch the task lands on, fetched now, else your checkout's.
fn neutral(root: &Path, t: &Obj) -> Res<String> {
    if crate::sync::via_remote(root, t) {
        let b = crate::sync::main_branch(root, t);
        let _ = fetch::fetch_branch(root, &b); // a remote that cannot be reached now: the copy it last gave
        if let Ok(x) = git_out(root, &["rev-parse", "--verify", "-q", &format!("refs/remotes/origin/{b}^{{commit}}")]) { return Ok(x); }
    }
    let h = crate::flow::git::head_of(root);
    if h.is_empty() { git_out(root, &["rev-parse", "HEAD"]) } else { Ok(h) }
}
/// Detach the task's slot at the neutral commit. Err: why not, in git's words; the slot then stays as it is.
pub fn park(t: &Obj) -> Res<()> {
    let Some((_, dir)) = held(t) else { return Ok(()) };
    let root = folder_of(t.s("id"));
    let at = neutral(&root, t)?;
    switch_keeping(&dir, &["switch", "--detach", &at]).map(|_| ())
}
/// An archived task gives its slot back once its space is closed: kept, and said on its line, when the slot has
/// uncommitted changes or could not be detached.
pub fn on_archive(t: &Task) {
    if held(t).is_none() { return; }
    let dirty = held(t).map(|(_, d)| !crate::flow::git::dirty(&d).is_empty()).unwrap_or(false);
    let why = if dirty { Some("uncommitted changes".to_string()) } else { park(t).err().map(|e| e.msg.lines().next().unwrap_or("").to_string()) };
    let _ = update_wait(t.s("id"), 10000, |c| {
        match &why {
            None => { c.del("slot"); c.put("worktree", Value::Null); }
            Some(w) => { let m = format!("{}{} Kept: {} ({w})", c.s("msg"), if c.s("msg").ends_with('.') || c.s("msg").is_empty() { "" } else { "." }, said(c)); c.put("msg", m.trim_start()); }
        }
        Ok(Change::Write)
    });
}
