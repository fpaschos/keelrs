#!/usr/bin/env bash
# Run cargo-mutants on a list of mutants: the test-housekeeping guard.
#   usage: scripts/mutants-guard.sh <mutants.txt> [out dir]
#   mutants.txt  mutant names as the matrix holds them, one per line
# Each name becomes an anchored, escaped --re filter. The run passes when
# cargo-mutants reports every selected mutant caught (exit 0). A name can
# match more than one mutant (same text at another site); extras are harmless.

set -euo pipefail

list=${1:?usage: scripts/mutants-guard.sh <mutants.txt> [out dir]}
out=${2:-target/mutants-guard}
[[ -s $list ]] || { echo "mutants-guard.sh: no mutants in $list; nothing to guard"; exit 0; }

args=()
while IFS= read -r m; do
  [[ -n $m ]] || continue
  args+=(--re "^$(printf '%s' "$m" | sed -E 's/[][\\.^$*+?(){}|/]/\\&/g')\$")
done <"$list"

exec cargo mutants -p "${CRATE:?set CRATE}" -j "${JOBS:-2}" -o "$out" "${args[@]}" -- --lib --tests
