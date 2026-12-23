#!/usr/bin/env bash
# Prints the Rune revision the root Cargo.toml pins every anomalyco/rune line to (scripts/arch-check.sh
# holds them to one), for installing Rune's own tools at that same revision: rune-update-sign
# (rune-update), which signs the release feed.
#
#   cargo install --locked --git https://github.com/anomalyco/rune --rev "$(scripts/release/rune-rev.sh)" \
#     rune-update --features manifest-sign --bin rune-update-sign
set -euo pipefail
cd "$(dirname "$0")/../.."

revs="$(grep -o 'github.com/anomalyco/rune", rev = "[0-9a-f]*"' Cargo.toml | sed 's/.*rev = "\(.*\)"/\1/' | sort -u)"
[[ -n "$revs" ]] || { echo "error: Cargo.toml pins no anomalyco/rune rev" >&2; exit 1; }
[[ "$(wc -l <<<"$revs" | tr -d ' ')" == 1 ]] || { echo "error: Cargo.toml pins Rune at more than one rev" >&2; exit 1; }
echo "$revs"
