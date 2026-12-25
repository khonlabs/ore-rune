#!/usr/bin/env bash
# Writes what the Gmail in memory holds every request to (crates/ore-sync/src/gmail/testing/api.json):
# each method Ore asks, with its parameters and the shapes of what it takes and gives, out of the
# document Google describes the API in. Run it to ask a method Ore didn't before, naming it below, or
# to hear what Google changed.
#
#   scripts/gmail-api.sh              from Google
#   scripts/gmail-api.sh <document>   from a copy of the document
set -euo pipefail
cd "$(dirname "$0")/.."

ADDRESS='https://gmail.googleapis.com/$discovery/rest?version=v1'
OUT=crates/ore-sync/src/gmail/testing/api.json
METHODS='[
  "getProfile", "labels.list", "settings.sendAs.list", "history.list", "threads.get",
  "messages.list", "messages.get", "messages.modify", "messages.batchModify", "messages.send",
  "drafts.list", "drafts.create", "drafts.delete"
]'

document() {
    if [ $# -gt 0 ]; then cat "$1"; else curl --fail --silent --show-error "$ADDRESS"; fi
}

written=$(document "$@" | jq -r --argjson asked "$METHODS" '
    # The type of a value: a name of a schema, a type of JSON, or a list of either.
    def type_of: if ."$ref" then ."$ref" elif .type == "array" then [.items | type_of] else .type end;
    # In an order of its own: the document has another each time.
    def sorted: to_entries | sort_by(.key) | from_entries;
    # The names of the schemas that `names` lead to, themselves among them.
    def reached($schemas): . as $names
        | ([$schemas[$names[]].properties[]? | .. | objects | ."$ref" // empty] + $names | unique) as $more
        | if $more == $names then $names else $more | reached($schemas) end;
    . as $document
    | [$asked[] | "gmail.users.\(.)"] as $asked
    | [.. | objects | select(.httpMethod? and (.id as $id | $asked | index($id)))] as $methods
    | if ($methods | length) != ($asked | length) then error("a method is not in the document") else . end
    | [$methods | sort_by(.id)[] | {
        id, httpMethod, path,
        query: (.parameters | with_entries(select(.value.location == "query") | .value |= {type, format, enum, repeated, required})
            | map_values(with_entries(select(.value != null))) | sorted),
        request: .request."$ref", response: .response."$ref", scopes: (.scopes | sort),
        upload: (.mediaUpload | if . then {maxSize, protocols: (.protocols | keys)} else null end)
      } | with_entries(select(.value != null))] as $methods
    | ([$methods[] | .request, .response | strings] | unique | reached($document.schemas)) as $schemas
    | "{",
      "  \"revision\": \(.revision | tojson),",
      "  \"methods\": [", ($methods | map("    " + tojson) | join(",\n")), "  ],",
      "  \"schemas\": {",
      ($schemas | map("    \(tojson): \($document.schemas[.].properties | map_values(type_of) | sorted | tojson)") | join(",\n")),
      "  }",
      "}"
')
printf '%s\n' "$written" >"$OUT"
echo "gmail-api: $(jq -r .revision "$OUT")"
