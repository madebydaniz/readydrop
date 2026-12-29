#!/usr/bin/env bash
# Xvfb only. Verify native Tab delivery and activation against a synthetic document.
set -euo pipefail
unset WAYLAND_DISPLAY
dir=$(mktemp -d)
export XDG_RUNTIME_DIR="$dir" XDG_DATA_HOME="$dir" LC_ALL=C.UTF-8
export RD_UPDATER_TEST_PROFILE="$dir/ReadyDrop"
mkdir -p "$RD_UPDATER_TEST_PROFILE"
python3 - <<'PY'
import json, os, pathlib, uuid
base = pathlib.Path(os.environ["RD_UPDATER_TEST_PROFILE"])
path = base.parent / "Example.md"
path.write_text("# Notes\n\nsample in prose\n\nsample in the last paragraph\n")
shelf = dict(id=str(uuid.uuid4()), open=True, title="Example", folders=[],
             paths=[str(path)], settings=dict(name="Example", pinned=True,
             color=5, own_space=False), sort="Added", grid=False, closed_at=0)
(base / "history.json").write_text(json.dumps([shelf]))
PY
cargo build --locked
# Exercise the app and offline OCR payload after relocation. This debug
# package is private to the test and never uploaded as an installer.
PYTHONPATH=scripts/package python3 -B - "$dir" <<'STAGE'
import json, pathlib, shutil, sys, tomllib
import layout, targets
root = pathlib.Path(sys.argv[1])
app = root / 'layout/opt/readydrop'
app.mkdir(parents=True)
shutil.copy2('target/debug/readydrop', app)
shutil.copytree('target/debug/ocr-runtime', app / 'ocr-runtime')
release = json.loads(pathlib.Path('scripts/package/release.json').read_text())
version = tomllib.loads(pathlib.Path('Cargo.toml').read_text())['package']['version']
layout.linux(root / 'layout', root, 'qa', version, release['build'],
             dict(target=targets.native(), channel='internal', minimum=release['minimum'][targets.native()]))
STAGE
dpkg-deb -x "$dir/qa.deb" "$dir/extracted"
cmp target/debug/ocr-runtime/eng.traineddata "$dir/extracted/opt/readydrop/ocr-runtime/eng.traineddata"
"$dir/extracted/opt/readydrop/readydrop" --qa-redaction 2> "$dir/app.log" &
app=$!
trap 'kill "$app" 2>/dev/null || true; tail -15 "$dir/app.log"' EXIT
id=$(timeout 30 xdotool search --sync --onlyvisible --pid "$app" | head -1)
xdotool windowfocus "$id"
sleep 2
eval "$(xdotool getwindowgeometry --shell "$id")"
echo "Smart Redaction ${WIDTH}x${HEIGHT}"
test "$WIDTH" = 408
# The native destination picker occupies a single standard field row.
test "$HEIGHT" = 515
setup_height=$HEIGHT
xdotool key F1
sleep 0.3
eval "$(xdotool getwindowgeometry --shell "$id")"
test "$HEIGHT" = "$setup_height"
xdotool key Escape
xdotool key Tab
sleep 0.3
xdotool type --delay 80 sample
sleep 0.2
xdotool key Return
for n in {1..100}; do
    if grep -qx "Redaction scan 2 suggestions" "$dir/app.log"; then break; fi
    sleep 0.1
done
for n in {1..100}; do
    for candidate in $(xdotool search --onlyvisible --pid "$app"); do
        if [[ "$candidate" == "$id" ]]; then continue; fi
        eval "$(xdotool getwindowgeometry --shell "$candidate")"
        if ((WIDTH >= 804 && HEIGHT >= 420)); then review=$candidate; break 2; fi
    done
    sleep 0.1
done
xdotool windowfocus "$review"
echo "Review $WIDTH x $HEIGHT"
# Xvfb has no window manager. Check the relationship that keeps the review
# above its floating Shelf without making unrelated windows transient.
python3 - "$review" "$id" <<'PYTHON'
import ctypes as c
import sys

x = c.CDLL("libX11.so.6")
x.XOpenDisplay.restype = c.c_void_p
display = c.c_void_p(x.XOpenDisplay(None))
parent = c.c_ulong()
assert display and x.XGetTransientForHint(display, c.c_ulong(int(sys.argv[1])), c.byref(parent)), "Missing Review owner"
assert parent.value == int(sys.argv[2]), "Review belongs to the wrong Shelf"
print("Review transient for its owning Shelf")
PYTHON
xdotool mousemove --window "$review" "$((WIDTH-190))" 235
sleep 0.5
xdotool click 1
sleep 0.5
ffmpeg -loglevel error -f x11grab -window_id "$review" -i "$DISPLAY" -frames:v 1 -threads 1 -y "$RUNNER_TEMP/redaction.png"
grep -x "Redaction scan 2 suggestions" "$dir/app.log"
test ! -f "$RD_UPDATER_TEST_PROFILE/Results/Example - Redacted.md"
echo 'Tab, typing and Return found both custom matches without publishing before review'
