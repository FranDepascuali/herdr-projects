//! A task's pull request as GitHub has it now, asked right before the board brings the branch up to date with main,
//! merges it, pushes it or sends its agent a conflict. Merged there (by anyone, on GitHub or by the board), the task is
//! done as merged, as the pull request poll makes it (housekeeping/prs.rs), and its branch is left as it is: no rebase,
//! no push, no word to the agent. Closed without merging, the task says so and waits for you. A pull request the agent
//! opened itself for the branch into another branch than main makes that branch the task's base before any of that.
use crate::clock::now;
use crate::err::Res;
use crate::flow::{git::{drop_remote_branch, gh, has_origin, pr_number}, sidebar::tell_sidebar, spaces::tidy_mark};
use crate::json::*;
use crate::runner::Guard;
use crate::store::failures::failure_patch;
use crate::store::settings::lookup::setting;
use crate::store::repos::{folder_of, git_out};
use crate::store::tasks::{get, update_wait, Change, Task};
use std::path::Path;

/// What GitHub says of a pull request: its `pr view` answer when it merged.
pub enum Host { Open, Merged(Value), Closed, Unknown }

/// Asked of GitHub now. Unknown (gh could not answer) says nothing, and the caller goes on as before.
pub fn ask(root: &Path, pr: &str) -> Host {
    let r = gh(&["pr", "view", &pr_number(pr), "--json", "state,mergedAt,mergeCommit,headRefOid"], root, 60000);
    if r.status != 0 { return Host::Unknown; }
    let Ok(v) = serde_json::from_str::<Value>(r.stdout.trim()) else { return Host::Unknown };
    match v.s("state") { "MERGED" => Host::Merged(v), "CLOSED" => Host::Closed, "OPEN" => Host::Open, _ => Host::Unknown }
}
/// The task as done, its pull request merged: `j` is GitHub's answer. Returns how its branch is cleaned up: "always", or
/// "merged" when the local branch holds a commit the merged head does not (made here since, never pushed): that one
/// landed nowhere, so its branch and worktree are kept.
pub fn mark_merged(t: &mut Task, j: &Value) -> &'static str {
    let root = folder_of(t.s("id"));
    let head = if j.b("headRefOid") { j.t("headRefOid") } else { t.t("prHead") };
    let tip = if t.b("branch") { git_out(&root, &["rev-parse", "--verify", &format!("refs/heads/{}", t.s("branch"))]).unwrap_or_default() } else { String::new() };
    let covered = tip.is_empty() || tip == head || (!head.is_empty() && git_out(&root, &["merge-base", "--is-ancestor", &tip, &head]).is_ok());
    let mode = if covered { "always" } else { "merged" };
    let pr = t.t("pr");
    t.put("stage", "done"); t.put("mergedAt", now()); if j.at("mergeCommit").b("oid") { t.put("mergeCommit", j.at("mergeCommit").t("oid")); }
    let tm = tidy_mark(t, mode, ""); t.put("tidy", tm.unwrap_or(Value::Null)); t.put("msg", format!("Merged: {pr}"));
    for k in ["failure", "prFailure", "mergeIntent", "lineAt", "lineTurn", "checksWait", "expectedWake"] { t.put(k, Value::Null); }
    for k in ["autoMerge", "autoMergeLocal", "mergeFailed", "requireApproval"] { t.put(k, false); }
    t.put("prMerged", true); t.put("prState", "merged");
    mode
}
/// What follows a merge seen on GitHub: the issues its work closes, the sidebar, the clean-up, and the branch at the
/// remote when it is still the merged head. `held`: the caller's runner holds the task, so the clean-up runs here.
pub fn after_merged(id: &str, t: Task, mode: &str, j: &Value, held: bool) {
    let root = folder_of(id);
    let closed = crate::land::closes::after_landing(&t, &root, t.s("mergeCommit"));
    let t = if closed.is_empty() { t } else { update_wait(id, 10000, |t| { let m = format!("{}. {closed}", t.s("msg").trim_end_matches('.')); t.put("msg", m); Ok(Change::Write) }).unwrap_or(t) };
    tell_sidebar(&t);
    if held { super::cleanup::tidy(id, mode); } else { super::cleanup::cleanup_job(id, mode); }
    let t = get(id).unwrap_or(t);
    let head = if mode != "always" { String::new() } else if j.b("headRefOid") { j.t("headRefOid") } else { t.t("prHead") };
    drop_remote_branch(&root, t.s("branch"), &head);
}
/// The task waits for you: its pull request was closed on GitHub without merging.
pub fn mark_closed(t: &mut Task) {
    let approved = t.b("autoMerge") || t.b("mergeIntent");
    t.put("autoMerge", false); t.put("autoMergeLocal", false); t.put("stage", "approval"); t.put("mergeFailed", true); t.put("mergeIntent", Value::Null); t.put("requireApproval", true); t.put("prState", "closed");
    t.put("expectedWake", Value::Null);
    t.put("msg", "Pull request was closed without merging");
    let detail = format!("Pull request: {}\nBranch: {}\n\nGitHub reports it as closed, not merged. {}", t.s("pr"), t.so("branch").unwrap_or("unknown"),
        if approved { "The approved merge did not happen." } else { "Nothing was rebased, pushed or merged." });
    for (k, v) in failure_patch(&obj(json!({ "stage": "merge", "title": "Pull request was closed without merging", "detail": detail, "next": "Reopen the pull request (gh pr reopen) and approve again, or open a new one from the task's branch. Nothing was cleaned up; the work is still on its branch.", "agentCanFix": false, "auth": false }))) { t.insert(k, v); }
}
/// Asked by a runner that holds the task, before it touches the branch: true when GitHub says the pull request merged
/// or closed, and the task now says so. The caller then stops, and does nothing more to the branch or the agent.
pub fn settled(id: &str, g: &mut Guard, t: &Task) -> Res<bool> {
    let t = &adopt(id, g, t)?;
    if !t.b("pr") || t.b("prMerged") { return Ok(false); }
    match ask(&folder_of(id), t.s("pr")) {
        Host::Merged(j) => {
            let mut mode = "always";
            let d = g.set(|t| mode = mark_merged(t, &j))?;
            after_merged(id, d, mode, &j, true);
            Ok(true)
        }
        Host::Closed => {
            let d = g.set(mark_closed)?;
            tell_sidebar(&d);
            Ok(true)
        }
        Host::Open | Host::Unknown => Ok(false),
    }
}
/// The task has no pull request on record and no branch named to land on, and its agent opened one for the branch into
/// another branch than origin's main: the branch it merges into is the task's base from now on (`prBase`,
/// sync/base.rs), so the branch is never brought onto main, and the finish takes that pull request as the task's or
/// opens the next one into the same branch, never a second one into main. An open one is looked at first, else the
/// newest that merged.
fn adopt(id: &str, g: &mut Guard, t: &Task) -> Res<Task> {
    let root = folder_of(id);
    if t.b("pr") || t.b("prBase") || !t.b("branch") || setting("merge.pr", Some(t)) != json!(true) || !has_origin(&root) || crate::sync::named_base(&root, t).is_some() { return Ok(t.clone()); }
    let prs = crate::finish::already::prs_of(t.s("branch"), &root);
    let of = |state: &str| prs.iter().find(|p| p.s("state") == state).map(|p| p.t("baseRefName"));
    let base = of("OPEN").or_else(|| of("MERGED")).unwrap_or_default();
    if base.is_empty() || base == crate::sync::default_branch(&root) { return Ok(t.clone()); }
    g.set(|t| t.put("prBase", base.clone()))
}
