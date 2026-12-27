#!/usr/bin/env bash
# Run one example as its user does, against the real model, and keep the evidence.
#   usage: scripts/verify.sh <hello-world|instructions|tools|skills|review-loop> [case]
# case: a file of examples/review-loop/cases, without `.json`.
# Needs ANTHROPIC_API_KEY in the environment. VERIFY_TIMEOUT: seconds (default 180).
# Evidence: answer.txt, stderr.log, build.log, facts.txt, summary.json. The last
# line printed is the evidence folder. Exits 0 only when every check passes,
# 2 on bad input. The checks are generic; the reader judges the answer.

set -uo pipefail

case ${1:-} in
hello-world | instructions | tools | skills | review-loop) example=$1 case=${2:-} ;;
*) sed -n '3p' "$0" >&2; exit 2 ;;
esac
[[ -n ${ANTHROPIC_API_KEY:-} ]] || { echo "verify.sh: ANTHROPIC_API_KEY is not set" >&2; exit 2; }

root=$(cd "$(dirname "$0")/.." && pwd)
out=$(mktemp -d "${TMPDIR:-/tmp}/keelrs-verify-$example${case:+-$case}-XXXXXX")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

checks=()
check() { # name, ok (true|false), detail
  checks+=("$(jq -nc --arg n "$1" --argjson o "$2" --arg d "$3" '{name: $n, ok: $o, detail: $d}')")
}

target=$(cargo metadata --no-deps --format-version 1 --manifest-path "$root/examples/Cargo.toml" | jq -r .target_directory)
if cargo build --locked --manifest-path "$root/examples/Cargo.toml" -p "example-$example" >"$out/build.log" 2>&1; then
  check built true ""
  { echo "started: $(date '+%Y-%m-%d %H:%M:%S %Z')"; echo "commit: $(git -C "$root" rev-parse --short HEAD)"; echo "tools_dir: $root/examples/tools/src"; } >"$out/facts.txt"
  # perl's alarm survives exec, so it stops the example itself; macOS has no `timeout`.
  (cd "$work" && TMPDIR=$work exec perl -e 'alarm shift; exec @ARGV' "${VERIFY_TIMEOUT:-180}" "$target/debug/example-$example" ${case:+"$case"}) \
    >"$out/answer.txt" 2>"$out/stderr.log"
  code=$?
  check exit_0 "$([[ $code == 0 ]] && echo true || echo false)" "exit code $code (142: timeout)"
  check answered "$(grep -q '[^[:space:]]' "$out/answer.txt" && echo true || echo false)" "$(wc -c <"$out/answer.txt" | tr -d ' ') bytes"
  check no_panic "$(grep -q 'panicked at' "$out/stderr.log" && echo false || echo true)" ""
else
  check built false "see build.log"
fi

printf '%s\n' "${checks[@]}" | jq -s '{pass: all(.ok), checks: .}' >"$out/summary.json"
jq -r '.checks[] | "\(if .ok then "ok  " else "FAIL" end) \(.name) \(.detail)"' "$out/summary.json"
echo "$out"
jq -e .pass "$out/summary.json" >/dev/null
