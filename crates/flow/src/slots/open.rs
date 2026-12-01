//! Putting a task in the slot it claimed, when its agent starts (delegate/jobs.rs): its branch is checked out there
//! with the slot's pins kept (core pool/pins.rs), and a herdr space of the task's own opens in the slot's folder. A
//! task that has its branch already (started again after its slot went back) gets that branch as it stands; a new one
//! is made from `workspace.from` as a fresh worktree's would be. A start that cannot use its slot gives it back at once.
use crate::delegate::from::start_commit;
use crate::delegate::worktree::{exclude_rule_dir, free_branch};
use crate::err::Res;
use crate::flow;
use crate::herdr::Herdr;
use crate::json::*;
use crate::pool::{held, switch_keeping, unusable};
use crate::runner::Guard;
use crate::store::files::board_env;
use crate::store::marks::tilde;
use crate::store::repos::git_out;
use crate::store::settings::places::repo_file;
use crate::store::tasks::Task;
use std::path::Path;

/// The task's own branch is there to check out again.
pub fn has_branch(root: &Path, t: &Obj) -> bool { t.b("branch") && git_out(root, &["rev-parse", "--verify", "-q", &format!("refs/heads/{}", t.s("branch"))]).is_ok() }
/// Check out the task's branch in its slot and open the slot in herdr. `from`: what the branch starts from
/// (delegate/from.rs: base_ref), read only for a new branch. Gives what herdr answered and what goes on the task.
pub fn open(api: &Herdr, root: &Path, t: &Task, label: &str, from: &str, named: bool) -> Res<(Value, Obj)> {
    let Some((n, dir)) = held(t) else { crate::fail!("{} holds no slot.", t.s("id")) };
    let at = tilde(&dir.display().to_string());
    if let Some(why) = unusable(root, &dir) { crate::fail!("Slot {n} ({at}) {why}, so the task cannot work in it. Make it usable (commit, stash or discard its changes), then delegate again."); }
    let again = has_branch(root, t);
    let (branch, base) = if again { (t.t("branch"), t.t("baseSha")) } else { (free_branch(root, t), start_commit(root, from)?) };
    let args: Vec<&str> = if again { vec!["switch", &branch] } else { vec!["switch", "-c", &branch, &base] };
    let kept = switch_keeping(&dir, &args).map_err(|e| crate::err::Error::new(format!("Could not check out {branch} in slot {n} ({at}): {}", e.msg)))?;
    let path = dir.display().to_string();
    let res = api.workspace_create(&path, label, &board_env())?;
    exclude_rule_dir(root);
    let mut patch = obj(json!({ "worktree": path, "branch": branch, "fresh": true }));
    if !again {
        let (facts, refused) = repo_file(root, Some(&base));
        for (k, v) in obj(json!({ "from": from, "fromNamed": named, "baseSha": base, "repoFile": facts, "repoRefused": refused, "ownNote": true })) { patch.insert(k, v); }
    }
    if !kept.is_empty() { patch.put("pinsKept", kept); }
    Ok((res, patch))
}
/// Open a task's existing checkout again as its space: a worktree as herdr opens one, a slot as a space of the task's
/// own in the slot's folder. Never the space a slot may already have open (yours, with what you run in it): the agent
/// would start in your pane, and its clean-up would close your space.
pub fn space(api: &Herdr, root: &Path, t: &Task, label: &str) -> Res<Value> {
    if crate::pool::is_slot(t, t.s("worktree")) { return Ok(api.workspace_create(t.s("worktree"), label, &board_env())?); }
    Ok(flow::spaces::opening_worktree(api, root, || api.worktree_open(&root.display().to_string(), t.s("worktree"), label))?)
}
/// The slot goes back unused: the start could not put the task in it.
pub fn unclaim(g: &mut Guard) { let _ = g.set(|t| { if !t.b("worktree") { t.del("slot"); } }); }
/// What the agent of a task in a slot is told about it: whose folder it is, and what stays for the tasks after it.
pub fn rule(t: &Obj) -> String {
    let Some((n, dir)) = held(t) else { return String::new() };
    format!("Your folder is slot {n} of the repo's pool ({}): a checkout made once and used by one task after another, yours until this task ends. Keep its installs and build output (no git clean, no removing node_modules or build folders), and leave the files git marks skip-worktree (its pinned ports and the like) as they are: commit no change to them.", tilde(&dir.display().to_string()))
}
/// The environment a slot's set-up and teardown get beside the board's own: its number and the task's branch.
pub fn env_of(t: &Obj) -> Vec<(String, String)> {
    held(t).map(|(n, _)| vec![("HERDR_PROJECTS_SLOT".to_string(), n.to_string()), ("HERDR_PROJECTS_BRANCH".to_string(), t.t("branch"))]).unwrap_or_default()
}
