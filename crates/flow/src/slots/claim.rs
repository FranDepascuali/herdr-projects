//! Claiming a slot: when a queued task gets its turn (actions/start.rs: start_queued, under the lock that hands out
//! `board.agents`' places, so two starts never take one slot). A slot is free when no task holds it (archived ones
//! included: one archived with unsaved work keeps it) and it can be used (core pool/dirs.rs: unusable). With none free
//! the task waits in the queue and says so, or, with `workspace.poolFull worktree`, starts in a fresh worktree.
use crate::json::*;
use crate::pool::{held, numbers, of_task, real, unusable, FULL};
use crate::store::marks::tilde;
use crate::store::repos::{can_worktree, folder_of};
use crate::store::settings::lookup::setting_text;
use crate::store::tasks::{list, update, Change, ListOpts, Task};
use std::path::{Path, PathBuf};

/// What a task gets at its turn: a slot (its number and folder), none (it works as without a pool), or a wait.
pub enum Claim { Slot(i64, PathBuf), None, Wait(String) }
/// Does the task take a slot at its start: its repo has a pool and it gets a fresh place to work. Not an attempt (it
/// works in a tab of its task's one space), and not one that holds a slot or still has a worktree of its own.
pub fn wants(t: &Obj) -> bool {
    !t.b("attemptOf") && held(t).is_none() && !(t.b("worktree") && Path::new(t.s("worktree")).exists()) && !of_task(t).is_empty() && can_worktree(&folder_of(t.s("id")))
}
/// The slots every task holds, and those taken in this same pass.
pub fn holders() -> Vec<PathBuf> { list(ListOpts { include_archived: true, attempts: true, ..Default::default() }).iter().filter_map(|t| held(t).map(|h| real(&h.1))).collect() }
/// The first free slot for the task, in the pool's order. `taken`: the slots held now.
pub fn claim_for(t: &Obj, taken: &[PathBuf]) -> Claim {
    if !wants(t) { return Claim::None; }
    let root = folder_of(t.s("id"));
    let mut why = vec![];
    let dirs = of_task(t);
    for (d, n) in dirs.iter().zip(numbers(&dirs)) {
        if taken.contains(&real(d)) { continue; }
        match unusable(&root, d) { Some(w) => why.push(format!("{} {w}", tilde(&d.display().to_string()))), None => return Claim::Slot(n, d.clone()) }
    }
    if setting_text(FULL, Some(t)) == "worktree" { return Claim::None; }
    Claim::Wait(why.join("; "))
}
/// The repo's name as its tasks' ids start.
fn repo_of(t: &Obj) -> String { t.s("id").split('/').next().unwrap_or("").to_string() }
/// The task waits for a slot: `poolWait` names the repo (shown/queue.rs says it), `poolWhy` the slots that could not
/// be used. Written only when it changed.
pub fn wait(t: &Task, why: &str) {
    if t.s("poolWait") == repo_of(t) && t.s("poolWhy") == why { return; }
    let _ = update(t.s("id"), |c| {
        if c.s("stage") != "queued" { return Ok(Change::Keep); }
        let r = repo_of(c);
        c.put("poolWait", r);
        if why.is_empty() { c.del("poolWhy"); } else { c.put("poolWhy", why); }
        Ok(Change::Write)
    });
}
/// Written on the task as it starts: the slot it holds from now on, and no wait.
pub fn hold(t: &mut Task, c: &Claim) {
    t.del("poolWait"); t.del("poolWhy");
    if let Claim::Slot(n, d) = c { t.put("slot", json!({ "n": n, "dir": d.display().to_string() })); }
}
