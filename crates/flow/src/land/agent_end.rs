//! Closing a task's space with its agent in it, for archive and for an idle done task (housekeeping/idle_close.rs): the
//! space must still be the task's own (herdr hands a closed space's id out again), the processes of its agent's group
//! (the agent, and what it runs beside itself for itself: a `caffeinate`) are read before it closes, and any of them
//! that outlive it are ended. They are the agent the board started: nothing else is touched, and what would not end is
//! said.
use crate::flow::live::owns_pane;
use crate::herdr::busy::found;
use crate::herdr::procs::running;
use crate::herdr::Herdr;
use crate::json::*;

/// The space the task's link names, while it is still the task's own: its worktree is checked out there, or its
/// agent's pane is in it, in a terminal the task was seen in. None: closed already, or another's now.
pub fn own_space(api: &Herdr, t: &Obj) -> Option<String> {
    let link = t.at("link");
    if !link.b("workspace") || !link.b("ownsWorkspace") { return None; }
    let ws = api.workspace_get(link.s("workspace"))?;
    let tree = ws.at("worktree").s("checkout_path");
    if t.b("worktree") && !tree.is_empty() { return (tree == t.s("worktree")).then(|| ws.t("workspace_id")); }
    let pane = api.pane_get(link.s("pane")).filter(|p| owns_pane(t, p) && !crate::flow::live::terminals(t).is_empty())?;
    (pane.s("workspace_id") == ws.s("workspace_id")).then(|| ws.t("workspace_id"))
}
/// The agent's process group in its pane, the pane's shell left out. Empty: no agent there, or herdr does not say.
pub fn agent_group(api: &Herdr, pane: &str) -> Vec<i32> {
    if !matches!(api.agent_get(pane), Ok(Some(_))) { return vec![]; }
    api.foreground_pids(pane).into_iter().map(|p| p as i32).collect()
}
/// What closing a space did: whether herdr closed it, and what of the agent's group would not end, in words.
#[derive(Default, Debug)]
pub struct Closed { pub closed: bool, pub left: Vec<String> }
/// Close the space `workspace`, then end what of `group` outlived it.
pub fn close_space(api: &Herdr, workspace: &str, group: &[i32]) -> Closed {
    let closed = match api.workspace_close(workspace) { Ok(_) => true, Err(e) => e.code.contains("not_found") };
    if !closed { return Closed::default(); }
    Closed { closed, left: end_group(group) }
}
/// End what of the agent's group still runs once its terminal is gone (it ends with its terminal, mostly): those that
/// would not end, in words.
pub fn end_group(group: &[i32]) -> Vec<String> {
    let named: Vec<(i32, String)> = group.iter().map(|p| (*p, found(*p as i64))).collect();
    for _ in 0..20 { if group.iter().all(|p| !running(*p as i64)) { break; } std::thread::sleep(std::time::Duration::from_millis(100)); }
    let stays = crate::leftovers::procs::end(group);
    named.into_iter().filter(|(p, _)| stays.contains(p)).map(|(_, w)| format!("{w}, which would not end")).collect()
}
