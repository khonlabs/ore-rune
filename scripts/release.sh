#!/usr/bin/env bash
# Builds Ore.app for Apple silicon Macs, signs it with Developer ID, notarizes it, and adds it to Ore's
# release feed in the khonlabs/updates site: a stapled DMG for first installs and a zip of the app for
# copies of Ore to replace themselves with (crates/ore-update), named by
# https://updates.khonlabs.com/ore/release.json.
#
# One-time setup:
#   1. A "Developer ID Application" certificate for team 67MBMKNV87 in the login keychain. With more than
#      one, the release signs with the one that expires last.
#   2. xcrun notarytool store-credentials notary --apple-id <apple-id> --team-id 67MBMKNV87
#      (asks for an app-specific password from account.apple.com)
#   3. brew install create-dmg; rustup target add aarch64-apple-darwin
#   4. The OAuth clients built into the release (apps/desktop/src/app/outside.rs): ORE_MICROSOFT_CLIENT_ID,
#      and ORE_GOOGLE_CLIENT_ID with ORE_GOOGLE_CLIENT_SECRET, or Google's download of its Desktop client
#      at ~/.config/ore/google-client.json (GOOGLE_CLIENT_JSON), read when those two aren't set.
#
# Before each release, raise version in the root Cargo.toml's [workspace.package] and write
# ReleaseNotes/<version>.html: an HTML fragment (no <html>/<body>), published as a page of its own.
#
# Usage: scripts/release.sh        Output: target/dist/<version>/, copied into the feed.
# Publishing the updates site afterwards is a separate, manual step (printed at the end).
#
# The release files go in public/ore/releases/, not beside the Swift app's Sparkle feed in public/ore/:
# Sparkle's generate_appcast adds every archive in that folder to its appcast, and would offer this
# build to the Swift app's copies.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="Ore"
BUNDLE_ID="com.khonlabs.ore"
TEAM_ID="67MBMKNV87"
TARGET="aarch64-apple-darwin"
# The updater's name for the computers this build is for (ore_update::target).
FEED_TARGET="macos-arm64"
NOTARY_PROFILE="${NOTARY_PROFILE:-notary}"
GOOGLE_CLIENT_JSON="${GOOGLE_CLIENT_JSON:-$HOME/.config/ore/google-client.json}"
UPDATES_DIR="${UPDATES_DIR:-$(cd "$ROOT/../.." && pwd)/updates}"
FEED_DIR="$UPDATES_DIR/public/ore"
RELEASES_DIR="$FEED_DIR/releases"
FEED_URL="https://updates.khonlabs.com/ore"
# Cloudflare Pages serves files up to 25 MiB.
MAX_SIZE=$((25 * 1024 * 1024))
# The requirement every copy of Ore checks a download against before it goes in (crates/ore-update/src/mac.rs):
# Khon Labs' Developer ID, for Ore's identifier.
REQUIREMENT="anchor apple generic and identifier \"$BUNDLE_ID\" and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"$TEAM_ID\""

