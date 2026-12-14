//! A pull request merged on GitHub by someone else (squashed, so main holds a new commit of its own) is never rebased,
//! pushed or merged again, and its agent hears nothing of the main it moved: while the task waits for approval, while
//! it waits for GitHub's checks, while the board is in the middle of landing it, while its agent works, and when the
//! squash commit conflicts with the branch. Closed there without merging, the task waits for you.
use crate::common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;
use sw::actions::{finish_line, talk};
use sw::housekeeping::{housekeeping, poll_prs, Force};
use sw::json::*;

const PR: &str = "https://github.com/o/r/pull/7";

fn rebasing(checks: &str) -> World { world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never", "merge.checks": checks, "merge.sync": "rebase" }), ..Default::default() }) }
/// Every prompt the board sent the task's agent, also once its pane is closed: herdr's own record of the calls.
fn sent(w: &World, pane: &str) -> Vec<String> { calls(w).into_iter().filter(|c| c.starts_with(&format!("agent prompt {pane} "))).collect() }
fn pushed(w: &World, branch: &str) -> String { git(&w.root, &["ls-remote", "--heads", "origin", branch]).split('\t').next().unwrap_or("").to_string() }
fn sync_jobs() -> usize { sw::runner::JOBS.with(|j| j.borrow().iter().filter(|(job, _, _)| job == "sync").count()) }
fn clear_jobs() { sw::runner::JOBS.with(|j| j.borrow_mut().clear()); }
/// The pull request is squash-merged on GitHub: main at the remote gets one new commit holding `body` in f.txt, and the
/// board's periodic fetch has seen it. GitHub then says it merged, with that commit. The commit.
fn squashed_on_github(w: &World, head: &str, body: &str) -> String {
    let other = w.base.join("merger");
    git(&w.base, &["clone", "-q", &w.base.join("origin.git").display().to_string(), &other.display().to_string()]);
    std::fs::write(other.join("f.txt"), body).unwrap(); git(&other, &["add", "-A"]); git(&other, &["commit", "-qm", "With a PR (#7)"]); git(&other, &["push", "-q", "origin", "main"]);
    let sha = git(&other, &["rev-parse", "HEAD"]);
    git(&w.root, &["fetch", "-q", "origin"]);
    w.gh_says(merged(head, &sha));
    sha
}
fn merged(head: &str, sha: &str) -> Value { json!({ "view": { "state": "MERGED", "headRefOid": head, "mergeCommit": { "oid": sha }, "statusCheckRollup": [], "comments": [], "reviews": [], "author": { "login": "me" } } }) }
/// What the task's branch was before GitHub merged it: here, at the remote, and what its agent had been told.
struct Before { head: String, remote: String, prompts: usize, branch: String, pane: String }
fn before(w: &World, id: &str) -> Before {
    let t = task(id);
    Before { head: git(Path::new(t.s("worktree")), &["rev-parse", "HEAD"]), remote: pushed(w, t.s("branch")), prompts: sent(w, t.at("link").s("pane")).len(), branch: t.t("branch"), pane: t.at("link").t("pane") }
}
/// Done as merged, with GitHub's merge commit, and nothing done to the branch: not rebased, not pushed over, not merged
/// again, and no word to the agent.
fn left_alone(w: &World, id: &str, b: &Before, sha: &str) {
    let t = task(id);
    assert_eq!(t.s("stage"), "done", "{} {}", t.s("msg"), t.at("failure"));
    assert_eq!((t.at("prMerged"), t.s("prState"), t.s("mergeCommit")), (&json!(true), "merged", sha));
    assert!(t.s("msg").starts_with(&format!("Merged: {PR}")), "{}", t.s("msg"));
    assert!(t.at("failure").is_null() && !t.b("autoMerge") && !t.b("mergeIntent"), "{}", t.at("failure"));
    assert!(b.prompts > 0 && sent(w, &b.pane).len() == b.prompts, "its agent is told nothing: {:?}", sent(w, &b.pane).last());
    assert!(!gh_log(w).contains("pr merge"), "not merged again: {}", gh_log(w));
    let remote = pushed(w, &b.branch);
    assert!(remote == b.remote || remote.is_empty(), "the branch at the remote is never pushed over: {remote} (was {})", b.remote);
    let local = sw::store::repos::git_out(&w.root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{}", b.branch)]).unwrap_or_default();
    assert!(local == b.head || local.is_empty(), "the branch is never rebased: {local} (was {})", b.head);
    assert_eq!(pushed(w, "main"), sha, "main holds GitHub's merge and nothing of the board's");
}
/// Main moved at the remote: the housekeeping pass asks for the task's sync, which runs now.
fn main_moved_sync(w: &World, id: &str) {
    clear_jobs();
    housekeeping(&w.socket, Force::Yes);
    assert_eq!(sync_jobs(), 1, "main moved, so the waiting task's sync is asked for");
    clear_jobs();
    sw::jobs::run_job("sync", id, &[]);
    settle(id);
}

#[test]
fn merged_on_github_while_it_waits_for_approval_the_sync_after_main_moved_leaves_the_branch_alone() {
    let w = rebasing("none");
    let id = to_approval(&w, "With a PR");
    let b = before(&w, &id);
    assert_eq!(task(&id).s("pr"), PR);
    // the same change, squashed: a rebase would go through cleanly and push a rewritten branch
    let sha = squashed_on_github(&w, &b.remote, "v1\n");
    main_moved_sync(&w, &id);
    left_alone(&w, &id, &b, &sha);
    assert!(gh_log(&w).contains("pr view 7 --json state,mergedAt,mergeCommit,headRefOid"), "{}", gh_log(&w));
}

#[test]
fn a_squash_commit_that_conflicts_with_the_branch_is_no_conflict_to_send_the_agent() {
    let w = rebasing("none");
    let id = to_approval(&w, "With a PR");
    let b = before(&w, &id);
    // edited while it was merged: rebasing the branch onto it conflicts in f.txt
    let sha = squashed_on_github(&w, &b.remote, "v1, edited while merging\n");
    main_moved_sync(&w, &id);
    left_alone(&w, &id, &b, &sha);
    let t = task(&id);
    assert!(sw::sync::conflict_log::conflicts().is_empty(), "no conflict was found, so none is kept");
    assert!(!t.s("msg").contains("conflict"), "{}", t.s("msg"));
}

#[test]
fn merged_on_github_between_the_look_and_the_conflict_the_conflict_is_not_sent() {
    let w = rebasing("none");
    let id = to_approval(&w, "With a PR");
    let b = before(&w, &id);
    let sha = squashed_on_github(&w, &b.remote, "v1, edited while merging\n");
    // GitHub's first answer is still "open" (the merge lands right after it): the sync rebases, the rebase conflicts and
    // is aborted, and the conflict's own look finds the merge
    let mut late = merged(&b.remote, &sha);
    late["late"] = json!({ "head": b.remote, "times": 1 });
    w.gh_says(late);
    main_moved_sync(&w, &id);
    left_alone(&w, &id, &b, &sha);
}

#[test]
fn merged_on_github_while_it_waits_for_checks_nothing_merges_or_rebases() {
    let w = rebasing("github");
    let id = to_approval(&w, "With a PR");
    let b = before(&w, &id);
    w.gh_says(json!({ "view": { "state": "OPEN", "headRefOid": b.remote, "statusCheckRollup": [{ "name": "build", "state": "PENDING" }], "comments": [], "reviews": [], "author": { "login": "me" } } }));
    finish_line::approve(&id, None, false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "merging"); assert!(t.b("autoMerge") && t.b("checksWait"), "{}", t.s("msg"));
    let sha = squashed_on_github(&w, &b.remote, "v1, edited while merging\n");
    clear_jobs();
    housekeeping(&w.socket, Force::Pr);
    settle(&id);
    left_alone(&w, &id, &b, &sha);
}

#[test]
fn merged_on_github_while_the_board_is_landing_it_the_land_stops_before_its_rebase() {
    let w = rebasing("none");
    let id = to_approval(&w, "With a PR");
    let b = before(&w, &id);
    clear_jobs();
    finish_line::approve(&id, None, false).unwrap();
    assert_eq!(task(&id).s("stage"), "merging");
    // merged on GitHub while the land job waits to run
    let sha = squashed_on_github(&w, &b.remote, "v1, edited while merging\n");
    settle(&id);
    left_alone(&w, &id, &b, &sha);
}

#[test]
fn merged_on_github_while_its_agent_works_the_poll_marks_it_done() {
    let w = rebasing("none");
    w.script(json!({ "worker": [{ "files": { "f.txt": "v1\n" }, "commit": "v1", "note": "Did v1." }, { "note": null, "status": "working" }] }));
    let id = to_approval(&w, "With a PR");
    talk::tell(&id, "One more thing.", false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "working");
    let b = before(&w, &id);
    let sha = squashed_on_github(&w, &b.remote, "v1\n");
    poll_prs();
    settle(&id);
    left_alone(&w, &id, &b, &sha);
}

#[test]
fn closed_on_github_without_merging_the_sync_stops_and_the_task_waits_for_you() {
    let w = rebasing("none");
    let id = to_approval(&w, "With a PR");
    let b = before(&w, &id);
    squashed_on_github(&w, &b.remote, "v1, edited on main\n");
    w.gh_says(json!({ "view": { "state": "CLOSED", "headRefOid": b.remote, "statusCheckRollup": [], "comments": [], "reviews": [], "author": { "login": "me" } } }));
    main_moved_sync(&w, &id);
    let t = task(&id);
    assert_eq!((t.s("stage"), t.s("prState"), t.s("msg")), ("approval", "closed", "Pull request was closed without merging"));
    assert!(t.at("failure").s("detail").contains("Nothing was rebased, pushed or merged."), "{}", t.at("failure"));
    assert!(!t.at("failure").b("agentCanFix"));
    assert_eq!(sent(&w, &b.pane).len(), b.prompts);
    assert_eq!(pushed(&w, &b.branch), b.remote); assert_eq!(git(Path::new(t.s("worktree")), &["rev-parse", "HEAD"]), b.head);
    clear_jobs();
    housekeeping(&w.socket, Force::Yes);
    assert_eq!(sync_jobs(), 0, "and it is not synced again behind your back");
}
