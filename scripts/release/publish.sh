#!/usr/bin/env bash
# Points Ore's release feed in the khonlabs/updates checkout at a release that macos.sh, windows.sh and
# linux.sh built into one folder: a page with the release notes and a link to each download in
# public/ore/releases/, then the two feeds that name the updater's download for each kind of computer,
# last. The files themselves are the assets of ore-rune's GitHub release v<version>, which must be up
# before the feeds name them; the feeds hold only the latest release, so the page of the one before is
# taken out. Commits and pushes nothing: CI's publish job does that, or you do.
#
#   public/ore/stable/latest.json   what Ore reads (rune-update, through crates/ore-update), served as
#                                   https://updates.khonlabs.com/ore/stable/latest.json: a schema 1
#                                   manifest built and signed by Rune's own rune-update-sign, as app
#                                   "ore", artifact "desktop", channel "stable". Each download in it is
#                                   signed with Khon Labs' update key, and a copy of Ore takes one only
#                                   when that signature holds against the public key built into it.
#   public/ore/release.json         the feed copies of Ore from before rune-update read, kept as it was
#                                   so they still find the release that moves them onto latest.json.
#
# Targets in latest.json, the keys rune-update looks for on each kind of computer:
#   darwin-aarch64       the Mac zip (Ore.app alone, which the updater unpacks with ditto)
#   macos-arm64-dmg      the DMG, which a Mac copy that can't replace itself offers to download
#   windows-x64          the Windows zip (ore.exe and its notices, which the updater puts in place)
#   windows-x64-setup    the installer, for a first install and for a copy that can't update itself
#   linux-x64-appimage   the AppImage, which is Linux's update as it is
#
# Usage: scripts/release/publish.sh <folder>      (default target/dist/<version>)
# UPDATES_DIR: the khonlabs/updates checkout, by default beside the ore folder this repo is in.
# ORE_UPDATE_SIGNING_KEY: Khon Labs' update signing seed, in base64 as `rune-update-sign keygen` writes
# it (scripts/release/setup-secrets.sh sets it for CI). Without it nothing is written: a feed is never
# published unsigned.
# rune-update-sign, at the rev Cargo.toml pins Rune to (or set RUNE_UPDATE_SIGN to it):
#   cargo install --locked --git https://github.com/anomalyco/rune --rev "$(scripts/release/rune-rev.sh)" rune-update \
#     --features manifest-sign --bin rune-update-sign
#
# The notes are ReleaseNotes/<version>.html: an HTML fragment (no <html>/<body>), published as the page,
# which both feeds name as the release's notes.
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
STABLE_DIR="$FEED_DIR/stable"
FEED_URL="https://updates.khonlabs.com/ore"
# Who latest.json is for: copies of Ore check all three before they read a word more of it.
MANIFEST_APP="ore"
MANIFEST_ARTIFACT="desktop"
MANIFEST_CHANNEL="stable"

fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

VERSION="${VERSION:-$("$ROOT/scripts/release/version.sh")}"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "version $VERSION isn't major.minor.patch"
DIST="${1:-$ROOT/target/dist/$VERSION}"
# Where the release's files are downloaded from: its GitHub release's assets.
DOWNLOAD_URL="${DOWNLOAD_URL:-https://github.com/khonlabs/ore-rune/releases/download/v$VERSION}"
NOTES="$ROOT/ReleaseNotes/$VERSION.html"
[[ -d "$DIST" ]] || fail "no release built at $DIST"
[[ -d "$FEED_DIR" ]] || fail "feed folder $FEED_DIR not found (set UPDATES_DIR to the khonlabs/updates checkout)"
[[ -f "$NOTES" ]] || fail "release notes ReleaseNotes/$VERSION.html not found"
for platform in macos windows linux; do
  [[ ! -e "$DIST/QUICK-$platform" ]] || fail "the $platform build in $DIST was made to try the build, with release-quick; build it with release"
done

# Signed, or not at all.
SIGN="${RUNE_UPDATE_SIGN:-$(command -v rune-update-sign || true)}"
[[ -n "$SIGN" && -x "$SIGN" ]] \
  || fail 'rune-update-sign not found (cargo install --locked --git https://github.com/anomalyco/rune --rev "$(scripts/release/rune-rev.sh)" rune-update --features manifest-sign --bin rune-update-sign), or set RUNE_UPDATE_SIGN to it'
