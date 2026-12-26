//! The Plugin: hyprland-vdm's desktops as a question, a stream, commands and an occurrence.
//!
//! - **`desktops.status` is a question and a stream of the same record**, with a sequence: the desktops
//!   with their names and how many windows each holds, the groups with their active desktop and the one
//!   shown before, the slots, the monitor profile, the profiles that can be forced, the laptop's lid and the
//!   session (how many reopened windows still wait for their place), and whether the displays are being
//!   arranged by hand; each desktop's properties (layout, gaps, decorations, wallpaper) and the wallpaper
//!   each slot shows; the scratchpads declared, those of each desktop that hold windows and the one open
//!   on each slot, and the sticky windows. A client that subscribes and then asks holds
//!   the present state, and drops what the stream brings at or below the sequence it was answered with.
//!   The record is read again whenever hyprland-vdm says something changed, and counted only when it did.
//! - **`desktops.windows` is a question and a stream too**, with a sequence of its own: every desktop with
//!   the slots it spans, each slot with its output's place and size and the windows on its workspace, at
//!   their geometry and the display each goes back to. What an overview needs to draw the desktops as miniatures; the pictures of the windows
//!   are not in it (a shell captures them itself, by the windows' addresses).
//! - **`desktops.capture` is a question that takes a profile's name**: hyprland-vdm's text for the displays
//!   as they are, to paste into the configuration, with its warnings. It is read when asked, never kept.
//! - **Where Hyprland or hyprland-vdm is not there, the record says so** (`available: false` and a
//!   `reason`), rather than the question failing: a bar shows nothing and waits.
//! - **The commands are hyprland-vdm's own** (`vdctl` in its JSON form): switching, renaming, moving a
//!   window (to a desktop, a slot, a position), focusing a window, forcing a profile, creating and
//!   destroying a desktop, writing the session or forgetting its places, arranging the displays by hand
//!   and ending it, setting a desktop's properties until the next reload and dropping them, summoning a
//!   scratchpad or moving a window into it, making a window sticky, and overriding the lid. hyprland-vdm's
//!   error codes come
//!   back as the command's failure.
//! - **A notice of hyprland-vdm** (`notify_via = "events"`) becomes a desktop notification and the
//!   occurrence `desktops.notice`, its facts as JSON in its detail.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use yoke_sdk::plugin::{Capability, Command, Declaration, Event, Object, Outcome, Question, Severity, Stream, Unit};

use crate::hypr::Hyprland;
use crate::notify::Notifier;

pub const PLUGIN: &str = "io.github.davboot01.hyprland-vdm";
/// The format every answer, sample and detail states as `schema`.
pub const SCHEMA: u32 = 1;
/// The version of hyprland-vdm's interface this Plugin speaks.
pub const API: u64 = 1;

pub const STATUS: &str = "desktops.status";
pub const WINDOWS: &str = "desktops.windows";
pub const CAPTURE: &str = "desktops.capture";
pub const QUERIES: [&str; 3] = [STATUS, WINDOWS, CAPTURE];

pub const SWITCH: &str = "desktops.switch";
pub const RENAME: &str = "desktops.rename";
pub const WINDOW_MOVE: &str = "desktops.window.move";
pub const WINDOW_FOCUS: &str = "desktops.window.focus";
pub const PROFILE_SET: &str = "desktops.profile.set";
pub const CREATE: &str = "desktops.create";
pub const DESTROY: &str = "desktops.destroy";
pub const SESSION: &str = "desktops.session";
pub const LAYOUT: &str = "desktops.layout";
pub const PROPERTIES_SET: &str = "desktops.properties.set";
pub const PROPERTIES_RESET: &str = "desktops.properties.reset";
pub const SCRATCHPAD: &str = "desktops.scratchpad";
pub const STICKY: &str = "desktops.sticky";
pub const LID: &str = "desktops.lid";
pub const COMMANDS: [&str; 14] = [
    SWITCH, RENAME, WINDOW_MOVE, WINDOW_FOCUS, PROFILE_SET, CREATE, DESTROY, SESSION, LAYOUT, PROPERTIES_SET, PROPERTIES_RESET,
    SCRATCHPAD, STICKY, LID,
];

pub const STREAMS: [&str; 2] = [STATUS, WINDOWS];

pub const NOTICE: &str = "desktops.notice";
pub const OCCURRENCES: [&str; 1] = [NOTICE];

/// The longest a command waits before it is failed.
pub const COMMAND_WAIT: Duration = Duration::from_secs(10);

