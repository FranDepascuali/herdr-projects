//! A pull request the agent opened itself for the task's branch into another branch than main (`native/next`), on a
//! task started from main (TML-233): that branch is the task's base, so the board never brings the branch onto main
//! and never opens a second pull request into main. Open, it is the task's; merged with all the work, the task is done.
use crate::common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;
use sw::housekeeping::{housekeeping, Force};
use sw::json::*;

const OWN: &str = "https://github.com/o/r/pull/8";

fn world() -> World { world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never", "merge.checks": "none", "merge.sync": "rebase" }), ..Default::default() }) }
/// A commit on `branch` at the remote, made in another clone: its sha.
fn pushed_on(w: &World, branch: &str, body: &str) -> String {
    let other = w.base.join(format!("other-{}", branch.replace('/', "-")));
    if !other.exists() { git(&w.base, &["clone", "-q", &w.base.join("origin.git").display().to_string(), &other.display().to_string()]); }
    git(&other, &["fetch", "-q", "origin"]);
    let from = if remote(w, branch).is_empty() { "origin/main".to_string() } else { format!("origin/{branch}") };
    git(&other, &["checkout", "-q", "-B", branch, &from]);
    std::fs::write(other.join("other.txt"), body).unwrap(); git(&other, &["add", "-A"]); git(&other, &["commit", "-qm", body.trim()]);
    git(&other, &["push", "-q", "origin", &format!("HEAD:{branch}")]);
    git(&w.root, &["fetch", "-q", "origin"]);
    git(&other, &["rev-parse", "HEAD"])
}
fn own_pr(state: &str) -> Value { json!([{ "number": 8, "url": OWN, "state": state, "baseRefName": "native/next" }]) }
fn view(state: &str, merge: &str) -> Value { json!({ "state": state, "headRefOid": "", "mergeCommit": { "oid": merge }, "statusCheckRollup": [], "comments": [], "reviews": [], "author": { "login": "me" } }) }
fn remote(w: &World, branch: &str) -> String { git(&w.root, &["ls-remote", "--heads", "origin", branch]).split('\t').next().unwrap_or("").to_string() }

#[test]
fn the_agents_own_pull_request_merged_into_another_branch_makes_the_task_done_and_no_second_one_is_opened() {
    let w = world();
    // what the agent's pull request #8 brought into native/next, squashed there
    pushed_on(&w, "native/next", "v1\n");
    let main_was = remote(&w, "main");
    w.gh_says(json!({ "prs": own_pr("MERGED"), "view": view("MERGED", "1234567890abcdef1234567890abcdef12345678") }));
    w.script(json!({ "worker": [{ "files": { "other.txt": "v1\n" }, "commit": "v1", "note": "Did v1." }] }));
    let id = w.add("Fix the crash");
    delegate(&id);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "done", "{} {}", t.s("msg"), t.at("failure"));
    assert_eq!(t.s("doneWhy"), "Already merged in #8", "{} {}", t.s("msg"), gh_log(&w));
    assert!(t.at("failure").is_null(), "{}", t.at("failure"));
    assert!(!gh_log(&w).contains("pr create"), "no second pull request: {}", gh_log(&w));
    assert!(!gh_log(&w).contains("pr merge"), "{}", gh_log(&w));
    assert_eq!(remote(&w, "main"), main_was, "nothing went to main");
}

#[test]
fn new_work_after_the_agents_pull_request_merged_into_another_branch_gets_its_next_one_there_not_into_main() {
    let w = world();
    pushed_on(&w, "native/next", "v1\n");
    w.gh_says(json!({ "prs": own_pr("MERGED"), "view": view("OPEN", "") }));
    let id = to_approval(&w, "More of the fix");
    let t = task(&id);
    assert!(gh_log(&w).contains("pr create") && gh_log(&w).contains("--base native/next"), "{}", gh_log(&w));
    assert_eq!(t.s("prBase"), "native/next");
}

#[test]
fn the_agents_own_open_pull_request_into_another_branch_is_the_tasks_and_main_moving_never_rebases_it() {
    let w = world();
    let next = pushed_on(&w, "native/next", "next\n");
    w.gh_says(json!({ "prs": own_pr("OPEN"), "view": view("OPEN", "") }));
    let id = to_approval(&w, "Fix the crash");
    let t = task(&id);
    assert_eq!((t.s("pr"), t.s("prBase")), (OWN, "native/next"));
    assert!(!gh_log(&w).contains("pr create"), "no second pull request: {}", gh_log(&w));
    let tree = t.t("worktree");
    let on = |c: &str| sw::store::repos::git_out(Path::new(&tree), &["merge-base", "--is-ancestor", c, "HEAD"]).is_ok();
    assert!(on(&next), "the branch is on native/next");
    // main moves at the remote: the waiting task is never brought onto it
    let moved = pushed_on(&w, "main", "on main\n");
    sw::runner::JOBS.with(|j| j.borrow_mut().clear());
    housekeeping(&w.socket, Force::Yes);
    let jobs: Vec<(String, String, Vec<String>)> = sw::runner::JOBS.with(|j| j.borrow().clone());
    for (job, i, a) in jobs { sw::jobs::run_job(&job, &i, &a); }
    let t = settle(&id);
    assert!(!on(&moved), "main's commit never comes onto a branch that merges into native/next");
    assert!(t.at("failure").is_null() || !t.at("failure").s("next").contains("main"), "{}", t.at("failure"));
    assert!(!gh_log(&w).contains("pr create"), "{}", gh_log(&w));
}
