#!/bin/bash
set -euo pipefail
dmg=$1
expected=$2
work=$(mktemp -d)
volume="$work/mounted"
mkdir "$volume" "$work/home"
pid=
cleanup() {
    if [[ -n "$pid" ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    hdiutil detach "$volume"
}
hdiutil attach -readonly -nobrowse -mountpoint "$volume" "$dmg"
trap cleanup EXIT
app="$volume/vWeapons Studio.app"
binary="$app/Contents/MacOS/vweapons-studio"
codesign --verify --deep --strict "$app"
test "$("$binary" --version)" = "vWeapons Studio $expected"
# Launch the packaged binary with a disposable profile and verify GPUI starts.
export HOME="$work/home"
log="$HOME/Library/Application Support/vWeaponsStudio/diagnostics.log"
"$binary" > "$work/startup.log" 2>&1 &
pid=$!
for ((i=0; i<60; i++)); do
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    if grep -q 'Application window opened' "$log" 2>/dev/null; then
        sleep 2
        kill -0 "$pid"
        echo "Mounted application passed startup checks"
        exit 0
    fi
    sleep 0.5
done
cat "$work/startup.log" >&2
if [[ -f "$log" ]]; then cat "$log" >&2; fi
exit 1
