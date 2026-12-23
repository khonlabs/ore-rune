#!/usr/bin/env bash
# Builds Ore for 64-bit Windows into target/dist/<version>/ (or the folder given): an installer for
# first installs, which puts Ore in the person's own %LOCALAPPDATA%\Programs\Ore without asking for an
# administrator, and a zip of ore.exe for copies of Ore to replace themselves with (rune-update, through
# crates/ore-update). scripts/release/publish.sh then adds them to the feed. GitHub Actions runs it in
# Git Bash (.github/workflows/release.yml); it runs on a PC of your own as well.
#
# The installer is a small program of its own (apps/setup) with that same zip appended to it, which it
# installs from: Rune's per-user installer (rune-update's win-install), as crates/ore-update/src/setup.rs
# configures it. It registers Ore in Settings › Apps and the Start menu; ore.exe itself then updates
# from the zips and uninstalls (ore.exe --uninstall).
#
# Neither is signed yet: Windows warns before the installer runs. The updater takes a download only
# when the feed, signed with Khon Labs' update key, names its length and SHA-256.
#
# The OAuth clients built into Ore, as for macos.sh: ORE_MICROSOFT_CLIENT_ID, ORE_GOOGLE_CLIENT_ID and
# ORE_GOOGLE_CLIENT_SECRET.
#
# The zip carries the third-party notices of what is built into ore.exe (scripts/release/notices.sh),
# the installer's own among them, and they land beside it as ThirdPartyNotices.txt; a licence notices.sh
# doesn't accept stops the release before the build.
#
# Tools: Rust with the MSVC build tools; 7-Zip (7z); cargo-about (notices.sh). Without NASM, set
# AWS_LC_SYS_PREBUILT_NASM=1 for aws-lc's own assembled objects.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
APP_NAME="Ore"
TARGET="x86_64-pc-windows-msvc"
# The Cargo profile: release, or release-quick (no whole-program optimisation) to try the pipeline fast.
PROFILE="${CARGO_PROFILE:-release}"
# The download names' word for the computers this build is for, as the feed's targets name them too
# (publish.sh: windows-x64, windows-x64-setup).
ARCH="x64"
# The largest each download may be, in MiB: a person waits for it. The installer is downloaded once; every
# update after that is the zip.
MAX_ZIP=100
MAX_SETUP=150

step() { printf '\n==> %s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

# The size of file `$1` in bytes.
size_of() { wc -c <"$1" | tr -d ' '; }

# Holds download `$1` to `$2` MiB, as linux.sh holds its AppImage to its own. Only a release is
# published: a trial build, without whole-program optimisation, is larger than the release, and main's
# own release build (.github/workflows/release.yml) holds the release to it.
within_max_size() {
  local size max="$2"
  size="$(size_of "$1")"
  echo "$(basename "$1"): $(awk -v s="$size" 'BEGIN { printf "%.1f MiB", s / 1048576 }')"
  (( size > max * 1048576 )) || return 0
  [[ "$PROFILE" != release ]] || fail "$(basename "$1") is over $max MiB"
  echo "warning: this trial build is over $max MiB; a release must be under it" >&2
}

step "Checking prerequisites"
command -v cargo >/dev/null || fail "cargo not found (rustup.rs)"
command -v cygpath >/dev/null || fail "run this in Git Bash on Windows"
command -v 7z >/dev/null || fail "7z not found (7-zip.org)"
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
WORK="$OUT/windows-work"
ZIP="$OUT/$APP_NAME-$VERSION-windows-$ARCH.zip"
SETUP="$OUT/$APP_NAME-$VERSION-windows-$ARCH-setup.exe"
rm -rf "$WORK" "$ZIP" "$SETUP" "$OUT/QUICK-windows"
mkdir -p "$WORK"

step "Writing the third-party notices"
NOTICES="$WORK/ThirdPartyNotices.txt"
"$ROOT/scripts/release/notices.sh" "$TARGET" "$NOTICES"

step "Building for $TARGET ($PROFILE)"
# ore.exe, without its tools for working on Ore; the installer, ore-setup.exe; and ore-setup-pack.exe,
# which gives the installer what it installs.
(cd "$ROOT" && cargo build --profile "$PROFILE" --locked --no-default-features \
  -p ore-desktop -p ore-setup --bins --target "$TARGET")
BUILT="$ROOT/target/$TARGET/$PROFILE"
# A quick build is for trying the pipeline: publish.sh turns it away.
[[ "$PROFILE" == release ]] || touch "$OUT/QUICK-windows"

step "Zipping for the updater"
# ore.exe and its notices, at the top of the zip: the installer and the updater both make the install
# folder of what the zip holds.
(cd "$BUILT" && 7z a -tzip -mx=9 "$(cygpath -w "$ZIP")" ore.exe >/dev/null)
(cd "$WORK" && 7z a -tzip -mx=9 "$(cygpath -w "$ZIP")" ThirdPartyNotices.txt >/dev/null)
within_max_size "$ZIP" "$MAX_ZIP"

step "Building the installer"
"$BUILT/ore-setup-pack.exe" "$(cygpath -w "$BUILT/ore-setup.exe")" "$(cygpath -w "$ZIP")" "$(cygpath -w "$SETUP")" \
  || fail "$(basename "$SETUP") wasn't put together"
within_max_size "$SETUP" "$MAX_SETUP"

rm -rf "$WORK"
step "Done: $OUT"
ls -l "$ZIP" "$SETUP"
