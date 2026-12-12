#!/usr/bin/env bash
# Builds Ore.app for Apple silicon Macs, signs it with Developer ID and notarizes it (or, for now, signs it ad hoc), into
# target/dist/<version>/ (or the folder given): a stapled DMG for first installs and a zip of the app
# for copies of Ore to replace themselves with (crates/ore-update). scripts/release/publish.sh then adds
# them to the feed. GitHub Actions runs it (.github/workflows/release.yml); it runs on a Mac of your own
# as well.
#
# Signing: a "Developer ID Application" certificate for team 67MBMKNV87 in the keychains searched (CI
# imports it into one of its own). With more than one, the one that expires last signs.
# Notarizing, whichever is set first:
#   NOTARY_KEY_PATH, NOTARY_KEY_ID, NOTARY_ISSUER   an App Store Connect API key (.p8), as CI does
#   NOTARY_APPLE_ID, NOTARY_PASSWORD                an Apple ID and an app-specific password
#   NOTARY_PROFILE (default "notary")               a keychain profile from
#       xcrun notarytool store-credentials notary --apple-id <apple-id> --team-id 67MBMKNV87
# UNSIGNED=1 builds without any of them: signed ad hoc and not notarized, as Ore is released for now. macOS
# then asks before a first open (System Settings › Privacy & Security › Open Anyway), and a copy that is Khon
# Labs' signed Ore never takes it as an update (crates/ore-update/src/mac.rs): once Mac releases are signed,
# keep them signed.
#
# The OAuth clients built into Ore (apps/desktop/src/app/outside.rs): ORE_MICROSOFT_CLIENT_ID, and
# ORE_GOOGLE_CLIENT_ID with ORE_GOOGLE_CLIENT_SECRET, or Google's download of its Desktop client at
# ~/.config/ore/google-client.json (GOOGLE_CLIENT_JSON), read when those two aren't set.
#
# Ore.app carries the third-party notices of what is built into it (scripts/release/notices.sh), in
# Contents/Resources/ThirdPartyNotices.txt; a licence notices.sh doesn't accept stops the release before the build.
#
# Tools: create-dmg (brew install create-dmg); rustup target add aarch64-apple-darwin; cargo-about (notices.sh).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
APP_NAME="Ore"
BUNDLE_ID="com.khonlabs.ore"
TEAM_ID="67MBMKNV87"
TARGET="aarch64-apple-darwin"
# The Cargo profile: release, or release-quick (no whole-program optimisation) to try the pipeline fast.
PROFILE="${CARGO_PROFILE:-release}"
# The updater's name for the computers this build is for (ore_update::target).
FEED_TARGET="macos-arm64"
GOOGLE_CLIENT_JSON="${GOOGLE_CLIENT_JSON:-$HOME/.config/ore/google-client.json}"
UNSIGNED="${UNSIGNED:-0}"
# The release goes into the khonlabs/updates repo, and GitHub turns away a file over 100 MiB.
MAX_SIZE=$((100 * 1024 * 1024))
# The requirement every copy of Ore checks a download against before it goes in (crates/ore-update/src/mac.rs):
# Khon Labs' Developer ID, for Ore's identifier.
REQUIREMENT="anchor apple generic and identifier \"$BUNDLE_ID\" and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"$TEAM_ID\""