pub fn declaration() -> Declaration {
    let answer = |q: &&str| Capability { name: format!("query.{q}.answer"), governs: Object::Query(q.to_string()) };
    let accept = |c: &&str| Capability { name: format!("command.{c}.accept"), governs: Object::Command(c.to_string()) };
    let publish = |s: &&str| Capability { name: format!("stream.{s}.publish"), governs: Object::Stream(s.to_string()) };
    let report = |o: &&str| Capability { name: format!("event.{o}.report"), governs: Object::Occurrence(o.to_string()) };
    Declaration {
        id: PLUGIN.into(),
        queries: QUERIES.iter().map(|q| q.to_string()).collect(),
        commands: COMMANDS.iter().map(|c| c.to_string()).collect(),
        streams: vec![
            // A desktop change is not one a bar may miss.
            Stream { id: STATUS.into(), tolerates_loss: false, tolerates_reorder: false, max_frame: 0 },
            // Nor is a window that went elsewhere, for an overview that is open.
            Stream { id: WINDOWS.into(), tolerates_loss: false, tolerates_reorder: false, max_frame: 0 },
        ],
        occurrences: OCCURRENCES.iter().map(|o| o.to_string()).collect(),
        capabilities: QUERIES
            .iter()
            .map(answer)
            .chain(COMMANDS.iter().map(accept))
            .chain(STREAMS.iter().map(publish))
            .chain(OCCURRENCES.iter().map(report))
            .collect(),
        ..Default::default()
    }
}

#[derive(Debug, PartialEq)]
pub enum Error {
    Invalid(String),
    /// Hyprland, or hyprland-vdm in it, is not there.
    Unavailable(String),
    /// hyprland-vdm refused the command: its code and message.
    Refused { code: String, message: String },
}

pub fn code(e: &Error) -> &'static str {
    match e {
        Error::Invalid(_) => "invalid",
        Error::Unavailable(_) => "unavailable",
        Error::Refused { code, .. } => match code.as_str() {
            "bad_argument" => "invalid",
            "not_found" => "not_found",
            "not_applicable" => "not_applicable",
            "not_ready" => "unavailable",
            _ => "backend",
        },
    }
}

pub fn message(e: &Error) -> String {
    match e {
        Error::Invalid(m) | Error::Unavailable(m) => m.clone(),
        Error::Refused { message, .. } => message.clone(),
    }
}

fn input<T: DeserializeOwned>(what: &str, payload: &[u8]) -> Result<T, Error> {
    let payload = if payload.iter().all(u8::is_ascii_whitespace) { b"{}".as_slice() } else { payload };
    serde_json::from_slice(payload).map_err(|e| {
        let kind = match e.classify() {
            serde_json::error::Category::Data => "a field is missing, unknown or of the wrong type",
            _ => "it is not JSON",
        };
        Error::Invalid(format!("the payload is not what {what} takes: {kind}, at line {} column {}", e.line(), e.column()))
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NoInput {}

/// `desktops.switch`: a desktop, `"next"`, `"prev"` or `"last"` (the desktop shown before, from
/// hyprland-vdm 0.6); the group, or the group of an output; neither is group `main`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwitchInput {
    pub desktop: Value,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameInput {
    pub desktop: u32,
    pub name: String,
}

/// `desktops.window.move`: the focused window, or the one at `window`, onto a desktop; onto a slot, or the
/// slot of an output, or else the slot it is on; a floating window at `x`, `y`, relative to the output.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveInput {
    pub desktop: u32,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub slot: Option<u32>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub follow: bool,
}

/// `desktops.window.focus`: a window, by address; its group switches to its desktop.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FocusInput {
    pub window: String,
}

/// `desktops.profile.set`: a profile's name, or `"auto"`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileInput {
    pub profile: String,
}

/// `desktops.create`: a desktop at the end, optionally named.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CreateInput {
    pub name: Option<String>,
}

/// `desktops.destroy`: a desktop by number, or `"current"`, the active desktop of the focused output's
/// group, which is also what an empty payload means.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DestroyInput {
    pub desktop: Option<Value>,
}

/// `desktops.session`: `"save"` writes the session now, `"forget"` drops the places still waiting for a
/// window (hyprland-vdm 0.7).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionInput {
    pub action: String,
}

/// `desktops.layout`: `"edit"` suspends hyprland-vdm's handling of the displays while they are arranged
/// by hand, `"cancel"` ends it and puts them back to the profile (hyprland-vdm 0.8).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutInput {
    pub action: String,
}

/// `desktops.properties.set`: a desktop by number, or `"current"` (also what its absence means), and the
/// properties to set on it until the next reload, as `vdm.desktop` takes them (hyprland-vdm 0.9). Their
/// names and values are hyprland-vdm's to check.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropertiesSetInput {
    #[serde(default)]
    pub desktop: Option<Value>,
    pub properties: serde_json::Map<String, Value>,
}

/// `desktops.properties.reset`: a desktop as above, and the fields set at runtime to drop; all of them
/// where none is named (hyprland-vdm 0.9).
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PropertiesResetInput {
    pub desktop: Option<Value>,
    pub fields: Vec<String>,
}

