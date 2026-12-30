#!/bin/sh
# Tries the built app on a real Mac: it must find a port, a held file, a held drive and what keeps the Mac awake.
# Run bundle.sh first. Leaves what it printed and a picture of the open menu in build/try.
set -eu
cd "$(dirname "$0")/.."
app="build/mac/What's using it.app"
out=build/try
rm -rf "$out"
mkdir -p "$out"
hold=$(mktemp -d)
echo hello > "$hold/draft.txt"
hdiutil create -quiet -size 5m -fs HFS+ -volname TryDrive "$hold/drive.dmg"
hdiutil attach -quiet -nobrowse "$hold/drive.dmg"
echo hello > /Volumes/TryDrive/on-drive.txt

python3 -m http.server 8123 --bind 127.0.0.1 >/dev/null 2>&1 & pids=$!
caffeinate -d & pids="$pids $!"
tail -f "$hold/draft.txt" >/dev/null & pids="$pids $!"
tail -f /Volumes/TryDrive/on-drive.txt >/dev/null & pids="$pids $!"
trap 'kill $pids 2>/dev/null || true; pkill -x WhatsUsingIt || true; sleep 1; hdiutil detach -quiet -force /Volumes/TryDrive || true; rm -rf "$hold"' EXIT
sleep 3

"$app/Contents/MacOS/WhatsUsingIt" --print "$hold/draft.txt" | tee "$out/found.txt"
failed=0
must() { grep -q -- "$1" "$out/found.txt" && echo "ok    $2" || { echo "FAIL  $2"; failed=1; }; }
must '8123' 'finds the port'
must 'only this Mac can connect' 'knows that others cannot reach it'
must 'caffeinate  Screen' 'finds what keeps the screen on'
must 'draft.txt' 'names the file'
must '^  tail' 'finds who holds the file'
must 'TryDrive  In use' 'finds the drive in use'

open "$app" --args --open
sleep 8
pgrep -x WhatsUsingIt >/dev/null && echo 'ok    the app keeps running' || { echo 'FAIL  the app stopped'; failed=1; }
# A picture for people to look at. Some Macs don't allow it, and that says nothing about the app.
screencapture -x "$out/menu.png" || echo 'no picture: screen recording is not allowed here'
exit $failed
