#!/bin/sh
# Stamps the release version into Cargo.toml, Cargo.lock and Info.plist.
#
#   scripts/ci-set-version.sh <build-number>
#
# MAJOR.MINOR come from Cargo.toml; PATCH is the build number (the release
# workflow passes its run number). Every push to main therefore gets a higher
# version than the last one without anyone editing a file. To start a new
# series, set Cargo.toml to e.g. 0.4.0 — releases continue as 0.4.<build>.
#
# Only the CI checkout is changed; nothing is committed back.
# Prints the version on stdout.
set -eu
cd "$(dirname "$0")/.."

build="${1:?usage: ci-set-version.sh <build-number>}"
case "$build" in
  ''|*[!0-9]*) echo "build number must be digits, got: $build" >&2; exit 1 ;;
esac

current=$(sed -n 's/^version = "\([0-9]*\.[0-9]*\)\.[0-9]*"$/\1/p' Cargo.toml | head -1)
if [ -z "$current" ]; then
  echo "could not read MAJOR.MINOR from Cargo.toml" >&2
  exit 1
fi
version="$current.$build"

# Cargo.toml: the first `version = ` line is the [package] version.
perl -0pi -e 's/^version = "[^"]*"/version = "'"$version"'"/m' Cargo.toml
# Cargo.lock: only this package's entry, so --locked builds still pass.
perl -0pi -e 's/(name = "studio-record"\nversion = )"[^"]*"/$1"'"$version"'"/' Cargo.lock
# Info.plist: what Finder, Gatekeeper and the updater see.
plist=packaging/macos/Info.plist
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $version" "$plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $version" "$plist"

grep -q "^version = \"$version\"" Cargo.toml
grep -q "version = \"$version\"" Cargo.lock
echo "$version"
