//! The Plugin against a Hyprland that is not there: a fake stands in for hyprland-vdm's answers, a recorder
//! for the Core and another for the notification server.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use hyprland_vdm::hypr::{HyprError, Hyprland};
use hyprland_vdm::notify::Notifier;
use hyprland_vdm::plugin::*;
use serde_json::{json, Value};
use yoke_sdk::plugin::{Command, Event, Outcome, Question};

/// hyprland-vdm on two monitors, five desktops, a window on desktop 2 and two on desktop 3.
struct Fake {
    loaded: Mutex<bool>,
    active: Mutex<u32>,
    asked: Mutex<Vec<String>>,
    answer: Mutex<String>,
}

impl Fake {
    fn new() -> Arc<Fake> {
        Arc::new(Fake {
            loaded: Mutex::new(true),
            active: Mutex::new(1),
            asked: Mutex::new(Vec::new()),
            answer: Mutex::new(r#"{"ok":true,"seq":9}"#.into()),
        })
    }

    fn status(&self) -> Value {
        let names = ["Main", "Web", "Code", "Chat", "Media"];
        json!({
            "api": 1, "seq": 7, "count": 5, "stride": 100, "max_slots": 4,
            "profile": { "name": "home", "kind": "exact", "forced": false },
            "desktops": names.iter().enumerate().map(|(i, n)| json!({ "index": i + 1, "name": n })).collect::<Vec<_>>(),
            "groups": [{ "name": "main", "active": *self.active.lock().unwrap(), "slots": [0, 1] }],
            "slots": [
                { "slot": 0, "connector": "DP-4", "output": "home_1", "group": "main", "static": false, "binding": "slot", "lane": 0, "workspace": 1, "geometry": {} },
                { "slot": 1, "connector": "DP-3", "output": "home_2", "group": "main", "static": false, "binding": "slot", "lane": 1, "workspace": 101, "geometry": {} },
            ],
            "reserved": [],
        })
    }

    fn windows() -> Value {
        let slot = |n: usize| json!({ "slot": 0, "windows": vec![json!({ "address": "0x1" }); n] });
        json!({ "api": 1, "seq": 7, "desktops": [
            { "index": 1, "name": "Main", "slots": [slot(0), slot(0)] },
            { "index": 2, "name": "Web", "slots": [slot(1), slot(0)] },
            { "index": 3, "name": "Code", "slots": [slot(1), slot(1)] },
        ] })
    }
}

#[async_trait]
impl Hyprland for Fake {
    async fn request(&self, command: &str) -> Result<String, HyprError> {
        self.asked.lock().unwrap().push(command.to_string());
        if !*self.loaded.lock().unwrap() {
            return Ok("unknown request".into());
        }
        Ok(match command {
            "j/vdstatus" => self.status().to_string(),
            "j/vdwindows" => Fake::windows().to_string(),
            "j/vdprofile" => json!({ "profiles": [{ "name": "home", "applicable": true }, { "name": "work", "applicable": false }] }).to_string(),
            _ => self.answer.lock().unwrap().clone(),
        })
    }
}

#[derive(Default)]
struct Core {
    said: Mutex<Vec<String>>,
}

impl Core {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.said.lock().unwrap())
    }
    fn push(&self, line: String) -> Result<(), yoke_sdk::base::Error> {
        self.said.lock().unwrap().push(line);
        Ok(())
    }
}

