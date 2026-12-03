//! A checkout that keeps its local pins: files marked skip-worktree or assume-unchanged (a port pinned in a
//! package.json) are changes git leaves out of its status, and a `git switch`, rebase or merge would refuse them or
//! drop them. Each pinned file is put back to its committed version, the git step is made, and the local change is
//! carried onto the new commit's version with a three-way merge (`git merge-file`). Where the two cannot be merged,
//! the file stays exactly as it was here. Then each gets its marks again. A step that fails puts every pinned file
//! back as it was.
use crate::err::Res;
use crate::store::repos::git_out;
use std::path::Path;
use std::process::{Command, Stdio};

/// A pinned file: its path, and whether it is marked skip-worktree, assume-unchanged or both.
pub struct Pin { pub path: String, pub skip: bool, pub assume: bool }
/// The files of the checkout marked skip-worktree or assume-unchanged (`ls-files -v`: `S`, or a lowercase tag).
pub fn pinned(dir: &Path) -> Vec<Pin> {
    git_out(dir, &["ls-files", "-v"]).unwrap_or_default().lines().filter_map(|l| {
        let (tag, path) = l.split_once(' ')?;
        let c = tag.chars().next()?;
        let (skip, assume) = (c.eq_ignore_ascii_case(&'S'), c.is_ascii_lowercase());
        (skip || assume).then(|| Pin { path: path.to_string(), skip, assume })
    }).collect()
}
/// The file as the checkout's current commit has it, byte for byte; None where that commit has no such file.
fn committed(dir: &Path, path: &str) -> Option<Vec<u8>> {
    let out = Command::new("git").args(["show", &format!("HEAD:{path}")]).current_dir(dir).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then_some(out.stdout)
}
/// One flag per call: given both, `update-index` applies only the last.
fn unmark(dir: &Path, p: &Pin) { for f in ["--no-skip-worktree", "--no-assume-unchanged"] { let _ = git_out(dir, &["update-index", f, "--", &p.path]); } }
fn mark(dir: &Path, p: &Pin) {
    if p.skip { let _ = git_out(dir, &["update-index", "--skip-worktree", "--", &p.path]); }
    if p.assume { let _ = git_out(dir, &["update-index", "--assume-unchanged", "--", &p.path]); }
}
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
/// Runs a git step in the checkout with its pinned files kept. `run` gives its result and whether it went through; one
/// that did not has rolled itself back already (an aborted rebase or merge), and the pinned files are put back as they
/// were. Also gives the pinned files that could not be merged with the new commit's version and were kept as they were.
pub fn keeping<T>(dir: &Path, run: impl FnOnce() -> (T, bool)) -> (T, Vec<String>) {
    let pins: Vec<(Pin, Option<Vec<u8>>, Option<Vec<u8>>)> = pinned(dir).into_iter().map(|p| { let (old, cur) = (committed(dir, &p.path), std::fs::read(dir.join(&p.path)).ok()); (p, old, cur) }).collect();
    for (p, old, _) in &pins {
        unmark(dir, p);
        if let Some(o) = old { let _ = std::fs::write(dir.join(&p.path), o); }
    }
    let (out, ok) = run();
    if !ok {
        for (p, _, cur) in &pins { if let Some(c) = cur { let _ = std::fs::write(dir.join(&p.path), c); } mark(dir, p); }
        return (out, vec![]);
    }
    let mut kept = vec![];
    for (p, old, cur) in &pins {
        let (Some(cur), Some(new)) = (cur, committed(dir, &p.path)) else { continue }; // gone here or in the new commit: nothing to pin
        let body = match old {
            Some(o) if *o == new => cur.clone(),
            Some(o) => merged(cur, o, &new).unwrap_or_else(|| { kept.push(p.path.clone()); cur.clone() }),
            None => { kept.push(p.path.clone()); cur.clone() }
        };
        let _ = std::fs::write(dir.join(&p.path), body);
        mark(dir, p);
    }
    (out, kept)
}
/// Runs `git <args>` (a switch) in the checkout with its pinned files kept. Ok: the pinned files that could not be
/// merged with the new commit's version and were kept as they were.
pub fn switch_keeping(dir: &Path, args: &[&str]) -> Res<Vec<String>> {
    let (r, kept) = keeping(dir, || { let r = git_out(dir, args); let ok = r.is_ok(); (r, ok) });
    r.map(|_| kept)
}
