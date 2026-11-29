#!/usr/bin/env bash
# Find test-deletion candidates in a kill matrix.
#   usage: find-candidates.sh <matrix.jsonl> <tests.txt> [unknown.txt] > candidates.json
#   matrix.jsonl  one line per mutant: {"mutant", "outcome", "killed_by": [test, ...]}
#   tests.txt     every test the matrix judges, one per line
#   unknown.txt   tests added or changed since the last full run, one per line;
#                 their kills are unknown, so they are neither candidates nor subsumers
# A test is a candidate when its kill set is empty ("zero"), when one other
# test kills a strict superset of it ("subsumed"), or when other tests kill
# exactly the same set ("equal"; a human picks the one to keep).
# Public tests win over internal ones (INTERNAL_RE, a regex on test names):
# a public test whose only strict subsumers are internal gets "review", not
# "subsumed"; a public test whose equal twins are all internal is not a
# candidate, and its internal twins are (public_twin: true).
# Setup mutants (MAX_KILLERS, an integer): a mutant more than MAX_KILLERS tests
# kill is shared setup, not any test's own contract, so subsumption and
# equality compare kill sets without it. "zero" still counts every kill, and
# a test whose kills are all setup mutants is not a candidate. Unset: no filter.
# Kept tests (KEPT, a JSONL file with a "test" field per line): tests a
# reviewer already kept are not candidates again; they still subsume others.
# Only "caught" mutants count. Output is sorted and deterministic.

set -euo pipefail

matrix=${1:?usage: find-candidates.sh <matrix.jsonl> <tests.txt>}
tests=${2:?usage: find-candidates.sh <matrix.jsonl> <tests.txt>}
unknown=${3:-/dev/null}
command -v jq &>/dev/null || { echo "find-candidates.sh: jq not found" >&2; exit 1; }

jq -n --slurpfile m "$matrix" --rawfile t "$tests" --rawfile u "$unknown" \
  --arg internal "${INTERNAL_RE:-}" --argjson max "${MAX_KILLERS:-null}" --slurpfile kept "${KEPT:-/dev/null}" '
  def internal: $internal != "" and test($internal);
  ($u | split("\n") | map(select(. != ""))) as $unknown
  | ($t | split("\n") | map(select(. != "")) | unique - $unknown) as $tests
  | [$m[] | select(.outcome == "caught")] as $caught
  | def kill_sets($ms): reduce $ms[] as $c ({}; reduce $c.killed_by[] as $k (.; .[$k] += [$c.mutant]))
      | with_entries(.value |= unique);
    kill_sets($caught) as $all
  | kill_sets([$caught[] | select($max == null or (.killed_by | length) <= $max)]) as $kills
  | [$tests[] | {test: ., all: ($all[.] // []), kills: ($kills[.] // [])}] as $rows
  | [$rows[] as $r
     | if ($r.all | length) == 0 then {test: $r.test, rule: "zero", kills: []}
       elif ($r.kills | length) == 0 then empty
       else
         [$rows[] | select(.test != $r.test and ($r.kills - .kills) == [])] as $sup
         | [$sup[] | select((.kills | length) == ($r.kills | length))] as $eq
         | [$sup[] | select((.kills | length) > ($r.kills | length))] as $strict
         | ($r.test | internal) as $int
         | if ($strict | length) > 0 then
             {test: $r.test, kills: $r.kills, subsumed_by: $strict}
             + if ($int | not) and all($strict[]; .test | internal)
               then {rule: "review"} else {rule: "subsumed"} end
           elif ($eq | length) > 0 then
             if ($int | not) and all($eq[]; .test | internal) then empty
             else {test: $r.test, rule: "equal", kills: $r.kills, same_as: [$eq[].test],
                   public_twin: ($int and any($eq[]; .test | internal | not))}
             end
           else empty end
       end]
  | ([$kept[].test]) as $kept_tests
  | map(select(.test as $t | $kept_tests | index($t) | not))
  | {
      summary: {
        kept: ($kept_tests | length),
        tests: ($tests | length),
        unknown: ($unknown | length),
        mutants: ($m | length),
        caught: ($caught | length),
        caught_by_no_current_test: ([$caught[] | select(.killed_by == [])] | length),
        missed: ([$m[] | select(.outcome == "missed")] | length),
        timeout: ([$m[] | select(.outcome == "timeout")] | length),
        unviable: ([$m[] | select(.outcome == "unviable")] | length),
        zero: ([.[] | select(.rule == "zero")] | length),
        subsumed: ([.[] | select(.rule == "subsumed")] | length),
        equal: ([.[] | select(.rule == "equal")] | length),
        review: ([.[] | select(.rule == "review")] | length)
      },
      candidates: sort_by(.test)
    }
'
