#!/usr/bin/env bash
# Feed generated speech into Suja with a real nested terminal and a private null sink.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${VCGE_NESTED_COMPOSITOR:?Set the absolute path of the nested compositor}"
: "${SUJA_LIVE_POCKET_DIR:?Set the installed Pocket model directory}"
: "${CROWNDICTATOR_MODEL_DIR:?Set the installed Nemotron model directory}"
root=$(mktemp -d /tmp/suja-roundtrip.XXXXXX)
trap 'rm -rf --one-file-system "$root"' EXIT

test_binary() {
    cargo test --locked --no-run --message-format=json "$@" | python3 -c '
import json,sys
paths=[obj["executable"] for obj in map(json.loads,sys.stdin)
       if obj.get("executable") and obj["profile"]["test"]]
if len(paths)!=1: raise SystemExit("expected one test executable")
print(paths[0])'
}
SUJA_VOICE_TEST=$(test_binary -p sujad --bin sujad)
export SUJA_VOICE_TEST
cd ../crownos-visual-context-engine
nested=$(test_binary -p crown-contextd --test nested_capture)
daemon="$(dirname "$nested")/../crown-contextd"
test -x "$daemon"
if [[ "$WAYLAND_DISPLAY" != /* ]]; then
    export WAYLAND_DISPLAY="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
fi
export XDG_RUNTIME_DIR="$root" PIPEWIRE_RUNTIME_DIR="$root" SUJA_TEST_RUNTIME="$root"
export GIO_USE_VFS=local
export PULSE_SERVER="$root/pulse/native" HOME="$root" XDG_CONFIG_HOME="$root/config"
export XDG_CACHE_HOME="$root/cache" XDG_STATE_HOME="$root/state" XDG_DATA_HOME="$root/data"
unset PIPEWIRE_REMOTE PIPEWIRE_NODE PIPEWIRE_PROPS
dbus-run-session -- bash -seu -- "$nested" "$daemon" <<'SESSION'
pipewire >"$HOME/pw.log" 2>&1 & pw=$!
pipewire-pulse >"$HOME/pulse.log" 2>&1 & pulse=$!
wireplumber -p policy >"$HOME/policy.log" 2>&1 & policy=$!
trap 'kill "$policy" "$pulse" "$pw" ${monitor:-} 2>/dev/null || true; wait || true' EXIT
for _ in {1..50}; do [[ -S "$PULSE_SERVER" ]] && break; sleep .1; done
test -S "$PULSE_SERVER"
timeout 5 pactl load-module module-null-sink sink_name=suja_isolated_sink
timeout 5 pactl set-default-sink suja_isolated_sink
test "$(pactl list short sinks | cut -f2)" = suja_isolated_sink
parec --device=suja_isolated_sink.monitor --raw --format=s16le --channels=1 --rate=16000 > "$HOME/monitor.raw" &
monitor=$!
timeout 90 sh crates/crown-contextd/tests/nested_capture/run-in-namespace.sh "$1" "$2" focused_terminal
kill "$monitor"
wait "$monitor" || true
unset monitor
python3 - "$HOME/monitor.raw" <<'PY'
import array,sys
from pathlib import Path
samples=array.array("h",Path(sys.argv[1]).read_bytes())
audible=[i for i in range(0,len(samples),320) if max(map(abs,samples[i:i+320]))>256]
groups=1+sum(right-left>16000 for left,right in zip(audible,audible[1:]))
print(f"{groups} audio groups, {len(audible)*20} ms above threshold")
if groups!=3 or len(audible)<150: raise SystemExit("expected three audible responses")
PY
SESSION
