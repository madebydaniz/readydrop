#!/usr/bin/env bash
# Keep the pointer, clipboard, and history inside a disposable display.
set -eu
unset WAYLAND_DISPLAY
for scenario in files text; do
SCENARIO="$scenario" xvfb-run -a bash -eu <<'TEST'
dir=$(mktemp -d)
export XDG_RUNTIME_DIR="$dir" XDG_DATA_HOME="$dir" LC_ALL=C.UTF-8
# Start directly on the Shelf in this disposable profile.
mkdir "$dir/ReadyDrop"
printf '"Completed"\n' > "$dir/ReadyDrop/first-run-v1.json"
echo "X11 scenario $SCENARIO"
if [[ $SCENARIO == files ]]; then
    mkdir "$dir/Folder"
    printf test > "$dir/a b#1.txt"
    printf 'file://%s/a%%20b%%231.txt\r\nfile://%s/Folder\r\n' "$dir" "$dir" > "$dir/uris"
    xclip -selection clipboard -t text/uri-list -i < "$dir/uris"
    expected="2 items"
else
    printf 'ReadyDrop 2026\nمی‌نویسم ۱۲۳' > "$dir/text"
    xclip -selection clipboard -t UTF8_STRING -i < "$dir/text"
    expected="1 item"
fi

python3 - "$dir" <<'PY' &
import gi
import os
import pathlib
import sys

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, Gtk

def receive(widget, context, x, y, selection, info, time):
    dest = pathlib.Path(sys.argv[1])
    if os.environ["SCENARIO"] == "text":
        (dest / "received-text").write_text(selection.get_text(), encoding="utf-8")
    else:
        (dest / "received").write_bytes(selection.get_data())
    Gtk.drag_finish(context, True, False, time)

window = Gtk.Window()
window.set_default_size(360, 320)
window.move(60, 300)
window.drag_dest_set(Gtk.DestDefaults.ALL, [], Gdk.DragAction.COPY)
if os.environ["SCENARIO"] == "text":
    window.drag_dest_add_text_targets()
else:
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
for i in {1..80}; do
    title=$(xdotool getwindowname "$id")
    [[ "$title" == "$expected" ]] && break
    sleep 0.1
done
echo "Shelf after paste: $title"
[[ "$title" == "$expected" ]]
drag_to_peer() {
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
        if [[ -s "$1" ]]; then return; fi
        sleep 0.1
    done
    echo "No drop received in $1" >&2
    return 1
}
if [[ $SCENARIO == files ]]; then
    drag_to_peer "$dir/received"
    cmp "$dir/uris" "$dir/received"
    [[ $(cat "$dir/a b#1.txt") == test && -d "$dir/Folder" ]]
else
    # Change the owner first so a no-op Copy cannot pass a round trip.
    cmp "$dir/text" "$dir"/ReadyDrop/Content/v1/*/Text-*.txt
    printf sentinel | xclip -selection clipboard -t UTF8_STRING -i
    sleep 0.3
    [[ $(xclip -selection clipboard -t UTF8_STRING -o) == sentinel ]]
    xdotool windowfocus "$id"
    xdotool key ctrl+c
    for i in {1..50}; do
        sleep 0.1
        timeout 2 xclip -selection clipboard -t UTF8_STRING -o > "$dir/copied" || continue
        cmp -s "$dir/text" "$dir/copied" && break
    done
    cmp "$dir/text" "$dir/copied"
    echo "X11 multiline clipboard round trip passed"
    drag_to_peer "$dir/received-text"
    cmp "$dir/text" "$dir/received-text"
fi
echo "X11 drag to GTK passed for $SCENARIO"
TEST
done
