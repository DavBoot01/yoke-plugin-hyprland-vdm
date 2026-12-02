//! hyprland-vdm: the virtual desktops of the Hyprland plugin hyprland-vdm as a Yoke Plugin unit.
//!
//! `hyprland-vdm [--instance <signature>]`: without a signature, the newest running Hyprland instance of
//! the account.

use std::sync::Arc;
use std::time::Duration;

use hyprland_vdm::hypr::{locate, runtime_dir, vdm_event, Hyprland, Socket};
use hyprland_vdm::notify::{Notifier, SessionBus};
use hyprland_vdm::plugin::{declaration, handle, Desktops};
use serde_json::Value;
use tokio::sync::mpsc;
use yoke_sdk::plugin::{start, Event};

/// hyprland-vdm says a change once per action, and a window change after a short debounce of its own;
/// what arrives meanwhile is read in the same pass.
const SETTLE: Duration = Duration::from_millis(30);
/// How often Hyprland is looked for again while it is not there.
const RETRY: Duration = Duration::from_secs(2);

enum Said {
    /// Something changed, or Hyprland came or went: read again.
    Changed,
    Notice(Value),
}

/// Finds Hyprland, attaches to it and follows its events, for as long as the Plugin runs; looks for it
/// again whenever it goes away.
async fn follow(desktops: Arc<Desktops>, signature: Option<String>, said: mpsc::UnboundedSender<Said>) {
    loop {
        let dir = match locate(&runtime_dir(), signature.as_deref()) {
            Ok(dir) => dir,
            Err(_) => {
                tokio::time::sleep(RETRY).await;
                continue;
            }
        };
        let socket = Socket { dir };
        let Ok(mut lines) = socket.events().await else {
            tokio::time::sleep(RETRY).await;
            continue;
        };
        desktops.attach(Some(Arc::new(socket) as Arc<dyn Hyprland>));
        let _ = said.send(Said::Changed);
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some((topic, payload)) = vdm_event(&line) {
                let _ = said.send(if topic == "notice" { Said::Notice(payload) } else { Said::Changed });
            }
        }
        desktops.attach(None);
        let _ = said.send(Said::Changed);
        tokio::time::sleep(RETRY).await;
    }
}

#[tokio::main]
async fn main() {
    // `hyprland-vdm --manifest` prints the Manifest the declaration generates, which the bundle carries.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--manifest") {
        print!("{}", declaration().manifest());
        return;
    }
    let signature = match args.as_slice() {
        [] => None,
        [flag, s] if flag == "--instance" => Some(s.clone()),
        _ => {
            eprintln!("usage: hyprland-vdm [--instance <signature>]");
            std::process::exit(2);
        }
    };
    let unit = match start(&declaration()).await {
        Ok(unit) => Arc::new(unit),
        Err(err) => {
            eprintln!("hyprland-vdm: {err}");
            std::process::exit(1);
        }
    };
    let notifier: Arc<dyn Notifier> = match SessionBus::connect().await {
        Ok(bus) => Arc::new(bus),
        Err(e) => {
            eprintln!("hyprland-vdm: no session bus, notices are only reported: {e}");
            Arc::new(Silent)
        }
    };
    let desktops = Desktops::new();
    let (tx, mut said) = mpsc::unbounded_channel();
    tokio::spawn(follow(desktops.clone(), signature, tx));
    let (_, health) = desktops.refresh(unit.as_ref()).await;
    let (grade, line) = health.unwrap_or((50, "Hyprland is not running".into()));
    let _ = unit.health(grade, &line).await;

    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("hyprland-vdm listens for SIGTERM");
    loop {
        tokio::select! {
            event = unit.next() => match event {
                None | Some(Event::Ended(_)) => return,
                Some(Event::Activated(a)) => {
                    if let Err(err) = desktops.activated(unit.as_ref(), &a.stream).await {
                        eprintln!("hyprland-vdm: {err}");
                    }
                }
                Some(Event::Stopped { stream }) => desktops.stopped(&stream),
                Some(event) => {
                    let (unit, desktops) = (unit.clone(), desktops.clone());
                    tokio::spawn(async move {
                        if let Err(err) = handle(unit.as_ref(), &event, &desktops).await {
                            eprintln!("hyprland-vdm: {err}");
                        }
                    });
                }
            },
            Some(s) = said.recv() => match s {
                Said::Notice(payload) => {
                    if let Err(err) = desktops.notice(unit.as_ref(), notifier.as_ref(), &payload).await {
                        eprintln!("hyprland-vdm: {err}");
                    }
                }
                Said::Changed => {
                    tokio::time::sleep(SETTLE).await;
                    let mut notices = Vec::new();
                    while let Ok(s) = said.try_recv() {
                        if let Said::Notice(p) = s {
                            notices.push(p);
                        }
                    }
                    let (emitted, health) = desktops.refresh(unit.as_ref()).await;
                    if let Err(err) = emitted {
                        eprintln!("hyprland-vdm: {err}");
                    }
                    if let Some((grade, line)) = health {
                        let _ = unit.health(grade, &line).await;
                    }
                    for p in notices {
                        let _ = desktops.notice(unit.as_ref(), notifier.as_ref(), &p).await;
                    }
                }
            },
            _ = term.recv() => {
                let _ = unit.close().await;
                while let Some(event) = unit.next().await {
                    if matches!(event, Event::Ended(_)) {
                        break;
                    }
                }
                return;
            }
        }
    }
}

/// Where there is no session bus: notices are reported as occurrences only.
struct Silent;

#[async_trait::async_trait]
impl Notifier for Silent {
    async fn notify(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
}
