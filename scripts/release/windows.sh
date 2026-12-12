#!/usr/bin/env bash
# Builds Ore for 64-bit Windows into target/dist/<version>/ (or the folder given): an installer for
# first installs, which puts Ore in the person's own %LOCALAPPDATA%\Programs\Ore without asking for an
# administrator (apps/desktop/bundle/ore.iss), and a zip of ore.exe for copies of Ore to replace
# themselves with (crates/ore-update). scripts/release/publish.sh then adds them to the feed. GitHub
# Actions runs it in Git Bash (.github/workflows/release.yml); it runs on a PC of your own as well.
#
# Neither is signed yet: Windows warns before the installer runs, and the updater trusts a download as
# far as the feed (HTTPS, and the feed's length and SHA-256).
#
# The OAuth clients built into Ore, as for macos.sh: ORE_MICROSOFT_CLIENT_ID, ORE_GOOGLE_CLIENT_ID and
# ORE_GOOGLE_CLIENT_SECRET.
#
# Both carry the third-party notices of what is built into ore.exe (scripts/release/notices.sh), which
# the installer puts beside it as ThirdPartyNotices.txt and each update brings again; a licence notices.sh
# doesn't accept stops the release before the build.
#
# Tools: Rust with the MSVC build tools; Inno Setup 6 (ISCC, or set ISCC to it); 7-Zip (7z); cargo-about
# (notices.sh). Without NASM, set AWS_LC_SYS_PREBUILT_NASM=1 for aws-lc's own assembled objects.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
APP_NAME="Ore"
TARGET="x86_64-pc-windows-msvc"
# The Cargo profile: release, or release-quick (no whole-program optimisation) to try the pipeline fast.
PROFILE="${CARGO_PROFILE:-release}"
# The updater's name for the computers this build is for (ore_update::target).
FEED_TARGET="windows-x64"
ARCH="x64"
# The release goes into the khonlabs/updates repo, and GitHub turns away a file over 100 MiB.
MAX_SIZE=$((100 * 1024 * 1024))

step() { printf '\n==> %s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

# The size of file `$1` in bytes.
size_of() { wc -c <"$1" | tr -d ' '; }

step "Checking prerequisites"
command -v cargo >/dev/null || fail "cargo not found (rustup.rs)"
command -v cygpath >/dev/null || fail "run this in Git Bash on Windows"
command -v 7z >/dev/null || fail "7z not found (7-zip.org)"
ISCC="${ISCC:-$(command -v iscc || true)}"
[[ -n "$ISCC" ]] || ISCC="/c/Program Files (x86)/Inno Setup 6/ISCC.exe"
[[ -x "$ISCC" ]] || fail "Inno Setup's ISCC not found (jrsoftware.org, or choco install innosetup); set ISCC to it"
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
ZIP="$OUT/$APP_NAME-$VERSION-$FEED_TARGET.zip"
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

step "Zipping for the updater"
# ore.exe and its notices, at the top of the zip: what the updater takes (staging::the_exe, windows::BESIDE).
(cd "$(dirname "$EXE")" && 7z a -tzip -mx=9 "$(cygpath -w "$ZIP")" ore.exe >/dev/null)
(cd "$WORK" && 7z a -tzip -mx=9 "$(cygpath -w "$ZIP")" ThirdPartyNotices.txt >/dev/null)
(( $(size_of "$ZIP") <= MAX_SIZE )) || fail "$(basename "$ZIP") is over 100 MiB, too big for GitHub to take into khonlabs/updates"

step "Building the installer"
# Git Bash would take ISCC's /D and /O switches for paths and rewrite them.
MSYS_NO_PATHCONV=1 "$ISCC" /Qp \
  "/DVersion=$VERSION" \
  "/DProgram=$(cygpath -w "$EXE")" \
  "/DNotices=$(cygpath -w "$NOTICES")" \
  "/DArch=$ARCH" \
  "/O$(cygpath -w "$OUT")" \
  "$(cygpath -w "$ROOT/apps/desktop/bundle/ore.iss")"
[[ -f "$SETUP" ]] || fail "Inno Setup didn't write $(basename "$SETUP")"
(( $(size_of "$SETUP") <= MAX_SIZE )) || fail "$(basename "$SETUP") is over 100 MiB, too big for GitHub to take into khonlabs/updates"

rm -rf "$WORK"
step "Done: $OUT"
ls -l "$ZIP" "$SETUP"
