//! A worktree's pinned files (skip-worktree, assume-unchanged: a port shifted for this checkout) are no obstacle to
//! the update: the board's rebase or merge goes through, main's change to them is taken in, and each keeps its local
//! change and its mark.
use crate::common;
use crate::workspace_from::they_push;
use common::*;
use serde_json::json;
use std::path::Path;
use sw::actions::talk;
use sw::json::*;

const PORTS: &str = "name\nport 8081\nkept\nend\n";
fn world(sync: &str) -> World { world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never", "merge.checks": "none", "merge.sync": sync }), ..Default::default() }) }
fn mark(dir: &Path, file: &str, flag: &str) -> String { common::worktrees::git(dir, &["ls-files", "-v", file]).unwrap_or_default().chars().next().map(|c| c.to_string()).unwrap_or_default() + flag }

fn pinned_files_survive_the_update(sync: &str) {
    let w = world(sync);
    they_push(&w, "main", "ports.txt", PORTS);
    they_push(&w, "main", "env.txt", PORTS);
    w.script(json!({ "worker": [{ "note": "Which one?" }, { "files": { "f.txt": "v1\n" }, "commit": "v1", "note": "Did v1." }] }));
    let id = w.add("Pinned ports");
    delegate(&id);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "asks", "{}", t.at("failure"));
    let dir = Path::new(t.s("worktree")).to_path_buf();
    // the worktree shifts its ports, as a post-checkout hook does, and main changes those files meanwhile
    std::fs::write(dir.join("ports.txt"), PORTS.replace("8081", "8381")).unwrap();
    std::fs::write(dir.join("env.txt"), PORTS.replace("8081", "8382")).unwrap();
    git(&dir, &["update-index", "--skip-worktree", "ports.txt"]);
    git(&dir, &["update-index", "--assume-unchanged", "env.txt"]);
    assert_eq!(git(&dir, &["status", "--porcelain"]), "", "clean to git");
    let m = they_push(&w, "main", "ports.txt", &PORTS.replace("end", "main's end"));
    they_push(&w, "main", "env.txt", &PORTS.replace("end", "main's end"));
    talk::tell(&id, "The first one.", false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    assert!(common::worktrees::git(&dir, &["merge-base", "--is-ancestor", &m, "HEAD"]).is_ok());
    assert_eq!(read(&dir.join("ports.txt")), "name\nport 8381\nkept\nmain's end\n");
    assert_eq!(read(&dir.join("env.txt")), "name\nport 8382\nkept\nmain's end\n");
    assert_eq!((mark(&dir, "ports.txt", ""), mark(&dir, "env.txt", "")), ("S".to_string(), "h".to_string()));
    assert_eq!(git(&dir, &["show", "HEAD:ports.txt"]), PORTS.replace("end", "main's end").trim_end(), "the local port is never committed");
}

#[test]
fn pinned_files_survive_the_boards_rebase() { pinned_files_survive_the_update("rebase"); }

#[test]
fn pinned_files_survive_the_boards_merge() { pinned_files_survive_the_update("always"); }
