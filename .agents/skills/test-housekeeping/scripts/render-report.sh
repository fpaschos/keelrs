#!/usr/bin/env bash
# Render a review batch in the shape reference/report-format.md fixes.
#   usage: render-report.sh <candidates.json> <verdicts.jsonl> <title> [chat|file]
#   candidates.json  find-candidates.sh output: the facts (kills, subsumers, twins)
#   verdicts.jsonl   one line per reviewed test: the judgment
#                    {"test", "verdict": "delete|merge|keep", "target", "tag", "why"}
#   title            e.g. "Batch 2: subsumed candidates"
#   chat             each row names the closest subsumer only (default)
#   file             each row names up to 3 subsumers
# Facts come only from candidates.json, judgment only from verdicts.jsonl, so
# the same two files give the same report. Subsumers are listed fewest kills
# first: the closest one is the most telling.

set -euo pipefail

usage='usage: render-report.sh <candidates.json> <verdicts.jsonl> <title> [chat|file]'
candidates=${1:?$usage}
verdicts=${2:?$usage}
title=${3:?$usage}
mode=${4:-chat}
command -v jq &>/dev/null || { echo "render-report.sh: jq not found" >&2; exit 1; }

jq -rn --slurpfile c "$candidates" --slurpfile v "$verdicts" --arg title "$title" \
  --argjson shown "$([[ $mode == file ]] && echo 3 || echo 1)" '
  ($c[0].candidates | map({(.test): .}) | add) as $facts
  | def fact($t): $facts[$t] // error("no candidate named \($t)");
    def others($f):
      if $f.subsumed_by then
        ($f.subsumed_by | sort_by((.kills | length), .test)) as $s
        | ([$s[:$shown][] | "`\(.test)` (\(.kills | length))"] | join(", "))
          + (if ($s | length) > $shown then " +\(($s | length) - $shown) more" else "" end)
      elif $f.same_as then "same as " + ([$f.same_as[] | "`\(.)`"] | join(", "))
      else "kills nothing" end;
    def cell: gsub("\\|"; "\\|");
  ($v | map(select(.verdict != "keep")) | sort_by((.verdict != "delete"), .test)) as $act
  | ($v | map(select(.verdict == "keep")) | sort_by(.test)) as $keep
  | "## \($title) (\($v | length))\n\n"
    + "Verdicts: \([$act[] | select(.verdict == "delete")] | length) delete · \([$act[] | select(.verdict == "merge")] | length) merge · \($keep | length) keep\n\n"
    + "### Actions\n\n"
    + (if ($act | length) == 0 then "None.\n\n"
       else "| # | Verdict | Test | Kills | Subsumed by (kills) | Target | Why |\n"
         + "|---|---------|------|-------|---------------------|--------|-----|\n"
         + ([$act | to_entries[] | .value as $r | fact($r.test) as $f
             | "| \(.key + 1) | \($r.verdict) | `\($r.test)` | \($f.kills | length) | \(others($f)) | \($r.target | cell) | \($r.why | cell) |"]
            | join("\n")) + "\n\n" end)
    + "### Keeps\n\n"
    + ([("setup-overlap", "contract", "unmutated") as $t | "\($t): \([$keep[] | select(.tag == $t)] | length)"] | join(" · ")) + "\n\n"
    + (if ($keep | length) == 0 then "None.\n\n"
       else "| # | Tag | Test | Kills | Subsumed by (kills) | Why |\n"
         + "|---|-----|------|-------|---------------------|-----|\n"
         + ([$keep | to_entries[] | .value as $r | fact($r.test) as $f
             | "| K\(.key + 1) | \($r.tag) | `\($r.test)` | \($f.kills | length) | \(others($f)) | \($r.why | cell) |"]
            | join("\n")) + "\n\n" end)
    + "**Approve:** reply with the numbers, e.g. `1-3 5`, or `none`."
'