/// `desktops.scratchpad`: `"toggle"` summons the current desktop's scratchpad `name` on the focused
/// output, or dismisses it; `"move"` puts a window (the focused one where none is given) into it, or takes
/// one already in it back to the current desktop (hyprland-vdm 0.10).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScratchpadInput {
    pub action: String,
    pub name: String,
    #[serde(default)]
    pub window: Option<String>,
}

/// `desktops.sticky`: `"on"`, `"off"` or `"toggle"`, for a window by address, or the focused one where
/// none is given: a sticky window is on every desktop of its output (hyprland-vdm 0.11).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StickyInput {
    pub action: String,
    #[serde(default)]
    pub window: Option<String>,
}

/// `desktops.lid`: `"closed"` or `"open"` overrides the lid state hyprland-vdm uses, `"auto"` follows
/// the lid switch again (hyprland-vdm 0.6).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LidInput {
    pub state: String,
}

/// A desktop by number from 1, or `"current"`, which is also what none means: what hyprland-vdm is sent,
/// and how the acknowledgement names it.
fn which(desktop: Option<Value>) -> Result<(Value, String), Error> {
    match desktop {
        None => Ok((json!("current"), "the current desktop".into())),
        Some(Value::String(s)) if s == "current" => Ok((json!(s), "the current desktop".into())),
        Some(Value::Number(n)) if n.as_u64().is_some_and(|n| n >= 1) => Ok((Value::Number(n.clone()), format!("desktop {n}"))),
        _ => Err(Error::Invalid("desktop is a number from 1 or \"current\"".into())),
    }
}

/// `desktops.capture`: the name of the profile to print for the displays as they are (hyprland-vdm 0.8).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureInput {
    pub name: String,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// The record's body where there is nothing to read.
pub fn unavailable(reason: &str) -> Value {
    json!({
        "available": false, "reason": reason, "api": null, "count": 0, "min": 0, "max": 0, "dynamic": null,
        "active": null,
        "desktops": [], "groups": [], "slots": [], "profile": null, "profiles": [], "lid": null,
        "session": null, "editing": false,
    })
}

/// The record's body from hyprland-vdm's answers to `vdstatus`, `vdwindows` and `vdprofile`: what is
/// compared to decide whether something changed. `active` is the desktop of group `main`, or of the
/// first group, which is what a single indicator shows. `min`, `max` and `dynamic` come with hyprland-vdm
/// 0.5; before, the number of desktops is fixed and both bounds are `count`. A group's `previous` and the
/// `lid` come with 0.6; before, they are `null`. The `session` (`file` and the places still `pending`)
/// comes with 0.7; it is `null` before, and where sessions are off. When it was written is left out: it
/// changes every second something changes, and would count a change of its own each time. `editing`
/// (the displays arranged by hand, from `vdprofile`) comes with 0.8; it is `false` before. A desktop's
/// `properties` and the fields of them set at runtime (`runtime`), and the `wallpaper` of the desktop a
/// slot shows, come with 0.9; before, they are `{}`, `[]` and `null`. The scratchpads declared
/// (`scratchpads`: `name`, `exec`), those of a desktop that hold windows (`scratchpads`: `name`, `windows`,
/// how many) and the one open on a slot (`scratchpad`: `desktop`, `name`) come with 0.10; before, they are
/// `[]`, `[]` and `null`. The sticky windows (`sticky`: `address`, and the `connector` it follows) come
/// with 0.11; before, they are `[]`.
pub fn body(status: &Value, windows: &Value, profile: &Value) -> Value {
    let empty = Vec::new();
    let list = |v: &Value| v.as_array().unwrap_or(&empty).clone();
    let mut held: HashMap<i64, usize> = HashMap::new();
    for d in list(&windows["desktops"]) {
        let n = list(&d["slots"]).iter().map(|s| list(&s["windows"]).len()).sum();
        held.insert(d["index"].as_i64().unwrap_or(0), n);
    }
    let desktops: Vec<Value> = list(&status["desktops"])
        .iter()
        .map(|d| {
            let index = d["index"].as_i64().unwrap_or(0);
            json!({
                "index": index, "name": d["name"], "windows": held.get(&index).copied().unwrap_or(0),
                "properties": if d["properties"].is_object() { d["properties"].clone() } else { json!({}) },
                "runtime": list(&d["runtime"]),
                "scratchpads": list(&d["scratchpads"]),
            })
        })
        .collect();
    let groups: Vec<Value> = list(&status["groups"])
        .iter()
        .map(|g| json!({ "name": g["name"], "active": g["active"], "previous": g["previous"], "slots": g["slots"] }))
        .collect();
    let active = groups
        .iter()
        .find(|g| g["name"] == "main")
        .or_else(|| groups.first())
        .map(|g| g["active"].clone())
        .unwrap_or(Value::Null);
    let slots: Vec<Value> = list(&status["slots"])
        .iter()
        .map(|s| {
            json!({
                "slot": s["slot"], "connector": s["connector"], "output": s["output"], "group": s["group"],
                "static": s["static"], "workspace": s["workspace"], "wallpaper": s["wallpaper"],
                "scratchpad": s["scratchpad"],
            })
        })
        .collect();
    let bound = |b: &str| if status[b].is_u64() { status[b].clone() } else { status["count"].clone() };
    json!({
        "available": true, "reason": null, "api": status["api"], "count": status["count"],
        "min": bound("min"), "max": bound("max"), "dynamic": status["dynamic"], "active": active,
        "desktops": desktops, "groups": groups, "slots": slots, "profile": status["profile"],
        "profiles": list(&profile["profiles"]), "lid": status["lid"],
        "session": if status["session"].is_object() {
            json!({ "file": status["session"]["file"], "pending": status["session"]["pending"] })
        } else {
            Value::Null
        },
        "editing": profile["editing"] == true,
        "scratchpads": list(&status["scratchpads"]),
        "sticky": list(&status["sticky"]),
    })
}

