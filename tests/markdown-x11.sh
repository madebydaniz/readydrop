#!/usr/bin/env bash
# Run only under a disposable Xvfb display, with a compile-time lab profile.
set -euo pipefail
unset WAYLAND_DISPLAY
dir=$(mktemp -d)
export XDG_RUNTIME_DIR="$dir" XDG_DATA_HOME="$dir" LC_ALL=C.UTF-8
export RD_UPDATER_TEST_PROFILE="$dir/ReadyDrop"
mkdir -p "$RD_UPDATER_TEST_PROFILE"
python3 - <<'PY'
import json, os, pathlib, uuid
base = pathlib.Path(os.environ["RD_UPDATER_TEST_PROFILE"])
files = ["Notes.docx", "Budget.xlsx", "Table.pdf", "Columns.pdf"]
shelf = dict(id=str(uuid.uuid4()), open=True, title="Markdown", folders=[],
             paths=[str(pathlib.Path("tests/markdown", f).resolve()) for f in files],
             settings=dict(name="Markdown", pinned=True, color=5, own_space=False),
             sort="Added", grid=False, closed_at=0)
(base / "history.json").write_text(json.dumps([shelf]))
PY
cargo build --locked
target/debug/readydrop --qa-markdown 2> "$dir/app.log" &
app=$!
trap 'kill "$app" 2>/dev/null || true; tail -30 "$dir/app.log"' EXIT
id=$(timeout 30 xdotool search --sync --onlyvisible --pid "$app" | head -1)
xdotool windowfocus "$id"
for n in {1..100}; do
    eval "$(xdotool getwindowgeometry --shell "$id")"
    if [[ $WIDTH == 408 ]] && grep -qx "Markdown scan height $HEIGHT" "$dir/app.log"; then break; fi
    sleep 0.1
done
sleep 1
eval "$(xdotool getwindowgeometry --shell "$id")"
echo "Markdown Quick Action ${WIDTH}x${HEIGHT}"
ffmpeg -loglevel error -f x11grab -window_id "$id" -i "$DISPLAY" -frames:v 1 -threads 1 -y "$RUNNER_TEMP/markdown.png"
[[ $WIDTH == 408 ]]
grep -x "Markdown scan height $HEIGHT" "$dir/app.log"
# Choose Inputs, clear the original batch and pick two rows. Restore the
# full selection before the existing four-output comparison.
click_in_panel() {
    xdotool mousemove --window "$id" "$1" "$2"
    sleep 0.15
    xdotool click 1
    sleep 0.3
}
click_in_panel 156 39
click_in_panel 141 114
click_in_panel 54 164
click_in_panel 54 220
ffmpeg -loglevel error -f x11grab -window_id "$id" -i "$DISPLAY" -frames:v 1 -threads 1 -y "$RUNNER_TEMP/markdown-selection.png"
click_in_panel 55 114
click_in_panel 358 31
xdotool mousemove --window "$id" 356 31
sleep 0.2
xdotool click 1
for n in {1..150}; do
    if [[ $(find "$RD_UPDATER_TEST_PROFILE" -name '*.md' | wc -l) == 4 ]]; then break; fi
    sleep 0.2
done
for name in Notes Budget Table Columns; do
    cmp "tests/markdown/expected/$name.md" "$RD_UPDATER_TEST_PROFILE/Results/$name.md"
done
echo 'Quick Apply produced all four Markdown references'
