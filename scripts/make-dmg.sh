#!/bin/sh
# Builds the drag-to-Applications installer disk image.
#
#   scripts/make-dmg.sh <path/to/Studio Record.app> <out.dmg>
#
# Needs Python 3.11+ with scripts/dmg-requirements.txt installed (set PYTHON
# to use a specific interpreter). Signing and notarizing the .dmg is the
# release workflow's job; this only lays it out.
set -eu
cd "$(dirname "$0")/.."

app="${1:?path to Studio Record.app}"
out="${2:?output .dmg path}"
python="${PYTHON:-python3}"

[ -d "$app/Contents/MacOS" ] || { echo "not an app bundle: $app" >&2; exit 1; }
# The disk's own icon: rounded, since disk icons are shown exactly as drawn.
icon=packaging/macos/icon/VolumeIcon.icns

rm -f "$out"
"$python" -m dmgbuild \
  -s packaging/macos/dmg-settings.py \
  -D app="$app" \
  -D icon="$icon" \
  "Studio Record" "$out"

# The window must hold exactly the app and the Applications shortcut.
mount=$(mktemp -d)
hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$out" > /dev/null
trap 'hdiutil detach -quiet "$mount" 2>/dev/null || true; rmdir "$mount" 2>/dev/null || true' EXIT
[ -d "$mount/Studio Record.app" ] || { echo "app missing from the disk image" >&2; exit 1; }
[ "$(readlink "$mount/Applications")" = "/Applications" ] || { echo "Applications shortcut missing" >&2; exit 1; }
[ -f "$mount/.DS_Store" ] || { echo "window layout missing" >&2; exit 1; }
codesign --verify --deep --strict "$mount/Studio Record.app"
echo "Built $out"
