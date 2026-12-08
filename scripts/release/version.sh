#!/usr/bin/env bash
# Prints the version being released: ore-desktop's, which is the workspace's ([workspace.package] in
# the root Cargo.toml).
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo pkgid -p ore-desktop | sed 's/.*[#@]//'
