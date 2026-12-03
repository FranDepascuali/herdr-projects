//! An agent's name in a setting: a program, the account it runs on and the model that travels with it
//! (`claude@personal/claude-opus-5-5`), read and checked. Another account is for a fallback list only (docs/fallback.md).
use super::values::{hint, refuse, word, NONE};
use crate::agents::kinds::{kind_named, KIND_NAMES};
use crate::agents::roles::refusal;
use crate::err::Res;
use crate::json::*;
use crate::store::settings_list::{Entry, Ty};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentName { pub kind: String, pub model: String, pub account: String }
/// "codex/gpt-5.5" -> codex and gpt-5.5; "claude@personal" -> claude on the personal account; "none" -> no kind.
pub fn agent_of(value: &str) -> AgentName {
    if value.is_empty() || value == NONE { return AgentName::default(); }
    let (who, model) = value.split_once('/').unwrap_or((value, ""));
    let (kind, account) = who.split_once('@').unwrap_or((who, ""));
    AgentName { kind: kind.into(), model: model.into(), account: account.into() }
}
/// The name as the board keeps and says it.
pub fn name_of(a: &AgentName) -> String {
    let mut s = a.kind.clone();
    if !a.account.is_empty() { s = format!("{s}@{}", a.account); }
    if !a.model.is_empty() { s = format!("{s}/{}", a.model); }
    s
}
/// The program and its account, without the model: who it is, as a hand-over says it.
pub fn who_of(value: &str) -> String { let a = agent_of(value); name_of(&AgentName { model: String::new(), ..a }) }
fn check_account(e: &Entry, k: &str, account: &str) -> Res<()> {
    if e.ty != Ty::Agents { return refuse(format!("{}: an agent on another account (@{account}) is only for worker.fallback and reviewer.fallback.", e.name)); }
    if k != "claude" { return refuse(format!("{}: only claude runs on another account, not {k}.", e.name)); }
    let ok = account.chars().next().map(|c| c.is_ascii_lowercase()).unwrap_or(false) && account.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !ok { return refuse(format!("{}: \"{account}\" is not an account name: lower-case letters, digits and dashes, such as personal.", e.name)); }
    Ok(())
}
pub(super) fn check_agent(e: &Entry, v: &Value) -> Res<Value> {
    let w = word(v);
    let n = agent_of(if w.to_lowercase() == NONE { NONE } else { &w });
    if n.kind.is_empty() {
        if e.none && w.to_lowercase() == NONE { return Ok(json!(NONE)); }
        return refuse(format!("{} must be {}{}, with an optional model after a slash.", e.name, KIND_NAMES.join(", "), if e.none { " or none" } else { "" }));
    }
    let Some(k) = kind_named(&n.kind).map(|a| a.name.to_string()) else {
        let k = n.kind.to_lowercase();
        return refuse(format!("{}: no agent program \"{}\". It must be {}{}.{}", e.name, n.kind, KIND_NAMES.join(", "), if e.none { " or none" } else { "" }, hint(&k, &KIND_NAMES)));
    };
    let account = n.account.to_lowercase();
    if w.split('/').next().unwrap_or("").contains('@') { check_account(e, &k, &account)?; }
    if w.contains('/') {
        // A model with its parameters in brackets (cursor: `claude-opus-4-8[effort=high]`), or its provider after an @.
        let ok = n.model.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false) && n.model.chars().all(|c| c.is_ascii_alphanumeric() || "._:/@[]-=,".contains(c));
        if !ok { return refuse(format!("{}: \"{}\" is not a model name.", e.name, n.model)); }
    }
    if let Some(why) = refusal(&e.name, &k, !n.model.is_empty()) { return refuse(why); }
    Ok(json!(name_of(&AgentName { kind: k, model: n.model, account })))
}