impl Acts for Core {
    async fn answer(&self, _q: &Question, payload: Vec<u8>) -> Result<(), yoke_sdk::base::Error> {
        self.push(format!("answer {}", String::from_utf8_lossy(&payload)))
    }
    async fn fail(&self, _q: &Question, code: &str, message: &str) -> Result<(), yoke_sdk::base::Error> {
        self.push(format!("fail {code}: {message}"))
    }
    async fn ack(&self, _c: &Command, outcome: Outcome, line: &str) -> Result<(), yoke_sdk::base::Error> {
        self.push(format!("ack {outcome:?}: {line}"))
    }
    async fn report(&self, occurrence: &str, severity: u8, line: &str, detail: Value) -> Result<(), yoke_sdk::base::Error> {
        assert!(detail.get("line").is_none(), "the line is the occurrence's own: {detail}");
        self.push(format!("report {occurrence} {severity}: {line} {detail}"))
    }
    async fn emit(&self, stream: &str, payload: Vec<u8>) -> Result<(), yoke_sdk::base::Error> {
        self.push(format!("emit {stream} {}", String::from_utf8_lossy(&payload)))
    }
}

#[derive(Default)]
struct Bus {
    shown: Mutex<Vec<String>>,
}

#[async_trait]
impl Notifier for Bus {
    async fn notify(&self, level: &str, message: &str) -> Result<(), String> {
        self.shown.lock().unwrap().push(format!("{level}: {message}"));
        Ok(())
    }
}

fn question(r#type: &str) -> Event {
    Event::Question(Question {
        id: "q-1".into(),
        r#type: r#type.into(),
        payload: Vec::new(),
        asker: "channel:shell".into(),
        deadline: std::time::UNIX_EPOCH,
        chain: "0".repeat(32),
    })
}

fn command(r#type: &str, payload: &str) -> Event {
    Event::Command(Command { id: "c-1".into(), r#type: r#type.into(), payload: payload.as_bytes().to_vec() })
}

fn json_of(line: &str, skip: usize) -> Value {
    serde_json::from_str(line.splitn(skip + 1, ' ').nth(skip).unwrap()).unwrap()
}

async fn status(core: &Core, d: &Desktops) -> Value {
    handle(core, &question(STATUS), d).await.unwrap();
    json_of(&core.take()[0], 1)
}

#[test]
fn the_manifest_kept_is_the_manifest_declared() {
    assert_eq!(declaration().manifest(), include_str!("../io.github.davboot01.hyprland-vdm.yaml"));
}

#[test]
fn every_object_declared_has_one_capability() {
    let d = declaration();
    assert_eq!(d.capabilities.len(), d.queries.len() + d.commands.len() + d.streams.len() + d.occurrences.len());
}

#[tokio::test]
async fn the_status_has_the_desktops_their_windows_and_the_profiles() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    d.refresh(&core).await.0.unwrap();
    let s = status(&core, &d).await;
    assert_eq!(s["schema"], 1);
    assert_eq!(s["sequence"], 1);
    assert_eq!(s["available"], true);
    assert_eq!(s["count"], 5);
    assert_eq!(s["active"], 1);
    let windows: Vec<u64> = s["desktops"].as_array().unwrap().iter().map(|d| d["windows"].as_u64().unwrap()).collect();
    assert_eq!(windows, vec![0, 1, 2, 0, 0]);
    assert_eq!(s["desktops"][1]["name"], "Web");
    assert_eq!(s["slots"][1]["connector"], "DP-3");
    assert!(s["slots"][1].get("geometry").is_none(), "only what a bar needs");
    assert_eq!(s["profile"]["name"], "home");
    assert_eq!(s["profiles"][1], json!({ "name": "work", "applicable": false }));
}

#[tokio::test]
async fn a_change_is_counted_once_and_emitted_where_the_stream_flows() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    d.refresh(&core).await.0.unwrap();
    assert!(core.take().is_empty(), "nothing flows yet");
    d.activated(&core, STATUS).await.unwrap();
    assert_eq!(json_of(&core.take()[0], 2)["sequence"], 1, "the present at once");

    d.refresh(&core).await.0.unwrap();
    assert!(core.take().is_empty(), "no change, nothing counted");

    *fake.active.lock().unwrap() = 3;
    d.refresh(&core).await.0.unwrap();
    let said = core.take();
    assert_eq!(said.len(), 1);
    let s = json_of(&said[0], 2);
    assert_eq!((s["sequence"].as_u64(), s["active"].as_u64()), (Some(2), Some(3)));

    d.stopped(STATUS);
    *fake.active.lock().unwrap() = 4;
    d.refresh(&core).await.0.unwrap();
    assert!(core.take().is_empty());
    assert_eq!(status(&core, &d).await["sequence"], 3, "counted whether or not the stream flows");
}

