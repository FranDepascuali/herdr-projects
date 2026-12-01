//! A checkout in a slot that keeps its local pins: files marked skip-worktree (a port pinned in a package.json) are
//! changes git leaves out of its status, and `git switch` would refuse them or drop them. Each pinned file is put back
//! to its committed version, the switch is made, and the local change is carried onto the new commit's version with a
//! three-way merge (`git merge-file`). Where the two cannot be merged, the file stays exactly as it was here. Then
//! each is marked skip-worktree again. A switch that fails puts every pinned file back as it was.
use crate::err::Res;
use crate::store::repos::git_out;
use std::path::Path;
use std::process::{Command, Stdio};

/// The files of the checkout marked skip-worktree.
pub fn pinned(dir: &Path) -> Vec<String> {
    git_out(dir, &["ls-files", "-v"]).unwrap_or_default().lines().filter_map(|l| l.strip_prefix("S ")).map(str::to_string).collect()
}
/// The file as the checkout's current commit has it, byte for byte; None where that commit has no such file.
fn committed(dir: &Path, path: &str) -> Option<Vec<u8>> {
    let out = Command::new("git").args(["show", &format!("HEAD:{path}")]).current_dir(dir).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then_some(out.stdout)
}
fn mark(dir: &Path, path: &str, on: bool) { let _ = git_out(dir, &["update-index", if on { "--skip-worktree" } else { "--no-skip-worktree" }, "--", path]); }
/// `mine` with the change from `base` to `theirs` in it, or None where the two changes meet.
fn merged(mine: &[u8], base: &[u8], theirs: &[u8]) -> Option<Vec<u8>> {
    let tmp = crate::temp::root().join(format!("pool-pin-{}-{}", std::process::id(), crate::clock::now()));
    std::fs::create_dir_all(&tmp).ok()?;
    let files = [("mine", mine), ("base", base), ("theirs", theirs)];
    let ok = files.iter().all(|(n, b)| std::fs::write(tmp.join(n), b).is_ok());
    let out = ok.then(|| Command::new("git").args(["merge-file", "-p", "mine", "base", "theirs"]).current_dir(&tmp).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()).flatten();
    let _ = std::fs::remove_dir_all(&tmp);
    out.filter(|o| o.status.code() == Some(0)).map(|o| o.stdout)
}
/// Runs `git <args>` (a switch) in the checkout with its pinned files kept. Ok: the pinned files that could not be
/// merged with the new commit's version and were kept as they were.
pub fn switch_keeping(dir: &Path, args: &[&str]) -> Res<Vec<String>> {
    let pins: Vec<(String, Option<Vec<u8>>, Option<Vec<u8>>)> = pinned(dir).into_iter().map(|p| { let (old, cur) = (committed(dir, &p), std::fs::read(dir.join(&p)).ok()); (p, old, cur) }).collect();
    for (p, old, _) in &pins {
        mark(dir, p, false);
        if let Some(o) = old { let _ = std::fs::write(dir.join(p), o); }
    }
    if let Err(e) = git_out(dir, args) {
        for (p, _, cur) in &pins { if let Some(c) = cur { let _ = std::fs::write(dir.join(p), c); } mark(dir, p, true); }
        return Err(e);
    }
    let mut kept = vec![];
    for (p, old, cur) in &pins {
        let (Some(cur), Some(new)) = (cur, committed(dir, p)) else { continue }; // gone here or in the new commit: nothing to pin
        let body = match old {
            Some(o) if *o == new => cur.clone(),
            Some(o) => merged(cur, o, &new).unwrap_or_else(|| { kept.push(p.clone()); cur.clone() }),
            None => { kept.push(p.clone()); cur.clone() }
        };
        let _ = std::fs::write(dir.join(p), body);
        mark(dir, p, true);
    }
    Ok(kept)
}
