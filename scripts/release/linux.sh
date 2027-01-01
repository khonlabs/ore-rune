#!/usr/bin/env bash
# Builds Ore for 64-bit Linux (x86_64) into target/dist/<version>/ (or the folder given): an AppImage,
# one file a person downloads, marks as a program and opens, on most distributions and with nothing to
# install. It is also what copies of Ore replace themselves with: the feed's download for linux-x64
# (crates/ore-update). scripts/release/publish.sh then adds it to the feed. GitHub Actions runs it on
# Ubuntu 22.04 (.github/workflows/release.yml), so Ore asks for no newer C library than 22.04's
# glibc 2.35; it runs on a Linux PC of your own as well.
#
# It isn't signed itself: the updater takes a download only when the feed, signed with Khon Labs' update
# key, names its length and SHA-256.
#
# The OAuth clients built into Ore, as for macos.sh: ORE_MICROSOFT_CLIENT_ID; and ORE_GOOGLE_CLIENT_ID
# with ORE_GOOGLE_CLIENT_SECRET, sealed with ORE_FOUNDER_CODE.
#
# The AppImage carries the third-party notices of what is built into ore (scripts/release/notices.sh),
# in usr/share/doc/ore/ThirdPartyNotices.txt; a licence notices.sh doesn't accept stops the release
# before the build.
#
# Tools: Rust; cargo-about (notices.sh); the headers Ore builds against (on Ubuntu, libxkbcommon-dev and
# libwayland-dev); curl and sha256sum, for appimagetool and the AppImage runtime at the releases below,
# which this fetches and checks by their SHA-256.
set -euo pipefail
source "$(dirname "$0")/common.sh"

# Ore's id among the system's apps: its desktop entry and icon are named after it, and its windows
# carry it (rune::set_app_id), for the desktop to match them.
APP_ID="com.khonlabs.ore"
TARGET="x86_64-unknown-linux-gnu"
# appimagetool, and the runtime it puts at the head of the AppImage, each at one release.
APPIMAGETOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
APPIMAGETOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"

# Fetches `$1` to `$3`, and fails unless it is the file whose SHA-256 is `$2`.
fetch() {
  curl -fsSL --retry 3 -o "$3" "$1" || fail "couldn't fetch $1"
  echo "$2  $3" | sha256sum --check --quiet - || fail "$(basename "$1") isn't the release this script was written for"
}

step "Checking prerequisites"
[[ "$(uname -s)" == Linux ]] || fail "run this on Linux"
[[ "$(uname -m)" == x86_64 ]] || fail "run this on an x86_64 computer, where appimagetool runs"
command -v curl >/dev/null || fail "curl not found"
command -v sha256sum >/dev/null || fail "sha256sum not found"
begin_build linux "$TARGET" "${1:-}"
rm -f "${OUT:?}/${APPIMAGE:?}"

step "Fetching appimagetool and the AppImage runtime"
TOOLS="$WORK/tools"
mkdir "$TOOLS"
fetch "$APPIMAGETOOL_URL" "$APPIMAGETOOL_SHA256" "$TOOLS/appimagetool.AppImage"
fetch "$RUNTIME_URL" "$RUNTIME_SHA256" "$TOOLS/runtime-x86_64"
chmod +x "$TOOLS/appimagetool.AppImage"
# Unpacked, it runs without FUSE, which CI's runners and containers don't have.
(cd "$TOOLS" && ./appimagetool.AppImage --appimage-extract >/dev/null)

step "Writing the third-party notices"
NOTICES="$WORK/ThirdPartyNotices.txt"
"$ROOT/scripts/release/notices.sh" "$TARGET" "$NOTICES"

step "Building for $TARGET ($PROFILE)"
# Without the tools for looking at an app (`tools`, in apps/desktop/Cargo.toml).
(cd "$ROOT" && cargo build --profile "$PROFILE" --locked -p ore-desktop --bin ore --no-default-features --target "$TARGET")

step "Laying out the AppImage"
APPDIR="$WORK/Ore.AppDir"
BUNDLE="$ROOT/apps/desktop/bundle"
ICON="usr/share/icons/hicolor/256x256/apps/$APP_ID.png"
install -Dm755 "$ROOT/target/$TARGET/$PROFILE/ore" "$APPDIR/usr/bin/ore"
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
ARCH=x86_64 VERSION="$VERSION" "$TOOLS/squashfs-root/AppRun" --no-appstream --runtime-file "$TOOLS/runtime-x86_64" \
  --comp zstd --mksquashfs-opt=-b --mksquashfs-opt=1M \
  --mksquashfs-opt=-Xcompression-level --mksquashfs-opt=19 \
  "$APPDIR" "$OUT/$APPIMAGE"
[[ -x "$OUT/$APPIMAGE" ]] || fail "appimagetool didn't write $APPIMAGE"
within_max_size "$OUT/$APPIMAGE"

rm -rf "${OUT:?}/linux-work"
step "Done: $OUT"
ls -l "$OUT/$APPIMAGE"
