#!/usr/bin/env bash
# Keep the pointer, clipboard, and history inside a disposable display.
set -eu
unset WAYLAND_DISPLAY
xvfb-run -a bash -eu <<'TEST'
dir=$(mktemp -d)
export XDG_RUNTIME_DIR="$dir" XDG_DATA_HOME="$dir" LC_ALL=C
mkdir "$dir/Folder"
printf test > "$dir/a b#1.txt"
printf 'file://%s/a%%20b%%231.txt\r\nfile://%s/Folder\r\n' "$dir" "$dir" > "$dir/uris"
xclip -selection clipboard -t text/uri-list -i < "$dir/uris"

python3 - "$dir" <<'PY' &
import gi
import pathlib
import sys

gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, Gtk

def receive(widget, context, x, y, selection, info, time):
    (pathlib.Path(sys.argv[1]) / "received").write_bytes(selection.get_data())
    Gtk.drag_finish(context, True, False, time)

window = Gtk.Window()
window.set_default_size(360, 320)
window.move(60, 300)
window.drag_dest_set(Gtk.DestDefaults.ALL, [], Gdk.DragAction.COPY)
window.drag_dest_add_uri_targets()
window.connect("drag-data-received", receive)
window.show_all()
Gtk.main()
PY

target/debug/readydrop &
app=$!
id=$(timeout 30 xdotool search --sync --onlyvisible --pid "$app" | head -1)
xdotool windowfocus "$id"
sleep 0.5
xdotool key ctrl+v
for i in {1..50}; do
    if [[ $(xdotool getwindowname "$id") == "2 items" ]]; then break; fi
    sleep 0.1
done
[[ $(xdotool getwindowname "$id") == "2 items" ]]
eval "$(xdotool getwindowgeometry --shell "$id")"
sleep 0.5
xdotool mousemove $((X + 99)) $((Y + 94)) mousedown 1
sleep 0.2
xdotool mousemove $((X + 70)) $((Y + 99))
sleep 0.5
for i in {1..20}; do
    xdotool mousemove $((X + 70 + (180 - X - 70) * i / 20)) $((Y + 99 + (390 - Y - 99) * i / 20))
    sleep 0.07
done
sleep 0.3
xdotool mouseup 1
for i in {1..50}; do
    if [[ -s "$dir/received" ]]; then break; fi
    sleep 0.1
done
cmp "$dir/uris" "$dir/received"
[[ $(cat "$dir/a b#1.txt") == test && -d "$dir/Folder" ]]
TEST