step() { printf '\n==> %s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

# How notarytool signs in, from whichever credentials are set.
if [[ -n "${NOTARY_KEY_PATH:-}" ]]; then
  NOTARY=(--key "$NOTARY_KEY_PATH" --key-id "${NOTARY_KEY_ID:?NOTARY_KEY_ID goes with NOTARY_KEY_PATH}" --issuer "${NOTARY_ISSUER:?NOTARY_ISSUER goes with NOTARY_KEY_PATH}")
elif [[ -n "${NOTARY_APPLE_ID:-}" ]]; then
  NOTARY=(--apple-id "$NOTARY_APPLE_ID" --password "${NOTARY_PASSWORD:?NOTARY_PASSWORD goes with NOTARY_APPLE_ID}" --team-id "$TEAM_ID")
else
  NOTARY=(--keychain-profile "${NOTARY_PROFILE:-notary}")
fi

# Submits a file to the notary service and fails with the notary log unless it is accepted.
notarize() {
  local file="$1" result id status
  result="$(xcrun notarytool submit "$file" "${NOTARY[@]}" --wait --output-format json)"
  id="$(plutil -extract id raw -o - - <<<"$result")"
  status="$(plutil -extract status raw -o - - <<<"$result")"
  if [[ "$status" != "Accepted" ]]; then
    xcrun notarytool log "$id" "${NOTARY[@]}" >&2 || true
    fail "notarization of $(basename "$file") finished with status: $status"
  fi
}

# When the certificate with SHA-1 `$1` expires, in seconds since 1970. awk reads to the end: stopping
# early would SIGPIPE security, which pipefail turns into a failure.
expiry() {
  local end
  end="$(security find-certificate -a -Z -p \
    | awk -v hash="$1" '/^SHA-1 hash:/ { take = ($3 == hash) }
                        take && /BEGIN CERTIFICATE/ { pem = 1 }
                        pem { print }
                        pem && /END CERTIFICATE/ { pem = 0; take = 0 }' \
    | openssl x509 -noout -enddate | cut -d= -f2)"
  date -j -f "%b %e %H:%M:%S %Y %Z" "$end" +%s
}

# The size of file `$1` in bytes.
size_of() { stat -f %z "$1"; }

step "Checking prerequisites"
if [[ "$UNSIGNED" == 1 ]]; then
  echo "warning: UNSIGNED=1: signing ad hoc and not notarizing" >&2
else
  IDENTITY="" IDENTITY_END=0
  while read -r hash; do
    end="$(expiry "$hash")"
    if (( end > IDENTITY_END )); then IDENTITY="$hash" IDENTITY_END="$end"; fi
  done < <(security find-identity -v -p codesigning | awk -v team="($TEAM_ID)" '/Developer ID Application/ && index($0, team) { print $2 }')
  [[ -n "$IDENTITY" ]] || fail "no 'Developer ID Application' certificate for team $TEAM_ID in the keychain"
  NOW="$(date +%s)"
  (( IDENTITY_END > NOW )) || fail "the Developer ID certificate expired on $(date -r "$IDENTITY_END" +%F)"
  if (( IDENTITY_END - NOW < 45 * 24 * 3600 )); then
    echo "warning: the Developer ID certificate expires on $(date -r "$IDENTITY_END" +%F); replace it now (updates/README.md)" >&2
  fi
  xcrun notarytool history "${NOTARY[@]}" >/dev/null 2>&1 || fail "the notary service turns away the credentials given"
fi
command -v cargo >/dev/null || fail "cargo not found (rustup.rs)"
command -v create-dmg >/dev/null || fail "create-dmg not found (brew install create-dmg)"
rustup target list --installed | grep -qx "$TARGET" || fail "Rust target $TARGET not installed (rustup target add $TARGET)"

if [[ -z "${ORE_GOOGLE_CLIENT_ID:-}" && -f "$GOOGLE_CLIENT_JSON" ]]; then
  ORE_GOOGLE_CLIENT_ID="$(plutil -extract installed.client_id raw -o - "$GOOGLE_CLIENT_JSON")"
  ORE_GOOGLE_CLIENT_SECRET="$(plutil -extract installed.client_secret raw -o - "$GOOGLE_CLIENT_JSON")"
fi
# A trial build (release-quick) goes on without them, with no Gmail or Outlook sign-in.
lacking() {
  if [[ "$PROFILE" != release ]]; then echo "warning: $*; this trial build has no sign-in for it" >&2
  else fail "$*"; fi
}
[[ -n "${ORE_GOOGLE_CLIENT_ID:-}" && -n "${ORE_GOOGLE_CLIENT_SECRET:-}" ]] \
  || lacking "no Google client: set ORE_GOOGLE_CLIENT_ID and ORE_GOOGLE_CLIENT_SECRET, or put it at $GOOGLE_CLIENT_JSON"
[[ -n "${ORE_MICROSOFT_CLIENT_ID:-}" ]] || lacking "no Microsoft client: set ORE_MICROSOFT_CLIENT_ID"
export ORE_GOOGLE_CLIENT_ID ORE_GOOGLE_CLIENT_SECRET ORE_MICROSOFT_CLIENT_ID

VERSION="$("$ROOT/scripts/release/version.sh")"
[[ "$VERSION" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]] || fail "version $VERSION isn't major.minor.patch"
(( BASH_REMATCH[2] < 100 && BASH_REMATCH[3] < 100 )) || fail "version $VERSION has a part over 99; its build number would collide"
# The system orders copies of the app by CFBundleVersion: one number that grows with the version.
BUILD=$(( BASH_REMATCH[1] * 10000 + BASH_REMATCH[2] * 100 + BASH_REMATCH[3] ))
echo "Version $VERSION ($BUILD)"

OUT="${1:-$ROOT/target/dist/$VERSION}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
WORK="$OUT/macos-work"
APP="$WORK/$APP_NAME.app"
DMG="$OUT/$APP_NAME-$VERSION.dmg"
ZIP="$OUT/$APP_NAME-$VERSION-$FEED_TARGET.zip"
rm -rf "$WORK" "$DMG" "$ZIP" "$OUT/QUICK-macos"
mkdir -p "$WORK"

step "Writing the third-party notices"
NOTICES="$WORK/ThirdPartyNotices.txt"
"$ROOT/scripts/release/notices.sh" "$TARGET" "$NOTICES"

step "Building for $TARGET ($PROFILE)"
(cd "$ROOT" && MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --profile "$PROFILE" --locked -p ore-desktop --bin ore --target "$TARGET")

step "Putting $APP_NAME.app together"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$ROOT/target/$TARGET/$PROFILE/ore" "$APP/Contents/MacOS/ore"
# A quick build is for trying the pipeline: publish.sh turns it away.
[[ "$PROFILE" == release ]] || touch "$OUT/QUICK-macos"
strip -x "$APP/Contents/MacOS/ore"
cp "$ROOT/apps/desktop/bundle/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"
cp "$NOTICES" "$APP/Contents/Resources/ThirdPartyNotices.txt"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@BUILD@/$BUILD/g" "$ROOT/apps/desktop/bundle/Info.plist" >"$APP/Contents/Info.plist"
plutil -lint -s "$APP/Contents/Info.plist" || fail "Info.plist doesn't parse"
printf 'APPL????' >"$APP/Contents/PkgInfo"

if [[ "$UNSIGNED" == 1 ]]; then
  step "Signing ad hoc"
  codesign --force --sign - "$APP"
  # What every copy released unsigned checks before it puts this one in its place.
  codesign --verify --deep --strict -R="identifier \"$BUNDLE_ID\"" "$APP" || fail "the app fails the updater's check"
else
  step "Signing with Developer ID"
  codesign --force --options runtime --timestamp --sign "$IDENTITY" "$APP"
  codesign --verify --deep --strict --verbose=2 "$APP"
  # What every copy of Ore checks before it puts this one in its place.
  codesign --verify --deep --strict -R="$REQUIREMENT" "$APP" || fail "the signed app fails the updater's requirement"

  # Staple the app itself too, so it still validates offline once copied out of the DMG or unzipped.
  step "Notarizing app"
  ditto -c -k --keepParent "$APP" "$WORK/notarize.zip"
  notarize "$WORK/notarize.zip"
  rm "$WORK/notarize.zip"
  xcrun stapler staple "$APP"
  codesign --verify --deep --strict -R="$REQUIREMENT and notarized" "$APP" || fail "the app isn't notarized"
fi

step "Zipping for the updater"
ditto -c -k --keepParent "$APP" "$ZIP"
(( $(size_of "$ZIP") <= MAX_SIZE )) || fail "$(basename "$ZIP") is over 100 MiB, too big for GitHub to take into khonlabs/updates"

step "Building DMG"
STAGING="$WORK/dmg"
mkdir -p "$STAGING"
ditto "$APP" "$STAGING/$APP_NAME.app"
# Positions match scripts/dmg/make-background.swift. create-dmg arranges the window through Finder, so the
# first run on a Mac asks for permission to control Finder; on a CI runner Finder can be slow to answer, so
# it gets three tries.
for try in 1 2 3; do
  rm -f "$DMG" "$WORK"/rw.*.dmg
  if create-dmg \
    --volname "$APP_NAME" \
    --volicon "$APP/Contents/Resources/AppIcon.icns" \
    --background "$ROOT/scripts/dmg/background.tiff" \
    --window-pos 200 120 \
    --window-size 660 400 \
    --icon-size 128 \
    --text-size 13 \
    --icon "$APP_NAME.app" 170 180 \
    --hide-extension "$APP_NAME.app" \
    --app-drop-link 490 180 \
    --hdiutil-quiet \
    "$DMG" "$STAGING"; then
    break
  fi
  (( try < 3 )) || fail "create-dmg failed three times"
  echo "create-dmg failed; trying again" >&2
  hdiutil info | awk '/\/Volumes\/'"$APP_NAME"'/ { print $1 }' | xargs -n1 hdiutil detach -force >/dev/null 2>&1 || true
done
if [[ "$UNSIGNED" != 1 ]]; then
  codesign --sign "$IDENTITY" --timestamp "$DMG"
fi
(( $(size_of "$DMG") <= MAX_SIZE )) || fail "$(basename "$DMG") is over 100 MiB, too big for GitHub to take into khonlabs/updates"

if [[ "$UNSIGNED" != 1 ]]; then
  step "Notarizing DMG"
  notarize "$DMG"
  xcrun stapler staple "$DMG"

  step "Verifying with Gatekeeper"
  spctl --assess --type execute -vv "$APP"
  spctl --assess --type open --context context:primary-signature -vv "$DMG"
fi

rm -rf "$WORK"
step "Done: $OUT"
ls -l "$DMG" "$ZIP"
