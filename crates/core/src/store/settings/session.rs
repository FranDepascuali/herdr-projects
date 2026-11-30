//! The herdr session a task opens in (`agent.session`): `default`, a session's name, or none for the session it is
//! delegated from; and the socket that names it for a task.
use crate::err::{Error, Res};
use crate::herdr::cli::{current_socket, session_socket};
use crate::json::*;

/// A session's name as herdr takes it after `--session`: letters, digits, `.`, `_` and `-`.
pub fn check(name: &str, v: &Value) -> Res<Value> {
    let w = v.as_str().map(str::trim).unwrap_or("");
    if w.eq_ignore_ascii_case(super::values::NONE) { return Ok(json!(super::values::NONE)); }
    let ok = !w.is_empty() && !w.starts_with('.') && w.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !ok { return Err(Error::refused(format!("{name} is default, the name of a herdr session (letters, digits, . _ -), or none; not \"{w}\"."))); }
    Ok(json!(w))
}
/// The socket of the session a setting's value names: none is the session this runs in.
pub fn socket_of(value: &Value) -> String {
    match value.as_str().unwrap_or("") { "" | super::values::NONE => current_socket(), s => session_socket(s) }
}
/// Whether a value names a session (none follows whoever delegates).
pub fn named(value: &Value) -> bool { !matches!(value.as_str().unwrap_or(""), "" | super::values::NONE) }
/// Whether a task's last space is still open in its session: its session runs and still has its pane.
pub fn still_open(link: &Value) -> bool {
    let (socket, pane) = (link.s("socket"), link.s("pane"));
    !socket.is_empty() && !pane.is_empty() && crate::herdr::cli::socket_exists(socket) && crate::herdr::Herdr::new(Some(socket.to_string())).pane_get(pane).is_some()
}