/// The windows record's body where there is nothing to read.
pub fn no_windows(reason: &str) -> Value {
    json!({ "available": false, "reason": reason, "desktops": [] })
}

/// The windows record's body from hyprland-vdm's answers to `vdstatus` and `vdwindows`. Every slot of a
/// desktop carries its output's place in the layout (`x`, `y`, from `vdstatus`) and its size and scale
/// (from `vdwindows`), all logical pixels, so that a miniature keeps the monitors where they are; windows
/// are at their geometry relative to the output, as `vdwindows` gives it, with the display they go back to
/// when it returns (`home`, from hyprland-vdm 0.6; `null` otherwise) and whether it is sticky (`sticky`,
/// on every desktop of its output, listed on the one where it is now: from 0.11; `false` before). A
/// desktop's scratchpads that hold windows (`scratchpads`: `name`, the connector it is `open` on or
/// `null`, and its `windows`, relative to the output they are on) come with 0.10; `[]` before.
pub fn windows_body(status: &Value, windows: &Value) -> Value {
    let empty = Vec::new();
    let list = |v: &Value| v.as_array().unwrap_or(&empty).clone();
    let declared = list(&status["slots"]);
    let active: HashMap<String, Value> =
        list(&status["groups"]).iter().filter_map(|g| Some((g["name"].as_str()?.to_string(), g["active"].clone()))).collect();
    let window = |w: &Value| {
        json!({
            "address": w["address"], "class": w["class"], "title": w["title"],
            "x": w["x"], "y": w["y"], "w": w["w"], "h": w["h"],
            "floating": w["floating"], "fullscreen": w["fullscreen"], "pinned": w["pinned"],
            "focus": w["focus"], "home": w["home"], "sticky": w["sticky"] == true,
        })
    };
    let desktops: Vec<Value> = list(&windows["desktops"])
        .iter()
        .map(|d| {
            let slots: Vec<Value> = list(&d["slots"])
                .iter()
                .map(|s| {
                    let decl = declared.iter().find(|x| x["slot"] == s["slot"] && x["connector"] == s["connector"]);
                    let at = |k: &str| decl.map_or(json!(0), |x| x["geometry"][k].clone());
                    let out = &s["output"];
                    let windows: Vec<Value> = list(&s["windows"]).iter().map(window).collect();
                    json!({
                        "slot": s["slot"], "connector": s["connector"],
                        "output": decl.map_or(Value::Null, |x| x["output"].clone()),
                        "group": s["group"], "static": s["static"], "workspace": s["workspace"], "active": s["active"],
                        "geometry": { "x": at("x"), "y": at("y"), "w": out["w"], "h": out["h"], "scale": out["scale"] },
                        "reserved": out["reserved"],
                        "windows": windows,
                    })
                })
                .collect();
            let index = &d["index"];
            let shown = slots.iter().any(|s| {
                s["static"] != true && s["group"].as_str().and_then(|g| active.get(g)).is_some_and(|a| a == index)
            });
            let scratchpads: Vec<Value> = list(&d["scratchpads"])
                .iter()
                .map(|p| {
                    let windows: Vec<Value> = list(&p["windows"]).iter().map(window).collect();
                    json!({ "name": p["name"], "open": p["open"], "windows": windows })
                })
                .collect();
            json!({ "index": index, "name": d["name"], "active": shown, "slots": slots, "scratchpads": scratchpads })
        })
        .collect();
    json!({ "available": true, "reason": null, "desktops": desktops })
}

/// What hyprland-vdm answered a command: whether it was queued behind an output change.
pub fn outcome(answer: &str) -> Result<bool, Error> {
    let Ok(v) = serde_json::from_str::<Value>(answer) else {
        return Err(Error::Unavailable(format!("hyprland-vdm is not loaded in Hyprland ({})", answer.trim())));
    };
    if v["ok"] == true {
        return Ok(v["queued"] == true);
    }
    match (v["code"].as_str(), v["error"].as_str()) {
        (Some(code), message) => Err(Error::Refused { code: code.into(), message: message.unwrap_or("").into() }),
        _ => Err(Error::Unavailable(format!("hyprland-vdm answered what this Plugin does not read: {}", answer.trim()))),
    }
}

