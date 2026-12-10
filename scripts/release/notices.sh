#!/usr/bin/env bash
# Writes Ore's third-party notices for one target from the lockfile: each crate built into Ore for
# it, with the address of its source, under the text of its licence (cargo-about, with
# scripts/release/about.toml and scripts/release/notices.hbs). macos.sh puts them in Ore.app,
# windows.sh beside ore.exe and in the updater's zip, linux.sh in the AppImage;
# .github/workflows/licenses.yml runs it for each target on each change to the dependencies.
#
# It fails on a crate under a licence about.toml doesn't accept, or whose licence can't be read, and
# on anything cargo-about warns of, such as a licence file that no longer matches its checksum there.
#
#   scripts/release/notices.sh aarch64-apple-darwin target/ThirdPartyNotices.txt
#
# Tools: cargo-about at the version below, which the workflows install too:
#   cargo install cargo-about --version <it> --locked --features cli
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# The cargo-about the clarifications and the template are written for.
ABOUT_VERSION="0.9.3"

fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

[[ $# == 2 ]] || fail "usage: $0 <target> <output file>"
TARGET="$1"
OUTPUT="$2"

installed="$(cargo about --version 2>/dev/null || true)"
[[ "$installed" == "cargo-about $ABOUT_VERSION" ]] \
  || fail "cargo-about $ABOUT_VERSION not found${installed:+ ($installed is)}: cargo install cargo-about --version $ABOUT_VERSION --locked --features cli"

LOG="$(mktemp)"
trap 'rm -f "$LOG"' EXIT
mkdir -p "$(dirname "$OUTPUT")"
rm -f "$OUTPUT"

if ! cargo about --color never generate \
  --locked \
  --fail \
  --config "$ROOT/scripts/release/about.toml" \
  --manifest-path "$ROOT/apps/desktop/Cargo.toml" \
  --target "$TARGET" \
  --output-file "$OUTPUT" \
  "$ROOT/scripts/release/notices.hbs" 2>"$LOG"; then
  cat "$LOG" >&2
  rm -f "$OUTPUT"
  fail "the notices for $TARGET weren't written: a licence above isn't accepted or can't be read (scripts/release/about.toml)"
fi
# A warning leaves a licence out or reads it some other way than about.toml says.
if [[ -s "$LOG" ]]; then
  cat "$LOG" >&2
  rm -f "$OUTPUT"
  fail "cargo-about warned while writing the notices for $TARGET; settle it in scripts/release/about.toml"
fi
echo "Third-party notices for $TARGET: $OUTPUT"
