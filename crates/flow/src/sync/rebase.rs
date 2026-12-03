//! Keeping a branch current by rebase (`merge.sync rebase`): the task's own commits are replayed onto main, so no merge
//! commit ever reaches its branch or pull request. A rebase that conflicts is aborted at once (the branch is where it
//! was) and goes to the agent as a merge conflict does. The rebased branch is pushed over the old one only while the
//! remote still holds the commit the board last pushed there (`lease`).
use super::Synced;
use crate::flow::git::head_of;
use crate::json::*;
use crate::store::repos::git_out;
use crate::store::settings::lookup::setting;
use std::path::Path;

pub fn by_rebase(t: &Obj) -> bool { setting("merge.sync", Some(t)) == json!("rebase") }
fn in_progress(tree: &Path) -> bool {
    ["rebase-merge", "rebase-apply"].iter().any(|d| git_out(tree, &["rev-parse", "--git-path", d]).map(|p| tree.join(p).exists()).unwrap_or(true))
}
/// Rebase the commits of the task's branch that main lacks onto `r.target`; when its base moved, only those after
/// `r.upstream` (`--onto`, sync/base.rs). A user's rebase settings that would change what is replayed (autosquash,
/// autostash, merges kept, other branches moved along) are switched off for it.
pub fn rebase(tree: &Path, r: Synced) -> Synced {
    let before = r.before.clone();
    let mut args = vec!["-c", "rebase.autoSquash=false", "-c", "rebase.autoStash=false", "-c", "rebase.rebaseMerges=false", "-c", "rebase.updateRefs=false", "rebase"];
    if r.upstream.is_empty() { args.push(&r.target); } else { args.extend(["--onto", r.target.as_str(), r.upstream.as_str()]); }
    if let Err(e) = git_out(tree, &args) {
        let files = git_out(tree, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
        let _ = git_out(tree, &["rebase", "--abort"]);
        let restored = head_of(tree) == before && !in_progress(tree);
        return Synced { status: "conflict", files, restored, out: e.msg, rebased: true, ..r };
    }
    let head = head_of(tree);
    if head == before { return Synced { status: "current", head, rebased: true, ..r }; }
    let overlap = super::overlap(tree, &before, &head, &r.target);
    Synced { status: "merged", head, overlap, rebased: true, ..r }
}
/// The lease for pushing a rebased branch: it goes over the remote's copy only while that is still the commit the board
/// last pushed (`prHead`), else what the remote-tracking ref says now; with neither, only while the branch is not there.
pub fn lease(tree: &Path, t: &Obj) -> String {
    let b = t.s("branch");
    let was = if t.b("prHead") { t.t("prHead") } else { git_out(tree, &["rev-parse", "--verify", "-q", &format!("refs/remotes/origin/{b}")]).unwrap_or_default() };
    format!("--force-with-lease={b}:{was}")
}
