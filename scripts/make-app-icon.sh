#!/bin/sh
# Rebuilds Studio Record's icons from packaging/macos/icon/source.* (any image
# macOS can read, square, opaque). To change the icon: replace the source
# image, run this on a Mac with Xcode 26 or later, commit the results.
#
#   scripts/make-app-icon.sh
#
# Writes, in packaging/macos/icon/:
#   Assets.car, AppIcon.icns  the app icon (Finder, Dock, Applications).
#     Compiled by Apple's actool from the full-square artwork: macOS 26 and
#     later recognise it as a native icon and apply their own rounded mask.
#     (An icon that is already rounded is shown on a grey tile there instead.)
#   VolumeIcon.icns  the installer disk's icon, rounded with a soft shadow,
#     because disk icons are shown exactly as drawn.
set -eu
cd "$(dirname "$0")/.."

dir=packaging/macos/icon
source=$(ls "$dir"/source.* | head -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# 1. App icon: full-square art → asset catalog → Assets.car (+ AppIcon.icns).
catalog="$work/Assets.xcassets"
set_dir="$catalog/AppIcon.appiconset"
mkdir -p "$set_dir"
sips -s format png -z 1024 1024 "$source" --out "$work/square.png" > /dev/null
printf '{"info":{"author":"xcode","version":1}}\n' > "$catalog/Contents.json"
entries=""
for size in 16 32 128 256 512; do
  for scale in 1 2; do
    px=$((size * scale))
    name="icon_${size}x${size}@${scale}x.png"
    sips -z "$px" "$px" "$work/square.png" --out "$set_dir/$name" > /dev/null
    entries="$entries${entries:+,}{\"idiom\":\"mac\",\"size\":\"${size}x${size}\",\"scale\":\"${scale}x\",\"filename\":\"$name\"}"
  done
done
printf '{"images":[%s],"info":{"author":"xcode","version":1}}\n' "$entries" > "$set_dir/Contents.json"
mkdir "$work/compiled"
xcrun actool --compile "$work/compiled" --platform macosx --minimum-deployment-target 12.0 \
  --app-icon AppIcon --output-partial-info-plist "$work/partial.plist" \
  --output-format human-readable-text "$catalog" > /dev/null
cp "$work/compiled/Assets.car" "$work/compiled/AppIcon.icns" "$dir/"

# 2. Installer disk icon: rounded tile with shadow.
swift "$dir/make-volume-icon.swift" "$source" "$work/volume.png"
volume_set="$work/VolumeIcon.iconset"
mkdir "$volume_set"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$work/volume.png" --out "$volume_set/icon_${size}x${size}.png" > /dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$work/volume.png" --out "$volume_set/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$volume_set" -o "$dir/VolumeIcon.icns"

echo "Wrote $dir/Assets.car, $dir/AppIcon.icns and $dir/VolumeIcon.icns"