/// The `vdctl` request a command is, in its JSON form, and the line its success is acknowledged with.
pub fn request(command: &str, payload: &[u8]) -> Result<(Value, String), Error> {
    match command {
        SWITCH => {
            let i: SwitchInput = input(command, payload)?;
            let desktop = match &i.desktop {
                Value::Number(n) if n.as_u64().is_some_and(|n| n >= 1) => i.desktop.clone(),
                Value::String(s) if s == "next" || s == "prev" || s == "last" => i.desktop.clone(),
                _ => return Err(Error::Invalid("desktop is a number from 1, \"next\", \"prev\" or \"last\"".into())),
            };
            let mut r = json!({ "op": "switch", "desktop": desktop });
            let whose = match (i.group, i.output) {
                (Some(_), Some(_)) => return Err(Error::Invalid("give a group or an output, not both".into())),
                (Some(g), None) => {
                    r["group"] = json!(g);
                    format!(" (group {g})")
                }
                (None, Some(o)) => {
                    r["output"] = json!(o);
                    format!(" (the group of {o})")
                }
                (None, None) => String::new(),
            };
            let to = match &desktop {
                Value::String(s) if s == "last" => "the previous desktop".to_string(),
                Value::String(s) => format!("the {s} desktop"),
                d => format!("desktop {d}"),
            };
            Ok((r, format!("switched to {to}{whose}")))
        }
        RENAME => {
            let i: RenameInput = input(command, payload)?;
            if i.name.trim().is_empty() {
                return Err(Error::Invalid("the name is empty".into()));
            }
            Ok((json!({ "op": "rename", "desktop": i.desktop, "name": i.name }), format!("desktop {} is {}", i.desktop, i.name)))
        }
        WINDOW_MOVE => {
            let i: MoveInput = input(command, payload)?;
            if i.desktop == 0 {
                return Err(Error::Invalid("desktop is a number from 1".into()));
            }
            let mut r = json!({ "op": "move", "desktop": i.desktop, "follow": i.follow });
            if let Some(w) = &i.window {
                r["window"] = json!(w);
            }
            let onto = match (i.slot, &i.output) {
                (Some(_), Some(_)) => return Err(Error::Invalid("give a slot or an output, not both".into())),
                (Some(n), None) => {
                    r["slot"] = json!(n);
                    format!(", slot {n}")
                }
                (None, Some(o)) => {
                    r["output"] = json!(o);
                    format!(", on {o}")
                }
                (None, None) => String::new(),
            };
            match (i.x, i.y) {
                (Some(x), Some(y)) => {
                    r["x"] = json!(x);
                    r["y"] = json!(y);
                }
                (None, None) => {}
                _ => return Err(Error::Invalid("x and y go together".into())),
            }
            let which = i.window.as_deref().map_or("the focused window".to_string(), |w| format!("window {w}"));
            Ok((r, format!("{which} is on desktop {}{onto}", i.desktop)))
        }
        WINDOW_FOCUS => {
            let i: FocusInput = input(command, payload)?;
            if i.window.trim().is_empty() {
                return Err(Error::Invalid("the window is empty".into()));
            }
            Ok((json!({ "op": "focus", "window": i.window }), format!("window {} has the focus", i.window)))
        }
        PROFILE_SET => {
            let i: ProfileInput = input(command, payload)?;
            let line = if i.profile == "auto" { "the profile is chosen automatically".to_string() } else { format!("the profile is {}", i.profile) };
            Ok((json!({ "op": "profile", "name": i.profile }), line))
        }
        CREATE => {
            let i: CreateInput = input(command, payload)?;
            let mut r = json!({ "op": "create" });
            match i.name {
                Some(n) if n.trim().is_empty() => return Err(Error::Invalid("the name is empty".into())),
                Some(n) => r["name"] = json!(n),
                None => {}
            }
            Ok((r, "a desktop was added".into()))
        }
        DESTROY => {
            let i: DestroyInput = input(command, payload)?;
            let (desktop, name) = which(i.desktop)?;
            Ok((json!({ "op": "destroy", "desktop": desktop }), format!("{name} was removed")))
        }
        SESSION => {
            let i: SessionInput = input(command, payload)?;
            let line = match i.action.as_str() {
                "save" => "the session was written",
                "forget" => "the places waiting for a window were forgotten",
                _ => return Err(Error::Invalid("action is \"save\" or \"forget\"".into())),
            };
            Ok((json!({ "op": "session", "action": i.action }), line.into()))
        }
        LAYOUT => {
            let i: LayoutInput = input(command, payload)?;
            let line = match i.action.as_str() {
                "edit" => "the displays are arranged by hand",
                "cancel" => "the displays are back to the profile",
                _ => return Err(Error::Invalid("action is \"edit\" or \"cancel\"".into())),
            };
            Ok((json!({ "op": "layout", "action": i.action }), line.into()))
        }
        PROPERTIES_SET => {
            let i: PropertiesSetInput = input(command, payload)?;
            if i.properties.is_empty() {
                return Err(Error::Invalid("properties is empty: give at least one".into()));
            }
            let (desktop, name) = which(i.desktop)?;
            let fields = i.properties.keys().cloned().collect::<Vec<_>>().join(", ");
            Ok((json!({ "op": "desktop", "desktop": desktop, "set": i.properties }), format!("{name} has {fields} until the next reload")))
        }
        PROPERTIES_RESET => {
            let i: PropertiesResetInput = input(command, payload)?;
            if i.fields.iter().any(|f| f.trim().is_empty()) {
                return Err(Error::Invalid("a field name is empty".into()));
            }
            let (desktop, name) = which(i.desktop)?;
            let line = if i.fields.is_empty() {
                format!("{name} is back to its configured properties")
            } else {
                format!("{name} is back to its configured {}", i.fields.join(", "))
            };
            Ok((json!({ "op": "desktop", "desktop": desktop, "reset": i.fields }), line))
        }
        SCRATCHPAD => {
            let i: ScratchpadInput = input(command, payload)?;
            if i.name.trim().is_empty() {
                return Err(Error::Invalid("name is empty".into()));
            }
            let mut r = json!({ "op": "scratchpad", "action": i.action, "name": i.name });
            let line = match (i.action.as_str(), i.window) {
                ("toggle", None) => format!("the scratchpad {} was summoned or dismissed", i.name),
                ("toggle", Some(_)) => return Err(Error::Invalid("toggle takes no window".into())),
                ("move", window) => {
                    let which = match window {
                        Some(w) if w.trim().is_empty() => return Err(Error::Invalid("window is empty".into())),
                        Some(w) => {
                            r["window"] = json!(w);
                            format!("window {w}")
                        }
                        None => "the focused window".into(),
                    };
                    format!("{which} was moved into or out of the scratchpad {}", i.name)
                }
                _ => return Err(Error::Invalid("action is \"toggle\" or \"move\"".into())),
            };
            Ok((r, line))
        }
        STICKY => {
            let i: StickyInput = input(command, payload)?;
            let mut r = json!({ "op": "sticky", "action": i.action });
            let which = match i.window {
                Some(w) if w.trim().is_empty() => return Err(Error::Invalid("window is empty".into())),
                Some(w) => {
                    r["window"] = json!(w);
                    format!("window {w}")
                }
                None => "the focused window".into(),
            };
            let line = match i.action.as_str() {
                "on" => format!("{which} is on every desktop of its output"),
                "off" => format!("{which} stays on its desktop"),
                "toggle" => format!("{which} was made sticky or ordinary"),
                _ => return Err(Error::Invalid("action is \"on\", \"off\" or \"toggle\"".into())),
            };
            Ok((r, line))
        }
        LID => {
            let i: LidInput = input(command, payload)?;
            let line = match i.state.as_str() {
                "closed" => "the lid counts as closed",
                "open" => "the lid counts as open",
                "auto" => "the lid follows its switch again",
                _ => return Err(Error::Invalid("state is \"closed\", \"open\" or \"auto\"".into())),
            };
            Ok((json!({ "op": "lid", "state": i.state }), line.into()))
        }
        other => Err(Error::Invalid(format!("{other} is not a command of {PLUGIN}"))),
    }
}

