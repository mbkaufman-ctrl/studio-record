#!/bin/sh
# Builds "dist/Studio Record.app" (release) and signs it.
#
# Signing matters for permissions: macOS remembers "Allow camera" for one
# code signature. Ad-hoc signatures change with every build, so approvals
# seem to get stuck. This script signs with a stable identity — your
# Developer ID or Apple Development certificate if one is in the keychain
# (override with SIGN_IDENTITY=...), ad-hoc only as a last resort.
# For Developer ID distribution, use SIGN_TIMESTAMP=--timestamp.
set -e
cd "$(dirname "$0")/.."
cargo build --locked --release
APP="dist/Studio Record.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "${CARGO_TARGET_DIR:-target}/release/studio-record" "$APP/Contents/MacOS/studio-record"
cp packaging/macos/Info.plist "$APP/Contents/Info.plist"
# The icon Finder and the Dock show (scripts/make-app-icon.sh).
cp packaging/macos/icon/Assets.car packaging/macos/icon/AppIcon.icns "$APP/Contents/Resources/"
mkdir -p "$APP/Contents/Resources/Licenses"
cp LICENSE-MIT LICENSE-APACHE assets/fonts/*-OFL.txt "$APP/Contents/Resources/Licenses/"
# Keep native executable code in Contents/MacOS so nested signing and notarization cover it.
ENGINE="$APP/Contents/MacOS/ffmpeg"
scripts/build-recording-engine.sh "$ENGINE" "$APP/Contents/Resources/Licenses/FFmpeg"

# Optional: in-app updates. SPARKLE_FRAMEWORK points at Sparkle.framework from
# the official Sparkle release; SPARKLE_PUBLIC_ED_KEY is the base64 EdDSA
# public key that every update must be signed with. Both are needed: the app
# only starts its updater when the framework and the key are present.
SPARKLE="$APP/Contents/Frameworks/Sparkle.framework"
if [ -n "$SPARKLE_FRAMEWORK" ]; then
  if [ -z "$SPARKLE_PUBLIC_ED_KEY" ]; then
    echo "SPARKLE_FRAMEWORK needs SPARKLE_PUBLIC_ED_KEY" >&2
    exit 1
  fi
  mkdir -p "$APP/Contents/Frameworks"
  ditto "$SPARKLE_FRAMEWORK" "$SPARKLE"
  # The XPC services exist for sandboxed apps; Studio Record isn't one.
  rm -rf "$SPARKLE/Versions/B/XPCServices" "$SPARKLE/XPCServices"
  /usr/libexec/PlistBuddy -c "Add :SUPublicEDKey string $SPARKLE_PUBLIC_ED_KEY" "$APP/Contents/Info.plist"
fi

if [ -z "$SIGN_IDENTITY" ]; then
  SIGN_IDENTITY=$(security find-identity -v -p codesigning 2>/dev/null | grep -m1 "Developer ID Application" | sed -E 's/.*"(.*)"/\1/')
fi
if [ -z "$SIGN_IDENTITY" ]; then
  SIGN_IDENTITY=$(security find-identity -v -p codesigning 2>/dev/null | grep -m1 "Apple Development" | sed -E 's/.*"(.*)"/\1/')
fi
if [ -z "$SIGN_IDENTITY" ] && security find-identity -p codesigning | grep -q '"Studio Record Local Development"'; then
  SIGN_IDENTITY="Studio Record Local Development"
fi
codesign --force --options runtime "${SIGN_TIMESTAMP:---timestamp=none}" --sign "${SIGN_IDENTITY:--}" "$ENGINE"
# Exercise stdin, the recording container and the final MP4 remux before publishing.
smoke=$(mktemp -d)
trap 'rm -rf "$smoke"' EXIT
dd if=/dev/zero bs=16384 count=3 2>/dev/null | "$ENGINE" -v error -f rawvideo -pixel_format rgba -video_size 64x64 -i - -c:v mpeg4 "$smoke/video.mkv"
"$ENGINE" -v error -i "$smoke/video.mkv" -c copy "$smoke/recording.mp4"
"$ENGINE" -v error -xerror -i "$smoke/recording.mp4" -f null -
# Sparkle's nested code is signed inside-out, each piece on its own and never
# with the app's entitlements or --deep (sparkle-project.org/documentation/sandboxing).
if [ -d "$SPARKLE" ]; then
  for item in "$SPARKLE/Versions/B/Autoupdate" "$SPARKLE/Versions/B/Updater.app" "$SPARKLE"; do
    codesign --force --options runtime "${SIGN_TIMESTAMP:---timestamp=none}" --sign "${SIGN_IDENTITY:--}" "$item"
  done
fi
if [ "$SIGN_IDENTITY" = "Studio Record Local Development" ]; then
  /usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier org.studiorecord.desktop.development" "$APP/Contents/Info.plist"
  /usr/libexec/PlistBuddy -c "Set :CFBundleDisplayName Studio Record Development" "$APP/Contents/Info.plist"
  /usr/libexec/PlistBuddy -c "Set :CFBundleName Studio Record Development" "$APP/Contents/Info.plist"
  codesign --force --timestamp=none --sign "$SIGN_IDENTITY" "$APP"
  codesign --verify --deep --strict "$APP"
elif [ -n "$SIGN_IDENTITY" ]; then
  codesign --force --options runtime "${SIGN_TIMESTAMP:---timestamp=none}" --entitlements packaging/macos/entitlements.plist --sign "$SIGN_IDENTITY" "$APP"
  echo "Signed with a stable identity — permission approvals will stick across updates."
else
  codesign --force --sign - "$APP"
  echo "WARNING: ad-hoc signed. Camera approvals reset on every rebuild."
fi
if [ -n "$INSTALL" ]; then
  rm -rf "/Applications/Studio Record.app" && cp -R "$APP" /Applications/ && echo "Installed to /Applications"
fi
echo "Built $APP"
