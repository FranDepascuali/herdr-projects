//! A repo's pool of slots (`workspace.pool`): a task works in a free slot instead of a fresh worktree, its slot's
//! pinned files (skip-worktree) and builds kept; the slot goes back detached at main when the task is done or archived;
//! two starts never take one slot; with every slot held a task waits and says so, or works in a worktree when
//! `workspace.poolFull` says so; and the pins survive every checkout, carried onto a branch that changed the file.
use crate::common;
use common::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use sw::actions::{archive, finish_line};
use sw::json::*;
use sw::pool::switch_keeping;
use sw::store::settings::change::set_value;
use sw::store::settings::lookup::Scope;

const PORTS: &str = "name\nkept\nport 8081\nkept\nend\n";
/// A world whose repo has slots made once: worktrees of it, each with its port pinned (skip-worktree) and a build in
/// an ignored folder, and the pool set for the repo.
fn pool_world(slots: usize) -> (World, Vec<PathBuf>) {
    let w = world_with(Opts { repo: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    std::fs::write(w.root.join("ports.txt"), PORTS).unwrap();
    std::fs::write(w.root.join(".gitignore"), "node_modules/\n").unwrap();
    git(&w.root, &["add", "-A"]); git(&w.root, &["commit", "-qm", "ports"]);
    let dirs: Vec<PathBuf> = (1..=slots).map(|n| {
        let d = w.base.join(format!("slot-{n}"));
        git(&w.root, &["worktree", "add", "-q", "--detach", &d.display().to_string(), "main"]);
        std::fs::write(d.join("ports.txt"), PORTS.replace("8081", &format!("84{n}1"))).unwrap();
        git(&d, &["update-index", "--skip-worktree", "ports.txt"]);
        std::fs::create_dir_all(d.join("node_modules")).unwrap(); std::fs::write(d.join("node_modules/built"), "yes\n").unwrap();
        d
    }).collect();
    sw::store::repos::repo_of(&w.root).unwrap(); // the repo is on the board
    set_value("workspace.pool", &json!(format!("{}/slot-{{1..{slots}}}", w.base.display())), &Scope::repo("proj")).unwrap();
    (w, dirs)
}
fn pinned_in(d: &Path, n: usize) -> bool { read(&d.join("ports.txt")).contains(&format!("port 84{n}1")) && git(d, &["ls-files", "-v", "ports.txt"]).starts_with("S ") }
fn on_branch(d: &Path) -> String { common::worktrees::git(d, &["symbolic-ref", "-q", "--short", "HEAD"]).unwrap_or_default() }
fn queued_task(w: &World, title: &str) -> String { let id = w.add(title); sw::actions::start::delegate(&id, vec![]).unwrap(); id }
fn working(w: &World, n: usize) { w.script(json!({ "worker": vec![json!({ "status": "working" }); n] })); }
fn agents(n: i64) { set_value("board.agents", &json!(n), &Scope::you()).unwrap(); }

#[test]
fn a_task_works_in_a_free_slot_with_its_pins_and_builds_and_gives_it_back_detached_at_main_when_done() {
    let (w, dirs) = pool_world(2);
    set_value("workspace.setup", &json!("echo \"$HERDR_PROJECTS_SLOT $HERDR_PROJECTS_BRANCH\" > node_modules/setup.txt"), &Scope::repo("proj")).unwrap();
    // the slot's own space, open before the task (yours, Metro running in it)
    let slot1 = dirs[0].display().to_string();
    w.patch(|s| {
        s["workspaces"].as_array_mut().unwrap().push(json!({ "workspace_id": "mine", "label": "slot 1", "cwd": slot1, "worktree": { "checkout_path": slot1, "repo_root": slot1, "is_linked_worktree": true } }));
        s["panes"].as_array_mut().unwrap().push(json!({ "pane_id": "mine:p1", "workspace_id": "mine", "tab_id": "mine:t1", "terminal_id": "term_1", "cwd": slot1, "agent": null }));
    });
    let id = to_approval(&w, "Work in a slot");
    let t = task(&id);
    let own = t.at("link").t("workspace");
    assert!(own != "mine" && t.at("link").b("ownsWorkspace"), "a space of its own: {}", t.at("link"));
    assert!(w.state().arr("panes").iter().find(|p| p.s("pane_id") == "mine:p1").map(|p| p.at("agent").is_null()).unwrap_or(false), "no agent in your pane");
    assert_eq!((t.at("slot").i("n"), t.s("worktree")), (1, dirs[0].display().to_string().as_str()), "{}", t.at("failure"));
    assert_eq!(on_branch(&dirs[0]), "work/1-work-in-a-slot");
    assert!(pinned_in(&dirs[0], 1), "{}", read(&dirs[0].join("ports.txt")));
    assert_eq!(read(&dirs[0].join("node_modules/setup.txt")), "1 work/1-work-in-a-slot\n", "the set-up ran in the slot with its number");
    assert_eq!(git(&w.root, &["worktree", "list"]).lines().count(), 3, "no worktree of its own was made");
    // it says which slot it holds: the list, details and show
    assert!(row(&id).at("slot").is_object());
    let d = finish_line::details(&id).unwrap();
    assert_eq!(d.at("slot").s("words"), format!("slot 1 ({})", dirs[0].display()));
    assert!(sw::store::settings::show::show_text(&Scope::task(&t)).contains("Holds slot 1"));
    assert!(sw::delegate::rules(&t).contains("Your folder is slot 1 of the repo's pool"), "the agent is told");
    let mut b = common::board::open(&w.root, 60); b.s.sel = id.clone(); b.load();
    let screen = b.screen(200);
    assert!(screen.iter().any(|l| l.contains("in a slot of 2 · given back when done")), "{}", screen.join("\n"));
    finish_line::approve(&id, None, false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "done", "{}", t.at("failure"));
    assert!(!t.b("slot") && !t.b("worktree"), "the slot went back: {}", t.at("kept"));
    assert_eq!(on_branch(&dirs[0]), "", "detached");
    assert_eq!(git(&dirs[0], &["rev-parse", "HEAD"]), git(&w.root, &["rev-parse", "main"]), "at main as it is now, the work in it");
    assert!(read(&dirs[0].join("f.txt")).contains("v1"));
    assert!(pinned_in(&dirs[0], 1) && dirs[0].join("node_modules/built").exists() && dirs[0].join("node_modules/setup.txt").exists(), "pins and builds stay");
    assert!(git(&w.root, &["branch", "--list", "work/1-work-in-a-slot"]).is_empty(), "its merged branch is deleted");
    let spaces: Vec<String> = w.state().arr("workspaces").iter().map(|x| x.t("workspace_id")).collect();
    assert!(spaces.contains(&"mine".to_string()) && !spaces.contains(&own), "its space closed, yours stays: {spaces:?}");
}

#[test]
fn two_starts_never_take_one_slot_a_slot_with_changes_is_passed_over_and_none_free_waits_and_says_so() {
    let (w, dirs) = pool_world(3);
    working(&w, 4);
    agents(1);
    let x = queued_task(&w, "Takes the one place");
    assert_eq!(settle(&x).at("slot").i("n"), 1);
    let (a, b) = (queued_task(&w, "First"), queued_task(&w, "Second"));
    assert_eq!((task(&a).s("stage"), task(&b).s("stage")), ("queued", "queued"));
    agents(8);
    let socket = task(&a).at("link").t("socket");
    sw::actions::start::start_queued(&socket);
    let (ta, tb) = (settle(&a), settle(&b));
    assert_eq!((ta.at("slot").i("n"), tb.at("slot").i("n")), (2, 3), "one pass, two slots: {} {}", ta.at("failure"), tb.at("failure"));
    assert_eq!((on_branch(&dirs[1]), on_branch(&dirs[2])), ("work/2-first".to_string(), "work/3-second".to_string()));
    let c = queued_task(&w, "Third");
    let tc = settle(&c);
    assert_eq!((tc.s("stage"), tc.s("poolWait")), ("queued", "proj"));
    assert!(row(&c).s("note").contains("waiting for a free slot of proj") || sw::shown::queue::words(&row(&c)).contains("waiting for a free slot of proj"), "{}", sw::shown::queue::words(&row(&c)));
    assert!(finish_line::details(&c).unwrap().at("queue").s("words").starts_with("waiting for a free slot of proj"));
    assert!(sw::store::settings::show::show_text(&Scope::task(&tc)).contains("Waits for a free slot of proj"));
    // a slot nobody holds but with a change of its own is passed over, and named
    drop(w);
    let (w, dirs) = pool_world(2);
    working(&w, 2);
    std::fs::write(dirs[0].join("a.txt"), "mine\n").unwrap();
    let t = settle(&queued_task(&w, "Takes two"));
    assert_eq!(t.at("slot").i("n"), 2, "{}", t.at("failure"));
    assert_eq!(read(&dirs[0].join("a.txt")), "mine\n", "your change is untouched");
    let u = settle(&queued_task(&w, "Waits"));
    assert_eq!(u.s("stage"), "queued");
    assert!(u.s("poolWhy").contains("slot-1 has uncommitted changes"), "{}", u.s("poolWhy"));
}

#[test]
fn a_freed_slot_goes_to_the_task_that_waited_and_pool_full_worktree_works_in_a_worktree_instead() {
    let (w, dirs) = pool_world(1);
    let a = to_approval(&w, "Holder");
    let b = queued_task(&w, "Waiter");
    assert_eq!(settle(&b).s("stage"), "queued");
    working(&w, 1);
    finish_line::approve(&a, None, false).unwrap();
    assert_eq!(settle(&a).s("stage"), "done");
    sw::actions::start::start_queued(&task(&b).at("link").t("socket"));
    let t = settle(&b);
    assert_eq!((t.s("stage"), t.at("slot").i("n"), t.b("poolWait")), ("working", 1, false), "{}", t.at("failure"));
    assert_eq!(on_branch(&dirs[0]), "work/2-waiter");
    assert!(pinned_in(&dirs[0], 1));
    set_value("workspace.poolFull", &json!("worktree"), &Scope::repo("proj")).unwrap();
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let c = settle(&queued_task(&w, "Elsewhere"));
    assert_eq!(c.s("stage"), "working", "{}", c.at("failure"));
    assert!(!c.b("slot") && c.b("worktree") && !c.s("worktree").contains("slot-"), "{}", c.s("worktree"));
}

#[test]
fn archive_gives_the_slot_back_unless_it_holds_unsaved_work_and_a_task_started_again_gets_its_own_branch_back() {
    let (w, dirs) = pool_world(1);
    let a = to_approval(&w, "Archived");
    let branch = task(&a).t("branch");
    archive::archive(&a).unwrap();
    let t = task(&a);
    assert!(!t.b("slot") && !t.b("worktree"), "{}", t.s("msg"));
    assert_eq!(on_branch(&dirs[0]), "");
    assert!(pinned_in(&dirs[0], 1) && dirs[0].join("node_modules/built").exists());
    assert!(!git(&w.root, &["branch", "--list", &branch]).is_empty(), "its unmerged branch stays");
    // started again: the slot, with its own branch as it was
    archive::restore(&a).unwrap();
    w.script(json!({ "worker": [{ "status": "working" }] }));
    delegate(&a);
    let t = settle(&a);
    assert_eq!((t.at("slot").i("n"), on_branch(&dirs[0])), (1, branch.clone()), "{}", t.at("failure"));
    assert!(read(&dirs[0].join("f.txt")).contains("v1"));
    // unsaved work keeps the slot the task's
    sw::actions::talk::stop(&a).unwrap();
    std::fs::write(dirs[0].join("a.txt"), "unsaved\n").unwrap();
    archive::archive(&a).unwrap();
    let t = task(&a);
    assert!(t.b("slot") && t.s("msg").contains("uncommitted changes"), "{}", t.s("msg"));
    assert_eq!(on_branch(&dirs[0]), branch);
}

#[test]
fn pinned_files_survive_every_checkout_and_are_carried_onto_a_branch_that_changed_them() {
    let w = world();
    std::fs::write(w.root.join("ports.txt"), PORTS).unwrap();
    git(&w.root, &["add", "-A"]); git(&w.root, &["commit", "-qm", "ports"]);
    git(&w.root, &["checkout", "-qb", "renamed"]);
    std::fs::write(w.root.join("ports.txt"), PORTS.replace("name", "new name")).unwrap();
    git(&w.root, &["commit", "-qam", "rename"]);
    git(&w.root, &["checkout", "-qb", "moved", "main"]);
    std::fs::write(w.root.join("ports.txt"), PORTS.replace("8081", "9091")).unwrap();
    git(&w.root, &["commit", "-qam", "move"]);
    git(&w.root, &["checkout", "-q", "main"]);
    let d = w.base.join("slot");
    git(&w.root, &["worktree", "add", "-q", "--detach", &d.display().to_string(), "main"]);
    std::fs::write(d.join("ports.txt"), PORTS.replace("8081", "8411")).unwrap();
    git(&d, &["update-index", "--skip-worktree", "ports.txt"]);
    let pin = |want: &str| { assert_eq!(read(&d.join("ports.txt")), want); assert!(git(&d, &["ls-files", "-v", "ports.txt"]).starts_with("S ")); };
    // a branch that changed another line of it: both changes
    assert_eq!(switch_keeping(&d, &["switch", "renamed"]).unwrap(), Vec::<String>::new());
    pin("new name\nkept\nport 8411\nkept\nend\n");
    // back, and a new branch
    switch_keeping(&d, &["switch", "-c", "mine", "main"]).unwrap();
    pin("name\nkept\nport 8411\nkept\nend\n");
    // a branch that changed the pinned line itself: the slot's own line is kept, and said
    assert_eq!(switch_keeping(&d, &["switch", "--detach", "moved"]).unwrap(), vec!["ports.txt".to_string()]);
    pin("name\nkept\nport 8411\nkept\nend\n");
    // a switch that fails leaves it all as it was
    assert!(switch_keeping(&d, &["switch", "no-such-branch"]).is_err());
    pin("name\nkept\nport 8411\nkept\nend\n");
    assert!(git(&d, &["status", "--porcelain", "--untracked-files=no"]).is_empty());
}

#[test]
fn pool_folders_are_spelled_out_and_none_means_no_pool() {
    let _w = world();
    let home = std::env::var("HOME").unwrap();
    assert_eq!(sw::pool::expand("~/work/app-{1..3}"), (1..=3).map(|n| format!("{home}/work/app-{n}")).collect::<Vec<_>>());
    assert_eq!(sw::pool::expand("/s/{3..2}/x"), vec!["/s/3/x".to_string(), "/s/2/x".to_string()]);
    assert!(sw::pool::expand("/s/{1..1000}").is_empty(), "a slip names nothing");
    let n = |v: &[&str]| sw::pool::numbers(&v.iter().map(PathBuf::from).collect::<Vec<_>>());
    assert_eq!(n(&["/w/app-3", "/w/app-4", "/w/app-6"]), vec![3, 4, 6], "named by the number its folder ends in");
    assert_eq!(n(&["/w/app-1", "/w/web-1"]), vec![1, 2], "the same number twice: by place");
    assert_eq!(n(&["/w/one", "/w/app-2"]), vec![1, 2]);
    assert!(sw::pool::dirs_in(&json!("none")).is_empty());
    assert_eq!(sw::pool::dirs_in(&json!(["/a", "/b-{1..2}"])).len(), 3);
    assert!(set_value("workspace.pool", &json!("/a"), &Scope::you()).is_err(), "one repo's own");
}