#[tokio::test]
async fn without_hyprland_or_the_plugin_the_record_says_why() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    let (_, health) = d.refresh(&core).await;
    assert_eq!(health, Some((50, "Hyprland is not running".to_string())));
    let s = status(&core, &d).await;
    assert_eq!((s["available"].as_bool(), s["reason"].as_str()), (Some(false), Some("Hyprland is not running")));
    assert_eq!(s["desktops"], json!([]));

    *fake.loaded.lock().unwrap() = false;
    d.attach(Some(fake.clone()));
    let (_, health) = d.refresh(&core).await;
    assert_eq!(health, None, "still unavailable: the reason changed, the health's grade did not");
    assert_eq!(status(&core, &d).await["reason"], "hyprland-vdm is not loaded in Hyprland");

    *fake.loaded.lock().unwrap() = true;
    let (_, health) = d.refresh(&core).await;
    assert_eq!(health, Some((0, "hyprland-vdm answers".to_string())));
}

#[tokio::test]
async fn commands_become_vdctl_requests() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    for (cmd, payload, request, line) in [
        (SWITCH, r#"{"desktop":3}"#, r#"j/vdctl {"desktop":3,"op":"switch"}"#, "switched to desktop 3"),
        (SWITCH, r#"{"desktop":"next","group":"side"}"#, r#"j/vdctl {"desktop":"next","group":"side","op":"switch"}"#, "switched to the next desktop (group side)"),
        (SWITCH, r#"{"desktop":2,"output":"DP-3"}"#, r#"j/vdctl {"desktop":2,"op":"switch","output":"DP-3"}"#, "switched to desktop 2 (the group of DP-3)"),
        (RENAME, r#"{"desktop":2,"name":"Mail"}"#, r#"j/vdctl {"desktop":2,"name":"Mail","op":"rename"}"#, "desktop 2 is Mail"),
        (WINDOW_MOVE, r#"{"desktop":4,"follow":true}"#, r#"j/vdctl {"desktop":4,"follow":true,"op":"move"}"#, "the focused window is on desktop 4"),
        (PROFILE_SET, r#"{"profile":"auto"}"#, r#"j/vdctl {"name":"auto","op":"profile"}"#, "the profile is chosen automatically"),
        (CREATE, "{}", r#"j/vdctl {"op":"create"}"#, "a desktop was added"),
        (CREATE, r#"{"name":"Notes"}"#, r#"j/vdctl {"name":"Notes","op":"create"}"#, "a desktop was added"),
        (DESTROY, "", r#"j/vdctl {"desktop":"current","op":"destroy"}"#, "the current desktop was removed"),
        (DESTROY, r#"{"desktop":"current"}"#, r#"j/vdctl {"desktop":"current","op":"destroy"}"#, "the current desktop was removed"),
        (DESTROY, r#"{"desktop":4}"#, r#"j/vdctl {"desktop":4,"op":"destroy"}"#, "desktop 4 was removed"),
    ] {
        handle(&core, &command(cmd, payload), &d).await.unwrap();
        assert_eq!(fake.asked.lock().unwrap().pop().unwrap(), request);
        assert_eq!(core.take(), vec![format!("ack Done: {line}")]);
    }
}

#[tokio::test]
async fn create_says_which_desktop_it_added() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    *fake.answer.lock().unwrap() = r#"{"ok":true,"seq":12,"desktop":6}"#.into();
    handle(&core, &command(CREATE, r#"{"name":"Notes"}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Done: desktop 6 was added"]);

    *fake.answer.lock().unwrap() = r#"{"error":"the number of desktops is managed by dynamic","code":"not_applicable"}"#.into();
    handle(&core, &command(CREATE, "{}"), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: not_applicable: the number of desktops is managed by dynamic"]);

    let asked = fake.asked.lock().unwrap().len();
    for (cmd, payload) in [(CREATE, r#"{"name":" "}"#), (CREATE, r#"{"name":3}"#), (DESTROY, r#"{"desktop":0}"#), (DESTROY, r#"{"desktop":"last"}"#), (DESTROY, r#"{"desktop":2,"follow":true}"#)] {
        handle(&core, &command(cmd, payload), &d).await.unwrap();
        assert!(core.take()[0].starts_with("ack Failed: invalid: "), "{cmd} {payload}");
    }
    assert_eq!(fake.asked.lock().unwrap().len(), asked, "nothing invalid reaches Hyprland");
}

#[tokio::test]
async fn the_bounds_come_from_hyprland_vdm_or_are_the_count() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    d.refresh(&core).await.0.unwrap();
    let s = status(&core, &d).await;
    assert_eq!((s["min"].as_u64(), s["max"].as_u64(), s["dynamic"].clone()), (Some(5), Some(5), Value::Null), "before 0.5 the number is fixed");

    let mut v05 = fake.status();
    v05["min"] = json!(2);
    v05["max"] = json!(9);
    v05["dynamic"] = json!({ "spare": 1, "shrink_delay_ms": 1000 });
    let windows = json!({ "desktops": [] });
    let b = body(&v05, &windows, &Value::Null);
    assert_eq!((b["min"].as_u64(), b["max"].as_u64()), (Some(2), Some(9)));
    assert_eq!(b["dynamic"]["spare"], 1);
}

#[tokio::test]
async fn refusals_and_bad_payloads_fail_the_command() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    *fake.answer.lock().unwrap() = r#"{"error":"profile 'work' needs outputs that are not connected","code":"not_applicable"}"#.into();
    handle(&core, &command(PROFILE_SET, r#"{"profile":"work"}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: not_applicable: profile 'work' needs outputs that are not connected"]);

    *fake.answer.lock().unwrap() = r#"{"ok":true,"seq":3,"queued":true}"#.into();
    handle(&core, &command(SWITCH, r#"{"desktop":1}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Done: switched to desktop 1, once the outputs settle"]);

    let asked = fake.asked.lock().unwrap().len();
    for payload in [r#"{"desktop":0}"#, r#"{"desktop":"last"}"#, r#"{"desktop":1,"group":"a","output":"b"}"#, r#"{"desktop":1,"colour":2}"#, "not json"] {
        handle(&core, &command(SWITCH, payload), &d).await.unwrap();
        assert!(core.take()[0].starts_with("ack Failed: invalid: "), "{payload}");
    }
    assert_eq!(fake.asked.lock().unwrap().len(), asked, "nothing invalid reaches Hyprland");

    *fake.loaded.lock().unwrap() = false;
    handle(&core, &command(SWITCH, r#"{"desktop":1}"#), &d).await.unwrap();
    assert!(core.take()[0].starts_with("ack Failed: unavailable: hyprland-vdm is not loaded"));
    d.attach(None);
    handle(&core, &command(SWITCH, r#"{"desktop":1}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: unavailable: Hyprland is not running"]);
}

#[tokio::test]
async fn a_notice_is_shown_and_reported() {
    let (core, bus) = (Core::default(), Bus::default());
    let d = Desktops::new();
    let notice = json!({ "v": 1, "seq": 4, "level": "warn", "code": "output_moved", "message": "DP-3 is not where profile home puts it" });
    d.notice(&core, &bus, &notice).await.unwrap();
    assert_eq!(*bus.shown.lock().unwrap(), vec!["warn: DP-3 is not where profile home puts it"]);
    let said = core.take();
    assert!(said[0].starts_with("report desktops.notice 40: DP-3 is not where profile home puts it"));
    assert!(said[0].contains(r#""code":"output_moved""#));
}