[[ -n "${ORE_UPDATE_SIGNING_KEY:-}" ]] \
  || fail "ORE_UPDATE_SIGNING_KEY isn't set: the feed is published signed or not at all (scripts/release/setup-secrets.sh)"

# Release order for rune-update, which takes only a manifest whose sequence is above the last it read:
# major.minor.patch as one number, so minor and patch each stay under 1000.
sequence_of() {
  local major minor patch
  IFS=. read -r major minor patch <<<"$1"
  (( 10#$minor < 1000 && 10#$patch < 1000 )) || fail "version $1: minor and patch must stay under 1000 for the feed's sequence"
  echo $(( 10#$major * 1000000 + 10#$minor * 1000 + 10#$patch ))
}
SEQUENCE="$(sequence_of "$VERSION")"

# Each kind of computer: the updater's download and the download for a first install, all required.
DMG="$APP_NAME-$VERSION.dmg"
SETUP="$APP_NAME-$VERSION-windows-x64-setup.exe"
MAC_ZIP="$APP_NAME-$VERSION-macos-arm64.zip"
WIN_ZIP="$APP_NAME-$VERSION-windows-x64.zip"
# Linux's download for a first install and for the updater both.
APPIMAGE="$APP_NAME-$VERSION-linux-x64.AppImage"
PAGE="$APP_NAME-$VERSION.html"
PAGE_URL="$FEED_URL/releases/$PAGE"
for name in "$DMG" "$MAC_ZIP" "$SETUP" "$WIN_ZIP" "$APPIMAGE"; do
  [[ -f "$DIST/$name" ]] || fail "$name isn't in $DIST; build the Mac's, Windows' and Linux's files first"
done
[[ ! -e "$RELEASES_DIR/$PAGE" ]] || fail "$PAGE is already in the feed; raise the version"

# Both feeds only move forward.
python3 - "$VERSION" "$SEQUENCE" "$FEED_DIR/release.json" "$STABLE_DIR/latest.json" <<'PY'
import json, os, sys
version, sequence, old_feed, manifest = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
parts = lambda v: tuple(int(p) for p in v.split("."))
if os.path.exists(old_feed):
    live = json.load(open(old_feed))["version"]
    if parts(live) >= parts(version):
        sys.exit(f"error: release.json already offers Ore {live}; raise the version past it")
if os.path.exists(manifest):
    doc = json.load(open(manifest))
    live, live_sequence = doc["release"]["version"], doc["sequence"]
    if parts(live) >= parts(version) or live_sequence >= sequence:
        sys.exit(f"error: latest.json already offers Ore {live} (sequence {live_sequence}); raise the version past it")
PY

SCRATCH="$(mktemp -d)"
FRESH_MANIFEST="$STABLE_DIR/.latest.json.new"
trap 'rm -rf "$SCRATCH"; rm -f "$FRESH_MANIFEST"' EXIT

# `--target <key>=<file>@<url>`: rune-update-sign hashes the file and signs its length and SHA-256 for
# that key, with the URL it is downloaded from.
target() { printf '%s=%s@%s' "$1" "$DIST/$2" "$DOWNLOAD_URL/$2"; }

# latest.json first, before anything in the checkout changes: a missing or wrong key stops here.
"$SIGN" manifest \
  --app "$MANIFEST_APP" \
  --artifact "$MANIFEST_ARTIFACT" \
  --channel "$MANIFEST_CHANNEL" \
  --version "$VERSION" \
  --sequence "$SEQUENCE" \
  --notes "$PAGE_URL" \
  --key-env ORE_UPDATE_SIGNING_KEY \
  --target "$(target darwin-aarch64 "$MAC_ZIP")" \
  --target "$(target macos-arm64-dmg "$DMG")" \
  --target "$(target windows-x64 "$WIN_ZIP")" \
  --target "$(target windows-x64-setup "$SETUP")" \
  --target "$(target linux-x64-appimage "$APPIMAGE")" \
  --out "$SCRATCH/latest.json"

# What rune-update-sign wrote, read back as a copy of Ore reads it: for Ore, on the stable channel, this
# version and sequence, and each download as it is in $DIST, signed.
python3 - "$SCRATCH/latest.json" "$MANIFEST_APP" "$MANIFEST_ARTIFACT" "$MANIFEST_CHANNEL" "$VERSION" "$SEQUENCE" \
  "$DIST" "$DOWNLOAD_URL" \
  darwin-aarch64="$MAC_ZIP" macos-arm64-dmg="$DMG" windows-x64="$WIN_ZIP" windows-x64-setup="$SETUP" \
  linux-x64-appimage="$APPIMAGE" <<'PY'
import hashlib, json, os, sys
path, app, artifact, channel, version, sequence, dist, download_url, *targets = sys.argv[1:]
doc = json.load(open(path))
def check(ok, what):
    if not ok:
        sys.exit(f"error: the signed latest.json {what}")
check(doc.get("schema") == 1, "isn't schema 1")
check((doc.get("app"), doc.get("artifact"), doc.get("channel")) == (app, artifact, channel), f"isn't for {app}/{artifact}/{channel}")
check(doc.get("sequence") == int(sequence), f"doesn't carry sequence {sequence}")
release = doc.get("release", {})
check(release.get("version") == version, f"doesn't offer {version}")
expected = dict(t.split("=", 1) for t in targets)
check(set(release.get("targets", {})) == set(expected), f"names {sorted(release.get('targets', {}))}, not {sorted(expected)}")
for key, name in expected.items():
    entry = release["targets"][key]
    data = open(os.path.join(dist, name), "rb").read()
    check(entry.get("url") == f"{download_url}/{name}", f"points {key} somewhere other than {name}")
    check(entry.get("size") == len(data) and entry.get("sha256") == hashlib.sha256(data).hexdigest(), f"doesn't match {name} for {key}")
    check(bool(entry.get("signature")), f"leaves {key} unsigned")
PY

mkdir -p "$RELEASES_DIR" "$STABLE_DIR"

# The page, then the feeds last and whole: a copy of Ore that reads a feed finds every file it names in
# place.
python3 - "$VERSION" "$FEED_DIR" "$RELEASES_DIR" "$FEED_URL" "$DOWNLOAD_URL" "$DIST" "$NOTES" "$DMG" "$SETUP" "$MAC_ZIP" "$WIN_ZIP" "$APPIMAGE" "$PAGE" <<'PY'
import hashlib, html, json, os, sys

version, feed_dir, releases, feed_url, download_url, dist, notes, dmg, setup, mac_zip, win_zip, appimage, page = sys.argv[1:]
link = lambda name: html.escape(f"{download_url}/{name}")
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
  <li><a href="{link(dmg)}">Download for Mac</a>: Apple silicon, macOS 13 or later</li>
  <li><a href="{link(setup)}">Download for Windows</a>: 64-bit, Windows 10 or later</li>
  <li><a href="{link(appimage)}">Download for Linux</a>: an AppImage for 64-bit PCs (x86_64), on Ubuntu 22.04, Debian 12, Fedora 36 or later; mark it as a program to open it</li>
</ul>
""")
    out.write(open(notes, encoding="utf-8").read())
    out.write("\n</body>\n</html>\n")

# The feed of copies from before rune-update, as they read it.
def download(name):
    data = open(os.path.join(dist, name), "rb").read()
    return {"url": f"{download_url}/{name}", "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}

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

# latest.json last, whole: copied beside it, then renamed over it.
cp "$SCRATCH/latest.json" "$FRESH_MANIFEST"
mv -f "$FRESH_MANIFEST" "$STABLE_DIR/latest.json"

# Only the latest release stays: its page. Downloads live on GitHub.
find "$RELEASES_DIR" -maxdepth 1 -type f ! -name "$PAGE" -delete

echo "Pointed $FEED_DIR at Ore $VERSION (sequence $SEQUENCE), downloaded from $DOWNLOAD_URL:"
ls -l "$RELEASES_DIR" "$FEED_DIR/release.json" "$STABLE_DIR/latest.json"
