#!/usr/bin/env bash
# Builds Ore for 64-bit Linux (x86_64) into target/dist/<version>/ (or the folder given): an AppImage,
# one file a person downloads, marks as a program and opens, on most distributions and with nothing to
# install. It is also what copies of Ore replace themselves with: the feed's download for linux-x64
# (crates/ore-update). scripts/release/publish.sh then adds it to the feed. GitHub Actions runs it on
# Ubuntu 22.04 (.github/workflows/release.yml), so Ore asks for no newer C library than 22.04's
# glibc 2.35; it runs on a Linux PC of your own as well.
#
# It isn't signed: the updater trusts a download as far as the feed (HTTPS, and the feed's length and
# SHA-256).
#
# The OAuth clients built into Ore, as for macos.sh: ORE_MICROSOFT_CLIENT_ID, ORE_GOOGLE_CLIENT_ID and
# ORE_GOOGLE_CLIENT_SECRET.
#
# The AppImage carries the third-party notices of what is built into ore (scripts/release/notices.sh),
# in usr/share/doc/ore/ThirdPartyNotices.txt; a licence notices.sh doesn't accept stops the release
# before the build.
#
# Tools: Rust; cargo-about (notices.sh); the headers Ore builds against (on Ubuntu, libxkbcommon-dev and
# libwayland-dev); curl and sha256sum, for appimagetool and the AppImage runtime at the releases below,
# which this fetches and checks by their SHA-256.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
APP_NAME="Ore"
# Ore's id among the system's apps: its desktop entry and icon are named after it, and its windows
# carry it (rune::set_app_id), for the desktop to match them.
APP_ID="com.khonlabs.ore"
TARGET="x86_64-unknown-linux-gnu"
# The Cargo profile: release, or release-quick (no whole-program optimisation) to try the pipeline fast.
PROFILE="${CARGO_PROFILE:-release}"
# The updater's name for the computers this build is for (ore_update::target).
FEED_TARGET="linux-x64"
# The release goes into the khonlabs/updates repo, and GitHub turns away a file over 100 MiB.
MAX_SIZE=$((100 * 1024 * 1024))
# appimagetool, and the runtime it puts at the head of the AppImage, each at one release.
APPIMAGETOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
APPIMAGETOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"

