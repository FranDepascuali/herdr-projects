//! A done task's agent nobody used for `agent.idleCloseAfter` is closed with its space, and what it runs for itself (a
//! `caffeinate`) with it; the task, worktree and branch stay, and a reply starts the agent again. Never a task that
//! works, waits for you, is queued or is a chat. Archive closes the task's space in its own session, whichever session
//! it runs in, and ends what of the agent outlives it.
use crate::common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;
use sw::json::*;
use sw::store::tasks::{update, Change};

const MIN: i64 = 60_000;
fn settings() -> Value { json!({ "review.when": "never", "workspace.cleanup": false }) }
fn pass(w: &World) { sw::housekeeping::housekeeping(&w.socket, sw::housekeeping::Force::Yes); }
fn pane(w: &World, id: &str, flag: &str) { w.patch(|s| { let p = s["panes"].as_array_mut().unwrap().iter_mut().find(|p| p.s("pane_id") == id).unwrap(); p[flag] = json!(true); }); }
fn space_open(w: &World, t: &Obj) -> bool { w.state().arr("workspaces").iter().any(|x| x.s("workspace_id") == t.at("link").s("workspace")) }
fn awake_ended(w: &World) -> bool { w.state().arr("killed").contains(&json!(6)) }
/// A task merged with its space kept (`workspace.cleanup false`), its agent at rest beside its `caffeinate`.
fn done(w: &World, title: &str) -> Obj {
    w.script(json!({ "worker": [{ "files": { format!("{title}.txt"): "x\n" }, "commit": title, "note": "Did it." }] }));
    let id = to_approval(w, title);
    sw::actions::finish_line::approve(&id, None, false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "done", "{}", t.at("failure"));
    assert!(space_open(w, &t), "{t:?}");
    pane(w, t.at("link").s("pane"), "keepAwake");
    t
}

#[test]
fn archive_from_another_session_closes_the_space_and_ends_the_agent_s_leftover_caffeinate() {
    let w = world_with(Opts { repo: true, settings: settings(), ..Default::default() });
    let t = done(&w, "archived");
    let id = t.t("id");
    unsafe { std::env::set_var("HERDR_SOCKET_PATH", w.base.join("another-session.sock")) };
    let a = sw::actions::archive::archive(&id);
    unsafe { std::env::set_var("HERDR_SOCKET_PATH", &w.socket) };
    let a = a.unwrap();
    assert!(!space_open(&w, &t) && awake_ended(&w), "{:?}", w.state().at("killed"));
    assert!(a.b("spaceClosed") && !a.b("stillRunning"), "{a:?}");
    assert!(Path::new(t.s("worktree")).exists(), "the worktree stays");
    // a later pass leaves it be: nothing of it is open any more
    let calls = w.state().arr("calls").len();
    pass(&w);
    assert!(!w.state().arr("calls")[calls..].iter().any(|c| text(c).starts_with("workspace close")));
}

#[test]
fn an_archived_task_whose_space_was_left_open_has_it_closed_by_the_next_pass_of_its_session() {
    let w = world_with(Opts { repo: true, settings: settings(), ..Default::default() });
    let t = done(&w, "left");
    let id = t.t("id");
    // archived as an older version did from another session: nothing closed
    update(&id, |t| { t.put("archivedAt", sw::clock::now()); Ok(Change::Write) }).unwrap();
    assert!(space_open(&w, &t));
    sw::clock::set(Some(sw::clock::now()));
    sw::clock::advance(2 * MIN); // past the pass's own once a minute
    pass(&w);
    sw::clock::set(None);
    assert!(!space_open(&w, &t) && awake_ended(&w));
    assert!(task(&id).b("spaceClosed"));
}

#[test]
fn a_done_task_s_agent_unused_past_the_setting_is_closed_and_a_reply_starts_it_again() {
    let w = world_with(Opts { repo: true, settings: settings(), ..Default::default() });
    let t = done(&w, "idle");
    let id = t.t("id");
    sw::clock::set(Some(sw::clock::now()));
    pass(&w);
    sw::clock::advance(59 * MIN);
    pass(&w);
    assert!(space_open(&w, &t) && !awake_ended(&w), "kept within the hour");
    sw::clock::advance(2 * MIN);
    pass(&w);
    let c = task(&id);
    assert!(!space_open(&w, &t) && awake_ended(&w), "{:?}", w.state().at("killed"));
    assert_eq!(c.s("stage"), "done");
    assert!(c.b("agentClosedAt") && !c.b("stillRunning") && !c.b("archivedAt"), "{c:?}");
    assert!(Path::new(c.s("worktree")).exists());
    assert_eq!(git(&w.root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{}", c.s("branch"))]).len(), 40, "the branch stays");
    sw::clock::set(None);
    sw::actions::talk::reply(&id, "One more thing.", "you").unwrap();
    let r = settle(&id);
    assert!(r.at("link").b("pane") && agent_of(&w, r.at("link").s("pane")).is_object(), "{r:?}");
    assert_ne!(r.at("link").s("pane"), t.at("link").s("pane"));
    assert!(prompts(&w, r.at("link").s("pane")).iter().any(|p| p.contains("One more thing.")), "{:?}", prompts(&w, r.at("link").s("pane")));
}

#[test]
fn tasks_that_work_wait_for_you_are_queued_or_chat_never_have_their_agent_closed_nor_with_the_setting_off() {
    let w = world_with(Opts { repo: true, settings: settings(), ..Default::default() });
    let hows = ["working", "approval", "queued", "chat", "off", "busy"];
    let kept: Vec<Obj> = hows.iter().map(|h| done(&w, h)).collect();
    for (t, how) in kept.iter().zip(hows) {
        let id = t.s("id");
        match how {
            "chat" => { update(id, |t| { t.put("chatRun", true); Ok(Change::Write) }).unwrap(); }
            "off" => { update(id, |t| { t.obj_mut("settings").put("agent.idleCloseAfter", "none"); Ok(Change::Write) }).unwrap(); }
            "busy" => pane(&w, t.at("link").s("pane"), "child"), // a command beside the agent
            stage => { update(id, |t| { t.put("stage", stage); Ok(Change::Write) }).unwrap(); }
        }
    }
    sw::clock::set(Some(sw::clock::now()));
    sw::clock::advance(24 * 60 * MIN);
    pass(&w);
    for t in &kept { assert!(space_open(&w, t), "{} was closed", t.s("title")); assert!(!task(t.s("id")).b("agentClosedAt")); }
    assert!(!awake_ended(&w));
    sw::clock::set(None);
}
