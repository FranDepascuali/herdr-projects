//! A task's base follows `workspace.from` set after its start, and the branch its pull request merges into: the next
//! update moves the branch onto that base with only its own commits, never main's, and the pull request goes there.
use super::{holds, they_push, tree};
use crate::common;
use common::*;
use serde_json::json;
use sw::actions::talk;
use sw::json::*;
use sw::store::settings::change::set_value;
use sw::store::settings::lookup::Scope;

fn pr_world(sync: &str) -> World { world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never", "merge.checks": "none", "merge.sync": sync }), ..Default::default() }) }
fn own_commits(t: &Obj, base: &str) -> String { git(tree(t), &["log", "--format=%s", &format!("{base}..HEAD")]) }

fn moves_onto_the_branch_set_later(sync: &str) {
    let w = pr_world(sync);
    let d1 = they_push(&w, "develop", "d.txt", "one\n");
    // main has a commit develop lacks, in the task's branch from its start
    let m1 = they_push(&w, "main", "m.txt", "main\n");
    w.script(json!({ "worker": [{ "note": "Which one?" }, { "files": { "f.txt": "v1\n" }, "commit": "v1", "note": "Did v1." }] }));
    let id = w.add("Base set later");
    delegate(&id);
    let t = settle(&id);
    assert_eq!((t.s("stage"), t.s("from")), ("asks", "origin/HEAD"), "{}", t.at("failure"));
    assert!(holds(tree(&t), &m1));
    set_value("workspace.from", &json!("develop"), &Scope::task(&task(&id))).unwrap();
    assert_eq!(sw::sync::main_branch(&w.root, &task(&id)), "develop", "read now, not frozen at the start");
    talk::tell(&id, "The first one.", false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    assert_eq!((t.s("from"), t.b("fromNamed")), ("origin/develop", true));
    assert!(holds(tree(&t), &d1) && !holds(tree(&t), &m1), "on develop, with none of main's commits");
    assert_eq!(own_commits(&t, &d1), "v1");
    assert_eq!(git(tree(&t), &["rev-list", "--merges", &format!("{d1}..HEAD")]), "");
    assert!(gh_log(&w).contains("--base develop"), "{}", gh_log(&w));
    assert_eq!(sw::sync::lands_on(&t), "develop");
}

#[test]
fn workspace_from_set_after_the_start_moves_the_branch_onto_it_by_rebase() { moves_onto_the_branch_set_later("rebase"); }

#[test]
fn workspace_from_set_after_the_start_moves_the_branch_onto_it_also_under_merge() { moves_onto_the_branch_set_later("always"); }

#[test]
fn a_move_that_conflicts_goes_to_the_agent_as_a_rebase_onto_the_new_base() {
    let w = pr_world("rebase");
    let d1 = they_push(&w, "develop", "f.txt", "develop\n");
    w.script(json!({ "worker": [{ "note": "Which one?" }, { "files": { "f.txt": "agent\n" }, "commit": "v1", "note": "Did v1." }, { "note": null, "status": "working" }] }));
    let id = w.add("Conflicting move");
    delegate(&id);
    assert_eq!(settle(&id).s("stage"), "asks");
    set_value("workspace.from", &json!("develop"), &Scope::task(&task(&id))).unwrap();
    talk::tell(&id, "The first one.", false).unwrap();
    let t = settle(&id);
    assert_eq!(t.at("failure").s("title"), "Rebase conflict with develop", "{}", t.at("failure"));
    assert_eq!(t.at("failure").s("base"), "origin/develop");
    let said = prompts(&w, t.at("link").s("pane")).last().cloned().unwrap_or_default();
    assert!(said.contains(&format!("git rebase --onto {d1} ")), "{said}");
    assert_eq!(t.s("from"), "origin/HEAD", "kept until the branch is really on the new base");
}

#[test]
fn the_branch_its_pull_request_merges_into_is_kept_never_main() {
    let w = pr_world("rebase");
    let d1 = they_push(&w, "develop", "d.txt", "one\n");
    let id = to_approval(&w, "Pull request moved");
    let t = task(&id);
    assert_eq!(t.s("prBase"), "main");
    // its base is changed to develop on GitHub, and main moves on meanwhile
    let m2 = they_push(&w, "main", "m.txt", "main\n");
    w.gh_says(json!({ "view": { "state": "OPEN", "headRefOid": t.at("prHead"), "baseRefName": "develop", "comments": [], "reviews": [], "author": { "login": "me" } } }));
    sw::runner::JOBS.with(|j| j.borrow_mut().clear());
    sw::housekeeping::poll_prs();
    assert_eq!(task(&id).s("prBase"), "develop");
    sw::housekeeping::housekeeping(&w.socket, sw::housekeeping::Force::Yes);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    assert!(holds(tree(&t), &d1) && !holds(tree(&t), &m2), "on develop, not main");
    assert_eq!(own_commits(&t, &d1), "v1");
    assert_eq!((t.s("from"), sw::sync::main_branch(&w.root, &t)), ("origin/develop", "develop".to_string()));
}

#[test]
fn started_again_after_its_base_changed_the_agent_goes_on_from_the_new_base() {
    let w = pr_world("rebase");
    let d1 = they_push(&w, "develop", "d.txt", "one\n");
    let m1 = they_push(&w, "main", "m.txt", "main\n");
    w.script(json!({ "worker": [{ "files": { "f.txt": "v1\n" }, "commit": "v1", "note": "Which one?" }, { "status": "working" }] }));
    let id = w.add("Started again");
    delegate(&id);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "asks", "{}", t.at("failure"));
    // its space was closed meanwhile
    let ws = t.at("link").t("workspace");
    w.patch(|s| { for k in ["workspaces", "panes", "tabs"] { s[k].as_array_mut().unwrap().retain(|x| x.s("workspace_id") != ws); } });
    set_value("workspace.from", &json!("develop"), &Scope::task(&task(&id))).unwrap();
    delegate(&id);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "working", "{}", t.at("failure"));
    assert_eq!((t.s("from"), t.s("baseSha")), ("origin/develop", d1.as_str()));
    assert!(holds(tree(&t), &d1) && !holds(tree(&t), &m1));
    assert_eq!(own_commits(&t, &d1), "v1");
}
