---
name: test-housekeeping
description: Prune redundant tests and strengthen weak ones, judged by a mutation-testing kill matrix. Run from time to time on the whole suite, or on a branch's diff.
disable-model-invocation: true
argument-hint: "full | diff [base]"
---

# Test housekeeping

Housekeeping keeps a suite lean and honest: delete or merge tests that add no protection, and add tests where mutants survive. The evidence is a **kill matrix**; [`reference/good-tests.md`](reference/good-tests.md) defines it and holds the rules for judging a test. The repo's tools come from its **adapter**, `docs/agents/skills/test-housekeeping.md`: "adapter *Run*", "adapter *Guard*" and the like name its items.

For the whole run:

- Change test code only. When a step needs a production change (a new seam, a derive), stop and report it.
- Every test change waits for the user's approval, given by number.
- `$SKILL` is this skill's folder. Run the scripts in `$SKILL/scripts/` as they are; the agent's own writing in a run is the verdicts and the test edits.
- Scratch files (candidates, verdicts, reports, lists) go in the adapter's scratch dir; `<dir>` below is the adapter's matrix dir.

## 0. Adapter

If the adapter file is missing, read [`reference/setup.md`](reference/setup.md) and finish it first.

## 1. Mode

Take the mode from the argument; ask when it is missing.

- `full`: prune (steps 2–6), then strengthen (step 7).
- `diff [base]`: strengthen only (step 7), on the mutants in lines changed since `base`, by default the merge-base with the adapter's default branch.

## 2. Measure

If `<dir>/matrix.jsonl` exists, tell the user its `full_run_commit`, how many commits it is behind `HEAD`, and how many `unknown_tests` it carries. When it is behind, offer a fresh full run with its time (adapter *Run*); the user decides.

A fresh run: adapter *Run* in the background, adapter *Parser* into `<dir>`, then write the meta file and drop kept lines for tests that no longer exist:

```sh
jq -n --arg c "$(git rev-parse --short HEAD)" --arg d "$(date +%F)" --arg t "<tool and version>" \
  '{commit: $c, date: $d, tool: $t, full_run_commit: $c, unknown_tests: []}' > <dir>/meta.json
jq -c --rawfile t <dir>/tests.txt 'select(.test as $n | $t | split("\n") | index($n))' <dir>/kept.jsonl > kept.new && mv kept.new <dir>/kept.jsonl
```

Done when the matrix files describe the current suite, or the user accepted the stale matrix.

## 3. Find

```sh
jq -r '.unknown_tests[]' <dir>/meta.json > <scratch>/unknown.txt
INTERNAL_RE=<adapter> MAX_KILLERS=<adapter> KEPT=<dir>/kept.jsonl \
  $SKILL/scripts/find-candidates.sh <dir>/matrix.jsonl <dir>/tests.txt <scratch>/unknown.txt > <scratch>/candidates.json
```

Show the summary and plan the batches: `zero` and `equal` first, then `subsumed`, then `review`. Done when the user has seen each batch's size.

## 4. Review a batch

For every candidate in the batch, read the candidate, its closest subsumers or twins, and the production code at its mutants (adapter *Test locator*). Judge it by `good-tests.md` and write its verdict line to `<scratch>/batch<n>-verdicts.jsonl` ([`reference/report-format.md`](reference/report-format.md) gives the format). A batch of more than about 20 can be split by module across subagents, each given `good-tests.md`, the format and its candidate names; then check every `delete` and `merge` yourself against the code.

Render both reports and paste the chat one:

```sh
$SKILL/scripts/render-report.sh <scratch>/candidates.json <scratch>/batch<n>-verdicts.jsonl "Batch <n>: <rule> candidates" file > <scratch>/batch<n>-report.md
$SKILL/scripts/render-report.sh <scratch>/candidates.json <scratch>/batch<n>-verdicts.jsonl "Batch <n>: <rule> candidates" chat
```

Done when every candidate in the batch has a verdict line, you checked every `delete` and `merge` against the code, and the user has the numbered report.

## 5. Apply and guard

Apply exactly the numbers the user approved. A merge becomes one table test that keeps every assertion of both tests.

Write `<scratch>/batch<n>-removed.txt` (deleted tests, and the old names of merged or renamed ones) and `<scratch>/batch<n>-added.txt` (new names, and tests whose body changed). Then guard:

1. The repo's checks pass (`AGENTS.md`).
2. Every mutant a removed test caught is still caught:

   ```sh
   $SKILL/scripts/guard-mutants.sh <dir>/matrix.jsonl <scratch>/batch<n>-removed.txt > <scratch>/guard<n>.txt
   ```

   then adapter *Guard* on `<scratch>/guard<n>.txt`.

When a guard mutant survives, move the assertion that caught it into a kept test, or restore the test, and guard again. Done when both pass.

## 6. Record

```sh
$SKILL/scripts/update-tests.sh <dir> <scratch>/batch<n>-removed.txt <scratch>/batch<n>-added.txt
jq -c 'select(.verdict == "keep") | {test, batch: <n>, tag, why}' <scratch>/batch<n>-verdicts.jsonl \
  | cat <dir>/kept.jsonl - | jq -sc 'sort_by(.test)[]' > kept.new && mv kept.new <dir>/kept.jsonl
```

Commit the test changes and `<dir>` together, the repo's way. Then the next batch, from step 4. Done when the last batch is committed.

## 7. Strengthen (draft)

This step has not yet run for real: follow it, and report what did not work.

The scope is every `missed` mutant: in `full` mode from `<dir>/matrix.jsonl`, in `diff` mode from adapter *Run* (diff) and adapter *Parser* into `<scratch>`. Group them by source file, read the code at each, and give each a verdict:

- **Gap**: callers depend on the behaviour and no test pins it.
- **Equivalent**: the mutant cannot change observable behaviour.
- **Not worth pinning**: observable, but pinning it would tie a test to a detail (log wording, a tuning constant).

Show a numbered table (`#`, verdict, mutant, why) and take the user's numbers. Approved Equivalent and Not-worth-pinning mutants go to adapter *Exclusions*, each with its reason.

For the approved Gaps, ask once per batch: **fast** or **slow**.

- **Fast**: pin each Gap through the nearest existing seam, as a new assertion or table row in an existing test, or a new test beside it.
- **Slow**: one red-green cycle per Gap with the `tdd` skill. When no `tdd` skill is installed, tell the user it is missing, follow `good-tests.md` instead, and skip the choice.

Prove every new or widened test: adapter *Guard* on a one-line list holding its mutant must report it caught. Record the new tests with `update-tests.sh` (empty removed list) and commit.

Done when every missed mutant in scope has a verdict, every approved Gap has a proven test, and every exclusion carries its reason.
