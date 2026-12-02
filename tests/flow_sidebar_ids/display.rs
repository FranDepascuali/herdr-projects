//! A task shown in herdr's sidebar as the Coordinator is: `display.label` names its space and `display.topic` is its
//! pane's title and its space's topic, on every write; `display.top` keeps its space right after the Coordinator's.
//! All three are one task's own; unset, the space is the task's number and title as before.
use crate::common;
use common::*;
use serde_json::{json, Value};
use sw::flow::display::reorder;
use sw::flow::sidebar::sync_sidebar;
use sw::json::*;
use sw::store::settings::{change::{set_many, unset_value}, lookup::Scope};
use sw::store::tasks::{update, Change};

fn sync() { sync_sidebar(&sw::flow::live::board(true), None, sw::clock::now()); }
fn label(w: &World, ws: &str) -> String { w.state().arr("workspaces").iter().find(|x| x.s("workspace_id") == ws).map(|x| x.t("label")).unwrap_or_default() }
fn order(w: &World) -> Vec<String> { w.state().arr("workspaces").iter().map(|x| x.t("workspace_id")).collect() }
fn set(id: &str, pairs: Value) { set_many(&pairs.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>(), &Scope::task(&task(id))).unwrap(); }
/// The last thing written to a pane or a space, as herdr was told it.
fn last(w: &World, key: &str, id: &str) -> Vec<String> { w.state().arr("metadata").iter().rev().find(|m| m.s(key) == id).map(|m| m.arr("args").iter().map(text).collect()).unwrap_or_default() }
fn topics(w: &World, ws: &str) -> Vec<Vec<String>> { w.state().arr("metadata").iter().filter(|m| m.s("workspace") == ws && m.arr("args").iter().any(|a| text(a).contains("topic"))).map(|m| m.arr("args").iter().map(text).collect()).collect() }
/// A space of the human's own at the end of the sidebar, as herdr opens one: its id.
fn new_space(w: &World, label: &str) -> String {
    let mut id = String::new();
    w.patch(|st| id = common::herdr::FakeHerdr::new_workspace(st, &sw::store::files::user_home().display().to_string(), Some(label), Value::Null).at("workspace").t("workspace_id"));
    id
}
fn started(w: &World, title: &str) -> (String, String, String) {
    let id = w.add(title);
    delegate(&id);
    settle(&id);
    let t = task(&id);
    (id, t.at("link").t("workspace"), t.at("link").t("pane"))
}

#[test]
fn a_task_with_a_label_and_a_topic_of_its_own_is_shown_under_them_and_under_its_number_again_once_unset() {
    let w = world();
    w.script(json!({ "worker": [{ "files": { "hello.txt": "hello\n" }, "note": "Added the greeting." }] }));
    let (id, ws, pane) = started(&w, "Onboarding sub-coordinator");
    sync();
    assert_eq!(label(&w, &ws), "PRJ-1 Onboarding sub-coordinator", "unset: its number and title");
    assert!(topics(&w, &ws).is_empty(), "unset: the board reports no topic of its own");
    set(&id, json!({ "display.label": "🏁 Onboarding", "display.topic": "Sub-coordinator" }));
    sync();
    assert_eq!(label(&w, &ws), "🏁 Onboarding");
    let p = last(&w, "pane", &pane);
    assert_eq!(p.iter().position(|a| a == "--title").map(|i| p[i + 1].as_str()), Some("Sub-coordinator"), "its pane's title, which Auto Title reports as the topic: {p:?}");
    assert_eq!(topics(&w, &ws).last().unwrap().iter().filter(|a| a.starts_with("topic=")).collect::<Vec<_>>(), ["topic=Sub-coordinator"]);
    // A rename by hand, then a change of the task's title: its name and topic say nothing of the title, so they hold.
    w.patch(|st| { for x in st["workspaces"].as_array_mut().unwrap() { if x.s("workspace_id") == ws { x["label"] = json!("renamed by hand"); } } });
    update(&id, |t| { t.put("title", "Onboarding, the rest"); Ok(Change::Write) }).unwrap();
    sync();
    assert_eq!(label(&w, &ws), "renamed by hand", "nothing it says changed: nothing is written");
    set(&id, json!({ "display.label": "🏁 Onboarding v2" }));
    sync();
    assert_eq!(label(&w, &ws), "🏁 Onboarding v2");
    unset_value("display.label", &Scope::task(&task(&id))).unwrap();
    unset_value("display.topic", &Scope::task(&task(&id))).unwrap();
    sync();
    assert_eq!(label(&w, &ws), "PRJ-1 Onboarding, the rest", "back to its number and title");
    assert_eq!(topics(&w, &ws).last().unwrap(), &["--source", "plugin:herdr-projects", "--clear-token", "topic"], "its topic taken off");
}

