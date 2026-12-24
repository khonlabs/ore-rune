#!/usr/bin/env bash
# Makes a release's patches, from macos.sh's and windows.sh's zips in one folder: each turns one of the
# last few releases into this one, for the updater to download in place of the whole zip, and lands
# beside the zip it stands for as <zip>-from-<older version>.rnpatch. ore-patch (apps/patch) makes them,
# proves that they give this release file for file, and leaves out those that save too little.
# scripts/release/publish.sh then names them in the feed. GitHub Actions runs it
# (.github/workflows/release.yml).
#
# The older zips are the assets of ore-rune's GitHub releases. One that isn't there means no patch from
# that release: its copies download the whole zip, as everyone further behind does.
#
# Not for Linux: its update is the AppImage as a person downloads it, compressed whole, and two of those
# have next to nothing in common (wiki/tooling/size.md).
#
# Usage: scripts/release/patches.sh <folder>      (default target/dist/<version>)
# VERSION: the version in that folder, by default the workspace's.
# BACK: how many of the releases before it get a patch.
#
# Tools: Rust; gh, signed in (or with GH_TOKEN), to list the releases; curl; unzip.
set -euo pipefail
source "$(dirname "$0")/common.sh"

release "${VERSION:-$("$ROOT/scripts/release/version.sh")}"
DIST="${1:-$ROOT/target/dist/$VERSION}"
[[ -f "$DIST/$MAC_ZIP" && -f "$DIST/$WIN_ZIP" ]] || fail "$MAC_ZIP and $WIN_ZIP aren't both in $DIST"
DIST="$(cd "$DIST" && pwd)"
BACK="${BACK:-4}"

WORK="$(mktemp -d)"
trap 'rm -rf "${WORK:?}"' EXIT

# With Rune's diff for release machines, and as cargo builds Ore's dependencies for working on it:
# optimised, without the long build of a release.
ore_patch() { (cd "$ROOT" && cargo run --quiet --locked -p ore-patch --features fast-diff -- "$@"); }

# Makes the patch from Ore `$1` for zip `$2`, whose folder `$3` is what the updater keeps and patches.
patch_from() {
  local was="$1" zip="$2" inside="$3"
  local old="${zip/"$VERSION"/$was}"
  mkdir -p "$WORK/$was"
  if ! curl -fsSL --retry 3 -o "$WORK/$was/$old" "$RELEASES_URL/v$was/$old"; then
    warn "couldn't fetch $old: no patch from it"
    return
  fi
  unzip -q "$WORK/$was/$old" -d "$WORK/$was/$old.d"
  ore_patch "$WORK/$was/$old" "$WORK/$was/$old.d/$inside" "$DIST/$zip" "$WORK/$zip.d/$inside" \
    "$DIST/${zip%.zip}-from-$was.rnpatch"
}

step "Looking for the releases before Ore $VERSION"
older="$(gh api "repos/$REPO/releases?per_page=100" --jq '
  [.[] | select((.draft or .prerelease) | not) | .tag_name | select(test("^v[0-9]+[.][0-9]+[.][0-9]+$")) | ltrimstr("v")]
  | map(select(. != "'"$VERSION"'")) | sort_by(split(".") | map(tonumber)) | reverse | .[:'"$BACK"'][]')" \
  || warn "GitHub didn't list the releases"
[[ -n "$older" ]] || warn "no release to make a patch from: Ore $VERSION goes out without"

unzip -q "$DIST/$MAC_ZIP" -d "$WORK/$MAC_ZIP.d"
unzip -q "$DIST/$WIN_ZIP" -d "$WORK/$WIN_ZIP.d"
for was in $older; do
  step "From Ore $was"
  patch_from "$was" "$MAC_ZIP" Ore.app
  patch_from "$was" "$WIN_ZIP" .
  rm -rf "${WORK:?}/${was:?}"
done
