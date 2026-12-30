#!/usr/bin/env bash
# Run one example, keelrsd, or a crew with a keelrs agent, as its user does, against the real model, and keep the evidence.
#   usage: scripts/verify.sh <hello-world|instructions|tools|skills|review-loop|keelrsd|crew> [case]
# case: a file of examples/review-loop/cases, without `.json`; for keelrsd, a case
# of scripts/verify-keelrsd.py (all of them, at the same time, when not given).
# The key: ANTHROPIC_API_KEY, else `examples/.env` of the main checkout; only the
# program gets it. VERIFY_TIMEOUT: seconds (default 180, for the crew 420).
# Evidence, in .verify/<UTC time>-<example>[-<case>]/: answer.txt, stderr.log,
# build.log, facts.txt, summary.json; for keelrsd and crew, also what
# verify-keelrsd.py and verify-crew.py name. The last line printed is this folder.
# Exits 0 only when every check passes, 2 on bad input. The checks are generic;
# the reader judges the answer.

set -uo pipefail

case ${1:-} in
hello-world | instructions | tools | skills | review-loop | keelrsd | crew) example=$1 case=${2:-} ;;
*) sed -n '3p' "$0" >&2; exit 2 ;;
esac
root=$(cd "$(dirname "$0")/.." && pwd)
keys=$(dirname "$(git -C "$root" rev-parse --path-format=absolute --git-common-dir)")/examples/.env
load_key() { # an error in the file could print a key, so it goes nowhere
  [[ -n ${ANTHROPIC_API_KEY:-} ]] || { set -a; . "$keys"; set +a; } >/dev/null 2>&1
  [[ -n ${ANTHROPIC_API_KEY:-} ]]
}
(load_key) || { echo "verify.sh: no ANTHROPIC_API_KEY=... in the environment or in $keys" >&2; exit 2; }

out=$root/.verify/$(date -u +%Y%m%dT%H%M%SZ)-$example${case:+-$case}
mkdir -p "$root/.verify" && mkdir "$out" || exit 2
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

checks=()
check() { # name, ok (true|false), detail
  checks+=("$(jq -nc --arg n "$1" --argjson o "$2" --arg d "$3" '{name: $n, ok: $o, detail: $d}')")
}

manifest=$root/examples/Cargo.toml package=example-$example limit=180
[[ $example == keelrsd || $example == crew ]] && manifest=$root/Cargo.toml package=keelrsd
[[ $example == crew ]] && limit=420
target=$(cargo metadata --no-deps --format-version 1 --manifest-path "$manifest" | jq -r .target_directory)
command=("$target/debug/$package")
# The client starts the daemons itself, so it is what runs here.
[[ $package == keelrsd ]] && command=(uv run --script "$root/scripts/verify-$example.py" "$target/debug/keelrsd" "$out")
if cargo build --locked --manifest-path "$manifest" -p "$package" >"$out/build.log" 2>&1; then
  check built true ""
  { echo "started: $(date '+%Y-%m-%d %H:%M:%S %Z')"; echo "commit: $(git -C "$root" rev-parse --short HEAD)"; echo "tools_dir: $root/examples/tools/src"; } >"$out/facts.txt"
  # perl's alarm survives exec, so it stops the program itself; macOS has no `timeout`.
  (load_key && cd "$work" && TMPDIR=$work PYTHONDONTWRITEBYTECODE=1 exec perl -e 'alarm shift; exec @ARGV' "${VERIFY_TIMEOUT:-$limit}" "${command[@]}" ${case:+"$case"}) \
    >"$out/answer.txt" 2>"$out/stderr.log"
  code=$?
  check exit_0 "$([[ $code == 0 ]] && echo true || echo false)" "exit code $code (142: timeout)"
  check answered "$(grep -q '[^[:space:]]' "$out/answer.txt" && echo true || echo false)" "$(wc -c <"$out/answer.txt" | tr -d ' ') bytes"
  [[ $package == keelrsd ]] && checks+=("$(cat "$out/answer.txt")") # its answer is its own checks
  check no_panic "$(grep -q 'panicked at' "$out"/*.log && echo false || echo true)" ""
else
  check built false "see build.log"
fi

printf '%s\n' "${checks[@]}" | jq -s '{pass: all(.ok), checks: .}' >"$out/summary.json"
jq -r '.checks[] | "\(if .ok then "ok  " else "FAIL" end) \(.name) \(.detail)"' "$out/summary.json"
echo "$out"
jq -e .pass "$out/summary.json" >/dev/null
