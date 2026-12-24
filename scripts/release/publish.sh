#!/usr/bin/env bash
# Points Ore's release feed in the khonlabs/updates checkout at a release that macos.sh, windows.sh and
# linux.sh built into one folder, with the patches patches.sh made there, if any: a page with the
# release notes and a link to each download in public/ore/releases/, then the two feeds that name the
# updater's download for each kind of computer, last (feed.py). The files themselves are the assets of
# ore-rune's GitHub release v<version>, which must be up before the feeds name them; the feeds hold
# only the latest release, so the page of the one before is taken out. Commits and pushes nothing: CI's
# publish job does that, or you do.
#
#   public/ore/stable/latest.json   what Ore reads (rune-update, through crates/ore-update), served as
#                                   https://updates.khonlabs.com/ore/stable/latest.json: a schema 1
#                                   manifest built and signed by Rune's own rune-update-sign, as app
#                                   "ore", artifact "desktop", channel "stable". Each download and each
#                                   patch in it is signed with Khon Labs' update key, and a copy of Ore
#                                   takes one only when that signature holds against the public key
#                                   built into it. What each target in it is: common.sh.
#   public/ore/release.json         the feed copies of Ore from before rune-update read, kept as it was
#                                   so they still find the release that moves them onto latest.json.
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
source "$(dirname "$0")/common.sh"

UPDATES_DIR="${UPDATES_DIR:-$(cd "$ROOT/../.." && pwd)/updates}"
FEED_DIR="$UPDATES_DIR/public/ore"
release "${VERSION:-$("$ROOT/scripts/release/version.sh")}"
DIST="${1:-$ROOT/target/dist/$VERSION}"
DOWNLOAD_URL="${DOWNLOAD_URL:-$RELEASES_URL/v$VERSION}"
NOTES="$ROOT/ReleaseNotes/$VERSION.html"

[[ -d "$DIST" ]] || fail "no release built at $DIST"
[[ -d "$FEED_DIR" ]] || fail "feed folder $FEED_DIR not found (set UPDATES_DIR to the khonlabs/updates checkout)"
[[ -f "$NOTES" ]] || fail "release notes ReleaseNotes/$VERSION.html not found"
for platform in macos windows linux; do
  [[ ! -e "$DIST/QUICK-$platform" ]] || fail "the $platform build in $DIST was made to try the build, with release-quick; build it with release"
done
for file in "${TARGETS[@]#*=}"; do
  [[ -f "$DIST/$file" ]] || fail "$file isn't in $DIST; build the Mac's, Windows' and Linux's files first"
done

# Signed, or not at all.
SIGN="${RUNE_UPDATE_SIGN:-$(command -v rune-update-sign || true)}"
[[ -n "$SIGN" && -x "$SIGN" ]] \
  || fail 'rune-update-sign not found (cargo install --locked --git https://github.com/anomalyco/rune --rev "$(scripts/release/rune-rev.sh)" rune-update --features manifest-sign --bin rune-update-sign), or set RUNE_UPDATE_SIGN to it'
[[ -n "${ORE_UPDATE_SIGNING_KEY:-}" ]] \
  || fail "ORE_UPDATE_SIGNING_KEY isn't set: the feed is published signed or not at all (scripts/release/setup-secrets.sh)"

python3 "$ROOT/scripts/release/feed.py" "$VERSION" "$DIST" "$DOWNLOAD_URL" "$NOTES" "$FEED_DIR" "$SIGN" "${TARGETS[@]}"
