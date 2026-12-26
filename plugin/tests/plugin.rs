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
    editing: Mutex<bool>,
}

impl Fake {
    fn new() -> Arc<Fake> {
        Arc::new(Fake {
            loaded: Mutex::new(true),
            active: Mutex::new(1),
            asked: Mutex::new(Vec::new()),
            answer: Mutex::new(r#"{"ok":true,"seq":9}"#.into()),
            editing: Mutex::new(false),
        })
    }

    fn status(&self) -> Value {
        let names = ["Main", "Web", "Code", "Chat", "Media"];
        json!({
            "api": 1, "seq": 7, "count": 5, "stride": 100, "max_slots": 4,
            "profile": { "name": "home", "kind": "exact", "forced": false },
            "desktops": names.iter().enumerate().map(|(i, n)| match i + 1 {
                3 => json!({ "index": 3, "name": n, "properties": { "layout": "master", "gaps_out": [0, 8, 0, 8], "wallpaper": "/home/u/code.jpg" }, "runtime": ["layout"], "scratchpads": [{ "name": "term", "windows": 1 }] }),
                index => json!({ "index": index, "name": n, "properties": { "wallpaper": "/home/u/default.jpg" }, "runtime": [] }),
            }).collect::<Vec<_>>(),
            "groups": [{ "name": "main", "active": *self.active.lock().unwrap(), "previous": 4, "slots": [0, 1] }],
            "slots": [
                { "slot": 0, "connector": "DP-4", "output": "home_1", "group": "main", "static": false, "binding": "slot", "lane": 0, "workspace": 1, "geometry": { "x": 0, "y": 0, "w": 2560, "h": 1440, "scale": 1.0, "transform": 0 }, "wallpaper": "/home/u/default.jpg", "scratchpad": { "desktop": 1, "name": "term" } },
                { "slot": 1, "connector": "DP-3", "output": "home_2", "group": "main", "static": false, "binding": "slot", "lane": 1, "workspace": 101, "geometry": { "x": 2560, "y": 0, "w": 2560, "h": 1440, "scale": 1.0, "transform": 0 }, "wallpaper": null, "scratchpad": null },
            ],
            "reserved": [],
            "lid": { "output": "embedded", "closed": true, "source": "device" },
            "scratchpads": [{ "name": "term", "exec": "kitty --class vdm-term" }, { "name": "notes", "exec": null }],
            "sticky": [{ "address": "0x20", "connector": "DP-4" }],
            "session": { "file": "/home/u/.local/state/hyprland-vdm/session.json", "saved_at": 1796323753000_u64, "pending": 2 },
        })
    }

    fn windows() -> Value {
        let slot = |desktop: u32, i: u32, n: usize| {
            let window = json!({
                "address": format!("0x{desktop}{i}"), "class": "kitty", "title": "shell", "x": 8.0, "y": 52.0,
                "w": 1268.0, "h": 1380.0, "floating": false, "fullscreen": "none", "pinned": false, "group": null, "focus": 0,
                "home": if desktop == 3 && i == 0 { json!("embedded") } else { Value::Null },
                "sticky": desktop == 2 && i == 0,
            });
            let connector = ["DP-4", "DP-3"][i as usize];
            json!({
                "slot": i, "connector": connector, "group": "main", "static": false,
                "workspace": i * 100 + desktop, "active": desktop == 1,
                "output": { "w": 2560, "h": 1440, "scale": 1.0, "reserved": { "top": 44.0, "right": 0.0, "bottom": 0.0, "left": 0.0 } },
                "windows": vec![window; n],
            })
        };
        json!({ "api": 1, "seq": 7, "desktops": [
            { "index": 1, "name": "Main", "slots": [slot(1, 0, 0), slot(1, 1, 0)] },
            { "index": 2, "name": "Web", "slots": [slot(2, 0, 1), slot(2, 1, 0)] },
            { "index": 3, "name": "Code", "slots": [slot(3, 0, 1), slot(3, 1, 1)], "scratchpads": [{ "name": "term", "open": "DP-4", "windows": [{
                "address": "0x3f", "class": "vdm-term", "title": "~", "x": 384.0, "y": 292.0, "w": 1152.0, "h": 540.0,
                "floating": true, "fullscreen": "none", "pinned": false, "group": null, "focus": 1, "home": null, "sticky": false,
            }] }] },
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
            "j/vdprofile" => json!({
                "profiles": [{ "name": "home", "applicable": true }, { "name": "work", "applicable": false }],
                "editing": *self.editing.lock().unwrap(),
            })
            .to_string(),
            "j/vdprofile capture home" => json!({
                "lines": ["-- replaces profile \"home\"", "vdm.profile(\"home\", { outputs = {", "    { output = \"home_2\", position = \"0x0\" },", "    { output = \"home_1\", position = \"2560x0\" },", "} })"],
                "warnings": [],
            })
            .to_string(),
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

fn asked(r#type: &str, payload: &str) -> Event {
    let Event::Question(mut q) = question(r#type) else { unreachable!() };
    q.payload = payload.as_bytes().to_vec();
    Event::Question(q)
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
    assert_eq!(s["groups"][0]["previous"], 4);
    assert_eq!(s["lid"], json!({ "output": "embedded", "closed": true, "source": "device" }));
    assert_eq!(s["session"], json!({ "file": "/home/u/.local/state/hyprland-vdm/session.json", "pending": 2 }), "not when it was written");
    assert_eq!(s["editing"], false);
}

#[tokio::test]
async fn the_status_has_each_desktops_properties_and_each_slots_wallpaper() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    d.refresh(&core).await.0.unwrap();
    let s = status(&core, &d).await;
    assert_eq!(s["desktops"][2]["properties"], json!({ "layout": "master", "gaps_out": [0, 8, 0, 8], "wallpaper": "/home/u/code.jpg" }));
    assert_eq!(s["desktops"][2]["runtime"], json!(["layout"]));
    assert_eq!(s["desktops"][0]["runtime"], json!([]));
    assert_eq!((s["slots"][0]["wallpaper"].clone(), s["slots"][1]["wallpaper"].clone()), (json!("/home/u/default.jpg"), Value::Null));

    let mut v08 = fake.status();
    for desktop in v08["desktops"].as_array_mut().unwrap() {
        let desktop = desktop.as_object_mut().unwrap();
        desktop.remove("properties");
        desktop.remove("runtime");
    }
    for slot in v08["slots"].as_array_mut().unwrap() {
        slot.as_object_mut().unwrap().remove("wallpaper");
    }
    let b = body(&v08, &json!({}), &Value::Null);
    assert_eq!((b["desktops"][2]["properties"].clone(), b["desktops"][2]["runtime"].clone()), (json!({}), json!([])), "before hyprland-vdm 0.9");
    assert_eq!(b["slots"][0]["wallpaper"], Value::Null, "before hyprland-vdm 0.9");
}

#[tokio::test]
async fn properties_become_vdctl_desktop_requests() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    for (cmd, payload, request, line) in [
        (PROPERTIES_SET, r#"{"desktop":3,"properties":{"layout":"scrolling"}}"#, r#"j/vdctl {"desktop":3,"op":"desktop","set":{"layout":"scrolling"}}"#, "desktop 3 has layout until the next reload"),
        (PROPERTIES_SET, r#"{"properties":{"gaps_out":"0 8","no_rounding":true}}"#, r#"j/vdctl {"desktop":"current","op":"desktop","set":{"gaps_out":"0 8","no_rounding":true}}"#, "the current desktop has gaps_out, no_rounding until the next reload"),
        (PROPERTIES_SET, r#"{"desktop":"current","properties":{"layout_opts":{"orientation":"left"}}}"#, r#"j/vdctl {"desktop":"current","op":"desktop","set":{"layout_opts":{"orientation":"left"}}}"#, "the current desktop has layout_opts until the next reload"),
        (PROPERTIES_RESET, "{}", r#"j/vdctl {"desktop":"current","op":"desktop","reset":[]}"#, "the current desktop is back to its configured properties"),
        (PROPERTIES_RESET, r#"{"desktop":2,"fields":["layout","wallpaper"]}"#, r#"j/vdctl {"desktop":2,"op":"desktop","reset":["layout","wallpaper"]}"#, "desktop 2 is back to its configured layout, wallpaper"),
    ] {
        handle(&core, &command(cmd, payload), &d).await.unwrap();
        assert_eq!(fake.asked.lock().unwrap().pop().unwrap(), request);
        assert_eq!(core.take(), vec![format!("ack Done: {line}")]);
    }

    *fake.answer.lock().unwrap() = r#"{"error":"desktop: unknown field 'colour'","code":"bad_argument"}"#.into();
    handle(&core, &command(PROPERTIES_SET, r#"{"properties":{"colour":"red"}}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: invalid: desktop: unknown field 'colour'"], "the names and values are hyprland-vdm's to check");
    *fake.answer.lock().unwrap() = r#"{"error":"unknown operation 'desktop'","code":"bad_argument"}"#.into();
    handle(&core, &command(PROPERTIES_RESET, "{}"), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: invalid: unknown operation 'desktop'"], "hyprland-vdm before 0.9");

    let asked = fake.asked.lock().unwrap().len();
    for (cmd, payload) in [
        (PROPERTIES_SET, "{}"),
        (PROPERTIES_SET, r#"{"properties":{}}"#),
        (PROPERTIES_SET, r#"{"properties":"layout=master"}"#),
        (PROPERTIES_SET, r#"{"desktop":0,"properties":{"layout":"master"}}"#),
        (PROPERTIES_SET, r#"{"desktop":"next","properties":{"layout":"master"}}"#),
        (PROPERTIES_SET, r#"{"properties":{"layout":"master"},"follow":true}"#),
        (PROPERTIES_RESET, r#"{"fields":"layout"}"#),
        (PROPERTIES_RESET, r#"{"fields":[" "]}"#),
        (PROPERTIES_RESET, r#"{"desktop":-1}"#),
    ] {
        handle(&core, &command(cmd, payload), &d).await.unwrap();
        assert!(core.take()[0].starts_with("ack Failed: invalid: "), "{cmd} {payload}");
    }
    assert_eq!(fake.asked.lock().unwrap().len(), asked, "nothing invalid reaches Hyprland");
}

#[tokio::test]
async fn editing_the_layout_shows_in_the_status() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    d.refresh(&core).await.0.unwrap();
    d.activated(&core, STATUS).await.unwrap();
    core.take();
    *fake.editing.lock().unwrap() = true;
    d.refresh(&core).await.0.unwrap();
    let said = core.take();
    assert_eq!(said.len(), 1, "{said:?}");
    let s = json_of(&said[0], 2);
    assert_eq!((s["sequence"].as_u64(), s["editing"].as_bool()), (Some(2), Some(true)));
    assert_eq!(body(&fake.status(), &json!({}), &Value::Null)["editing"], false, "before hyprland-vdm 0.8");
}

#[tokio::test]
async fn capture_answers_the_text_to_paste() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    handle(&core, &asked(CAPTURE, r#"{"name":"home"}"#), &d).await.unwrap();
    assert_eq!(fake.asked.lock().unwrap().pop().unwrap(), "j/vdprofile capture home");
    let a = json_of(&core.take()[0], 1);
    assert_eq!(a["schema"], 1);
    assert_eq!(a["name"], "home");
    assert_eq!(a["lines"].as_array().unwrap().len(), 5);
    assert_eq!(a["warnings"], json!([]));
    assert!(a["text"].as_str().unwrap().starts_with("-- replaces profile \"home\"\nvdm.profile(\"home\""));
    assert!(a["text"].as_str().unwrap().ends_with("} })\n"));

    *fake.answer.lock().unwrap() = r#"{"error":"unknown argument 'capture' (identify?)","code":"bad_argument"}"#.into();
    handle(&core, &asked(CAPTURE, r#"{"name":"desk"}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["fail invalid: unknown argument 'capture' (identify?)"], "hyprland-vdm before 0.8");

    let n = fake.asked.lock().unwrap().len();
    for payload in ["{}", r#"{"name":" "}"#, r#"{"name":"a\nb"}"#, r#"{"name":"a","as":"b"}"#] {
        handle(&core, &asked(CAPTURE, payload), &d).await.unwrap();
        assert!(core.take()[0].starts_with("fail invalid: "), "{payload}");
    }
    assert_eq!(fake.asked.lock().unwrap().len(), n, "nothing invalid reaches Hyprland");

    d.attach(None);
    handle(&core, &asked(CAPTURE, r#"{"name":"home"}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["fail unavailable: Hyprland is not running"]);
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
        (SWITCH, r#"{"desktop":"last"}"#, r#"j/vdctl {"desktop":"last","op":"switch"}"#, "switched to the previous desktop"),
        (SWITCH, r#"{"desktop":2,"output":"DP-3"}"#, r#"j/vdctl {"desktop":2,"op":"switch","output":"DP-3"}"#, "switched to desktop 2 (the group of DP-3)"),
        (RENAME, r#"{"desktop":2,"name":"Mail"}"#, r#"j/vdctl {"desktop":2,"name":"Mail","op":"rename"}"#, "desktop 2 is Mail"),
        (WINDOW_MOVE, r#"{"desktop":4,"follow":true}"#, r#"j/vdctl {"desktop":4,"follow":true,"op":"move"}"#, "the focused window is on desktop 4"),
        (WINDOW_MOVE, r#"{"desktop":2,"window":"0x5a","slot":1}"#, r#"j/vdctl {"desktop":2,"follow":false,"op":"move","slot":1,"window":"0x5a"}"#, "window 0x5a is on desktop 2, slot 1"),
        (WINDOW_MOVE, r#"{"desktop":3,"window":"0x5a","output":"DP-3","x":100,"y":80.5}"#, r#"j/vdctl {"desktop":3,"follow":false,"op":"move","output":"DP-3","window":"0x5a","x":100.0,"y":80.5}"#, "window 0x5a is on desktop 3, on DP-3"),
        (WINDOW_FOCUS, r#"{"window":"0x5a"}"#, r#"j/vdctl {"op":"focus","window":"0x5a"}"#, "window 0x5a has the focus"),
        (PROFILE_SET, r#"{"profile":"auto"}"#, r#"j/vdctl {"name":"auto","op":"profile"}"#, "the profile is chosen automatically"),
        (CREATE, "{}", r#"j/vdctl {"op":"create"}"#, "a desktop was added"),
        (CREATE, r#"{"name":"Notes"}"#, r#"j/vdctl {"name":"Notes","op":"create"}"#, "a desktop was added"),
        (DESTROY, "", r#"j/vdctl {"desktop":"current","op":"destroy"}"#, "the current desktop was removed"),
        (DESTROY, r#"{"desktop":"current"}"#, r#"j/vdctl {"desktop":"current","op":"destroy"}"#, "the current desktop was removed"),
        (DESTROY, r#"{"desktop":4}"#, r#"j/vdctl {"desktop":4,"op":"destroy"}"#, "desktop 4 was removed"),
        (SESSION, r#"{"action":"save"}"#, r#"j/vdctl {"action":"save","op":"session"}"#, "the session was written"),
        (SESSION, r#"{"action":"forget"}"#, r#"j/vdctl {"action":"forget","op":"session"}"#, "the places waiting for a window were forgotten"),
        (LAYOUT, r#"{"action":"edit"}"#, r#"j/vdctl {"action":"edit","op":"layout"}"#, "the displays are arranged by hand"),
        (LAYOUT, r#"{"action":"cancel"}"#, r#"j/vdctl {"action":"cancel","op":"layout"}"#, "the displays are back to the profile"),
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
    for (cmd, payload) in [(CREATE, r#"{"name":" "}"#), (CREATE, r#"{"name":3}"#), (DESTROY, r#"{"desktop":0}"#), (DESTROY, r#"{"desktop":"last"}"#), (DESTROY, r#"{"desktop":2,"follow":true}"#), (SESSION, r#"{"action":"drop"}"#), (SESSION, "{}"), (LAYOUT, r#"{"action":"capture"}"#), (LAYOUT, "{}")] {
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
    for payload in [r#"{"desktop":0}"#, r#"{"desktop":"first"}"#, r#"{"desktop":1,"group":"a","output":"b"}"#, r#"{"desktop":1,"colour":2}"#, "not json"] {
        handle(&core, &command(SWITCH, payload), &d).await.unwrap();
        assert!(core.take()[0].starts_with("ack Failed: invalid: "), "{payload}");
    }
    for (cmd, payload) in [
        (WINDOW_MOVE, r#"{"desktop":2,"slot":0,"output":"DP-3"}"#),
        (WINDOW_MOVE, r#"{"desktop":2,"x":10}"#),
        (WINDOW_MOVE, r#"{"desktop":0}"#),
        (WINDOW_FOCUS, r#"{"window":" "}"#),
        (WINDOW_FOCUS, "{}"),
    ] {
        handle(&core, &command(cmd, payload), &d).await.unwrap();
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

#[tokio::test]
async fn the_windows_have_their_desktops_slots_and_geometry() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    d.refresh(&core).await.0.unwrap();
    handle(&core, &question(WINDOWS), &d).await.unwrap();
    let w = json_of(&core.take()[0], 1);
    assert_eq!((w["schema"].as_u64(), w["sequence"].as_u64(), w["available"].as_bool()), (Some(1), Some(1), Some(true)));
    let shown: Vec<bool> = w["desktops"].as_array().unwrap().iter().map(|d| d["active"].as_bool().unwrap()).collect();
    assert_eq!(shown, vec![true, false, false], "the desktop group main shows");
    let s = &w["desktops"][2]["slots"][1];
    assert_eq!((s["slot"].as_u64(), s["connector"].as_str(), s["output"].as_str()), (Some(1), Some("DP-3"), Some("home_2")));
    assert_eq!(s["workspace"], 103);
    assert_eq!(s["geometry"], json!({ "x": 2560, "y": 0, "w": 2560, "h": 1440, "scale": 1.0 }), "place from vdstatus, size from vdwindows");
    assert_eq!(s["reserved"]["top"], 44.0);
    assert_eq!(s["windows"][0]["address"], "0x31");
    assert_eq!(s["windows"][0]["w"], 1268.0);
    assert!(s["windows"][0].get("group").is_none(), "only what a miniature needs");
    assert_eq!(s["windows"][0]["home"], Value::Null);
    assert_eq!(w["desktops"][2]["slots"][0]["windows"][0]["home"], "embedded");
}

#[tokio::test]
async fn the_windows_stream_flows_on_its_own() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    d.refresh(&core).await.0.unwrap();
    d.activated(&core, WINDOWS).await.unwrap();
    let said = core.take();
    assert!(said[0].starts_with("emit desktops.windows "), "{said:?}");

    *fake.active.lock().unwrap() = 3;
    d.refresh(&core).await.0.unwrap();
    let said = core.take();
    assert_eq!(said.len(), 1, "the status does not flow: {said:?}");
    let w = json_of(&said[0], 2);
    assert_eq!(w["sequence"], 2);
    assert_eq!(w["desktops"][2]["active"], true);

    d.stopped(WINDOWS);
    *fake.loaded.lock().unwrap() = false;
    d.refresh(&core).await.0.unwrap();
    assert!(core.take().is_empty());
    handle(&core, &question(WINDOWS), &d).await.unwrap();
    let w = json_of(&core.take()[0], 1);
    assert_eq!((w["available"].as_bool(), w["reason"].as_str()), (Some(false), Some("hyprland-vdm is not loaded in Hyprland")));
    assert_eq!(w["desktops"], json!([]));
}

#[tokio::test]
async fn the_status_has_the_scratchpads_and_the_sticky_windows() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    d.refresh(&core).await.0.unwrap();
    let s = status(&core, &d).await;
    assert_eq!(s["scratchpads"], json!([{ "name": "term", "exec": "kitty --class vdm-term" }, { "name": "notes", "exec": null }]));
    assert_eq!(s["desktops"][2]["scratchpads"], json!([{ "name": "term", "windows": 1 }]));
    assert_eq!(s["desktops"][0]["scratchpads"], json!([]));
    assert_eq!((s["slots"][0]["scratchpad"].clone(), s["slots"][1]["scratchpad"].clone()), (json!({ "desktop": 1, "name": "term" }), Value::Null));
    assert_eq!(s["sticky"], json!([{ "address": "0x20", "connector": "DP-4" }]));

    let mut v09 = fake.status();
    let o = v09.as_object_mut().unwrap();
    o.remove("scratchpads");
    o.remove("sticky");
    for desktop in v09["desktops"].as_array_mut().unwrap() {
        desktop.as_object_mut().unwrap().remove("scratchpads");
    }
    for slot in v09["slots"].as_array_mut().unwrap() {
        slot.as_object_mut().unwrap().remove("scratchpad");
    }
    let b = body(&v09, &json!({}), &Value::Null);
    assert_eq!((b["scratchpads"].clone(), b["sticky"].clone()), (json!([]), json!([])), "before hyprland-vdm 0.10");
    assert_eq!((b["desktops"][2]["scratchpads"].clone(), b["slots"][0]["scratchpad"].clone()), (json!([]), Value::Null));
}

#[tokio::test]
async fn the_windows_have_their_scratchpads_and_say_which_are_sticky() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    d.refresh(&core).await.0.unwrap();
    handle(&core, &question(WINDOWS), &d).await.unwrap();
    let w = json_of(&core.take()[0], 1);
    assert_eq!(w["desktops"][1]["slots"][0]["windows"][0]["sticky"], true);
    assert_eq!(w["desktops"][2]["slots"][0]["windows"][0]["sticky"], false);
    assert_eq!(w["desktops"][0]["scratchpads"], json!([]));
    let p = &w["desktops"][2]["scratchpads"][0];
    assert_eq!((p["name"].as_str(), p["open"].as_str()), (Some("term"), Some("DP-4")));
    assert_eq!(p["windows"][0]["address"], "0x3f");
    assert_eq!(p["windows"][0]["floating"], true);
    assert!(p["windows"][0].get("group").is_none(), "only what a miniature needs");

    let mut v09 = Fake::windows();
    for desktop in v09["desktops"].as_array_mut().unwrap() {
        desktop.as_object_mut().unwrap().remove("scratchpads");
        for slot in desktop["slots"].as_array_mut().unwrap() {
            for window in slot["windows"].as_array_mut().unwrap() {
                window.as_object_mut().unwrap().remove("sticky");
            }
        }
    }
    let b = windows_body(&fake.status(), &v09);
    assert_eq!(b["desktops"][2]["scratchpads"], json!([]), "before hyprland-vdm 0.10");
    assert_eq!(b["desktops"][1]["slots"][0]["windows"][0]["sticky"], false, "before hyprland-vdm 0.11");
}

#[tokio::test]
async fn scratchpads_and_sticky_windows_become_vdctl_requests() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    for (cmd, payload, request, line) in [
        (SCRATCHPAD, r#"{"action":"toggle","name":"term"}"#, r#"j/vdctl {"action":"toggle","name":"term","op":"scratchpad"}"#, "the scratchpad term was summoned or dismissed"),
        (SCRATCHPAD, r#"{"action":"move","name":"term"}"#, r#"j/vdctl {"action":"move","name":"term","op":"scratchpad"}"#, "the focused window was moved into or out of the scratchpad term"),
        (SCRATCHPAD, r#"{"action":"move","name":"notes","window":"0x21"}"#, r#"j/vdctl {"action":"move","name":"notes","op":"scratchpad","window":"0x21"}"#, "window 0x21 was moved into or out of the scratchpad notes"),
        (STICKY, r#"{"action":"toggle"}"#, r#"j/vdctl {"action":"toggle","op":"sticky"}"#, "the focused window was made sticky or ordinary"),
        (STICKY, r#"{"action":"on","window":"0x21"}"#, r#"j/vdctl {"action":"on","op":"sticky","window":"0x21"}"#, "window 0x21 is on every desktop of its output"),
        (STICKY, r#"{"action":"off","window":"0x21"}"#, r#"j/vdctl {"action":"off","op":"sticky","window":"0x21"}"#, "window 0x21 stays on its desktop"),
    ] {
        handle(&core, &command(cmd, payload), &d).await.unwrap();
        assert_eq!(fake.asked.lock().unwrap().pop().unwrap(), request);
        assert_eq!(core.take(), vec![format!("ack Done: {line}")]);
    }

    *fake.answer.lock().unwrap() = r#"{"error":"scratchpad 'mail' is not declared","code":"not_found"}"#.into();
    handle(&core, &command(SCRATCHPAD, r#"{"action":"toggle","name":"mail"}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: not_found: scratchpad 'mail' is not declared"]);
    *fake.answer.lock().unwrap() = r#"{"error":"0x21 is on a special workspace: it cannot be sticky","code":"not_applicable"}"#.into();
    handle(&core, &command(STICKY, r#"{"action":"on","window":"0x21"}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: not_applicable: 0x21 is on a special workspace: it cannot be sticky"]);
    *fake.answer.lock().unwrap() = r#"{"error":"unknown operation 'sticky'","code":"bad_argument"}"#.into();
    handle(&core, &command(STICKY, r#"{"action":"toggle"}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: invalid: unknown operation 'sticky'"], "hyprland-vdm before 0.11");

    let asked = fake.asked.lock().unwrap().len();
    for (cmd, payload) in [
        (SCRATCHPAD, "{}"),
        (SCRATCHPAD, r#"{"action":"toggle"}"#),
        (SCRATCHPAD, r#"{"action":"toggle","name":" "}"#),
        (SCRATCHPAD, r#"{"action":"open","name":"term"}"#),
        (SCRATCHPAD, r#"{"action":"toggle","name":"term","window":"0x21"}"#),
        (SCRATCHPAD, r#"{"action":"move","name":"term","window":""}"#),
        (SCRATCHPAD, r#"{"action":"toggle","name":"term","desktop":2}"#),
        (STICKY, "{}"),
        (STICKY, r#"{"action":"pin"}"#),
        (STICKY, r#"{"action":"on","window":" "}"#),
        (STICKY, r#"{"action":"on","window":33}"#),
    ] {
        handle(&core, &command(cmd, payload), &d).await.unwrap();
        assert!(core.take()[0].starts_with("ack Failed: invalid: "), "{cmd} {payload}");
    }
    assert_eq!(fake.asked.lock().unwrap().len(), asked, "nothing invalid reaches Hyprland");
}

#[tokio::test]
async fn the_lid_becomes_a_vdctl_request() {
    let (fake, core) = (Fake::new(), Core::default());
    let d = Desktops::new();
    d.attach(Some(fake.clone()));
    for (payload, request, line) in [
        (r#"{"state":"closed"}"#, r#"j/vdctl {"op":"lid","state":"closed"}"#, "the lid counts as closed"),
        (r#"{"state":"open"}"#, r#"j/vdctl {"op":"lid","state":"open"}"#, "the lid counts as open"),
        (r#"{"state":"auto"}"#, r#"j/vdctl {"op":"lid","state":"auto"}"#, "the lid follows its switch again"),
    ] {
        handle(&core, &command(LID, payload), &d).await.unwrap();
        assert_eq!(fake.asked.lock().unwrap().pop().unwrap(), request);
        assert_eq!(core.take(), vec![format!("ack Done: {line}")]);
    }

    *fake.answer.lock().unwrap() = r#"{"error":"no output is declared with lid = true","code":"not_applicable"}"#.into();
    handle(&core, &command(LID, r#"{"state":"closed"}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: not_applicable: no output is declared with lid = true"]);
    *fake.answer.lock().unwrap() = r#"{"error":"unknown operation 'lid'","code":"bad_argument"}"#.into();
    handle(&core, &command(LID, r#"{"state":"closed"}"#), &d).await.unwrap();
    assert_eq!(core.take(), vec!["ack Failed: invalid: unknown operation 'lid'"], "hyprland-vdm before 0.6");

    let asked = fake.asked.lock().unwrap().len();
    for payload in ["{}", r#"{"state":"shut"}"#, r#"{"state":true}"#, r#"{"state":"auto","output":"embedded"}"#] {
        handle(&core, &command(LID, payload), &d).await.unwrap();
        assert!(core.take()[0].starts_with("ack Failed: invalid: "), "{payload}");
    }
    assert_eq!(fake.asked.lock().unwrap().len(), asked, "nothing invalid reaches Hyprland");
}
