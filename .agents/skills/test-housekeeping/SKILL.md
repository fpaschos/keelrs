---
name: test-housekeeping
description: Prune redundant tests and strengthen weak ones, judged by a mutation-testing kill matrix. Run on a branch's diff while developing, refresh the matrix after a merge, and run on the whole suite from time to time. Each run ends with a test-health report.
disable-model-invocation: true
argument-hint: "full | diff [base] | refresh"
---

# Test housekeeping

Housekeeping keeps a suite lean and honest: delete or merge tests that add no protection, and add tests where mutants survive. The evidence is a **kill matrix**; [`reference/good-tests.md`](reference/good-tests.md) defines it and holds the rules for judging a test. The repo's tools come from its **adapter**, `docs/agents/skills/test-housekeeping.md`: "adapter *Run*", "adapter *Guard*" and the like name its items.

For the whole run:

- Change test code only. When a step needs a production change (a new seam, a derive), stop and report it.
- Every test change waits for the user's approval, given by number.
- `$SKILL` is this skill's folder. Run `$SKILL/scripts/find-candidates.sh` as it is; the agent's own writing in a run is the verdicts, the reports and the test edits.
- Scratch files (candidates, verdicts, reports, lists) go in the adapter's scratch dir; `<dir>` below is the adapter's matrix dir.
- Run every mutation run and guard in the harness's background mode, so you are told when it ends.

## 0. Adapter

If the adapter file is missing, read [`reference/setup.md`](reference/setup.md) and finish it first.

## 1. Mode

Take the mode from the argument; ask when it is missing.

- `full`: prune (steps 2–6), then strengthen (step 7).
- `diff [base]`: strengthen only (step 7), on the mutants in lines changed since `base`, by default the merge-base with the adapter's default branch. The matrix files stay as they are: the branch commits tests and exclusions only.
- `refresh`: bring the matrix up to `HEAD` on the default branch without a full run (step 2, Refresh), commit it, report the changed files' missed mutants, and stop.

Every mode ends with step 8, the report, also when it stops early.

The cycle: `diff` on a branch before its PR, `refresh` on the default branch after each merge, `full` when `unknown_tests` holds more than a tenth of `tests.txt`, or before a prune. Only `full` learns every kill set, so only `full` prunes.

## 2. Measure

If `<dir>/matrix.jsonl` exists, tell the user its `commit` and `full_run_commit`, how many commits each is behind `HEAD`, and how many `unknown_tests` it carries. When `commit` is behind, offer a **refresh** (minutes, in proportion to the changed files) or a fresh **full run** with its time (adapter *Run*); the user decides. A refresh is exact for the outcomes of the files it reruns, but new tests' kill sets stay unknown outside them: before a prune with many `unknown_tests`, recommend the full run.

A fresh run: adapter *Run* in the background, adapter *Parser* into `<dir>`, then write the meta file and drop kept lines for tests that no longer exist:

```sh
jq -n --arg c "$(git rev-parse --short HEAD)" --arg d "$(date +%F)" --arg t "<tool and version>" \
  '{commit: $c, date: $d, tool: $t, full_run_commit: $c, unknown_tests: []}' > <dir>/meta.json
jq -c --rawfile t <dir>/tests.txt 'select(.test as $n | $t | split("\n") | index($n))' <dir>/kept.jsonl > kept.new && mv kept.new <dir>/kept.jsonl
```

### Refresh

A refresh reruns every mutant of each source file changed since the matrix's `commit`: whole files, since a mutant's name holds its line and an edit above it renames it. It also reruns each file with a missed mutant: a new test can kill that mutant while its file stays the same. List the files, deleted ones included:

```sh
{ git diff --name-only <meta commit> HEAD -- <adapter source paths>
  jq -r 'select(.outcome == "missed") | .mutant | split(":")[0]' <dir>/matrix.jsonl
} | sort -u > <scratch>/changed.txt
```

When the list is empty, set `commit` to `HEAD` and stop. Otherwise adapter *Run* (file) on the files that still exist, in the background, then adapter *Parser* into `<scratch>/refresh`.

An exclusion anchors on its mutant's name, so an edit above the mutant moves it out of its exclusion and the run reports it missed. For each missed mutant, look in adapter *Exclusions* for one with the same file, function and replacement at another line. Re-anchor that exclusion to the new name, keep its comment, and drop the mutant's line from `<scratch>/refresh/matrix.jsonl`: an excluded mutant has no matrix line. Tell the user how many exclusions you re-anchored.

Swap the changed files' lines and take the new test list:

