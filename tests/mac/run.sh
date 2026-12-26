#!/bin/bash
# Drives the built app on a Mac and leaves pictures and logs in results/.
set -u
cd "$(dirname "$0")/../.."
mkdir -p results; R=$PWD/results
SHOTS=/tmp/shots; mkdir -p $SHOTS
SHELF="$HOME/Library/Application Support/Notch Shelf"
fail=0
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; fail=1; fi | tee -a "$R/summary.txt"; eval "$2" || fail=1; }
snap() { screencapture -x -t jpg "$R/$1.jpg"; }
items() { find "$SHELF/Items" -type f 2>/dev/null | wc -l | tr -d ' '; }

swiftc -O tests/mac/mouse.swift -o /tmp/mouse
read -r W H <<< "$(/tmp/mouse size)"; echo "screen $W x $H"; sw_vers
MID=$((W / 2))
defaults write com.apple.screencapture location $SHOTS
defaults write com.apple.screencapture show-thumbnail -bool false
defaults write app.notchshelf.NotchShelf askedAboutInstant -bool true
APP="$PWD/dist/Notch Shelf.app"
codesign --verify --deep --strict --verbose=2 "$APP"; check "signature valid" "codesign --verify --deep --strict '$APP'"
start() { open --env NOTCH_SHELF_TEST=1 "$APP"; sleep 3; }
running() { pgrep -x notch-shelf >/dev/null; }

/tmp/mouse move 300 700
start; check "starts" running
snap 01-closed
/tmp/mouse move $MID 5; sleep 1; snap 02-hover-empty
/tmp/mouse move 300 700; sleep 1.5; snap 03-closed-again

screencapture -x -R 200,300,700,450 "$SHOTS/Snímek obrazovky.png"
xattr -l "$SHOTS/Snímek obrazovky.png" | cut -c1-80 | head
TAG=com.apple.metadata:kMDItemIsScreenCapture
xattr -p $TAG "$SHOTS/Snímek obrazovky.png" >/dev/null 2>&1 || {
  echo "tagging by hand"; xattr -wx $TAG 62706C6973743030090800000000000001010000000000000001000000000000000000000000000000 09 2>/dev/null
  xattr -w $TAG 1 "$SHOTS/Snímek obrazovky.png"; }
for i in 1 2 3 4 5 6 7 8 9 10 11 12; do snap "04-flight-$i"; done
sleep 1; check "screenshot added" '[ "$(items)" = 1 ]'
/tmp/mouse move $MID 5; sleep 1; snap 05-one-item

# First tile's centre, from the notch height the app logged.
NH=$(sed -n 's/.*notch Rect {.* h: \([0-9]*\).*/\1/p' "$HOME/Library/Logs/Notch Shelf.log" | tail -1)
TX=$((MID - 300 + 18 + 64)); TY=$((NH + 8 + 42)); echo "tile at $TX,$TY"
/tmp/mouse move $TX $TY; sleep 0.6; snap 06-tile-hover
rm -f "$HOME/Desktop/"*.png
/tmp/mouse drag $TX $TY $((MID + 100)) $((H - 300)); sleep 2; snap 07-dragged-out
ls -la "$HOME/Desktop"
check "drag out copies to Desktop" 'ls "$HOME/Desktop/"*.png >/dev/null 2>&1'
check "shelf keeps its copy" '[ "$(items)" = 1 ]'

/tmp/mouse drag $((MID + 100)) $((H - 300)) $MID 8 & sleep 1.9; snap 08-dragging-in; wait $!
sleep 1; snap 09-dropped
check "drag in adds a file" '[ "$(items)" = 2 ]'

/tmp/mouse move 300 700
check "still running" running
pkill -x notch-shelf; sleep 1; start
/tmp/mouse move $MID 5; sleep 1.2; snap 10-after-restart
check "items survive restart" '[ "$(items)" -ge 1 ] && running'
cp "$HOME/Library/Logs/Notch Shelf.log" "$R/app.log"; cp "$HOME/Library/Logs/DiagnosticReports/"*notch* "$R/" 2>/dev/null
echo "--- app log"; cat "$R/app.log"
! grep -q FAIL "$R/summary.txt"
