//! The plugin's notices as desktop notifications: `org.freedesktop.Notifications.Notify` on the session's
//! bus, so that whichever server holds the name — Yoke's `notifications` Plugin, mako, dunst — shows them
//! with every other notification. Behind a trait, so that a test stands in for it.
//!
//! A Yoke unit is launched with no environment beyond its own, so without `DBUS_SESSION_BUS_ADDRESS` the
//! account's bus is looked for where systemd puts it, `/run/user/<uid>/bus`.

use std::collections::HashMap;

use async_trait::async_trait;
use zbus::Connection;
use zvariant::Value;

pub const APP_NAME: &str = "hyprland-vdm";
pub const SUMMARY: &str = "Virtual desktops";

#[async_trait]
pub trait Notifier: Send + Sync + 'static {
    /// One notice: `level` is hyprland-vdm's, `info`, `warn` or `error`.
    async fn notify(&self, level: &str, message: &str) -> Result<(), String>;
}

/// The freedesktop urgency of a level: low, normal, critical.
pub fn urgency(level: &str) -> u8 {
    match level {
        "error" => 2,
        "warn" => 1,
        _ => 0,
    }
}

pub struct SessionBus {
    conn: Connection,
}

impl SessionBus {
    pub async fn connect() -> zbus::Result<SessionBus> {
        let builder = if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
            zbus::connection::Builder::session()?
        } else {
            let bus = crate::hypr::runtime_dir().join("bus");
            zbus::connection::Builder::address(format!("unix:path={}", bus.display()).as_str())?
        };
        Ok(SessionBus { conn: builder.build().await? })
    }
}

#[async_trait]
impl Notifier for SessionBus {
    async fn notify(&self, level: &str, message: &str) -> Result<(), String> {
        let mut hints: HashMap<&str, Value> = HashMap::new();
        hints.insert("urgency", Value::U8(urgency(level)));
        hints.insert("desktop-entry", Value::from(APP_NAME));
        let actions: Vec<&str> = Vec::new();
        self.conn
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &(APP_NAME, 0u32, "", SUMMARY, message, actions, hints, -1i32),
            )
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}
