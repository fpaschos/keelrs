# Report format

Never write a review report by hand. Write the judgment to a verdicts file
and render the report with `scripts/render-report.sh`. The facts (kills, subsumers,
twins) come from `candidates.json`, the judgment from the verdicts file, so
the same two files always give the same report.

```sh
$SKILL/scripts/render-report.sh candidates.json verdicts.jsonl "Batch <n>: <rule> candidates" chat   # paste in chat
$SKILL/scripts/render-report.sh candidates.json verdicts.jsonl "Batch <n>: <rule> candidates" file   # the report file
```

## Verdicts file

One JSON object per reviewed test, one per line:

```json
{"test": "<full name>", "verdict": "delete|merge|keep", "target": "<markdown or empty>", "tag": "<keep tag or empty>", "why": "<one sentence>"}
```

- **verdict**: `delete`, `merge` or `keep`. Nothing else.
- **target**: for `delete`, the test that already asserts the behaviour;
  for `merge`, the receiving test, and `→ <new name>` if its name changes;
  empty for `keep`.
- **tag** (keep only): exactly one of
  - `setup-overlap`: the kill sets share setup code only; this test is the only test of its behaviour
  - `contract`: an exact message, error variant, serialized shape or ordering
  - `unmutated`: a path the mutation tool does not mutate (literals, timeouts, signals, destructors, platform code)
- **why**: one sentence, concrete: the assertion and where else it is
  asserted, or what only this test asserts.

## What the renderer gives

Two tables, one row per test. Order: `delete`, then `merge`, then `keep`;
inside each, by test name. Action rows are numbered `1..n` (the user
approves these numbers), keep rows `K1..Kn` (no approval needed). The
subsumer column lists subsumers fewest kills first, since the closest one
tells the most: one in `chat` mode, up to 3 in `file` mode, then
`+N more`. An `equal` candidate shows `same as <twin>`, a `zero` one
`kills nothing`.

````markdown
## Batch 2: subsumed candidates (83)

Verdicts: 2 delete · 3 merge · 78 keep

### Actions

| # | Verdict | Test | Kills | Subsumed by (kills) | Target | Why |
|---|---------|------|-------|---------------------|--------|-----|
| 1 | delete | `it::sandbox_exec::a_command_past_its_timeout_ends_timed_out` | 3 | `it::sandbox_exec::wait_discards_unread_output_instead_of_blocking_the_command` (4) +13 more | `it::sandbox_exec::a_timeout_stops_a_group_member_that_ignores_sigterm` | The target times out a foreground `sleep 30` too and asserts `Exit::TimedOut`. |

### Keeps

setup-overlap: 33 · contract: 33 · unmutated: 12

| # | Tag | Test | Kills | Subsumed by (kills) | Why |
|---|-----|------|-------|---------------------|-----|
| K1 | contract | `it::builtin::a_builtin_name_is_reserved_with_or_without_only` | 25 | `it::turn_setup::a_wrong_declaration_fails_the_dispatch_with_its_reason` (70) | Only test of the reserved-name message for the 8 sandbox built-ins. |

**Approve:** reply with the numbers, e.g. `1-3 5`, or `none`.
````