/// The answer to `desktops.capture` from hyprland-vdm's to `vdprofile capture`: its lines, its warnings
/// and the whole text, ready to paste.
pub fn captured(name: &str, answer: &str) -> Result<Value, Error> {
    let Ok(v) = serde_json::from_str::<Value>(answer) else {
        return Err(Error::Unavailable(format!("hyprland-vdm is not loaded in Hyprland ({})", answer.trim())));
    };
    if let (Some(code), message) = (v["code"].as_str(), v["error"].as_str()) {
        return Err(Error::Refused { code: code.into(), message: message.unwrap_or("").into() });
    }
    let strings = |k: &str| -> Option<Vec<String>> {
        v[k].as_array()?.iter().map(|l| l.as_str().map(str::to_string)).collect()
    };
    let (Some(lines), Some(warnings)) = (strings("lines"), strings("warnings")) else {
        return Err(Error::Unavailable(format!("hyprland-vdm answered what this Plugin does not read: {}", answer.trim())));
    };
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    Ok(json!({ "schema": SCHEMA, "name": name, "lines": lines, "warnings": warnings, "text": text }))
}

/// The desktop a `create` added, where hyprland-vdm says which (not when the command was queued).
pub fn created(answer: &str) -> Option<u64> {
    serde_json::from_str::<Value>(answer).ok()?["desktop"].as_u64()
}

/// How alarming a notice is, by its level.
pub fn severity(level: &str) -> u8 {
    match level {
        "error" => 60,
        "warn" => 40,
        _ => 10,
    }
}

