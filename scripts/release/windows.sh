#!/usr/bin/env bash
# Builds Ore for 64-bit Windows into target/dist/<version>/ (or the folder given): an installer for
# first installs, which puts Ore in the person's own %LOCALAPPDATA%\Programs\Ore without asking for an
# administrator, and a zip of ore.exe for copies of Ore to replace themselves with (rune-update, through
# crates/ore-update). scripts/release/publish.sh then adds them to the feed. GitHub Actions runs it in
# Git Bash (.github/workflows/release.yml); it runs on a PC of your own as well.
#
# The installer is Rune's own (`rune bundle --format win-setup`): ore.exe itself with what it installs
# appended to it (an RNWINSETUP_V1 overlay). ore.exe is built with rune-update's win-install, so run as
# that setup.exe it installs itself, registers itself in Settings › Apps and the Start menu, and later
# uninstalls itself (ore.exe --uninstall) and updates itself from the zip. An ore.exe built without it
# would only open Ore from the download, so the build stops if it doesn't carry win-install's mark.
#
# Neither is signed yet: Windows warns before the installer runs. The updater takes a download only
# when the feed, signed with Khon Labs' update key, names its length and SHA-256.
#
# The OAuth clients built into Ore, as for macos.sh: ORE_MICROSOFT_CLIENT_ID, ORE_GOOGLE_CLIENT_ID and
# ORE_GOOGLE_CLIENT_SECRET.
#
# Both carry the third-party notices of what is built into ore.exe (scripts/release/notices.sh), which
# the installer puts beside it as ThirdPartyNotices.txt and each update brings again; a licence notices.sh
# doesn't accept stops the release before the build.
#
# Tools: Rust with the MSVC build tools; Rune's CLI, `rune`, at the rev Cargo.toml pins (or set RUNE to
# it): cargo install --locked --git https://github.com/anomalyco/rune --rev "$(scripts/release/rune-rev.sh)"
# rune-cli; 7-Zip (7z); cargo-about (notices.sh). Without NASM, set AWS_LC_SYS_PREBUILT_NASM=1 for
# aws-lc's own assembled objects.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
APP_NAME="Ore"
# Ore's id among installed programs (its Apps & features entry, its Start menu shortcut's AppUserModelID)
# and its publisher there. Never change the id: a new one installs a second Ore.
APP_ID="com.khonlabs.ore"
PUBLISHER="Khon Labs"
TARGET="x86_64-pc-windows-msvc"
# The Cargo profile: release, or release-quick (no whole-program optimisation) to try the pipeline fast.
PROFILE="${CARGO_PROFILE:-release}"
# The download names' word for the computers this build is for, as the feed's targets name them too
# (publish.sh: windows-x64, windows-x64-setup).
ARCH="x64"
# Each file is a download from a GitHub release; keep it well inside what a person waits for. In MiB. The
# installer has more room: it holds Ore twice, as the program it runs as and, zipped, as what it installs.
# It is downloaded once; every update after that is the zip.
MAX_ZIP=100
MAX_SETUP=150

step() { printf '\n==> %s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

# The size of file `$1` in bytes.
size_of() { wc -c <"$1" | tr -d ' '; }

# Whether file `$1` holds the bytes `$2` anywhere.
holds() { LC_ALL=C grep -aqF "$2" "$1"; }

# Holds download `$1` to `$2` MiB, as linux.sh holds its AppImage to its own. Only a release is
# published: a trial build, without whole-program optimisation, is larger than the release, and main's
# own release build (.github/workflows/release.yml) holds the release to it.
within_max_size() {
  local size max="$2"
  size="$(size_of "$1")"
  echo "$(basename "$1"): $(awk -v s="$size" 'BEGIN { printf "%.1f MiB", s / 1048576 }')"
  (( size > max * 1024 * 1024 )) || return 0
  [[ "$PROFILE" != release ]] || fail "$(basename "$1") is over $max MiB"
  echo "warning: this trial build is over $max MiB; a release must be under it" >&2
}

step "Checking prerequisites"
command -v cargo >/dev/null || fail "cargo not found (rustup.rs)"
command -v cygpath >/dev/null || fail "run this in Git Bash on Windows"
command -v 7z >/dev/null || fail "7z not found (7-zip.org)"
RUNE="${RUNE:-$(command -v rune || true)}"
[[ -n "$RUNE" && -x "$RUNE" ]] \
  || fail 'Rune'"'"'s CLI not found: cargo install --locked --git https://github.com/anomalyco/rune --rev "$(scripts/release/rune-rev.sh)" rune-cli, or set RUNE to it'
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
(cd "$ROOT" && cargo build --profile "$PROFILE" --locked -p ore-desktop --bin ore --target "$TARGET")
EXE="$ROOT/target/$TARGET/$PROFILE/ore.exe"
# A quick build is for trying the pipeline: publish.sh turns it away.
[[ "$PROFILE" == release ]] || touch "$OUT/QUICK-windows"
# rune-update's win-install puts this mark in ore.exe; without it the setup.exe below wouldn't install.
holds "$EXE" RNWININSTALL_V1 \
  || fail "ore.exe wasn't built with rune-update's win-install (no RNWININSTALL_V1 in it): its setup.exe wouldn't install Ore"

step "Zipping for the updater"
# ore.exe and its notices, at the top of the zip, as the installer puts them: the updater swaps the
# install folder's program for what the zip holds.
(cd "$(dirname "$EXE")" && 7z a -tzip -mx=9 "$(cygpath -w "$ZIP")" ore.exe >/dev/null)
(cd "$WORK" && 7z a -tzip -mx=9 "$(cygpath -w "$ZIP")" ThirdPartyNotices.txt >/dev/null)
within_max_size "$ZIP" "$MAX_ZIP"

step "Building the installer"
# ore.exe as cargo built it (--bin-path), with its notices beside it. No --icon: ore.exe carries its
# own, and rune bundle would add an Assets\Ore.ico the first update then takes away. No --scheme: Ore
# offers itself for mailto: links on its own, through Settings › Apps › Default apps. rune bundle names
# its file after the binary (ore-windows-x86_64-setup.exe), so it is written to the work folder and
# moved to the download's name. Paths go as Windows writes them, untouched by Git Bash.
BUNDLE="$WORK/bundle"
(cd "$ROOT" && MSYS_NO_PATHCONV=1 "$RUNE" bundle \
  --package ore-desktop --bin ore \
  --target "$TARGET" \
  --bin-path "$(cygpath -w "$EXE")" \
  --out-dir "$(cygpath -w "$BUNDLE")" \
  --format win-setup \
  --name "$APP_NAME" \
  --id "$APP_ID" \
  --publisher "$PUBLISHER" \
  --version "$VERSION" \
  --resource "$(cygpath -w "$NOTICES"):ThirdPartyNotices.txt")
built=("$BUNDLE"/*-setup.exe)
[[ ${#built[@]} == 1 && -f "${built[0]}" ]] || fail "rune bundle didn't write one setup.exe in $BUNDLE"
mv "${built[0]}" "$SETUP"
# What setup.exe installs from: the RNWINSETUP_V1 footer at its very end (it isn't signed yet).
[[ "$(tail -c 80 "$SETUP" | head -c 13)" == RNWINSETUP_V1 ]] || fail "$(basename "$SETUP") carries no RNWINSETUP_V1 overlay"
within_max_size "$SETUP" "$MAX_SETUP"

rm -rf "$WORK"
step "Done: $OUT"
ls -l "$ZIP" "$SETUP"
