#!/usr/bin/env bash
# Print the test-housekeeping exclusions as JSONL, for the report.
#   usage: scripts/mutants-exclusions.sh [.cargo/mutants.toml]
#   prints {"re", "verdict"} per exclude_re entry, in file order
# The verdict is the first word(s) before ":" of the first comment line above
# each regex: "Equivalent" -> equivalent, "Not worth pinning" -> not-worth,
# "Overkill" -> overkill.

set -euo pipefail

file=${1:-.cargo/mutants.toml}
command -v jq &>/dev/null || { echo "mutants-exclusions.sh: jq not found" >&2; exit 1; }
[[ -e $file ]] || exit 0

awk -v q="'" '
  $0 ~ "^ *# " { if (c == "") { c = $0; sub(/^ *# /, "", c) } next }
  $0 ~ "^ *" q "\\^" {
    v = c; sub(/:.*/, "", v)
    r = $0; sub("^ *" q, "", r); sub(q ",?$", "", r)
    print v "\t" r; c = ""; next
  }
  { c = "" }
' "$file" \
  | jq -Rc 'split("\t") | {re: .[1], verdict: (.[0] | ascii_downcase
      | if startswith("not worth") then "not-worth" else . end)}'