pub trait Acts {
    fn answer(&self, q: &Question, payload: Vec<u8>) -> impl std::future::Future<Output = Result<(), yoke_sdk::base::Error>>;
    fn fail(&self, q: &Question, code: &str, message: &str) -> impl std::future::Future<Output = Result<(), yoke_sdk::base::Error>>;
    fn ack(&self, c: &Command, outcome: Outcome, line: &str) -> impl std::future::Future<Output = Result<(), yoke_sdk::base::Error>>;
    /// An occurrence, its facts as JSON in its detail.
    fn report(&self, occurrence: &str, severity: u8, line: &str, detail: Value) -> impl std::future::Future<Output = Result<(), yoke_sdk::base::Error>>;
    fn emit(&self, stream: &str, payload: Vec<u8>) -> impl std::future::Future<Output = Result<(), yoke_sdk::base::Error>>;
}

impl Acts for Unit {
    async fn answer(&self, q: &Question, payload: Vec<u8>) -> Result<(), yoke_sdk::base::Error> {
        Unit::answer(self, q, payload).await
    }
    async fn fail(&self, q: &Question, code: &str, message: &str) -> Result<(), yoke_sdk::base::Error> {
        Unit::fail(self, &q.id, code, message).await
    }
    async fn ack(&self, c: &Command, outcome: Outcome, line: &str) -> Result<(), yoke_sdk::base::Error> {
        Unit::ack(self, c, outcome, line).await
    }
    async fn report(&self, occurrence: &str, severity: u8, line: &str, detail: Value) -> Result<(), yoke_sdk::base::Error> {
        Unit::report(self, occurrence, Some(Severity::of(severity)), line, detail.to_string().into_bytes()).await
    }
    async fn emit(&self, stream: &str, payload: Vec<u8>) -> Result<(), yoke_sdk::base::Error> {
        Unit::emit(self, stream, payload).await
    }
}

struct Status {
    sequence: u64,
    body: Value,
    at: u64,
}

impl Status {
    fn record(&self) -> Value {
        let mut v = json!({ "schema": SCHEMA, "sequence": self.sequence, "at": self.at });
        if let (Some(v), Some(body)) = (v.as_object_mut(), self.body.as_object()) {
            v.extend(body.clone());
        }
        v
    }
}

/// One record and whether its stream flows.
struct Record {
    status: Mutex<Status>,
    flows: AtomicBool,
}

impl Record {
    fn new() -> Record {
        Record { status: Mutex::new(Status { sequence: 0, body: Value::Null, at: now_ms() }), flows: AtomicBool::new(false) }
    }

    /// Takes the body read; the record counted, where it changed.
    fn take(&self, next: Value) -> Option<Value> {
        let mut status = self.status.lock().unwrap();
        if status.body == next {
            return None;
        }
        status.body = next;
        status.sequence += 1;
        status.at = now_ms();
        Some(status.record())
    }
}

pub struct Desktops {
    hyprland: Mutex<Option<Arc<dyn Hyprland>>>,
    status: Record,
    windows: Record,
}

impl Desktops {
    pub fn new() -> Arc<Desktops> {
        Arc::new(Desktops { hyprland: Mutex::new(None), status: Record::new(), windows: Record::new() })
    }

    fn record(&self, stream: &str) -> Option<&Record> {
        match stream {
            STATUS => Some(&self.status),
            WINDOWS => Some(&self.windows),
            _ => None,
        }
    }

    /// The instance found, or none where Hyprland went away.
    pub fn attach(&self, hyprland: Option<Arc<dyn Hyprland>>) {
        *self.hyprland.lock().unwrap() = hyprland;
    }

    fn hyprland(&self) -> Result<Arc<dyn Hyprland>, Error> {
        self.hyprland.lock().unwrap().clone().ok_or_else(|| Error::Unavailable("Hyprland is not running".into()))
    }

    /// Reads hyprland-vdm's state: the status record's body and the windows record's.
    pub async fn read(&self) -> (Value, Value) {
        let missing = |reason: &str| (unavailable(reason), no_windows(reason));
        let h = match self.hyprland() {
            Ok(h) => h,
            Err(e) => return missing(&message(&e)),
        };
        let status = match h.request("j/vdstatus").await {
            Ok(a) => a,
            Err(e) => return missing(&e.to_string()),
        };
        let Ok(status) = serde_json::from_str::<Value>(&status) else {
            return missing("hyprland-vdm is not loaded in Hyprland");
        };
        if let Some(e) = status["error"].as_str() {
            return missing(&format!("hyprland-vdm: {e}"));
        }
        if status["api"].as_u64() != Some(API) {
            return missing(&format!("hyprland-vdm speaks interface {}, this Plugin speaks {API}", status["api"]));
        }
        let parsed = |a: Result<String, _>| a.ok().and_then(|a| serde_json::from_str::<Value>(&a).ok()).unwrap_or(Value::Null);
        let windows = parsed(h.request("j/vdwindows").await);
        let profile = parsed(h.request("j/vdprofile").await);
        (body(&status, &windows, &profile), windows_body(&status, &windows))
    }

