#!/usr/bin/env bash
# Print the test-health report: a pass/fail verdict, the headline metrics and
# the weakest files, as markdown. The same inputs at the same commit print
# the same report.
#   usage: report.sh <matrix dir> <coverage.lcov> [exclusions.jsonl]
#   matrix dir        holds matrix.jsonl and meta.json (adapter-contract.md)
#   coverage.lcov     line coverage in lcov format (SF and DA records)
#   exclusions.jsonl  {"re", "verdict"} per excluded mutant
# Environment (the adapter's report variables):
#   SOURCE_PATHS     space-separated paths the matrix covers (required)
#   MIN_LINES        minimum line coverage, percent (default 90)
#   MIN_STRENGTH     minimum test strength, percent (default 85)
#   MAX_STALE_FILES  maximum source files changed since the matrix (default 0)
# Mutant states, as Stryker and PIT count them: caught and timeout are
# detected; a missed mutant on a line some test runs "survived", on a line no
# test runs it has "no coverage"; unviable and excluded mutants do not count.
#   mutation score = detected / (detected + survived + no coverage)
#   test strength  = detected / (detected + survived)

set -euo pipefail

usage='usage: report.sh <matrix dir> <coverage.lcov> [exclusions.jsonl]'
dir=${1:?$usage}
coverage=${2:?$usage}
exclusions=${3:-/dev/null}
: "${SOURCE_PATHS:?report.sh: set SOURCE_PATHS}"
command -v jq &>/dev/null || { echo "report.sh: jq not found" >&2; exit 1; }

commit=$(jq -r .commit "$dir/meta.json")
read -r -a paths <<<"$SOURCE_PATHS"
# lcov to {file, line, hits}, file relative to the repo root.
root=$(git rev-parse --show-toplevel)
cov=$(mktemp)
trap 'rm -f "$cov"' EXIT
awk -v root="$root/" '
  /^SF:/ { f = substr($0, 4); if (index(f, root) == 1) f = substr(f, length(root) + 1) }
  /^DA:/ { split(substr($0, 4), a, ","); print f "\t" a[1] "\t" a[2] }
' "$coverage" | jq -Rc 'split("\t") | {file: .[0], line: (.[1] | tonumber), hits: (.[2] | tonumber)}' > "$cov"
stale=$(git diff --name-only "$commit" HEAD -- "${paths[@]}" | jq -Rsc 'split("\n") | map(select(. != ""))')

jq -nr --slurpfile m "$dir/matrix.jsonl" --slurpfile meta "$dir/meta.json" \
  --slurpfile cov "$cov" --slurpfile excl "$exclusions" \
  --arg head "$(git rev-parse --short HEAD)" \
  --argjson behind "$(git rev-list --count "$commit"..HEAD)" \
  --argjson stale "$stale" --arg paths "$SOURCE_PATHS" \
  --argjson min_lines "${MIN_LINES:-90}" --argjson min_strength "${MIN_STRENGTH:-85}" \
  --argjson max_stale "${MAX_STALE_FILES:-0}" '
  def pct(a; b): if b == 0 then null else (a * 1000 / b | round) / 10 end;
  def show: if . == null then "–" else "\(.)%" end;
  def short: sub("^(\($paths | split(" ") | map(. + "/") | join("|")))"; "");
  def mark(ok): if ok then "✓" else "✗" end;
  ($paths | split(" ")) as $roots
  | [$cov[] | select(.file as $f | any($roots[]; . as $r | $f | startswith($r + "/")))] as $lines
  | ($lines | map({key: "\(.file):\(.line)", value: .hits}) | from_entries) as $hit
  | ($lines | group_by(.file)
     | map({key: .[0].file, value: {n: length, c: (map(select(.hits > 0)) | length)}})
     | from_entries) as $files
  | ($stale | map(select(. as $f | $files | has($f)))) as $stale
  | [$m[] | (.mutant | split(":")) as $p | .mutant as $name
     | ([$excl[] | select(.re as $r | $name | test($r))][0].verdict) as $x
     | {file: $p[0], excluded: $x,
        state: (if $x then "excluded"
                elif .outcome == "caught" or .outcome == "timeout" then "detected"
                elif .outcome == "missed" then
                  (if ($hit["\($p[0]):\($p[1])"] // 0) > 0 then "survived" else "nocov" end)
                else "unviable" end)}] as $ms
  | def count($s): map(select(.state == $s)) | length;
  ($ms | group_by(.file) | map({file: .[0].file, d: count("detected"), s: count("survived"),
      u: count("nocov")})) as $rows
  | ($ms | count("detected")) as $d | ($ms | count("survived")) as $s | ($ms | count("nocov")) as $u
  | ($files | [.[]] | {n: (map(.n) | add // 0), c: (map(.c) | add // 0)}) as $lt
  | pct($lt.c; $lt.n) as $line_pct | pct($d; $d + $s) as $strength
  | [ {ok: (($line_pct // 0) >= $min_lines), text: "line coverage \($line_pct | show) (min \($min_lines)%)"},
      {ok: (($strength // 0) >= $min_strength), text: "test strength \($strength | show) (min \($min_strength)%)"},
      {ok: (($stale | length) <= $max_stale),
       text: "\($stale | length) source files changed since the matrix (max \($max_stale))"} ] as $gate
  | ($excl | map(.re | sub("^\\^"; "") | split(":")[0] | gsub("\\\\"; "")) | group_by(.)
     | map({key: .[0], value: length}) | from_entries) as $xfile
  | "## Test health: \($head) — \(if all($gate[]; .ok) then "PASS" else "FAIL" end)",
    "",
    ($gate | sort_by(.ok)[] | "- \(mark(.ok)) \(.text)"),
    "",
    "| Metric | Value |",
    "|---|---|",
    "| Line coverage | \($line_pct | show) (\($lt.c) of \($lt.n) lines) |",
    "| Mutation score | \(pct($d; $d + $s + $u) | show) (\($d) detected of \($d + $s + $u)) |",
    "| Test strength | \($strength | show) (\($d) detected of \($d + $s) covered) |",
    "| Open gaps | \($s) survived · \($u) no coverage |",
    "| Exclusions | \($excl | group_by(.verdict) | map("\(length) \(.[0].verdict)") | join(" · ") | if . == "" then "none" else . end) |",
    "| Matrix | `\($meta[0].commit)`, \($behind) commits behind · full run `\($meta[0].full_run_commit)` · \($meta[0].unknown_tests | length) unknown tests |",
    "",
    "### Weakest files",
    "",
    (if any($rows[]; .s + .u > 0) then
      "| File | Lines | Score | Strength | Survived | No cov | Excluded |",
      "|---|---|---|---|---|---|---|",
      ($rows | map(select(.s + .u > 0)) | sort_by(-(.s + .u), .file)[:10][]
       | ($files[.file] // {n: 0, c: 0}) as $f
       | "| `\(.file | short)` | \(pct($f.c; $f.n) | show) | \(pct(.d; .d + .s + .u) | show) | \(pct(.d; .d + .s) | show) | \(.s) | \(.u) | \($xfile[.file] // 0) |")
     else "No open gaps." end),
    (if ($stale | length) > 0 then
      "", "### Not measured", "",
      "Changed since the matrix commit; their mutants are unknown until a refresh:", "",
      ($stale[] | "- `\(.)`")
     else empty end)
'
