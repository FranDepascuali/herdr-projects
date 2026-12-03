//! The fallback agents, what the first ports left out: herdr's sidebar and the task's details name the agent that took
//! over, the panel's note says who was passed over when nobody is left, and after you step in the list starts again.
//! And the fallback on another account (`claude@personal`): out of allowance, claude goes on in the same pane and the
//! same conversation with CLAUDE_WORK_ACCOUNT set, and once the allowance is back a new start is plain claude again.
use crate::common;
use common::*;
use serde_json::json;
use sw::json::*;
use sw::store::handovers::{handover_line, handovers, next_fallback, nobody_left, on_now};

fn has(text: &str, re: &str) -> bool { regex::Regex::new(re).unwrap().is_match(text) }

#[test]
fn the_agent_that_took_over_is_named_in_the_sidebar_and_the_details_and_the_panel_says_who_was_passed_over() {
    let w = cut_world("30,30", json!({ "worker.fallback": ["codex", "pi"] }));
    w.script(json!({ "worker": [{ "files": { "half.txt": "half\n" }, "commit": "half the work", "ends": "claude-usage-limit-made" }, { "status": "working" }] }));
    let id = w.add("Runs out");
    delegate(&id);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "working", "{}", t.at("failure"));
    // the sidebar's row names the agent that is on it now
    let e = sw::flow::sidebar::entry_now(&t, sw::clock::now());
    assert!(e.place.starts_with("agent codex · "), "{e:?}");
    // `details` keeps who did what, in the words the board says it
    let d = sw::actions::finish_line::details(&id).unwrap();
    assert_eq!(d.arr("handovers").iter().map(|h| (h.t("role"), h.t("from"), h.t("to"), h.t("words"))).collect::<Vec<_>>(),
        vec![("worker".to_string(), "claude".to_string(), "codex".to_string(), "codex took over from claude: out of allowance until 17:00".to_string())]);
    // with nobody left the panel's note says who was passed over
    sw::store::tasks::patch(&id, |t| { t.put("fallbacks", json!({ "worker": nobody_left("worker.fallback", &["pi is not installed here".to_string()]) })); }).unwrap();
    let mut b = common::board::open(&w.root, 70);
    b.press(&["alt+t"]);
    let panel = b.text();
    assert!(has(&panel, r" Note +worker\.fallback: nobody left to take over \(pi is not installed here\)"), "{panel}");
}

#[test]
fn after_you_step_in_the_list_is_gone_through_again_from_its_start() {
    let w = cut_world("30", json!({ "worker.fallback": "claude, codex, pi" }));
    w.script(json!({ "worker": [{ "ends": "claude-model-not-found" }, { "ends": "codex-unauthorized" }, { "ends": "pi-unknown-provider" }] }));
    let id = w.add("Nobody can");
    delegate(&id);
    assert_eq!(settle(&id).s("stage"), "failed");
    w.script(json!({ "worker": [{ "status": "working" }] }));
    sw::actions::talk::tell(&id, "try again", false).unwrap();
    let t = task(&id);
    let setting = sw::store::settings::lookup::setting("worker.fallback", Some(&t));
    let list = sw::store::settings::values::list_of(&setting);
    let tried: Vec<String> = t.arr("tried").iter().map(text).collect();
    let agent = text(&sw::store::settings::lookup::setting("worker.agent", Some(&t)));
    assert_eq!(next_fallback(&list, &on_now(&t, &agent), &tried, |_| String::new()).0, "claude");
}

fn agent_starts(w: &World) -> Vec<String> { calls(w).into_iter().filter(|c| c.starts_with("agent start") && !c.contains("-r --kind")).collect() }
fn last_at(all: &[String], what: &str) -> usize { all.iter().rposition(|c| c.contains(what)).unwrap_or_else(|| panic!("no call with {what}: {all:#?}")) }
fn at(all: &[String], what: &str) -> usize { all.iter().position(|c| c.contains(what)).unwrap_or_else(|| panic!("no call with {what}: {all:#?}")) }

