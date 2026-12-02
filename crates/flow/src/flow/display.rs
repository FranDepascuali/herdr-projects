//! A task shown in herdr's sidebar as the Coordinator is: under a name and a topic of its own (`display.label`,
//! `display.topic`) and kept on top, right after the Coordinator's space (`display.top`). All three are one task's own
//! settings, so they are read from the task alone. Unset, the space and its topic are the task's number and title.
use super::sidebar_entry::cut;
use crate::coordinator::{co::Co, state::get};
use crate::herdr::cli::same_socket;
use crate::herdr::{socket::ask, Herdr};
use crate::json::*;

fn own(t: &Obj, name: &str) -> Option<String> {
    t.at("settings").at(name).as_str().map(str::trim).filter(|s| !s.is_empty() && *s != "none").map(cut)
}
/// The name of the task's space, where `display.label` gives one.
pub fn label(t: &Obj) -> Option<String> { own(t, "display.label") }
/// The task's topic (its pane's title), where `display.topic` gives one.
pub fn topic(t: &Obj) -> Option<String> { own(t, "display.topic") }
pub fn on_top(t: &Obj) -> bool { t.at("settings").at("display.top") == &json!(true) }

/// The spaces of the tasks kept on top in this session, in the order they stand: by repo and number.
fn kept(socket: &str, tasks: &[Obj]) -> Vec<String> {
    let mut on: Vec<(String, i64, String)> = tasks.iter()
        .filter(|t| on_top(t) && !t.b("archivedAt") && t.at("link").b("ownsWorkspace") && t.at("link").b("workspace") && same_socket(t.at("link").s("socket"), socket))
        .map(|t| (t.t("repo"), t.i("n"), t.at("link").t("workspace"))).collect();
    on.sort();
    on.into_iter().map(|(_, _, w)| w).collect()
}
/// Where the kept spaces go: [space ids in sidebar order], the block, and the Coordinator's space. The block right after
/// that space (at the very top without it), the rest as they are. None: they already stand there.
pub fn reorder(order: &[String], block: &[String], anchor: Option<&str>) -> Option<Option<String>> {
    let block: Vec<&String> = block.iter().filter(|w| order.contains(w)).collect();
    if block.is_empty() { return None; }
    let rest: Vec<&String> = order.iter().filter(|w| !block.contains(w)).collect();
    let at = anchor.and_then(|a| rest.iter().position(|w| *w == a)).map(|i| i + 1).unwrap_or(0);
    let mut want = rest.clone();
    for (i, w) in block.iter().enumerate() { want.insert(at + i, w); }
    if want.iter().map(|w| w.as_str()).eq(order.iter().map(|w| w.as_str())) { return None; }
    Some(rest.get(at).map(|w| w.to_string()))
}
/// Puts the spaces of the tasks kept on top back right after the Coordinator's space, where they are not there now.
/// Never fails: the sidebar's order is a convenience.
pub fn keep_on_top(socket: &str, tasks: &[Obj]) {
    let block = kept(socket, tasks);
    if block.is_empty() { return; }
    let Ok(list) = Herdr::new(Some(socket.to_string())).workspaces() else { return };
    let order: Vec<String> = list.iter().map(|w| w.t("workspace_id")).collect();
    let anchor = get(Co::top(socket)).map(|c| if c.b("space") { c.t("space") } else { c.t("workspace") }).filter(|s| !s.is_empty());
    let Some(before) = reorder(&order, &block, anchor.as_deref()) else { return };
    let block: Vec<&String> = block.iter().filter(|w| order.contains(w)).collect();
    let _ = ask("workspace.move_block", &json!({ "workspace_ids": block, "before_workspace_id": before }), Some(socket));
}
