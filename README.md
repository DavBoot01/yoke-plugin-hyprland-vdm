# hyprland-vdm

A Yoke Plugin for the virtual desktops of [hyprland-vdm](https://github.com/DavBoot01/hyprland-vdm), the Hyprland plugin that switches every monitor together and applies monitor profiles. A shell or a panel reads the desktops and switches them through Yoke, without talking to Hyprland's sockets itself.

| | |
| --- | --- |
| questions | `desktops.status`: the desktops with their names and how many windows each holds, the groups with their active desktop and the one shown before (`previous`), the slots, the monitor profile and the profiles that can be forced, the laptop's lid (`lid`: `output`, `closed`, `source`, or `null`), the session (`session`: its `file` and how many reopened windows are still `pending` for their place, or `null`), whether the displays are being arranged by hand (`editing`), each desktop's `properties` and the fields of them set at runtime (`runtime`), the wallpaper each slot shows (`wallpaper`), the bounds of the number of desktops (`min`, `max`) and whether spare desktops manage it (`dynamic`), with its sequence; `desktops.windows`: every desktop, whether it shows, and the slots it spans, each with its connector, output declaration, workspace, the output's place and size in the layout (`geometry`: `x`, `y`, `w`, `h`, `scale`, logical pixels) and `reserved` area, and the windows on it (`address`, `class`, `title`, `x`, `y`, `w`, `h` relative to the output, `floating`, `fullscreen`, `pinned`, `focus`, and `home`, the display the window goes back to when it returns, or `null`), with a sequence of its own; `desktops.capture` `{"name"}`: the profile `name` for the displays as they are now, to paste into the configuration (`lines`, `warnings`, and the whole `text`) |
| commands | `desktops.switch` `{"desktop": 3 \| "next" \| "prev" \| "last", "group"?: "…", "output"?: "…"}`, `desktops.rename` `{"desktop", "name"}`, `desktops.window.move` `{"desktop", "window"?, "slot"? \| "output"?, "x"?, "y"?, "follow"?}`, `desktops.window.focus` `{"window"}`, `desktops.profile.set` `{"profile": "<name>" \| "auto"}`, `desktops.create` `{"name"?}`, `desktops.destroy` `{"desktop"?: 3 \| "current"}`, `desktops.session` `{"action": "save" \| "forget"}`, `desktops.layout` `{"action": "edit" \| "cancel"}`, `desktops.properties.set` `{"desktop"?: 3 \| "current", "properties": {…}}`, `desktops.properties.reset` `{"desktop"?: 3 \| "current", "fields"?: ["…"]}` |
| streams | `desktops.status` and `desktops.windows`: every change, none lost |
| occurrences | `desktops.notice`: a notice of hyprland-vdm (10 info, 40 warn, 60 error), its level, code and message in its detail |

Every payload is JSON and states `schema`; a question takes `{}`, except `desktops.capture`.

**An interface that attaches late** subscribes to `desktops.status` (or `desktops.windows`), then asks it, and drops what the stream brings at or below the sequence it was answered with.

**Where Hyprland or hyprland-vdm is not there**, the status says so with `available: false` and a `reason`, and the unit's health says the same; commands are failed as `unavailable`. Loading hyprland-vdm, or a new Hyprland, brings it back without restarting the unit.

**Commands are hyprland-vdm's own** (`vdctl` in its JSON form), and its error codes come back as the command's failure: `invalid`, `not_found`, `not_applicable`, `unavailable`. A command that arrives while outputs are changing is done once they settle.

**Windows** are moved by address: `desktops.window.move` puts one on a desktop, on the slot given (or the slot of an output), otherwise on the slot it is on; a floating window moved with `x` and `y` is placed there, relative to the destination output. `desktops.window.focus` focuses a window, switching its group to its desktop. The windows record carries no pictures: a shell that shows miniatures captures the windows itself, matching them by address. hyprland-vdm says when windows open, close, move between workspaces or change floating or fullscreen state; a move or resize with the pointer, or a new title, shows at the next change.

**Docking** (hyprland-vdm 0.6): `desktops.switch` with `"last"` goes back to the desktop the group showed before. When a display goes away, hyprland-vdm moves its windows elsewhere and brings them back when it returns: `home` names that display (its output declaration, or make, model and serial, or connector), so an overview can mark the windows that are waiting for it. `lid` says whether the laptop's lid keeps its panel out of the layout; it is `null` where no output is declared with `lid = true`.

**Sessions** (hyprland-vdm 0.7): hyprland-vdm keeps its desktops across a restart of Hyprland, and a window that opens again goes back to the place it had. `session.pending` counts the places still waiting for their window, so a panel can show it; `desktops.session` with `"forget"` drops them, and with `"save"` writes the session file at once. Where sessions are off (`persist = false`) `session` is `null` and the command fails as `not_applicable`.

**Capturing a layout** (hyprland-vdm 0.8): `desktops.layout` with `"edit"` suspends hyprland-vdm's handling of the displays while they are arranged by hand with another tool (wdisplays, wlr-randr), and `editing` turns `true`. `desktops.capture` then answers the profile for the displays as they are, as text to paste into the configuration; its warnings come first in it as comments, and in `warnings`. A reload of the configuration ends the editing, `"cancel"` puts the displays back to the profile, and connecting or disconnecting a display, or the lid, cancels it with a notice. Capturing is a question, not a command: it changes nothing, and can be asked outside the editing too.

**Desktop properties** (hyprland-vdm 0.9): each desktop can have its own layout, gaps, border, decorations and wallpaper. In the status, a desktop's `properties` are the fields set on it, runtime over configured over defaults, as hyprland-vdm gives them (gaps as `[top, right, bottom, left]`), and `runtime` names those set at runtime; a slot's `wallpaper` is that of the desktop it shows, or `null` where none is declared. `desktops.properties.set` sets fields on a desktop, the current one by default, until the next reload: `layout`, `layout_opts`, `gaps_in`, `gaps_out`, `border_size`, `no_rounding`, `no_shadow`, `decorate`, `wallpaper`, as `vdm.desktop` takes them; their names and values are hyprland-vdm's to check, and a wrong one fails as `invalid`. `desktops.properties.reset` drops the fields named, all of them where none is, and the configured values apply again. The Plugin does not draw wallpapers: a script does, from the status or from hyprland-vdm's `vdm.wallpapers` event.

**Creating and destroying desktops** works where the number of desktops is variable (`min` below `max`) and not managed by spare desktops (`dynamic` is `null`); otherwise hyprland-vdm refuses it as `not_applicable`. `desktops.create` adds a desktop at the end, and its acknowledgement names it ("desktop 6 was added"). `desktops.destroy` removes one, the current desktop by default: its windows go to the previous desktop and the following ones are renumbered, which the status stream shows.

**Notices** reach the Plugin when hyprland-vdm sends them as events (`vdm.defaults{ notify_via = "events" }`). Each becomes a desktop notification on the session's bus, shown by whichever server holds `org.freedesktop.Notifications` with every other notification, and the occurrence `desktops.notice`.

## Finding Hyprland

A Yoke unit is launched with no environment beyond its own, so `HYPRLAND_INSTANCE_SIGNATURE` is not there. The Plugin looks under `$XDG_RUNTIME_DIR/hypr`, or `/run/user/<uid>/hypr`, for the newest instance whose lock names a running process, and looks again whenever Hyprland goes away. `--instance <signature>` in the unit's `args` names one instead.

## Requirements

- Hyprland 0.57 with hyprland-vdm 0.4.0 or newer (interface 1). With 0.5.0 come `profiles` in `vdprofile` (empty before), the bounds `min`, `max` and `dynamic` (before, both bounds are `count` and `dynamic` is `null`), and `desktops.create` and `desktops.destroy`, which fail as `invalid` before. With 0.6.0 come `previous`, `lid` and `home` (`null` before) and `"last"` in `desktops.switch` (failed as `invalid` before). With 0.7.0 come `session` (`null` before) and `desktops.session` (failed as `invalid` before). With 0.8.0 come `editing` (`false` before), `desktops.layout` and `desktops.capture` (failed as `invalid` before). With 0.9.0 come `properties`, `runtime` and `wallpaper` (`{}`, `[]` and `null` before), `desktops.properties.set` and `desktops.properties.reset` (failed as `invalid` before).
- Yoke 0.17 or newer.

## Use

Take it into an application with `yoke-compose add plugin https://github.com/DavBoot01/yoke-plugin-hyprland-vdm@<tag> --as desktops`. Build it with `yoke-compose build`, and try it from `try/`.

Keep the instance's and the unit's names short: the Core refuses an application whose longest socket path would pass 107 characters.

Licensed under the BSD 3-Clause License.