#[test]
fn out_of_allowance_claude_goes_on_on_the_personal_account_in_the_same_conversation() {
    let w = cut_world("30,30", json!({ "worker.fallback": "claude@personal", "worker.agent": "claude/claude-opus-5-5" }));
    w.script(json!({ "worker": [{ "files": { "half.txt": "half\n" }, "commit": "half the work", "ends": "claude-usage-limit-made" }, { "status": "working" }] }));
    let id = w.add("Runs out");
    delegate(&id);
    let t = settle(&id);
    let session = t.t("session");
    assert_eq!(t.s("stage"), "working", "{}", t.at("failure"));
    assert_eq!((t.s("agent"), t.s("on")), ("claude", "claude@personal"));
    assert_eq!(handover_line(&handovers(&t)[0]), "claude@personal took over from claude: out of allowance until 17:00");
    assert!(handovers(&t)[0].i("back") > 0, "{:?}", handovers(&t));
    let all = calls(&w);
    let started = agent_starts(&w);
    assert_eq!(started.len(), 2, "{started:#?}");
    assert!(started[0].contains(&format!("--session-id {session}")), "{}", started[0]);
    assert!(started[1].contains(&format!("--resume {session}")) && started[1].contains("--model claude-opus-5-5"), "{}", started[1]);
    assert!(at(&all, "export CLAUDE_WORK_ACCOUNT=personal") < at(&all, &started[1]));
    assert!(!started[0].contains("CLAUDE_WORK_ACCOUNT") && at(&all, &started[0]) < at(&all, "export CLAUDE_WORK_ACCOUNT"));
    let told = prompts(&w, t.at("link").s("pane")).last().cloned().unwrap_or_default();
    assert!(told.starts_with("Your work was stopped because claude could not go on: out of allowance until 17:00. It goes on now on another account, in this same conversation."), "{told}");

    sw::clock::set(Some(handovers(&t)[0].i("back") + 1000));
    w.patch(|s| { for p in s["panes"].as_array_mut().unwrap() { if p.at("agent").s("kind") == "claude" { p["agent"] = Value::Null; } } });
    sw::actions::talk::tell(&id, "One more thing.", false).unwrap_or_else(|e| panic!("{}", e.msg));
    let t = settle(&id);
    assert_eq!(t.s("on"), "claude/claude-opus-5-5");
    assert_eq!(handover_line(handovers(&t).last().unwrap()), "claude took over from claude@personal: its allowance is back");
    let all = calls(&w);
    let started = agent_starts(&w);
    assert_eq!(started.len(), 3, "{started:#?}");
    assert!(started[2].contains(&format!("--resume {session}")), "{}", started[2]);
    assert!(at(&all, "unset CLAUDE_WORK_ACCOUNT") < last_at(&all, &started[2]) && last_at(&all, "export CLAUDE_WORK_ACCOUNT") < at(&all, "unset CLAUDE_WORK_ACCOUNT"));
}

#[test]
fn a_task_that_never_used_another_account_runs_nothing_more() {
    let w = cut_world("30,30", json!({ "worker.fallback": ["codex"] }));
    w.script(json!({ "worker": [{ "ends": "claude-usage-limit-made" }, { "status": "working" }] }));
    let id = w.add("Runs out");
    delegate(&id);
    let t = settle(&id);
    assert_eq!(t.s("on"), "codex");
    assert!(!calls(&w).iter().any(|c| c.contains("CLAUDE_WORK_ACCOUNT")));
    assert!(handovers(&t)[0].at("back").is_null());
}

#[test]
fn the_reviewer_on_the_personal_account_is_told_so_and_goes_back_once_the_allowance_is_back() {
    let w = cut_world("30", json!({ "reviewer.fallback": "claude@personal" }));
    let id = w.add("Reviewed");
    let ch = sw::store::settings::lookup::work(Some(&task(&id)));
    sw::store::tasks::patch(&id, |t| {
        t.put("reviewerOn", "claude@personal");
        t.put("handovers", json!([{ "at": 1, "role": "reviewer", "from": "claude", "to": "claude@personal", "why": "out of allowance until 17:00", "back": sw::clock::now() + 60_000 }]));
    }).unwrap();
    assert_eq!(sw::finish::review_fallback::reviewer_now(&task(&id), &ch).0, "claude@personal");
    sw::clock::advance(61_000);
    assert_eq!(sw::finish::review_fallback::reviewer_now(&task(&id), &ch).0, ch.t("reviewer.agent"));
    assert_eq!(sw::agents::accounts::env_of("personal"), vec![("CLAUDE_WORK_ACCOUNT".to_string(), "personal".to_string())]);
}

#[test]
fn the_setting_takes_claude_on_another_account_only_in_a_fallback_list() {
    let check = |name: &str, v: &str| sw::store::settings::values::check(name, &json!(v), "").map_err(|e| e.msg);
    assert_eq!(check("worker.fallback", "Claude@personal, claude@personal/claude-opus-5-5").unwrap(), json!(["claude@personal", "claude@personal/claude-opus-5-5"]));
    assert_eq!(check("reviewer.fallback", "claude@personal").unwrap(), json!(["claude@personal"]));
    assert!(check("worker.agent", "claude@personal").unwrap_err().contains("only for worker.fallback and reviewer.fallback"));
    assert!(check("worker.fallback", "codex@personal").unwrap_err().contains("only claude runs on another account, not codex"));
    assert!(check("worker.fallback", "claude@Per$onal").unwrap_err().contains("is not an account name"));
    let a = sw::store::settings::values::agent_of("claude@personal/claude-opus-5-5");
    assert_eq!((a.kind.as_str(), a.account.as_str(), a.model.as_str()), ("claude", "personal", "claude-opus-5-5"));
    assert_eq!(sw::store::handovers::reset_at("You've hit your limit · resets Dec 6 at 2am (America/Buenos_Aires)", sw::clock::now()), "Dec 6 02:00");
    assert_eq!(sw::store::handovers::reset_at("out of allowance until Dec 6 02:00", sw::clock::now()), "Dec 6 02:00");
}
