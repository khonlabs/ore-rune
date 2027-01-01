#!/usr/bin/env bash
# Builds Ore.app for Apple silicon Macs, signs it with Developer ID and notarizes it, into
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
# UNSIGNED=1 builds without any of them: signed ad hoc and not notarized. macOS then asks before a first
# open (System Settings › Privacy & Security › Open Anyway), and for the keychain again at each update.
# Mac releases are signed: keep them signed.
#
# The OAuth clients built into Ore (apps/desktop/src/app/outside.rs): ORE_MICROSOFT_CLIENT_ID; and the
# founder's at Google, sealed with ORE_FOUNDER_CODE (common.sh), ORE_GOOGLE_CLIENT_ID with
# ORE_GOOGLE_CLIENT_SECRET, or Google's download of it at ~/.config/ore/google-client.json
# (GOOGLE_CLIENT_JSON), read when those two aren't set.
#
# Ore.app carries the third-party notices of what is built into it (scripts/release/notices.sh), in
# Contents/Resources/ThirdPartyNotices.txt; a licence notices.sh doesn't accept stops the release before the build.
#
# Tools: create-dmg (brew install create-dmg); rustup target add aarch64-apple-darwin; cargo-about (notices.sh).
set -euo pipefail
source "$(dirname "$0")/common.sh"

BUNDLE_ID="com.khonlabs.ore"
TEAM_ID="67MBMKNV87"
TARGET="aarch64-apple-darwin"
GOOGLE_CLIENT_JSON="${GOOGLE_CLIENT_JSON:-$HOME/.config/ore/google-client.json}"
UNSIGNED="${UNSIGNED:-0}"
# What a signed Ore is: Khon Labs' Developer ID, for Ore's identifier.
REQUIREMENT="anchor apple generic and identifier \"$BUNDLE_ID\" and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"$TEAM_ID\""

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

step "Checking prerequisites"
if [[ "$UNSIGNED" == 1 ]]; then
  warn "UNSIGNED=1: signing ad hoc and not notarizing"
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
    warn "the Developer ID certificate expires on $(date -r "$IDENTITY_END" +%F); replace it now (updates/README.md)"
  fi
  xcrun notarytool history "${NOTARY[@]}" >/dev/null 2>&1 || fail "the notary service turns away the credentials given"
fi
command -v create-dmg >/dev/null || fail "create-dmg not found (brew install create-dmg)"
if [[ -z "${ORE_GOOGLE_CLIENT_ID:-}" && -f "$GOOGLE_CLIENT_JSON" ]]; then
  ORE_GOOGLE_CLIENT_ID="$(plutil -extract installed.client_id raw -o - "$GOOGLE_CLIENT_JSON")"
  ORE_GOOGLE_CLIENT_SECRET="$(plutil -extract installed.client_secret raw -o - "$GOOGLE_CLIENT_JSON")"
fi
begin_build macos "$TARGET" "${1:-}"
rm -f "${OUT:?}/${DMG:?}" "${OUT:?}/${MAC_ZIP:?}"
APP="$WORK/Ore.app"
IFS=. read -r major minor patch <<<"$VERSION"
(( minor < 100 && patch < 100 )) || fail "version $VERSION has a part over 99; its build number would collide"
# The system orders copies of the app by CFBundleVersion: one number that grows with the version.
BUILD=$(( major * 10000 + minor * 100 + patch ))

step "Writing the third-party notices"
NOTICES="$WORK/ThirdPartyNotices.txt"
"$ROOT/scripts/release/notices.sh" "$TARGET" "$NOTICES"

step "Building for $TARGET ($PROFILE)"
# Without the tools for looking at an app (`tools`, in apps/desktop/Cargo.toml).
(cd "$ROOT" && MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --profile "$PROFILE" --locked -p ore-desktop --bin ore --no-default-features --target "$TARGET")

