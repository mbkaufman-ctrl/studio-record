#!/bin/sh
# Writes the Sparkle appcast for one release to stdout.
#
#   printf '%s' "$SPARKLE_ED_PRIVATE_KEY" | \
#     SIGN_UPDATE=…/bin/sign_update scripts/ci-appcast.sh <version> <zip> <download-url> <notes.md>
#
# The appcast holds only the newest release: Sparkle needs nothing older to
# update any installed version. It is published as a release asset, so
# .../releases/latest/download/appcast.xml always describes the latest build.
set -eu

version="${1:?version}"
zip="${2:?zip}"
url="${3:?download url}"
notes="${4:?release notes file}"
sign_update="${SIGN_UPDATE:?path to the Sparkle sign_update tool}"

case "$version" in
  ''|*[!0-9.]*) echo "unexpected version: $version" >&2; exit 1 ;;
esac
case "$url" in
  https://*) ;;
  *) echo "download URL must be https: $url" >&2; exit 1 ;;
esac

# Prints: sparkle:edSignature="…" length="…"
signature=$("$sign_update" --ed-key-file - "$zip")
printf '%s' "$signature" | grep -Eq '^sparkle:edSignature="[A-Za-z0-9+/=]+" length="[0-9]+"$' \
  || { echo "unexpected sign_update output" >&2; exit 1; }

published=$(LC_ALL=C date -u '+%a, %d %b %Y %H:%M:%S +0000')
# Release notes are Markdown (Sparkle 2.9+, macOS 12+), kept verbatim in CDATA.
split_cdata_end='s/]]>/]]]]><![CDATA[>/g'
body=$(sed "$split_cdata_end" "$notes")

cat <<EOF
<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>Studio Record</title>
    <item>
      <title>Studio Record $version</title>
      <pubDate>$published</pubDate>
      <sparkle:version>$version</sparkle:version>
      <sparkle:shortVersionString>$version</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>12.0.0</sparkle:minimumSystemVersion>
      <sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements>
      <description sparkle:format="markdown"><![CDATA[$body]]></description>
      <enclosure url="$url" type="application/octet-stream" $signature />
    </item>
  </channel>
</rss>
EOF
