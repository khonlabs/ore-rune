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
# The OAuth clients built into Ore, as for macos.sh: ORE_MICROSOFT_CLIENT_ID; and ORE_GOOGLE_CLIENT_ID
# with ORE_GOOGLE_CLIENT_SECRET, sealed with ORE_FOUNDER_CODE.
#
# The zip carries the third-party notices of what is built into ore.exe (scripts/release/notices.sh),
# the installer's own among them, and they land beside it as ThirdPartyNotices.txt; a licence notices.sh
# doesn't accept stops the release before the build.
#
# Tools: Rust with the MSVC build tools; 7-Zip (7z); cargo-about (notices.sh). Without NASM, set
# AWS_LC_SYS_PREBUILT_NASM=1 for aws-lc's own assembled objects.
set -euo pipefail
source "$(dirname "$0")/common.sh"

TARGET="x86_64-pc-windows-msvc"
# The largest each download may be, in MiB: a person waits for it. The installer is downloaded once; every
# update after that is the zip, or a patch in place of it.
MAX_ZIP=100
MAX_SETUP=150

step "Checking prerequisites"
command -v cygpath >/dev/null || fail "run this in Git Bash on Windows"
command -v 7z >/dev/null || fail "7z not found (7-zip.org)"
begin_build windows "$TARGET" "${1:-}"
rm -f "${OUT:?}/${WIN_ZIP:?}" "${OUT:?}/${SETUP:?}"

step "Writing the third-party notices"
"$ROOT/scripts/release/notices.sh" "$TARGET" "$WORK/ThirdPartyNotices.txt"

step "Building for $TARGET ($PROFILE)"
# ore.exe, without its tools for working on Ore; the installer, ore-setup.exe; and ore-setup-pack.exe,
# which gives the installer what it installs.
(cd "$ROOT" && cargo build --profile "$PROFILE" --locked --no-default-features \
  -p ore-desktop -p ore-setup --bins --target "$TARGET")
BUILT="$ROOT/target/$TARGET/$PROFILE"

step "Zipping for the updater"
# ore.exe and its notices, at the top of the zip: the installer and the updater both make the install
# folder of what the zip holds.
(cd "$BUILT" && 7z a -tzip -mx=9 "$(cygpath -w "$OUT/$WIN_ZIP")" ore.exe >/dev/null)
(cd "$WORK" && 7z a -tzip -mx=9 "$(cygpath -w "$OUT/$WIN_ZIP")" ThirdPartyNotices.txt >/dev/null)
within_max_size "$OUT/$WIN_ZIP" "$MAX_ZIP"

step "Building the installer"
"$BUILT/ore-setup-pack.exe" "$(cygpath -w "$BUILT/ore-setup.exe")" "$(cygpath -w "$OUT/$WIN_ZIP")" \
  "$(cygpath -w "$OUT/$SETUP")" || fail "$SETUP wasn't put together"
within_max_size "$OUT/$SETUP" "$MAX_SETUP"

rm -rf "${OUT:?}/windows-work"
step "Done: $OUT"
ls -l "$OUT/$WIN_ZIP" "$OUT/$SETUP"