step() { printf '\n==> %s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

# Submits a file to the notary service and fails with the notary log unless it is accepted.
notarize() {
  local file="$1" result id status
  result="$(xcrun notarytool submit "$file" --keychain-profile "$NOTARY_PROFILE" --wait --output-format json)"
  id="$(plutil -extract id raw -o - - <<<"$result")"
  status="$(plutil -extract status raw -o - - <<<"$result")"
  if [[ "$status" != "Accepted" ]]; then
    xcrun notarytool log "$id" --keychain-profile "$NOTARY_PROFILE" >&2 || true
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
IDENTITY="" IDENTITY_END=0
while read -r hash; do
  end="$(expiry "$hash")"
  if (( end > IDENTITY_END )); then IDENTITY="$hash" IDENTITY_END="$end"; fi
done < <(security find-identity -v -p codesigning | awk -v team="($TEAM_ID)" '/Developer ID Application/ && index($0, team) { print $2 }')
[[ -n "$IDENTITY" ]] || fail "no 'Developer ID Application' certificate for team $TEAM_ID in the keychain (see setup step 1)"
NOW="$(date +%s)"
(( IDENTITY_END > NOW )) || fail "the Developer ID certificate expired on $(date -r "$IDENTITY_END" +%F)"
if (( IDENTITY_END - NOW < 45 * 24 * 3600 )); then
  echo "warning: the Developer ID certificate expires on $(date -r "$IDENTITY_END" +%F); replace it now (updates/README.md)" >&2
fi
xcrun notarytool history --keychain-profile "$NOTARY_PROFILE" >/dev/null 2>&1 \
  || fail "notary keychain profile '$NOTARY_PROFILE' not found (see setup step 2)"
command -v cargo >/dev/null || fail "cargo not found (rustup.rs)"
command -v create-dmg >/dev/null || fail "create-dmg not found (brew install create-dmg)"
rustup target list --installed | grep -qx "$TARGET" || fail "Rust target $TARGET not installed (rustup target add $TARGET)"
[[ -d "$FEED_DIR" ]] || fail "feed folder $FEED_DIR not found (set UPDATES_DIR to the khonlabs/updates checkout)"

if [[ -z "${ORE_GOOGLE_CLIENT_ID:-}" && -f "$GOOGLE_CLIENT_JSON" ]]; then
  ORE_GOOGLE_CLIENT_ID="$(plutil -extract installed.client_id raw -o - "$GOOGLE_CLIENT_JSON")"
  ORE_GOOGLE_CLIENT_SECRET="$(plutil -extract installed.client_secret raw -o - "$GOOGLE_CLIENT_JSON")"
fi
[[ -n "${ORE_GOOGLE_CLIENT_ID:-}" && -n "${ORE_GOOGLE_CLIENT_SECRET:-}" ]] \
  || fail "no Google client: set ORE_GOOGLE_CLIENT_ID and ORE_GOOGLE_CLIENT_SECRET, or put it at $GOOGLE_CLIENT_JSON (see setup step 4)"
[[ -n "${ORE_MICROSOFT_CLIENT_ID:-}" ]] || fail "no Microsoft client: set ORE_MICROSOFT_CLIENT_ID (see setup step 4)"
export ORE_GOOGLE_CLIENT_ID ORE_GOOGLE_CLIENT_SECRET ORE_MICROSOFT_CLIENT_ID

VERSION="$(cd "$ROOT" && cargo pkgid -p ore-desktop | sed 's/.*[#@]//')"
[[ "$VERSION" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]] || fail "version $VERSION isn't major.minor.patch"
(( BASH_REMATCH[2] < 100 && BASH_REMATCH[3] < 100 )) || fail "version $VERSION has a part over 99; its build number would collide"
# The system orders copies of the app by CFBundleVersion: one number that grows with the version.
BUILD=$(( BASH_REMATCH[1] * 10000 + BASH_REMATCH[2] * 100 + BASH_REMATCH[3] ))
NOTES="$ROOT/ReleaseNotes/$VERSION.html"
echo "Version $VERSION ($BUILD)"
[[ -f "$NOTES" ]] || fail "release notes ReleaseNotes/$VERSION.html not found"

DMG_NAME="$APP_NAME-$VERSION.dmg"
ZIP_NAME="$APP_NAME-$VERSION-$FEED_TARGET.zip"
NOTES_NAME="$APP_NAME-$VERSION.html"
# Released files are cached forever, so none may be reused, and the feed only moves forward.
for name in "$DMG_NAME" "$ZIP_NAME" "$NOTES_NAME"; do
  [[ ! -e "$RELEASES_DIR/$name" ]] || fail "$name is already in the feed; raise the version"
done
if [[ -f "$FEED_DIR/release.json" ]]; then
  LIVE="$(plutil -extract version raw -o - "$FEED_DIR/release.json")"
  [[ "$(printf '%s\n%s\n' "$LIVE" "$VERSION" | sort -t. -k1,1n -k2,2n -k3,3n | tail -1)" == "$VERSION" && "$LIVE" != "$VERSION" ]] \
    || fail "the feed already offers Ore $LIVE; raise the version past it"
fi

OUT="$ROOT/target/dist/$VERSION"
APP="$OUT/$APP_NAME.app"
rm -rf "$OUT"
mkdir -p "$OUT"

step "Building for $TARGET"
(cd "$ROOT" && MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --release --locked -p ore-desktop --bin ore --target "$TARGET")

step "Putting $APP_NAME.app together"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$ROOT/target/$TARGET/release/ore" "$APP/Contents/MacOS/ore"
strip -x "$APP/Contents/MacOS/ore"
cp "$ROOT/apps/desktop/bundle/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@BUILD@/$BUILD/g" "$ROOT/apps/desktop/bundle/Info.plist" >"$APP/Contents/Info.plist"
plutil -lint -s "$APP/Contents/Info.plist" || fail "Info.plist doesn't parse"
printf 'APPL????' >"$APP/Contents/PkgInfo"

step "Signing with Developer ID"
codesign --force --options runtime --timestamp --sign "$IDENTITY" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
# What every copy of Ore checks before it puts this one in its place.
codesign --verify --deep --strict -R="$REQUIREMENT" "$APP" || fail "the signed app fails the updater's requirement"

# Staple the app itself too, so it still validates offline once copied out of the DMG or unzipped.
step "Notarizing app"
ditto -c -k --keepParent "$APP" "$OUT/notarize.zip"
notarize "$OUT/notarize.zip"
rm "$OUT/notarize.zip"
xcrun stapler staple "$APP"
codesign --verify --deep --strict -R="$REQUIREMENT and notarized" "$APP" || fail "the app isn't notarized"

step "Zipping for the updater"
ZIP="$OUT/$ZIP_NAME"
ditto -c -k --keepParent "$APP" "$ZIP"
(( $(size_of "$ZIP") <= MAX_SIZE )) || fail "$ZIP_NAME is over 25 MiB, too big for Pages"

step "Building DMG"
DMG="$OUT/$DMG_NAME"
STAGING="$OUT/dmg"
mkdir -p "$STAGING"
ditto "$APP" "$STAGING/$APP_NAME.app"
# Positions match scripts/dmg/make-background.swift. create-dmg arranges the window through Finder, so the
# first run asks for permission to control Finder.
create-dmg \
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
  "$DMG" "$STAGING"
rm -rf "$STAGING"
codesign --sign "$IDENTITY" --timestamp "$DMG"
(( $(size_of "$DMG") <= MAX_SIZE )) || fail "$DMG_NAME is over 25 MiB, too big for Pages"

step "Notarizing DMG"
notarize "$DMG"
xcrun stapler staple "$DMG"

step "Verifying with Gatekeeper"
spctl --assess --type execute -vv "$APP"
spctl --assess --type open --context context:primary-signature -vv "$DMG"

step "Adding to the feed"
mkdir -p "$RELEASES_DIR"
cp "$ZIP" "$DMG" "$RELEASES_DIR/"
{
  printf '<!doctype html>\n<html lang="en">\n<meta charset="utf-8">\n'
  printf '<meta name="viewport" content="width=device-width, initial-scale=1">\n'
  printf '<title>What’s new in %s %s</title>\n<body>\n<h1>%s %s</h1>\n' "$APP_NAME" "$VERSION" "$APP_NAME" "$VERSION"
  cat "$NOTES"
  printf '\n</body>\n</html>\n'
} >"$RELEASES_DIR/$NOTES_NAME"
# The feed goes last, and whole: a copy of Ore that reads it finds every file it names in place.
cat >"$FEED_DIR/.release.json.new" <<EOF
{
  "version": "$VERSION",
  "page": "$FEED_URL/releases/$DMG_NAME",
  "notes": "$FEED_URL/releases/$NOTES_NAME",
  "downloads": {
    "$FEED_TARGET": {
      "url": "$FEED_URL/releases/$ZIP_NAME",
      "size": $(size_of "$ZIP"),
      "sha256": "$(shasum -a 256 "$ZIP" | cut -d' ' -f1)"
    }
  }
}
EOF
plutil -convert xml1 -o /dev/null "$FEED_DIR/.release.json.new" || fail "release.json doesn't parse"
mv "$FEED_DIR/.release.json.new" "$FEED_DIR/release.json"

step "Done: $OUT"
cat <<EOF
Added to $FEED_DIR. Review, then publish the updates site (Pages deploys on push to main):
  cd "$UPDATES_DIR"
  git add -A && git commit -m "Ore $VERSION (Rune)"
  git push
EOF
