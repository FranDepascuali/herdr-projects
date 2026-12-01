//! Archive, restore, and clearing a task away for good.
use super::talk::stop_as;
use crate::leftovers::ends::Ended;
use crate::err::{Error, Res};
use crate::flow;
use crate::herdr::{cli::{current_socket, same_socket, socket_exists}, Herdr};
use crate::land::agent_end::{agent_group, close_space, own_space};
use crate::json::*;
use crate::runner::runner_alive;
use crate::store::files::{marker, with_task_lock, SLOT_STAGES};
use crate::store::repos::folder_of;
use crate::store::tasks::{find, get, remove, update, update_wait, Change, Task};

/// Archive closes the task's own herdr workspace in its own session (the agent ends with it, and so does what it runs
/// for itself) and frees its temporary files; the worktree, branch and history stay, and so does what runs from the
/// worktree: its line names it for you to end. A slot of the repo's pool goes back (slots/release.rs).
pub fn archive(id: &str) -> Res<Task> {
    let cur = find(id)?;
    if cur.b("archivedAt") { return Ok(cur); }
    let (mut workspace, mut socket) = (String::new(), String::new());
    let t = update(cur.s("id"), |t| {
        if t.b("archivedAt") { return Ok(Change::Keep); }
        if runner_alive(t) && t.at("runner").s("job") == "cleanup" { return Err(Error::busy(format!("{} is busy cleaning up after its merge. Try again in a moment.", t.s("id")))); }
        if SLOT_STAGES.contains(&t.s("stage")) || ["queued", "attempts"].contains(&t.s("stage")) || runner_alive(t) || t.b("autoMerge") || t.b("mergeIntent") {
            crate::fail!("{} is still active. Stop its agent first; an automatic merge must finish first.", t.s("id"));
        }
        t.put("archivedAt", crate::clock::now());
        if t.at("link").b("workspace") && t.at("link").b("ownsWorkspace") { workspace = t.at("link").t("workspace"); socket = t.at("link").t("socket"); }
        Ok(Change::Write)
    })?;
    let before = crate::land::cleanup_ends::before_archive(&t); // sorted while its panes are there (cleanup_ends.rs)
    let (mut closed, mut gone, mut wont) = (false, workspace.is_empty(), vec![]);
    // Its own session is asked, whichever session this runs in: a task of another session is archived all the same.
    if !workspace.is_empty() && (same_socket(&socket, &current_socket()) || socket_exists(&socket)) {
        let h = Herdr::new(Some(socket));
        let c = close_own_space(&h, &t);
        (closed, gone, wont) = (c.closed, c.gone, c.left);
        flow::spaces::close_repo_space(&h, &folder_of(t.s("id")));
    }
    if gone { crate::slots::release::on_archive(&t); } // its slot of the repo's pool goes back once its space is closed
    let mut left = Ended { ended: vec![], left: wont };
    left.left.extend(crate::land::cleanup_ends::still_running(&t, before, closed));
    // Its agent gone with its space: its temporary files go too, and its line says what that freed.
    let freed = crate::leftovers::sweep::free_ended(&t);
    if crate::leftovers::said(freed).is_empty() && left.is_empty() && !gone { return Ok(t); }
    update(t.s("id"), |t| {
        if gone { t.put("spaceClosed", true); }
        if !left.is_empty() { t.put("stillRunning", left.left.clone()); }
        let m = crate::leftovers::with_said(&crate::leftovers::then_say(t.s("msg"), &left.said()), freed);
        t.put("msg", m);
        Ok(Change::Write)
    })
}
/// What closing an archived task's own space did: `gone` once it is closed, or no longer its own.
pub struct SpaceClosed { pub closed: bool, pub gone: bool, pub left: Vec<String> }
/// Close the archived task's own space with its agent, and end what of the agent's group outlives it (land/agent_end.rs).
pub fn close_own_space(h: &Herdr, t: &Task) -> SpaceClosed {
    let Some(ws) = own_space(h, t) else { return SpaceClosed { closed: false, gone: h.alive(), left: vec![] } };
    let group = agent_group(h, t.at("link").s("pane"));
    let c = close_space(h, &ws, &group);
    SpaceClosed { closed: c.closed, gone: c.closed, left: c.left }
}
/// An archived task whose space its session could not close then (it was down): closed once that session is up.
pub fn close_left_open(t: &Task) {
    let h = Herdr::new(Some(t.at("link").t("socket")));
    let c = close_own_space(&h, t);
    if !c.gone { return; }
    crate::slots::release::on_archive(t);
    let _ = update(t.s("id"), |t| {
        if !t.b("archivedAt") { return Ok(Change::Keep); }
        t.put("spaceClosed", true);
        if !c.left.is_empty() { let mut l = strings(t.at("stillRunning")); l.extend(c.left.clone()); t.put("stillRunning", l); }
        Ok(Change::Write)
    });
}
/// Restore changes nothing in herdr and starts nothing.
pub fn restore(id: &str) -> Res<Task> { let cur = find(id)?; update(cur.s("id"), |t| { t.put("archivedAt", Value::Null); Ok(Change::Write) }) }
/// Clear: stop the agent, run teardown, end what it left running from its folders, remove the worktree without force,
/// delete the branch only if merged. A checkout with unsaved or unmerged work is kept and the caller is told where, and
/// what was ended and what still runs for you to end (`Ended`).
pub fn clear(id: &str) -> Res<(String, Vec<String>, Ended)> {
    let cur = find(id)?;
    let cid = cur.t("id");
    let mut ends = Ended::default();
    if (SLOT_STAGES.contains(&cur.s("stage")) && flow::task::is_agent_task(&cur) && !cur.b("archivedAt")) || cur.s("stage") == "attempts" { if let Ok((_, e)) = stop_as(&cid, true) { ends = e; } }
    let Some(t) = get(&cid) else { return Ok((cid, vec![], ends)) };
    if runner_alive(&t) { unsafe { libc::kill(t.at("runner").i("pid") as i32, libc::SIGTERM); } }
    // Removing the worktree is a clean-up like the one after a merge: it holds a runner marker while it runs.
    let _ = update_wait(&cid, 5000, |t| { let mut m = marker(); m.put("job", "cleanup"); t.put("runner", m); Ok(Change::Write) });
    let c = crate::land::cleanup(&t, "merged");
    ends.add(c.ends);
    let mut kept = c.kept;
    if !t.arr("attempts").is_empty() { kept.extend(crate::attempts::adopt::discard_all(&cid)); }
    if kept.is_empty() { flow::task::clear_notes(&t); }
    crate::leftovers::free(&t); // its temporary files, whatever was kept
    with_task_lock(&cid, 5000, || { remove(&cid); Ok(()) })?;
    Ok((cid, kept, ends))
}
