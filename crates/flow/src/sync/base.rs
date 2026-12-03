//! A task's base follows its current `workspace.from`, read every time, and not only what it started from: set later
//! on a task that already runs, it moves the task to that branch. With no branch named, the one its pull request
//! merges into (`prBase`, read from GitHub) is kept, never origin's main. The task's branch moves with it on its next
//! update: its own commits are rebased onto the new base (`git rebase --onto`), so none of the old base's commits
//! come along.
use crate::json::*;
use crate::store::repos::git_out;
use crate::store::settings::from::named;
use crate::store::settings::lookup::setting_text;
use std::path::Path;

/// The base a task keeps up with now, as (`from`, `fromNamed`): the branch its `workspace.from` names, else the branch
/// its pull request merges into, else origin's main where a branch it named is no longer named, else where it started.
pub fn base_of(t: &Obj) -> (String, bool) {
    let kept = (t.t("from"), t.b("fromNamed"));
    if kept.0.is_empty() { return kept; }
    let set = setting_text("workspace.from", Some(t));
    if let Some(b) = named(&set) { return (format!("origin/{b}"), true); }
    if t.b("prBase") { return (format!("origin/{}", t.s("prBase")), true); }
    let other = || kept.0.strip_prefix("origin/").is_some_and(|b| b != "HEAD" && b != super::default_branch(&crate::store::repos::folder_of(t.s("id"))));
    if set == "main" && (kept.1 || other()) { return ("origin/HEAD".into(), false); }
    kept
}
/// The branch a `from` names, origin's main for `origin/HEAD`; `from` itself for your checkout's commit (`HEAD`).
fn branch_in(root: &Path, from: &str) -> String {
    match from.strip_prefix("origin/") { Some("HEAD") => super::default_branch(root), Some(b) => b.to_string(), None => from.to_string() }
}
/// The commit the task's branch was really made on, when its base has moved since: the old base at origin, else the
/// commit it started from. None while the base is where the branch stands.
pub fn moving(root: &Path, t: &Obj) -> Option<String> {
    let was = t.s("from");
    if was.is_empty() || branch_in(root, was) == branch_in(root, &base_of(t).0) { return None; }
    let at = was.strip_prefix("origin/").map(|_| format!("refs/remotes/origin/{}", branch_in(root, was)));
    Some(at.filter(|r| git_out(root, &["rev-parse", "--verify", "-q", r]).is_ok()).unwrap_or_else(|| t.t("baseSha")))
}
/// Where the task's own commits begin, for `git rebase --onto <target> <this>`: the later of where the branch meets its
/// old base and where it meets the new one (a branch already moved by hand replays only its own commits).
pub fn upstream(tree: &Path, was: &str, target: &str) -> String {
    let meet = |r: &str| if r.is_empty() { None } else { git_out(tree, &["merge-base", "HEAD", r]).ok() };
    match (meet(was), meet(target)) {
        (Some(a), Some(b)) => if git_out(tree, &["merge-base", "--is-ancestor", &a, &b]).is_ok() { b } else { a },
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => target.to_string(),
    }
}
/// Started again with its base moved since: its branch goes onto the new base now, so the agent works on that. A
/// conflict, or a worktree with unsaved files, leaves it as it was: the update at the finish brings that to the agent.
pub fn follow(g: &mut crate::runner::Guard, t: &Obj) -> crate::err::Res<Obj> {
    let tree = super::tree_of(t);
    if tree.is_empty() || moving(&crate::store::repos::folder_of(t.s("id")), t).is_none() || !crate::flow::git::dirty(Path::new(&tree)).is_empty() { return Ok(t.clone()); }
    let r = super::sync_main(t, &tree);
    if r.status != "current" && r.status != "merged" { return Ok(t.clone()); }
    g.set(|t| { let p = super::seen_patch(t, Some(&r)); super::apply(t, p); })
}