```sh
jq -c --rawfile f <scratch>/changed.txt '($f | split("\n") | map(select(. != ""))) as $c
  | select(.mutant | split(":")[0] | IN($c[]) | not)' <dir>/matrix.jsonl \
  | cat - <scratch>/refresh/matrix.jsonl | jq -sc 'sort_by(.mutant)[]' > m.new && mv m.new <dir>/matrix.jsonl
jq --arg c "$(git rev-parse --short HEAD)" --rawfile old <dir>/tests.txt --rawfile now <scratch>/refresh/tests.txt \
  '(($old | split("\n")) - [""]) as $o | (($now | split("\n")) - [""]) as $n
   | .commit = $c | .unknown_tests = ([.unknown_tests[] | select(IN($n[]))] + ($n - $o) | unique)' \
  <dir>/meta.json > j.new && mv j.new <dir>/meta.json
cp <scratch>/refresh/tests.txt <dir>/tests.txt
```

Tests new since the last run join `unknown_tests`; tests that no longer exist leave it. Drop the kept lines of tests that no longer exist, as after a full run. `full_run_commit` stays: it marks the last run that knew every kill set.

Report the changed files' missed mutants, a count per file, largest first:

```sh
jq -r 'select(.outcome == "missed") | .mutant | split(":")[0]' <scratch>/refresh/matrix.jsonl | sort | uniq -c | sort -rn
```

Code merged without a `diff` run lands here as gaps. When any mutant is missed, recommend `diff <c>` on a new branch, with `<c>` the meta `commit` this refresh started from: its scope is every line changed since the matrix last saw the code.

Done when the matrix files describe the current suite and the user has the missed report, or the user accepted the stale matrix.

## 3. Find

```sh
jq -r '.unknown_tests[]' <dir>/meta.json > <scratch>/unknown.txt
INTERNAL_RE=<adapter> MAX_KILLERS=<adapter> KEPT=<dir>/kept.jsonl \
  $SKILL/scripts/find-candidates.sh <dir>/matrix.jsonl <dir>/tests.txt <scratch>/unknown.txt > <scratch>/candidates.json
```

Show the summary and plan the batches: `zero` and `equal` first, then `subsumed`, then `review`. Number them on from the highest `batch` in `<dir>/kept.jsonl`. Done when the user has seen each batch's size.

## 4. Review a batch

For every candidate in the batch, read the candidate, its closest subsumers or twins, and the production code at its mutants (adapter *Test locator*). Judge it by `good-tests.md` and write its verdict line to `<scratch>/batch<n>-verdicts.jsonl` ([`reference/report-format.md`](reference/report-format.md) gives the format).

A batch of more than about 20 goes to **reviewer subagents**, one per module slice. Start each with a fresh context window, in the background, and brief it only with context pointers: its candidate names, `<scratch>/candidates.json`, `good-tests.md` "Judging a candidate", and `report-format.md` "Verdicts file". Each reviewer subagent writes one verdict line per candidate to `<scratch>/batch<n>-<slice>-verdicts.jsonl`, changes no other file, and replies with its counts; join the slices into `<scratch>/batch<n>-verdicts.jsonl`.

Every `delete` and `merge` then goes to a **challenger subagent**, a skeptic: it holds the verdict wrong until both test bodies prove it right. Start it with a fresh context window and brief it with the candidate's and the target's names only, never the verdict or its reason. It reads both bodies line by line, with the setup and helpers each calls, and lists everything the candidate checks that the target does not: each assertion, exact string, input, setup difference and code path. An empty list confirms the verdict; any item turns it to `keep`, unless you move that check into the target.

Write the report exactly as [`reference/report-format.md`](reference/report-format.md) shows the prune report, save it to `<scratch>/batch<n>-report.md`, and paste it.

Done when every candidate in the batch has a verdict line, a challenger subagent answered for every `delete` and `merge`, and the user has the numbered report.

## 5. Apply and guard

Apply exactly the numbers the user approved. A merge becomes one table test that keeps every assertion of both tests.

Write `<scratch>/batch<n>-removed.txt` (deleted tests, and the old names of merged or renamed ones) and `<scratch>/batch<n>-added.txt` (new names, and tests whose body changed). Then guard:

1. The repo's checks pass (`AGENTS.md`).
2. Every mutant a removed test caught is still caught:

   ```sh
   jq -r --rawfile r <scratch>/batch<n>-removed.txt '($r | split("\n") | map(select(. != ""))) as $gone
     | select(.outcome == "caught" and any(.killed_by[]; IN($gone[]))) | .mutant' \
     <dir>/matrix.jsonl | LC_ALL=C sort -u > <scratch>/guard<n>.txt
   ```

   then adapter *Guard* on `<scratch>/guard<n>.txt`.

When a guard mutant survives, move the assertion that caught it into a kept test, or restore the test, and guard again. Done when both pass.

## 6. Record

Drop the removed tests from the matrix and add the new ones as unknown; their kills stay unknown until the next full run:

