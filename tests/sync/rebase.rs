//! Under `merge.sync rebase` a task's branch is kept current by rebasing its own commits onto main (or the named branch
//! it started from), never by a merge: no merge commit reaches the branch or its pull request. A rebase that conflicts
//! is aborted and goes to the agent; the rebased branch is pushed only over the commit the board itself last pushed.
use crate::common;
use common::*;
use serde_json::json;
use std::path::Path;
use sw::actions::{finish_line, talk};
use sw::json::*;

fn holds(dir: &Path, sha: &str) -> bool { common::worktrees::git(dir, &["merge-base", "--is-ancestor", sha, "HEAD"]).is_ok() }
fn tree(t: &Obj) -> &Path { Path::new(t.s("worktree")) }
fn head(t: &Obj) -> String { git(tree(t), &["rev-parse", "HEAD"]) }
fn merges(t: &Obj, target: &str) -> String { git(tree(t), &["rev-list", "--merges", &format!("{target}..HEAD")]) }
fn pushed(w: &World, t: &Obj) -> String { git(&w.root, &["ls-remote", "--heads", "origin", t.s("branch")]).split('\t').next().unwrap_or("").to_string() }
fn last_prompt(w: &World, id: &str) -> String { prompts(w, task(id).at("link").s("pane")).last().cloned().unwrap_or_default() }
fn rebasing() -> World { world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never", "merge.checks": "none", "merge.sync": "rebase" }), ..Default::default() }) }
/// Someone else pushes a commit to `branch` at the remote (made from main when it is new there): the commit.
fn they_push(w: &World, branch: &str, file: &str, body: &str) -> String {
    let n = std::fs::read_dir(&w.base).map(|d| d.count()).unwrap_or(0);
    let other = w.base.join(format!("other-{n}"));
    git(&w.base, &["clone", "-q", &w.base.join("origin.git").display().to_string(), &other.display().to_string()]);
    if git(&other, &["ls-remote", "--heads", "origin", branch]).is_empty() { git(&other, &["checkout", "-q", "-b", branch]); } else { git(&other, &["checkout", "-q", branch]); }
    std::fs::write(other.join(file), body).unwrap(); git(&other, &["add", "-A"]); git(&other, &["commit", "-qm", &format!("{branch}: {file}")]); git(&other, &["push", "-q", "origin", branch]);
    git(&other, &["rev-parse", "HEAD"])
}
/// Main moves at the remote, the periodic fetch sees it, and the waiting tasks are synced.
fn base_moves(w: &World) {
    sw::runner::JOBS.with(|j| j.borrow_mut().clear());
    sw::housekeeping::poll_prs();
    sw::housekeeping::housekeeping(&w.socket, sw::housekeeping::Force::Yes);
}
fn waiting(w: &World, title: &str, file: &str) -> String {
    w.script(json!({ "worker": [{ "files": { file: format!("{title}\n") }, "commit": title, "note": format!("Did {title}.") }, { "note": null, "status": "working" }] }));
    let id = w.add(title);
    delegate(&id);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    id
}

#[test]
fn before_review_and_whenever_main_moves_the_branch_is_rebased_onto_it_and_pushed_with_no_merge_commit() {
    let w = rebasing();
    w.script(json!({ "worker": [{ "note": "Which one?" }, { "files": { "f.txt": "v1\n" }, "commit": "v1", "note": "Did v1." }] }));
    let id = w.add("Rebased");
    delegate(&id);
    assert_eq!(settle(&id).s("stage"), "asks");
    // before review: main moved while the agent worked
    let m1 = they_push(&w, "main", "g.txt", "one\n");
    talk::tell(&id, "The first one.", false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    assert!(holds(tree(&t), &m1)); assert_eq!(merges(&t, "origin/main"), ""); assert_eq!(t.s("syncedTo"), m1);
    assert_eq!(git(tree(&t), &["rev-parse", "HEAD~1"]), m1, "its one commit sits right on main");
    assert_eq!(pushed(&w, &t), head(&t));
    let first = head(&t);
    // while it waits: main moves again, and the branch is rebased and pushed over the old one
    let m2 = they_push(&w, "main", "h.txt", "two\n");
    base_moves(&w);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    assert!(holds(tree(&t), &m2)); assert!(!holds(tree(&t), &first), "rewritten, not merged into");
    assert_eq!(merges(&t, &m1), ""); assert_eq!(git(tree(&t), &["rev-parse", "HEAD~1"]), m2);
    assert_eq!(pushed(&w, &t), head(&t)); assert_eq!((t.s("syncedTo"), t.s("prHead")), (m2.as_str(), head(&t).as_str()));
    assert_eq!(prompts(&w, t.at("link").s("pane")).len(), 2, "its task and your answer: nothing about main");
    finish_line::approve(&id, None, false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "done", "{}", t.at("failure"));
}

#[test]
fn a_named_base_is_what_the_branch_is_rebased_onto() {
    let w = rebasing();
    they_push(&w, "develop", "d.txt", "one\n");
    sw::store::settings::change::set_value("workspace.from", &json!("develop"), &sw::store::settings::lookup::Scope::you()).unwrap();
    let id = waiting(&w, "On develop", "f.txt");
    let d2 = they_push(&w, "develop", "e.txt", "two\n");
    let m2 = they_push(&w, "main", "m.txt", "main\n");
    base_moves(&w);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    assert!(holds(tree(&t), &d2) && !holds(tree(&t), &m2)); assert_eq!(git(tree(&t), &["rev-parse", "HEAD~1"]), d2);
    assert_eq!(merges(&t, "origin/develop"), ""); assert_eq!(pushed(&w, &t), head(&t));
}

#[test]
fn a_rebase_that_conflicts_is_aborted_and_goes_to_the_agent_to_rebase_not_merge() {
    let w = rebasing();
    let id = waiting(&w, "Clash", "a.txt");
    let before = task(&id);
    let target = they_push(&w, "main", "a.txt", "theirs\n");
    base_moves(&w);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "working", "{}", t.at("failure"));
    assert_eq!(t.at("failure").s("title"), "Rebase conflict with main"); assert!(t.at("failure").s("detail").contains("The private rebase attempt was rolled back"), "{}", t.at("failure"));
    assert_eq!(head(&t), head(&before), "the branch is where it was"); assert_eq!(git(tree(&t), &["status", "--porcelain"]), "");
    assert!(!tree(&t).join(git(tree(&t), &["rev-parse", "--git-path", "rebase-merge"])).exists(), "no rebase left in progress");
    assert_eq!(pushed(&w, &t), head(&before), "nothing pushed");
    let said = last_prompt(&w, &id);
    assert!(said.contains("Conflicting files:\n- a.txt") && said.contains(&format!("git rebase {target}")) && said.contains("Do not merge it in and do not push"), "{said}");
}

#[test]
fn the_rebased_branch_never_goes_over_a_commit_the_board_did_not_push_there() {
    let w = rebasing();
    let id = waiting(&w, "Leased", "f.txt");
    let ours = pushed(&w, &task(&id));
    // someone pushes to the task's branch at the remote, and the periodic fetch sees it; then main moves
    let theirs = they_push(&w, task(&id).s("branch"), "x.txt", "someone else\n");
    assert_ne!(theirs, ours);
    // a fetch moved the remote-tracking ref too, so a bare --force-with-lease would go over their commit
    git(&w.root, &["fetch", "-q", "origin", task(&id).s("branch")]);
    they_push(&w, "main", "g.txt", "main\n");
    base_moves(&w);
    let t = settle(&id);
    assert_eq!(pushed(&w, &t), theirs, "their commit is still there");
    assert_eq!((t.s("stage"), t.at("failure").s("title")), ("failed", "Could not push the branch"), "{}", t.at("failure"));
    assert!(t.at("failure").s("detail").contains("stale info") || t.at("failure").s("detail").contains("rejected"), "{}", t.at("failure"));
}

#[test]
fn a_clean_rebase_of_reviewed_work_keeps_its_review_and_says_it_was_rebased() {
    let w = world_with(Opts { repo: true, origin: true, settings: json!({ "merge.checks": "none", "merge.sync": "rebase" }), ..Default::default() });
    let id = waiting(&w, "Kept", "f.txt");
    assert_eq!(task(&id).i("reviewRound"), 1);
    let m = they_push(&w, "main", "g.txt", "main\n");
    base_moves(&w);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    assert!(holds(tree(&t), &m)); assert_eq!(merges(&t, "origin/main"), "");
    assert_eq!(t.i("reviewRound"), 1); assert!(t.at("review").b("keptAt")); assert_eq!(t.s("reviewedHead"), head(&t));
    assert_eq!(t.at("review").at("kept").at("rebased"), &json!(true));
    assert!(sw::store::reviews::kept_words(t.at("review").at("kept"), 1).starts_with("rebased onto main"));
}
