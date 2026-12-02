#!/usr/bin/env bash
# Runs the application on a local Core, grants the Plugin what its Manifest declares, and waits; an interrupt
# stops everything. Questions and commands go from another terminal, as the script says when it is ready.
#
# Usage: run.sh [--instance <signature>]
#   --instance   the Hyprland instance to follow, as HYPRLAND_INSTANCE_SIGNATURE names it; without it, the
#                newest one running, which is a nested one when one runs
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
plugin=io.github.davboot01.hyprland-vdm unit=desktops
manifest="$here/../plugin/$plugin.yaml"
signature=""
while (( $# )); do
  case "$1" in
    --instance) signature="$2"; shift ;;
    *) echo "run.sh: unknown argument $1" >&2; exit 2 ;;
  esac
  shift
done

# The Plugin as the application carries it, built from ../plugin whenever it changed.
cargo build --release --quiet --manifest-path "$here/../plugin/Cargo.toml"
mkdir -p "$here/components/plugins"
if ! cmp -s "$here/../plugin/target/release/hyprland-vdm" "$here/components/plugins/$unit"; then
  cp "$here/../plugin/target/release/hyprland-vdm" "$here/components/plugins/$unit"
  cp "$manifest" "$here/manifests/"
fi
yoke-compose set "units.$unit.digest" "sha256:$(sha256sum "$here/components/plugins/$unit" | cut -d' ' -f1)" --dir "$here" > /dev/null
if [[ -n "$signature" ]]; then
  yoke-compose set "units.$unit.args" "[\"--instance\", \"$signature\"]" --dir "$here" > /dev/null
else
  yoke-compose remove "units.$unit.args" --dir "$here" > /dev/null 2>&1 || true
fi

log="$(mktemp)"
yoke app run --from "$here" > "$log" 2>&1 &
run=$!
trap 'kill -INT "$run" 2>/dev/null; wait "$run" 2>/dev/null; rm -f "$log"' EXIT
until grep -q 'is observable' "$log"; do
  kill -0 "$run" 2>/dev/null || { cat "$log" >&2; exit 1; }
  sleep 0.3
done
instance="$(sed -n '1s/ runs .*//p' "$log")"
export YOKE_INSTANCE="$instance"

# A run's instance starts with nothing granted; a grant reaches the unit at its next admission.
for capability in $(sed -n 's/^  - name: //p' "$manifest"); do
  yoke plugin grant "$plugin" "$capability" > /dev/null
done
yoke unit restart "$unit" > /dev/null
cat >&2 <<SAID
run.sh: $instance runs. From another terminal:
  export YOKE_INSTANCE=$instance
  yoke unit ask $unit desktops.status
  echo '{"desktop":2}' | yoke unit command $unit desktops.switch --input -
SAID
wait "$run"