```sh
gone=$(jq -Rsc 'split("\n") | map(select(. != ""))' <scratch>/batch<n>-removed.txt)
new=$(jq -Rsc 'split("\n") | map(select(. != ""))' <scratch>/batch<n>-added.txt)
jq -c --argjson g "$gone" '.killed_by -= $g' <dir>/matrix.jsonl > m.new && mv m.new <dir>/matrix.jsonl
jq -rn --rawfile t <dir>/tests.txt --argjson g "$gone" --argjson n "$new" \
  '($t | split("\n") | map(select(. != ""))) - $g + $n | unique[]' > t.new && mv t.new <dir>/tests.txt
jq --argjson g "$gone" --argjson n "$new" '.unknown_tests = ((.unknown_tests - $g) + $n | unique)' \
  <dir>/meta.json > j.new && mv j.new <dir>/meta.json
jq -c 'select(.verdict == "keep") | {test, batch: <n>, tag, why}' <scratch>/batch<n>-verdicts.jsonl \
  | cat <dir>/kept.jsonl - | jq -sc 'sort_by(.test)[]' > kept.new && mv kept.new <dir>/kept.jsonl
```

Commit the test changes and `<dir>` together, the repo's way. Then the next batch, from step 4. Done when the last batch is committed.

## 7. Strengthen

The scope is every `missed` mutant: in `full` mode from `<dir>/matrix.jsonl`, in `diff` mode from adapter *Run* (diff) and adapter *Parser* into `<scratch>`.

A **drafter subagent** gives one batch its verdicts. Start each with a fresh context window, in the background, and brief it only with context pointers: its batch list, the two reference sections below, and the repo's test locations (adapter *Test locator*). Each drafter subagent:

- reads `good-tests.md`, "Judging a missed mutant": its rules;
- reads the code at each mutant and the tests that reach it, and changes no file but its output;
- writes one line per mutant, in list order, to `<scratch>/s-<X>-verdicts.jsonl`, as `report-format.md`, "Verdict lines", shows;
- replies with the count per verdict and the mutants it was unsure of.

1. **Batches.** Group the missed mutants by source file. Fill batches of about 45 with whole files, largest file first, and letter them A, B, …. Write each to `<scratch>/s-<X>.txt` and show the user the plan: letter, count, files.
2. **Draft.** Start one **drafter subagent** per batch, all in one message.
3. **Check.** As each drafter subagent reports, check every gap and every exclusion (overkill, equivalent, not-worth) against the code by `good-tests.md`, and correct a wrong verdict in its line.
4. **Report**, one batch at a time, in letter order, exactly as [`reference/report-format.md`](reference/report-format.md) shows the strengthen report. Take the user's numbers and **fast** or **slow** in one answer. A gap left out of the numbers becomes overkill.
   - **Fast**: pin each gap through the nearest existing seam, as a new assertion or table row in an existing test, or a new test beside it.
   - **Slow**: one red-green cycle per gap with the `tdd` skill; red is the test failing with its mutant applied. When no `tdd` skill is installed, tell the user, follow `good-tests.md`, and skip the choice.
5. **Prove.** Adapter *Guard* on the approved gaps' mutants must report every one caught. A list can match a few more mutants than it names; that is harmless. When one survives, fix its test and guard again.
6. **Exclude.** After the test edits, write each approved exclusion to adapter *Exclusions*, with its verdict and reason. Test edits can move mutant lines, so take each name from adapter *List*. Then run *List* again: its count must drop by exactly the number of exclusions.
7. **Record.** In `full` mode, step 6's matrix update, with the old names of renamed tests as removed, and new and changed tests as added; in `diff` mode the matrix stays, and the next refresh records them. The repo's checks pass; commit, the repo's way. Close the batch with the summary table from the report format, then the next batch.

Done when every missed mutant in scope has a checked verdict, every approved gap has a proven test, and every exclusion carries its reason.

Then tell the user how many `unknown_tests` the matrix now carries, and offer a fresh full run with its time (adapter *Run*), so the next prune judges the new tests too.

## 8. Report

The report is the project's test health: a pass/fail verdict, the headline metrics, the weakest files, and the files the matrix has not measured. Make it once the mode's last step is done and the user has started nothing else.

1. In the background, adapter *Coverage* into `<scratch>/coverage.lcov`; meanwhile the adapter's *Exclusions* printer into `<scratch>/exclusions.jsonl`.
2. Run the script with the adapter's report variables and *Run* source paths:

   ```sh
   SOURCE_PATHS=<adapter> MIN_LINES=<adapter> MIN_STRENGTH=<adapter> MAX_STALE_FILES=<adapter> \
     $SKILL/scripts/report.sh <dir> <scratch>/coverage.lcov <scratch>/exclusions.jsonl
   ```

3. Paste its output unchanged. Under it, one line per failed condition names the mode that fixes it: changed source files, `refresh` on the default branch or `diff <matrix commit>` on a branch; low test strength, `diff` or `full` on the weakest files; low line coverage, the *No cov* gaps.

Done when the user has the report and the next step for each failed condition.
