#!/usr/bin/env bash
# The wiki's health (wiki/, AGENTS.md "Wiki"). Fails, listing every problem, when a page is missing
# from wiki/index.md or listed twice, names no source or one that is gone, links to nothing, or has
# outgrown what is read in one go.
#
#   scripts/wiki-check.sh           check
#   scripts/wiki-check.sh --stale   list the pages whose sources have commits newer than the page:
#                                   what to read against the code next, not a failure
set -euo pipefail

cd "$(dirname "$0")/.."
LARGEST=$((30 * 1024))
failed=0

fail() {
    echo "wiki-check: $*" >&2
    failed=1
}

pages() { find wiki -name '*.md' ! -path wiki/index.md ! -path wiki/log.md | sort; }

# The paths under "sources:" in a page's front matter.
sources() {
    awk 'NR == 1 && $0 != "---" { exit }
         NR > 1 && $0 == "---"  { exit }
         /^sources:$/           { listing = 1; next }
         /^[^ ]/                { listing = 0 }
         listing                { sub(/^ *- */, ""); print }' "$1"
}

# A file's link targets, leaving out code, addresses on the web and places within the page.
links() {
    awk '/^ *```/ { code = !code; next } !code { gsub(/`[^`]*`/, ""); print }' "$1" |
        { grep -oE '\]\([^)]+\)' || true; } |
        sed -E 's/^\]\(//; s/\)$//; s/#.*$//' |
        { grep -vE '^$|^[a-z]+:' || true; }
}

stale() {
    local page source written newer
    while IFS= read -r page; do
        written="$(git log -1 --format=%H -- "$page")"
        [ -n "$written" ] || continue
        set --
        while IFS= read -r source; do
            set -- "$@" "$source"
            # A module's file stands for the folder of its parts too.
            case "$source" in *.rs) set -- "$@" "${source%.rs}" ;; esac
        done < <(sources "$page")
        [ "$#" -gt 0 ] || continue
        newer="$(git rev-list --count "$written..HEAD" -- "$@")"
        [ "$newer" -eq 0 ] || printf '%4d  %s\n' "$newer" "$page"
    done < <(pages) | sort -rn
}

if [ "${1:-}" = "--stale" ]; then
    stale
    exit 0
fi

while IFS= read -r page; do
    listed="$(links wiki/index.md | grep -cFx "${page#wiki/}" || true)"
    [ "$listed" -eq 1 ] || fail "$page is in wiki/index.md $listed times; list it once"

    named=0
    while IFS= read -r source; do
        named=1
        [ -e "$source" ] || fail "$page: its source $source is gone"
    done < <(sources "$page")
    [ "$named" -eq 1 ] || fail "$page names no sources"

    size="$(wc -c <"$page" | tr -d ' ')"
    [ "$size" -le "$LARGEST" ] || fail "$page is $size bytes; shorten it or split it by subject (limit $LARGEST)"
done < <(pages)

while IFS= read -r file; do
    while IFS= read -r target; do
        [ -e "$(dirname "$file")/$target" ] || fail "$file links to $target, which isn't there"
    done < <(links "$file")
done < <(find wiki -name '*.md' | sort)

[ "$failed" -eq 0 ] || exit 1
echo "wiki-check: ok"
