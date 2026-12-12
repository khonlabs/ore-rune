#!/usr/bin/env bash
# Adds a release that macos.sh, windows.sh and linux.sh built into one folder to Ore's release feed in
# the khonlabs/updates checkout: each file into public/ore/releases/, a page with the release notes and
# a link to each download, and public/ore/release.json last, naming the updater's download for each
# kind of computer (crates/ore-update): a zip for Macs and PCs, the AppImage itself for Linux. Commits and pushes nothing: CI's publish job does that, or you do.
#
# Usage: scripts/release/publish.sh <folder>      (default target/dist/<version>)
# UPDATES_DIR: the khonlabs/updates checkout, by default beside the ore folder this repo is in.
#
# The notes are ReleaseNotes/<version>.html: an HTML fragment (no <html>/<body>), published as the page.
# The release workflow picks the version and writes the notes when no pull request did
# (.github/workflows/release.yml); by hand, set VERSION or raise Cargo.toml's and write them first.
#
# The files go in public/ore/releases/, not beside the Swift app's Sparkle feed in public/ore/: Sparkle's
# generate_appcast adds every archive in that folder to its appcast, and would offer this build to the
# Swift app's copies.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
APP_NAME="Ore"
UPDATES_DIR="${UPDATES_DIR:-$(cd "$ROOT/../.." && pwd)/updates}"
FEED_DIR="$UPDATES_DIR/public/ore"
RELEASES_DIR="$FEED_DIR/releases"
FEED_URL="https://updates.khonlabs.com/ore"

fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

VERSION="${VERSION:-$("$ROOT/scripts/release/version.sh")}"
DIST="${1:-$ROOT/target/dist/$VERSION}"
NOTES="$ROOT/ReleaseNotes/$VERSION.html"
[[ -d "$DIST" ]] || fail "no release built at $DIST"
[[ -d "$FEED_DIR" ]] || fail "feed folder $FEED_DIR not found (set UPDATES_DIR to the khonlabs/updates checkout)"
[[ -f "$NOTES" ]] || fail "release notes ReleaseNotes/$VERSION.html not found"
for platform in macos windows linux; do
  [[ ! -e "$DIST/QUICK-$platform" ]] || fail "the $platform build in $DIST was made to try the build, with release-quick; build it with release"
done

# Each kind of computer: the updater's zip and the download for a first install, both required.
DMG="$APP_NAME-$VERSION.dmg"
SETUP="$APP_NAME-$VERSION-windows-x64-setup.exe"
MAC_ZIP="$APP_NAME-$VERSION-macos-arm64.zip"
WIN_ZIP="$APP_NAME-$VERSION-windows-x64.zip"
# Linux's download for a first install and for the updater both.
APPIMAGE="$APP_NAME-$VERSION-linux-x64.AppImage"
PAGE="$APP_NAME-$VERSION.html"
for name in "$DMG" "$MAC_ZIP" "$SETUP" "$WIN_ZIP" "$APPIMAGE"; do
  [[ -f "$DIST/$name" ]] || fail "$name isn't in $DIST; build the Mac's, Windows' and Linux's files first"
done
# Released files are cached forever, so none may be reused.
for name in "$DMG" "$MAC_ZIP" "$SETUP" "$WIN_ZIP" "$APPIMAGE" "$PAGE"; do
  [[ ! -e "$RELEASES_DIR/$name" ]] || fail "$name is already in the feed; raise the version"
done

# The feed only moves forward.
python3 - "$VERSION" "$FEED_DIR/release.json" <<'PY'
import json, os, sys
version, feed = sys.argv[1:]
parts = lambda v: tuple(int(p) for p in v.split("."))
if os.path.exists(feed):
    live = json.load(open(feed))["version"]
    if parts(live) >= parts(version):
        sys.exit(f"error: the feed already offers Ore {live}; raise the version past it")
PY

mkdir -p "$RELEASES_DIR"
cp "$DIST/$DMG" "$DIST/$MAC_ZIP" "$DIST/$SETUP" "$DIST/$WIN_ZIP" "$DIST/$APPIMAGE" "$RELEASES_DIR/"

# The page, then the feed last and whole: a copy of Ore that reads the feed finds every file it names in
# place.
python3 - "$VERSION" "$FEED_DIR" "$RELEASES_DIR" "$FEED_URL" "$NOTES" "$DMG" "$SETUP" "$MAC_ZIP" "$WIN_ZIP" "$APPIMAGE" "$PAGE" <<'PY'
import hashlib, html, json, os, sys

version, feed_dir, releases, feed_url, notes, dmg, setup, mac_zip, win_zip, appimage, page = sys.argv[1:]
feed = os.path.join(feed_dir, "release.json")

name = f"Ore {html.escape(version)}"
with open(os.path.join(releases, page), "w", encoding="utf-8") as out:
    out.write(f"""<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>What’s new in {name}</title>
<style>body {{ font: 16px/1.5 system-ui, sans-serif; max-width: 40rem; margin: 3rem auto; padding: 0 1rem }}</style>
<body>
<h1>{name}</h1>
<ul class="downloads">
  <li><a href="{html.escape(dmg)}">Download for Mac</a>: Apple silicon, macOS 13 or later</li>
  <li><a href="{html.escape(setup)}">Download for Windows</a>: 64-bit, Windows 10 or later</li>
  <li><a href="{html.escape(appimage)}">Download for Linux</a>: an AppImage for 64-bit PCs (x86_64), on Ubuntu 22.04, Debian 12, Fedora 36 or later; mark it as a program to open it</li>
</ul>
""")
    out.write(open(notes, encoding="utf-8").read())
    out.write("\n</body>\n</html>\n")

def download(name):
    data = open(os.path.join(releases, name), "rb").read()
    return {"url": f"{feed_url}/releases/{name}", "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}

release = {
    "version": version,
    "page": f"{feed_url}/releases/{page}",
    "notes": f"{feed_url}/releases/{page}",
    "downloads": {"macos-arm64": download(mac_zip), "windows-x64": download(win_zip), "linux-x64": download(appimage)},
}
fresh = feed + ".new"
with open(fresh, "w") as out:
    json.dump(release, out, indent=2)
    out.write("\n")
os.replace(fresh, feed)
PY

echo "Added Ore $VERSION to $FEED_DIR:"
ls -l "$RELEASES_DIR/$DMG" "$RELEASES_DIR/$MAC_ZIP" "$RELEASES_DIR/$SETUP" "$RELEASES_DIR/$WIN_ZIP" "$RELEASES_DIR/$APPIMAGE" \
  "$RELEASES_DIR/$PAGE" "$FEED_DIR/release.json"
