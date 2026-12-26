# Trying hyprland-vdm

This directory is an application project that uses the Plugin in `..`: `yoke-compose init` made it and `add plugin .. --as desktops --yes` took the Plugin into it. Nothing here is the Plugin, and taking the Plugin into another application never takes this directory.

| Path | What it is |
| --- | --- |
| `yoke.yaml` | the application: the unit `desktops` |
| `run.sh` | runs the application on a local Core, grants what the Plugin declares, and says how to ask and command it |

The names are short on purpose: the Core refuses an application whose longest socket path, which holds the instance's and the unit's names, would pass 107 characters.

Hyprland must run with the plugin hyprland-vdm loaded. To try it against a nested Hyprland, start one with `dbg/run_nested.sh -p` from hyprland-vdm's repository and give its signature:

```sh
./run.sh --instance "$HYPRLAND_INSTANCE_SIGNATURE"
```

Then, from another terminal, with the `YOKE_INSTANCE` the script prints:

```sh
yoke unit ask desktops desktops.status
echo '{"desktop":3}'              | yoke unit command desktops desktops.switch --input -
echo '{"desktop":"next"}'         | yoke unit command desktops desktops.switch --input -
echo '{"desktop":"last"}'         | yoke unit command desktops desktops.switch --input -
echo '{"desktop":2,"name":"Web"}' | yoke unit command desktops desktops.rename --input -
echo '{"desktop":4}'              | yoke unit command desktops desktops.window.move --input -
echo '{"profile":"auto"}'         | yoke unit command desktops desktops.profile.set --input -
echo '{"name":"Notes"}'          | yoke unit command desktops desktops.create --input -
echo '{"desktop":"current"}'      | yoke unit command desktops desktops.destroy --input -
echo '{"action":"forget"}'      | yoke unit command desktops desktops.session --input -
echo '{"action":"edit"}'        | yoke unit command desktops desktops.layout --input -
echo '{"name":"home"}'          | yoke unit ask desktops desktops.capture --input - | jq -r .text
echo '{"action":"cancel"}'      | yoke unit command desktops desktops.layout --input -
echo '{"properties":{"layout":"master","gaps_out":"0 8"}}' | yoke unit command desktops desktops.properties.set --input -
echo '{"desktop":3,"fields":["layout"]}'                   | yoke unit command desktops desktops.properties.reset --input -
echo '{"action":"toggle","name":"term"}' | yoke unit command desktops desktops.scratchpad --input -
echo '{"action":"move","name":"term"}'   | yoke unit command desktops desktops.scratchpad --input -
echo '{"action":"toggle"}'               | yoke unit command desktops desktops.sticky --input -
echo '{"state":"closed"}'                | yoke unit command desktops desktops.lid --input -
echo '{"state":"auto"}'                  | yoke unit command desktops desktops.lid --input -
```

Unloading hyprland-vdm (`hyprctl plugin unload …`) or closing Hyprland turns the status unavailable, with its reason; loading it again, or a new Hyprland, brings it back.
