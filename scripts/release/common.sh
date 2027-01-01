# What the release's scripts and the workflow's own steps share, sourced: what a release's files are
# called and what each is to Ore's updater, which this file alone says, and what the builds for each
# system do alike. For bash 3.2 too, a Mac's.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# The Cargo profile: release, or release-quick (no whole-program optimisation) to try the pipeline fast.
PROFILE="${CARGO_PROFILE:-release}"
# Where releases are kept: ore-rune's GitHub releases, each under its tag, v<version>, and its files
# downloaded from under RELEASES_URL/v<version>/.
REPO="khonlabs/ore-rune"
RELEASES_URL="https://github.com/$REPO/releases/download"

# On GitHub's runners a warning or an error shows on the run's own page as well.
if [[ "${GITHUB_ACTIONS:-}" == true ]]; then WARNING="::warning::" ERROR="::error::"
else WARNING="warning: " ERROR="error: "; fi
step() { printf '\n==> %s\n' "$*"; }
warn() { printf '%s%s\n' "$WARNING" "$*" >&2; }
fail() { printf '%s%s\n' "$ERROR" "$*" >&2; exit 1; }

# Names Ore `$1` and its files: VERSION, and DMG to APPIMAGE.
release() {
  [[ "$1" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "version $1 isn't major.minor.patch"
  VERSION="$1"
  DMG="Ore-$1.dmg"
  MAC_ZIP="Ore-$1-macos-arm64.zip"
  SETUP="Ore-$1-windows-x64-setup.exe"
  WIN_ZIP="Ore-$1-windows-x64.zip"
  APPIMAGE="Ore-$1-linux-x64.AppImage"
  # What each is to the updater, <target>=<file>, by the keys rune-update looks for.
  TARGETS=(
    # Ore.app alone, which the updater unpacks with ditto.
    "darwin-aarch64=$MAC_ZIP"
    # What a Mac copy that can't replace itself offers to download.
    "macos-arm64-dmg=$DMG"
    # ore.exe and its notices, which the updater puts in place.
    "windows-x64=$WIN_ZIP"
    # For a first install, and for a PC's copy that can't replace itself.
    "windows-x64-setup=$SETUP"
    # Linux's update as it is, and its first install.
    "linux-x64-appimage=$APPIMAGE"
  )
}

# Begins the build of `$1`'s files (macos, windows or linux) for Rust target `$2` into folder `$3`, by
# default target/dist/<version>/: OUT, with WORK in it for what isn't released.
begin_build() {
  command -v cargo >/dev/null || fail "cargo not found (rustup.rs)"
  # Not grep -q, which leaves at its match: rustup, still writing, would then fail the check.
  rustup target list --installed | grep -x "$2" >/dev/null || fail "Rust target $2 not installed (rustup target add $2)"
  [[ -n "${ORE_MICROSOFT_CLIENT_ID:-}" ]] || lacking "no Microsoft client: set ORE_MICROSOFT_CLIENT_ID"
  export ORE_MICROSOFT_CLIENT_ID
  seal_founder_client
  release "$("$ROOT/scripts/release/version.sh")"
  echo "Version $VERSION"
  OUT="${3:-$ROOT/target/dist/$VERSION}"
  mkdir -p "$OUT"
  OUT="$(cd "$OUT" && pwd)"
  WORK="$OUT/$1-work"
  rm -rf "${OUT:?}/$1-work" "${OUT:?}/QUICK-$1"
  mkdir -p "$WORK"
  # A quick build is for trying the pipeline: publish.sh turns it away.
  [[ "$PROFILE" == release ]] || touch "$OUT/QUICK-$1"
}

# Seals the founder's Google client, ORE_GOOGLE_CLIENT_ID and ORE_GOOGLE_CLIENT_SECRET, with their code,
# ORE_FOUNDER_CODE, into what Ore carries of it, ORE_FOUNDER_CLIENT (crates/ore-seal): anyone can read what
# is in a copy of Ore, so neither the client nor the code goes into one as it is. What seals it runs here,
# whichever system Ore is built for.
seal_founder_client() {
  if [[ -z "${ORE_GOOGLE_CLIENT_ID:-}" || -z "${ORE_GOOGLE_CLIENT_SECRET:-}" || -z "${ORE_FOUNDER_CODE:-}" ]]; then
    lacking "no founder's Google client: set ORE_GOOGLE_CLIENT_ID, ORE_GOOGLE_CLIENT_SECRET and ORE_FOUNDER_CODE"
    return 0
  fi
  step "Sealing the founder's Google client"
  export ORE_FOUNDER_CODE
  ORE_FOUNDER_CLIENT="$(
    printf '{"installed":{"client_id":"%s","client_secret":"%s"}}' "$ORE_GOOGLE_CLIENT_ID" "$ORE_GOOGLE_CLIENT_SECRET" \
      | cargo run --quiet --locked --manifest-path "$ROOT/Cargo.toml" -p ore-seal --example seal
  )" || fail "the founder's Google client couldn't be sealed"
  export ORE_FOUNDER_CLIENT
  # Nothing built from here on needs them.
  unset ORE_GOOGLE_CLIENT_ID ORE_GOOGLE_CLIENT_SECRET ORE_FOUNDER_CODE
}

# A trial build (release-quick) goes on without an OAuth client, with no sign-in for it.
lacking() {
  if [[ "$PROFILE" != release ]]; then warn "$*; this trial build has no sign-in for it"; else fail "$*"; fi
}

# Holds download `$1` to `$2` MiB, 100 by default: a person waits for it. Only a release is published: a
# trial build, without whole-program optimisation, is larger than the release, and main's own release
# build (.github/workflows/release.yml) holds the release to it.
within_max_size() {
  local size max="${2:-100}"
  size="$(wc -c <"$1" | tr -d ' ')"
  echo "$(basename "$1"): $(awk -v s="$size" 'BEGIN { printf "%.1f MiB", s / 1048576 }')"
  (( size > max * 1048576 )) || return 0
  [[ "$PROFILE" != release ]] || fail "$(basename "$1") is over $max MiB"
  warn "this trial build is over $max MiB; a release must be under it"
}