step "Putting Ore.app together"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$ROOT/target/$TARGET/$PROFILE/ore" "$APP/Contents/MacOS/ore"
cp "$ROOT/apps/desktop/bundle/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"
cp "$NOTICES" "$APP/Contents/Resources/ThirdPartyNotices.txt"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@BUILD@/$BUILD/g" "$ROOT/apps/desktop/bundle/Info.plist" >"$APP/Contents/Info.plist"
plutil -lint -s "$APP/Contents/Info.plist" || fail "Info.plist doesn't parse"
printf 'APPL????' >"$APP/Contents/PkgInfo"

if [[ "$UNSIGNED" == 1 ]]; then
  step "Signing ad hoc"
  codesign --force --sign - "$APP"
  codesign --verify --deep --strict -R="identifier \"$BUNDLE_ID\"" "$APP" || fail "the app isn't signed as Ore"
else
  step "Signing with Developer ID"
  codesign --force --options runtime --timestamp --sign "$IDENTITY" "$APP"
  codesign --verify --deep --strict --verbose=2 "$APP"
  codesign --verify --deep --strict -R="$REQUIREMENT" "$APP" || fail "the app isn't signed as Khon Labs' Ore"

  # Staple the app itself too, so it still validates offline once copied out of the DMG or unzipped.
  step "Notarizing app"
  ditto -c -k --keepParent "$APP" "$WORK/notarize.zip"
  notarize "$WORK/notarize.zip"
  rm "$WORK/notarize.zip"
  xcrun stapler staple "$APP"
  codesign --verify --deep --strict -R="$REQUIREMENT and notarized" "$APP" || fail "the app isn't notarized"
fi

step "Zipping for the updater"
ditto -c -k --keepParent "$APP" "$OUT/$MAC_ZIP"
within_max_size "$OUT/$MAC_ZIP"

step "Building DMG"
STAGING="$WORK/dmg"
mkdir -p "$STAGING"
ditto "$APP" "$STAGING/Ore.app"
# Positions match scripts/dmg/make-background.swift. create-dmg arranges the window through Finder, so the
# first run on a Mac asks for permission to control Finder; on a CI runner Finder can be slow to answer, so
# it gets three tries. Compressed with LZMA (ULMO), which a Mac opens since 10.15: about a quarter smaller
# than create-dmg's own zlib.
for try in 1 2 3; do
  rm -f "$WORK"/*.dmg
  if create-dmg \
    --volname "Ore" \
    --volicon "$APP/Contents/Resources/AppIcon.icns" \
    --background "$ROOT/scripts/dmg/background.tiff" \
    --window-pos 200 120 \
    --window-size 660 400 \
    --icon-size 128 \
    --text-size 13 \
    --icon "Ore.app" 170 180 \
    --hide-extension "Ore.app" \
    --app-drop-link 490 180 \
    --format ULMO \
    --hdiutil-quiet \
    "$WORK/$DMG" "$STAGING"; then
    break
  fi
  (( try < 3 )) || fail "create-dmg failed three times"
  warn "create-dmg failed; trying again"
  hdiutil info | awk '/\/Volumes\/Ore/ { print $1 }' | xargs -n1 hdiutil detach -force >/dev/null 2>&1 || true
done
mv "$WORK/$DMG" "$OUT/$DMG"
if [[ "$UNSIGNED" != 1 ]]; then
  codesign --sign "$IDENTITY" --timestamp "$OUT/$DMG"
fi
within_max_size "$OUT/$DMG"

if [[ "$UNSIGNED" != 1 ]]; then
  step "Notarizing DMG"
  notarize "$OUT/$DMG"
  xcrun stapler staple "$OUT/$DMG"

  step "Verifying with Gatekeeper"
  spctl --assess --type execute -vv "$APP"
  spctl --assess --type open --context context:primary-signature -vv "$OUT/$DMG"
fi

rm -rf "${OUT:?}/macos-work"
step "Done: $OUT"
ls -l "$OUT/$DMG" "$OUT/$MAC_ZIP"
