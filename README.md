# hyprland-vdm

A Yoke Plugin for the virtual desktops of [hyprland-vdm](https://github.com/DavBoot01/hyprland-vdm), the Hyprland plugin that switches every monitor together and applies monitor profiles. A shell or a panel reads the desktops and switches them through Yoke, without talking to Hyprland's sockets itself.

| | |
| --- | --- |
| questions | `desktops.status`: the desktops with their names and how many windows each holds, the groups with their active desktop, the slots, the monitor profile and the profiles that can be forced, with its sequence |
| commands | `desktops.switch` `{"desktop": 3 \| "next" \| "prev", "group"?: "…", "output"?: "…"}`, `desktops.rename` `{"desktop", "name"}`, `desktops.window.move` `{"desktop", "window"?, "follow"?}`, `desktops.profile.set` `{"profile": "<name>" \| "auto"}` |
| streams | `desktops.status`: every change, none lost |
| occurrences | `desktops.notice`: a notice of hyprland-vdm (10 info, 40 warn, 60 error), its level, code and message in its detail |

Every payload is JSON and states `schema`; a question takes `{}`.

**An interface that attaches late** subscribes to `desktops.status`, then asks it, and drops what the stream brings at or below the sequence it was answered with.

**Where Hyprland or hyprland-vdm is not there**, the status says so with `available: false` and a `reason`, and the unit's health says the same; commands are failed as `unavailable`. Loading hyprland-vdm, or a new Hyprland, brings it back without restarting the unit.

**Commands are hyprland-vdm's own** (`vdctl` in its JSON form), and its error codes come back as the command's failure: `invalid`, `not_found`, `not_applicable`, `unavailable`. A command that arrives while outputs are changing is done once they settle.

**Notices** reach the Plugin when hyprland-vdm sends them as events (`vdm.defaults{ notify_via = "events" }`). Each becomes a desktop notification on the session's bus, shown by whichever server holds `org.freedesktop.Notifications` with every other notification, and the occurrence `desktops.notice`.

## Finding Hyprland

A Yoke unit is launched with no environment beyond its own, so `HYPRLAND_INSTANCE_SIGNATURE` is not there. The Plugin looks under `$XDG_RUNTIME_DIR/hypr`, or `/run/user/<uid>/hypr`, for the newest instance whose lock names a running process, and looks again whenever Hyprland goes away. `--instance <signature>` in the unit's `args` names one instead.

## Requirements

- Hyprland 0.57 with hyprland-vdm 0.4.0 or newer (interface 1). `profiles` in `vdprofile` comes with 0.5.0, and is empty before.
- Yoke 0.17 or newer.

## Use

Take it into an application with `yoke-compose add plugin https://github.com/DavBoot01/yoke-plugin-hyprland-vdm@<tag> --as desktops`. Build it with `yoke-compose build`, and try it from `try/`.

Keep the instance's and the unit's names short: the Core refuses an application whose longest socket path would pass 107 characters.

Licensed under the BSD 3-Clause License.
