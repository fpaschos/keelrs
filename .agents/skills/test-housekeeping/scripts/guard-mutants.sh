#!/usr/bin/env bash
# List the mutants a guard run must still catch after tests are removed.
#   usage: guard-mutants.sh <matrix.jsonl> <removed.txt> > guard.txt
#   removed.txt  tests deleted or merged away, one per line
# Prints every caught mutant a removed test killed, one name per line, sorted.
# Feed the list to the adapter's guard command: every one must be caught again.

set -euo pipefail

matrix=${1:?usage: guard-mutants.sh <matrix.jsonl> <removed.txt>}
removed=${2:?usage: guard-mutants.sh <matrix.jsonl> <removed.txt>}
command -v jq &>/dev/null || { echo "guard-mutants.sh: jq not found" >&2; exit 1; }

jq -r --rawfile r "$removed" '
  ($r | split("\n") | map(select(. != ""))) as $gone
  | select(.outcome == "caught" and any(.killed_by[]; IN($gone[])))
  | .mutant
' "$matrix" | LC_ALL=C sort -u
