#!/usr/bin/env bash
# Sets the version Ore is built as, in this checkout only: [workspace.package] in the root Cargo.toml
# and the workspace's own crates in Cargo.lock, so `cargo build --locked` still holds. The release
# workflow runs it before each build it publishes, with the version its Plan job chose from the tags
# and the Conventional Commits since the last one;
# nothing is committed.
#
# Usage: scripts/release/set-version.sh <major.minor.patch>
set -euo pipefail
cd "$(dirname "$0")/../.."

version="${1:-}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "error: give a version such as 0.1.17, not '$version'" >&2; exit 1; }

# The first `version = ` after [workspace.package].
perl -0pi -e 's/(\[workspace\.package\][^\[]*?\nversion = )"[^"]*"/$1"'"$version"'"/' Cargo.toml
# Each workspace crate: an ore-* package with no source line, as crates from elsewhere carry one.
perl -0pi -e 's/(\[\[package\]\]\nname = "ore-[a-z0-9-]+"\nversion = )"[^"]*"(\n(?!source))/$1"'"$version"'"$2/g' Cargo.lock

[[ "$(scripts/release/version.sh)" == "$version" ]] || { echo "error: Cargo.toml didn't take $version" >&2; exit 1; }
echo "Ore is built as $version"
