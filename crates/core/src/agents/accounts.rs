//! An agent on another account (`claude@personal`, docs/fallback.md): the same program, started with
//! `CLAUDE_WORK_ACCOUNT=<account>` in its environment, which a launcher in front of `claude` reads to run it on that
//! account while it keeps the same profile, so the same conversation can be resumed. And when it goes back to the
//! agent it took over from: once that one's allowance is back.
use crate::clock::now;
use crate::json::*;
use crate::store::handovers::last_handover;
use crate::store::settings::values::agent_of;
use crate::store::tasks::Task;

pub const ENV: &str = "CLAUDE_WORK_ACCOUNT";
/// The environment that names the account, for a program started in a tab of its own.
pub fn env_of(account: &str) -> Vec<(String, String)> { if account.is_empty() { vec![] } else { vec![(ENV.into(), account.into())] } }
/// The line that gives the working agent's shell its account before its program starts there, or takes it away again
/// once the task is back on its own account. None when the task never changed accounts: nothing is run.
pub fn shell_line(t: &Task) -> Option<String> {
    let account = agent_of(t.s("on")).account;
    if !account.is_empty() { return Some(format!(" export {ENV}={account}")); }
    let ever = t.arr("handovers").iter().any(|h| h.s("role") == "worker" && !agent_of(h.s("to")).account.is_empty());
    ever.then(|| format!(" unset {ENV}"))
}
/// An agent on another account (`on`) goes back to the one it took over from once the moment that one's allowance
/// comes back (`back` on the hand-over) has passed: the one it took over from, or None.
pub fn back_from(t: &Task, role: &str, on: &str) -> Option<String> {
    if agent_of(on).account.is_empty() { return None; }
    let h = last_handover(t, role).filter(|h| h.s("to") == on)?;
    (h.i("back") > 0 && now() >= h.i("back")).then(|| h.t("from"))
}
