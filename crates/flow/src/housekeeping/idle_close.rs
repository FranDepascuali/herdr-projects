//! Closing the agent of a done task nobody has used for a while (`agent.idleCloseAfter`), so finished agents do not pile
//! up in memory: its space closes with the agent and what the agent runs for itself (land/agent_end.rs). The task, its
//! worktree, branch and conversation stay, and a reply starts its agent again in the same conversation
//! (actions/talk.rs). Done tasks only: never one that works, waits for you, is queued, is a chat, or has anything but
//! its agent at work in its space. And archived tasks whose space their session could not close at the time.
use crate::chat_only::is_chat;
use crate::clock::now;
use crate::flow::live::owns_pane;
use crate::flow::task::is_agent_task;
use crate::herdr::{cli::same_socket, turns::completion, Herdr};
use crate::json::*;
use crate::land::agent_end::{agent_group, close_space, own_space};
use crate::runner::runner_alive;
use crate::store::settings::{lookup::setting, values::ms};
use crate::store::tasks::{get, update, Change, Task};

/// How long a done task's agent may stay unused (`agent.idleCloseAfter`); None: never closed.
pub fn idle_after(t: &Task) -> Option<i64> { let l = ms(&text(&setting("agent.idleCloseAfter", Some(t)))); (l > 0).then_some(l) }
/// The last thing the task's agent or you did: a turn of it began or ended, you sent it words, it changed stage (it
/// ended: `at`), it merged.
pub fn last_used(t: &Task) -> i64 {
    let last = t.at("last");
    let turn_end = if last.has("compAt") { last.i("compAt") } else { last.i("at") };
    [turn_end, t.i("workedAt"), t.i("armedAt"), t.i("since"), t.i("at"), t.i("mergedAt")].into_iter().max().unwrap_or(0)
}
fn done_and_quiet(t: &Task, socket: &str) -> bool {
    t.s("stage") == "done" && !t.b("archivedAt") && is_agent_task(t) && !t.at("chat").is_object() && same_socket(t.at("link").s("socket"), socket)
        && !runner_alive(t) && !is_chat(t) && idle_after(t).is_some_and(|after| now() - last_used(t) >= after)
}
/// Each done task of this session whose agent has gone unused for `agent.idleCloseAfter`.
pub fn idle_pass(tasks: &[Task], socket: &str) {
    let due: Vec<&Task> = tasks.iter().filter(|t| done_and_quiet(t, socket)).collect();
    if due.is_empty() { return; }
    let api = Herdr::new(Some(socket.into()));
    for t in due {
        let Some(t) = get(t.s("id")).filter(|c| done_and_quiet(c, socket)) else { continue };
        close_idle(&api, &t);
    }
}
/// Its agent at rest, its last turn the one the board saw end, and nothing else at work in its space: closed.
fn close_idle(api: &Herdr, t: &Task) -> bool {
    let pane = t.at("link").s("pane");
    let Some(p) = api.pane_get(pane).filter(|p| owns_pane(t, p)) else { return false };
    let Ok(Some(a)) = api.agent_get(pane) else { return false };
    if !["idle", "done"].contains(&a.s("agent_status")) || completion(&a) != *t.at("last").at("comp") { return false; }
    if !api.pane_childless(pane, a.s("agent")) { return false; }
    let Some(ws) = own_space(api, t) else { return false };
    let Ok(panes) = api.panes(Some(&ws)) else { return false };
    if panes.iter().filter(|o| o.s("pane_id") != p.s("pane_id")).any(|o| matches!(api.agent_get(o.s("pane_id")), Ok(Some(_))) || !api.pane_idle(o.s("pane_id"))) { return false; }
    let group = agent_group(api, pane);
    let c = close_space(api, &ws, &group);
    if !c.closed { return false; }
    let _ = update(t.s("id"), |t| {
        if t.s("stage") != "done" { return Ok(Change::Keep); }
        t.put("agentClosedAt", now());
        if !c.left.is_empty() { let mut l = strings(t.at("stillRunning")); l.extend(c.left.clone()); t.put("stillRunning", l); }
        Ok(Change::Write)
    });
    true
}
/// Archived tasks of this session whose own space is still open (archived while their session was down, or by an
/// older version that only closed spaces of the session it ran in): closed now, once each.
pub fn archived_pass(tasks: &[Task], socket: &str) {
    for t in tasks.iter().filter(|t| t.b("archivedAt") && !t.b("spaceClosed") && t.at("link").b("workspace") && t.at("link").b("ownsWorkspace") && same_socket(t.at("link").s("socket"), socket)) {
        if let Some(t) = get(t.s("id")) { crate::actions::archive::close_left_open(&t); }
    }
}
