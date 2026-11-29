#!/usr/bin/env bash
# Record deleted and added tests in a committed kill matrix, with no run.
#   usage: update-tests.sh <matrix dir> <removed.txt> <added.txt>
#   removed.txt  tests deleted or merged away, one per line (may be empty)
#   added.txt    tests added or changed, one per line (may be empty)
# A removed test leaves tests.txt and every killed_by. An added test joins
# tests.txt and meta.json's unknown_tests: its kills are unknown until the
# next full run, so find-candidates.sh neither judges it nor lets it subsume.

set -euo pipefail

dir=${1:?usage: update-tests.sh <matrix dir> <removed.txt> <added.txt>}
removed=${2:?usage: update-tests.sh <matrix dir> <removed.txt> <added.txt>}
added=${3:?usage: update-tests.sh <matrix dir> <removed.txt> <added.txt>}
command -v jq &>/dev/null || { echo "update-tests.sh: jq not found" >&2; exit 1; }

list() { jq -R . "$1" | jq -sc 'map(select(. != ""))'; }
gone=$(list "$removed")
new=$(list "$added")

jq -c --argjson gone "$gone" '.killed_by -= $gone' "$dir/matrix.jsonl" >"$dir/matrix.jsonl.new"
mv "$dir/matrix.jsonl.new" "$dir/matrix.jsonl"

jq -rn --rawfile t "$dir/tests.txt" --argjson gone "$gone" --argjson new "$new" \
  '($t | split("\n") | map(select(. != ""))) - $gone + $new | unique | .[]' >"$dir/tests.txt.new"
mv "$dir/tests.txt.new" "$dir/tests.txt"

jq --argjson gone "$gone" --argjson new "$new" \
  '.unknown_tests = ((.unknown_tests - $gone) + $new | unique)' "$dir/meta.json" >"$dir/meta.json.new"
mv "$dir/meta.json.new" "$dir/meta.json"