step() { printf '\n==> %s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

# The size of file `$1` in bytes.
size_of() { wc -c <"$1" | tr -d ' '; }

# Fetches `$1` to `$3`, and fails unless it is the file whose SHA-256 is `$2`.
fetch() {
  curl -fsSL --retry 3 -o "$3" "$1" || fail "couldn't fetch $1"
  echo "$2  $3" | sha256sum --check --quiet - || fail "$(basename "$1") isn't the release this script was written for"
}

step "Checking prerequisites"
[[ "$(uname -s)" == Linux ]] || fail "run this on Linux"
[[ "$(uname -m)" == x86_64 ]] || fail "run this on an x86_64 computer, where appimagetool runs"
command -v cargo >/dev/null || fail "cargo not found (rustup.rs)"
command -v curl >/dev/null || fail "curl not found"
command -v sha256sum >/dev/null || fail "sha256sum not found"
rustup target list --installed | grep -qx "$TARGET" || fail "Rust target $TARGET not installed (rustup target add $TARGET)"
# A trial build (release-quick) goes on without them, with no Gmail or Outlook sign-in.
lacking() {
  if [[ "$PROFILE" != release ]]; then echo "warning: $*; this trial build has no sign-in for it" >&2
  else fail "$*"; fi
}
[[ -n "${ORE_GOOGLE_CLIENT_ID:-}" && -n "${ORE_GOOGLE_CLIENT_SECRET:-}" ]] \
  || lacking "no Google client: set ORE_GOOGLE_CLIENT_ID and ORE_GOOGLE_CLIENT_SECRET"
[[ -n "${ORE_MICROSOFT_CLIENT_ID:-}" ]] || lacking "no Microsoft client: set ORE_MICROSOFT_CLIENT_ID"
export ORE_GOOGLE_CLIENT_ID ORE_GOOGLE_CLIENT_SECRET ORE_MICROSOFT_CLIENT_ID

VERSION="$("$ROOT/scripts/release/version.sh")"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "version $VERSION isn't major.minor.patch"
echo "Version $VERSION"

OUT="${1:-$ROOT/target/dist/$VERSION}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
WORK="$OUT/linux-work"
APPIMAGE="$OUT/$APP_NAME-$VERSION-$FEED_TARGET.AppImage"
rm -rf "$WORK" "$APPIMAGE" "$OUT/QUICK-linux"
mkdir -p "$WORK/tools"

step "Fetching appimagetool and the AppImage runtime"
fetch "$APPIMAGETOOL_URL" "$APPIMAGETOOL_SHA256" "$WORK/tools/appimagetool.AppImage"
fetch "$RUNTIME_URL" "$RUNTIME_SHA256" "$WORK/tools/runtime-x86_64"
chmod +x "$WORK/tools/appimagetool.AppImage"
# Unpacked, it runs without FUSE, which CI's runners and containers don't have.
(cd "$WORK/tools" && ./appimagetool.AppImage --appimage-extract >/dev/null)
APPIMAGETOOL="$WORK/tools/squashfs-root/AppRun"

step "Writing the third-party notices"
NOTICES="$WORK/ThirdPartyNotices.txt"
"$ROOT/scripts/release/notices.sh" "$TARGET" "$NOTICES"

step "Building for $TARGET ($PROFILE)"
(cd "$ROOT" && cargo build --profile "$PROFILE" --locked -p ore-desktop --bin ore --target "$TARGET")
EXE="$ROOT/target/$TARGET/$PROFILE/ore"
# A quick build is for trying the pipeline: publish.sh turns it away.
[[ "$PROFILE" == release ]] || touch "$OUT/QUICK-linux"

step "Laying out the AppImage"
APPDIR="$WORK/Ore.AppDir"
BUNDLE="$ROOT/apps/desktop/bundle"
ICON="usr/share/icons/hicolor/256x256/apps/$APP_ID.png"
install -Dm755 "$EXE" "$APPDIR/usr/bin/ore"
# Without its local symbols, as macos.sh's `strip -x` leaves Ore for a Mac.
strip --discard-all "$APPDIR/usr/bin/ore"
install -Dm644 "$BUNDLE/$APP_ID.desktop" "$APPDIR/usr/share/applications/$APP_ID.desktop"
install -Dm644 "$BUNDLE/$APP_ID.png" "$APPDIR/$ICON"
install -Dm644 "$NOTICES" "$APPDIR/usr/share/doc/ore/ThirdPartyNotices.txt"
# What the runtime opens, and where a desktop reads the AppImage's name and icon.
ln -s usr/bin/ore "$APPDIR/AppRun"
ln -s "usr/share/applications/$APP_ID.desktop" "$APPDIR/$APP_ID.desktop"
ln -s "$ICON" "$APPDIR/$APP_ID.png"
ln -s "$ICON" "$APPDIR/.DirIcon"

step "Building the AppImage"
# No update information of AppImage's own: Ore updates itself from Khon Labs' feed. Packed with zstd,
# the one the runtime opens besides zlib, at level 19 in 1 MiB blocks, squashfs's largest, where
# appimagetool would take level 15 in 128 KiB: about a tenth smaller, for a smaller download.
# The options follow appimagetool's own, so mksquashfs takes these.
ARCH=x86_64 VERSION="$VERSION" "$APPIMAGETOOL" --no-appstream --runtime-file "$WORK/tools/runtime-x86_64" \
  --comp zstd --mksquashfs-opt=-b --mksquashfs-opt=1M \
  --mksquashfs-opt=-Xcompression-level --mksquashfs-opt=19 \
  "$APPDIR" "$APPIMAGE"
[[ -x "$APPIMAGE" ]] || fail "appimagetool didn't write $(basename "$APPIMAGE")"
size="$(size_of "$APPIMAGE")"
echo "$(basename "$APPIMAGE"): $(awk -v s="$size" 'BEGIN { printf "%.1f MiB", s / 1048576 }')"
# Only a release is published: a trial build, without whole-program optimisation, is larger than the
# release, and main's own release build (.github/workflows/release.yml) holds the release to it.
if (( size > MAX_SIZE )); then
  [[ "$PROFILE" != release ]] || fail "$(basename "$APPIMAGE") is over 100 MiB, too big for GitHub to take into khonlabs/updates"
  echo "warning: this trial build is over 100 MiB, which GitHub wouldn't take into khonlabs/updates; a release must be under it" >&2
fi

rm -rf "$WORK"
step "Done: $OUT"
ls -l "$APPIMAGE"