#[test]
fn display_settings_are_one_tasks_own() {
    let _w = world();
    let refused = set_many(&[("display.label".into(), json!("🏁 Onboarding"))], &Scope::you()).unwrap_err().msg;
    assert!(refused.contains("display.label"), "{refused}");
    assert!(set_many(&[("display.top".into(), json!(true))], &Scope::repo("proj")).is_err());
}

#[test]
fn tasks_kept_on_top_stand_right_after_the_coordinators_space_and_go_back_there_when_moved() {
    let w = world();
    w.script(json!({ "worker": [{ "files": { "a.txt": "a\n" }, "note": "A." }, { "files": { "b.txt": "b\n" }, "note": "B." }, { "files": { "c.txt": "c\n" }, "note": "C." }] }));
    let (a, wa, _) = started(&w, "Datos sub-coordinator");
    let (b, wb, _) = started(&w, "Onboarding sub-coordinator");
    let (_, wc, _) = started(&w, "Something else");
    let general = new_space(&w, "🧭 General");
    let other = new_space(&w, "timeless");
    sw::coordinator::state::change(&w.socket, |c| { c.put("space", general.as_str()); true }).unwrap();
    // The Coordinator's space is not at the top either: the kept ones go right after it, wherever it stands.
    w.patch(|st| { let all = st["workspaces"].as_array_mut().unwrap(); let i = all.iter().position(|x| x.s("workspace_id") == general).unwrap(); let g = all.remove(i); all.insert(1, g); });
    set(&b, json!({ "display.top": true }));
    set(&a, json!({ "display.top": true }));
    sw::clock::advance(6000);
    sync();
    let o = order(&w);
    let g = o.iter().position(|x| *x == general).unwrap();
    assert_eq!(&o[g + 1..g + 3], [wa.clone(), wb.clone()], "by number, right after the Coordinator's: {o:?}");
    assert!(o.contains(&wc) && o.contains(&other));
    // Moved away by hand: back on the next look, and only once it is due.
    w.patch(|st| { let all = st["workspaces"].as_array_mut().unwrap(); let i = all.iter().position(|x| x.s("workspace_id") == wa).unwrap(); let x = all.remove(i); all.push(x); });
    let moved = order(&w);
    sync();
    assert_eq!(order(&w), moved, "not looked at again within 5s");
    sw::clock::advance(6000);
    sync();
    assert_eq!(order(&w), o, "back right after the Coordinator's");
    let asked = w.state().arr("asked").len();
    sw::clock::advance(6000);
    sync();
    assert_eq!(w.state().arr("asked").len(), asked, "where they stand already, nothing is moved");
}

#[test]
fn the_order_the_kept_spaces_are_moved_to() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(reorder(&s(&["g", "x", "a", "y"]), &s(&["a"]), Some("g")), Some(Some("x".into())), "before the one after the Coordinator's");
    assert_eq!(reorder(&s(&["g", "a", "b", "y"]), &s(&["a", "b"]), Some("g")), None, "already there");
    assert_eq!(reorder(&s(&["g", "b", "a", "y"]), &s(&["a", "b"]), Some("g")), Some(Some("y".into())), "in their own order");
    assert_eq!(reorder(&s(&["x", "a"]), &s(&["a"]), None), Some(Some("x".into())), "no Coordinator's space: the very top");
    assert_eq!(reorder(&s(&["a", "x"]), &s(&["a"]), Some("gone")), None, "a Coordinator's space herdr no longer has: the very top");
    assert_eq!(reorder(&s(&["x", "g", "a"]), &s(&["a"]), Some("g")), None, "last, right after it");
    assert_eq!(reorder(&s(&["x", "a", "g"]), &s(&["a"]), Some("g")), Some(None), "after it, at the end");
    assert_eq!(reorder(&s(&["x"]), &s(&["a"]), Some("x")), None, "a space herdr does not have");
}
