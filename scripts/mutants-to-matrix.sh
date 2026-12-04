#!/usr/bin/env bash
# Turn a cargo-mutants run into the test-housekeeping kill matrix.
#   usage: scripts/mutants-to-matrix.sh <mutants.out dir> <out dir>
#   writes <out dir>/matrix.jsonl  {"mutant", "outcome", "killed_by": [test, ...]},
#                                  sorted by mutant, killed_by sorted
#          <out dir>/tests.txt     every test the baseline ran, sorted, one per line
# The run must pass --no-fail-fast to cargo test, so each log lists every
# failing test. Test names are prefixed with their target (keelrs::, it::).
# A test binary runs from target/debug/deps/ or, since Rust 1.100, from
# target/debug/build/<pkg>/<hash>/out/.
# Doc tests are dropped: they are never candidates.

set -euo pipefail

src=${1:?usage: mutants-to-matrix.sh <mutants.out dir> <out dir>}
out=${2:?usage: mutants-to-matrix.sh <mutants.out dir> <out dir>}
command -v jq &>/dev/null || { echo "mutants-to-matrix.sh: jq not found" >&2; exit 1; }
mkdir -p "$out"

# Print "<status>\t<target>::<test>" for each libtest result line in a log.
tests_in_log() {
  awk '
    /^     Running `[^ ]*\/(deps|out)\/[^ `]*`$/ {
      bin = $2; gsub(/`/, "", bin); sub(/.*\//, "", bin); sub(/-[0-9a-f]+$/, "", bin)
      target = bin; next
    }
    /^   Doc-tests / { target = ""; next }
    target != "" && /^test .* \.\.\. (ok|FAILED)$/ {
      name = $0; sub(/^test /, "", name); sub(/ \.\.\. (ok|FAILED)$/, "", name)
      print $NF "\t" target "::" name
    }
  ' "$1"
}

tests_in_log "$src/log/baseline.log" | cut -f2 | LC_ALL=C sort -u >"$out/tests.txt"

jq -r '.outcomes[] | select(.scenario != "Baseline")
       | [.scenario.Mutant.name, .summary, .log_path] | @tsv' "$src/outcomes.json" |
  while IFS=$'\t' read -r mutant summary log; do
    case $summary in
      CaughtMutant) outcome=caught ;;
      MissedMutant) outcome=missed ;;
      Timeout) outcome=timeout ;;
      Unviable) outcome=unviable ;;
      *) outcome=$summary ;;
    esac
    killed=$(if [[ $outcome == caught ]]; then
      tests_in_log "$src/$log" | awk -F'\t' '$1 == "FAILED" { print $2 }' | LC_ALL=C sort -u
    fi)
    jq -cn --arg m "$mutant" --arg o "$outcome" --arg k "$killed" \
      '{mutant: $m, outcome: $o, killed_by: ($k | split("\n") | map(select(. != "")))}'
  done | jq -sc 'sort_by(.mutant)[]' >"$out/matrix.jsonl"
