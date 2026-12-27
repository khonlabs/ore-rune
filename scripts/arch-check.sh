#!/usr/bin/env bash
# Architecture guardrails (wiki/architecture/overview.md). Cheap: reads manifests and sources only.
# Exits non-zero on the first broken rule set, listing every violation it found.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
failed=0

fail() {
    echo "arch-check: $*" >&2
    failed=1
}

# 1. One Rune rev: every anomalyco/rune dependency and patch shares a single URL and rev.
revs="$(grep -o 'github.com/anomalyco/rune", rev = "[0-9a-f]*"' Cargo.toml | sort -u | wc -l | tr -d ' ')"
if [ "$revs" != "1" ]; then
    fail "Cargo.toml pins Rune at $revs different revs; every rune line must share one rev"
fi
if grep -rn --include=Cargo.toml 'anomalyco/rune' apps crates features >/dev/null; then
    fail "pin Rune only in the root Cargo.toml's [workspace.dependencies]; members use 'rune.workspace = true'"
fi

# 2. Layers point down: crates/ never depend on features/ or apps/; features/ never on apps/, on
#    each other, or on the crates that read, fetch, send, store and sync mail and sign accounts in
#    (ore-imap, ore-keychain, ore-mime, ore-net, ore-oauth, ore-smtp, ore-store, ore-sync), keep
#    Ore itself current (ore-update) and show mail in the system's web view (ore-webview), which are
#    the app's to use: a feature sees mail through ore-core alone.
for manifest in crates/*/Cargo.toml; do
    if grep -nE '^ore-(feature-|desktop)' "$manifest" >/dev/null; then
        fail "$manifest: crates/ may not depend on features/ or apps/"
    fi
done
for manifest in features/*/Cargo.toml; do
    if grep -nE '^ore-(feature-|desktop)' "$manifest" >/dev/null; then
        fail "$manifest: a feature may not depend on another feature or on apps/"
    fi
    if grep -nE '^ore-(imap|keychain|mime|net|oauth|smtp|store|sync|update|webview)\b' "$manifest" >/dev/null; then
        fail "$manifest: a feature may not depend on ore-imap, ore-keychain, ore-mime, ore-net, ore-oauth, ore-smtp, ore-store, ore-sync, ore-update or ore-webview; the app does their work"
    fi
done

# 3. Feature crates are named ore-feature-<folder>.
for dir in features/*/; do
    name="$(basename "$dir")"
    if ! grep -q "^name = \"ore-feature-$name\"" "$dir/Cargo.toml"; then
        fail "$dir/Cargo.toml: the crate must be named ore-feature-$name"
    fi
done

# 4. No unsafe code in Ore's own crates.
for entry in apps/*/src/lib.rs apps/*/src/main.rs crates/*/src/lib.rs features/*/src/lib.rs; do
    [ -f "$entry" ] || continue
    if ! grep -q '^#!\[forbid(unsafe_code)\]' "$entry"; then
        fail "$entry: add #![forbid(unsafe_code)]"
    fi
done

# 5. Hand-written Rust files stay under 800 lines (tests excluded by keeping them in tests.rs).
while IFS= read -r file; do
    case "$file" in */tests.rs | *_tests.rs) continue ;; esac
    lines="$(wc -l <"$file" | tr -d ' ')"
    if [ "$lines" -gt 800 ]; then
        fail "$file has $lines lines; split it by capability (limit 800)"
    fi
done < <(find apps crates features -name '*.rs' -not -path '*/target/*')

if [ "$failed" -ne 0 ]; then
    exit 1
fi
echo "arch-check: ok"