    /// Reads everything again and says what changed: the record counted, and emitted where it flows.
    /// The first reading counts as sequence 1. Returns the unit's health where availability changed.
    pub async fn refresh(&self, u: &impl Acts) -> (Result<(), yoke_sdk::base::Error>, Option<(u8, String)>) {
        let (next, windows) = self.read().await;
        let was = self.status.status.lock().unwrap().body["available"].clone();
        let health = (was != next["available"]).then(|| match next["reason"].as_str() {
            None => (0, "hyprland-vdm answers".to_string()),
            Some(reason) => (50, reason.to_string()),
        });
        let mut emitted = Ok(());
        for (stream, record, body) in [(STATUS, &self.status, next), (WINDOWS, &self.windows, windows)] {
            if let Some(r) = record.take(body) {
                if record.flows.load(Ordering::Relaxed) {
                    if let Err(e) = u.emit(stream, r.to_string().into_bytes()).await {
                        emitted = Err(e);
                    }
                }
            }
        }
        (emitted, health)
    }

    /// A stream was activated: it is given the present record at once.
    pub async fn activated(&self, u: &impl Acts, stream: &str) -> Result<(), yoke_sdk::base::Error> {
        let Some(record) = self.record(stream) else {
            return Ok(());
        };
        record.flows.store(true, Ordering::Relaxed);
        let r = record.status.lock().unwrap().record();
        u.emit(stream, r.to_string().into_bytes()).await
    }

    pub fn stopped(&self, stream: &str) {
        if let Some(record) = self.record(stream) {
            record.flows.store(false, Ordering::Relaxed);
        }
    }

    pub async fn answer(&self, query: &str, payload: &[u8]) -> Result<Vec<u8>, Error> {
        if query == CAPTURE {
            let i: CaptureInput = input(query, payload)?;
            let name = i.name.trim();
            if name.is_empty() || name.contains('\n') {
                return Err(Error::Invalid("the name is empty or spans lines".into()));
            }
            let h = self.hyprland()?;
            let answer = h.request(&format!("j/vdprofile capture {name}")).await.map_err(|e| Error::Unavailable(e.to_string()))?;
            return Ok(captured(name, &answer)?.to_string().into_bytes());
        }
        let _: NoInput = input(query, payload)?;
        match self.record(query) {
            Some(record) => Ok(record.status.lock().unwrap().record().to_string().into_bytes()),
            None => Err(Error::Invalid(format!("{query} is not a question of {PLUGIN}"))),
        }
    }

    pub async fn act(&self, command: &str, payload: &[u8]) -> Result<String, Error> {
        let (r, line) = request(command, payload)?;
        let h = self.hyprland()?;
        let answer = h.request(&format!("j/vdctl {r}")).await.map_err(|e| Error::Unavailable(e.to_string()))?;
        let queued = outcome(&answer)?;
        let line = match created(&answer) {
            Some(n) if command == CREATE => format!("desktop {n} was added"),
            _ => line,
        };
        Ok(if queued { format!("{line}, once the outputs settle") } else { line })
    }

    /// A notice of hyprland-vdm: a desktop notification, and the occurrence.
    pub async fn notice(&self, u: &impl Acts, n: &dyn Notifier, payload: &Value) -> Result<(), yoke_sdk::base::Error> {
        let level = payload["level"].as_str().unwrap_or("info");
        let text = payload["message"].as_str().unwrap_or("");
        if let Err(e) = n.notify(level, text).await {
            eprintln!("hyprland-vdm: the notice is not shown: {e}");
        }
        let detail = json!({ "schema": SCHEMA, "level": level, "code": payload["code"], "message": text });
        u.report(NOTICE, severity(level), text, detail).await
    }
}

pub async fn handle(u: &impl Acts, event: &Event, d: &Desktops) -> Result<(), yoke_sdk::base::Error> {
    match event {
        Event::Question(q) if QUERIES.contains(&q.r#type.as_str()) => match d.answer(&q.r#type, &q.payload).await {
            Ok(answer) => u.answer(q, answer).await,
            Err(e) => u.fail(q, code(&e), &message(&e)).await,
        },
        Event::Command(c) if COMMANDS.contains(&c.r#type.as_str()) => {
            match tokio::time::timeout(COMMAND_WAIT, d.act(&c.r#type, &c.payload)).await {
                Ok(Ok(line)) => u.ack(c, Outcome::Done, &line).await,
                Ok(Err(e)) => u.ack(c, Outcome::Failed, &format!("{}: {}", code(&e), message(&e))).await,
                Err(_) => u.ack(c, Outcome::Failed, "backend: Hyprland did not answer").await,
            }
        }
        _ => Ok(()),
    }
}
