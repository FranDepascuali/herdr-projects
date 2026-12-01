//! The pool's folders as `workspace.pool` names them (`~/work/app-{1..6}`, slot 1 first), the slot a task holds (`slot`
//! on the task: its number and folder), and whether a slot can be used now.
use crate::json::*;
use crate::store::files::{absolute, user_home};
use crate::store::marks::tilde;
use crate::store::repos::git_out;
use crate::store::settings::lookup::{lookup, setting, Scope};
use crate::store::settings::places::yours;
use crate::store::settings::values::NONE;
use std::path::{Path, PathBuf};

pub const POOL: &str = "workspace.pool";
pub const FULL: &str = "workspace.poolFull";
/// The most folders one range may name: a slip such as `{1..1000}` names no folders at all.
const MAX_RANGE: i64 = 64;

/// One entry with `~` and a range of numbers (`{1..6}`, `{6..1}`) spelled out.
pub fn expand(item: &str) -> Vec<String> {
    let item = item.trim();
    let item = if item == "~" { user_home().display().to_string() } else if let Some(r) = item.strip_prefix("~/") { user_home().join(r).display().to_string() } else { item.to_string() };
    let range = item.find('{').zip(item.find('}')).filter(|(a, b)| a < b).and_then(|(a, b)| {
        let (lo, hi) = item[a + 1..b].split_once("..")?;
        Some((a, b, lo.trim().parse::<i64>().ok()?, hi.trim().parse::<i64>().ok()?))
    });
    let Some((a, b, lo, hi)) = range else { return vec![item] };
    if (hi - lo).abs() >= MAX_RANGE { return vec![]; }
    let nums: Vec<i64> = if lo <= hi { (lo..=hi).collect() } else { (hi..=lo).rev().collect() };
    nums.into_iter().flat_map(|n| expand(&format!("{}{n}{}", &item[..a], &item[b + 1..]))).collect()
}
/// The folders a value of `workspace.pool` names, in order.
pub fn dirs_in(v: &Value) -> Vec<PathBuf> {
    let items = match v { Value::String(s) if s.trim() == NONE || s.trim().is_empty() => vec![], Value::String(s) => vec![s.clone()], _ => strings(v) };
    items.iter().filter(|i| i.trim() != NONE).flat_map(|i| expand(i)).filter(|s| !s.is_empty()).map(|s| absolute(Path::new(&s))).collect()
}
/// Each folder's slot number: the number its name ends in (`app-3` is slot 3) when every one ends in a number of its
/// own, else its place in the pool (1 for the first). So a slot keeps the number its simulator or port is named by.
pub fn numbers(dirs: &[PathBuf]) -> Vec<i64> {
    let tail = |d: &PathBuf| { let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(); let digits: String = name.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect(); digits.parse::<i64>().ok() };
    let tails: Vec<Option<i64>> = dirs.iter().map(tail).collect();
    let mut seen: Vec<i64> = tails.iter().flatten().copied().collect();
    seen.sort(); seen.dedup();
    if tails.iter().all(|x| x.is_some()) && seen.len() == dirs.len() { tails.into_iter().flatten().collect() } else { (1..=dirs.len() as i64).collect() }
}
pub fn of_task(t: &Obj) -> Vec<PathBuf> { dirs_in(&setting(POOL, Some(t))) }
pub fn of_repo(repo: &str) -> Vec<PathBuf> { lookup(POOL, &Scope::repo(repo), &yours()).map(|f| dirs_in(&f.value)).unwrap_or_default() }
/// Is `dir` a slot of any repo's pool: never a leftover, and its builds never go.
pub fn in_any_pool(dir: &Path) -> bool { let d = real(dir); crate::store::repos::known_repos().keys().any(|r| of_repo(r).iter().any(|p| real(p) == d)) }
/// A folder as the disk names it, links followed: two spellings of one slot are one slot.
pub fn real(p: &Path) -> PathBuf { std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()) }
/// The slot a task holds: its number (numbers) and its folder.
pub fn held(t: &Obj) -> Option<(i64, PathBuf)> { t.at("slot").is_object().then(|| (t.at("slot").i("n"), PathBuf::from(t.at("slot").s("dir")))) }
/// Is `dir` the slot the task holds?
pub fn is_slot(t: &Obj, dir: &str) -> bool { held(t).map(|(_, d)| !dir.is_empty() && real(&d) == real(Path::new(dir))).unwrap_or(false) }
/// The slot a task holds, in words: `slot 3 (~/work/app-3)`. Empty when it holds none.
pub fn said(t: &Obj) -> String { held(t).map(|(n, d)| format!("slot {n} ({})", tilde(&d.display().to_string()))).unwrap_or_default() }
/// Why a slot cannot take a task now, or None when it can: it must be there, be a worktree of the repo (so its
/// branches are the repo's), not be the repo's own checkout, and have no change of its own to a tracked file, nor a
/// merge or rebase under way. A file marked skip-worktree (a pinned port) is no change: git leaves it out.
pub fn unusable(root: &Path, dir: &Path) -> Option<String> {
    if !dir.is_dir() { return Some("is not there".into()); }
    if real(dir) == real(root) { return Some("is the repo's own checkout".into()); }
    let common = |d: &Path| git_out(d, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok().map(|p| real(Path::new(&p)));
    match (common(dir), common(root)) { (Some(a), Some(b)) if a == b => {} _ => return Some("is not a worktree of the repo".into()) }
    match git_out(dir, &["status", "--porcelain", "--untracked-files=no"]) {
        Ok(s) if !s.is_empty() => return Some("has uncommitted changes".into()),
        Err(e) => return Some(format!("could not be read: {}", e.msg.lines().next().unwrap_or(""))),
        Ok(_) => {}
    }
    let busy = ["MERGE_HEAD", "rebase-merge", "rebase-apply", "CHERRY_PICK_HEAD"].iter().any(|f| git_out(dir, &["rev-parse", "--git-path", f]).map(|p| dir.join(p).exists()).unwrap_or(false));
    busy.then(|| "is in the middle of a merge or rebase".into())
}
