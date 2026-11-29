# Report format

Two reports, one per kind of batch: the prune report (step 4) and the
strengthen report (step 7, [below](#strengthen-report)).

## Prune report

The facts (kills, subsumers, twins) come from `candidates.json` only, the
judgment from the verdicts file only. Write the report exactly as the
example shows it.

### Verdicts file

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

### The report

Rows: `delete`, then `merge`, then `keep`, each by test name. Actions are
numbered `1..n`, keeps `K1..Kn`. The subsumer column names the closest
subsumer (fewest kills) and `+N more`; an `equal` candidate shows
`same as <twin>`, a `zero` one `kills nothing`.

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

## Strengthen report

The drafter subagents write the verdict lines; you check them and write
the report exactly as the example shows it.

### Verdict lines

One line per missed mutant, in the batch list's order; the line number is
the mutant's `#`. `breaks` for gap and overkill, `test` and `change` for
gap only:

```json
{"mutant": "src/search:132:45: replace - with + in search", "verdict": "gap", "why": "`kept` grows by the matches of each file, so the cap counts across files.", "breaks": "The 100-match cap holds within one file only, so several files show more than 100", "test": "search_stops_at_100_matches", "change": "widen"}
{"mutant": "src/search:132:31: replace > with >= in search", "verdict": "overkill", "why": "The exact boundary of the 100-match constant.", "breaks": "Exactly 100 matches get a false cut note", "test": "", "change": ""}
{"mutant": "src/search:140:64: replace - with + in search", "verdict": "equivalent", "why": "The context end past the last line only bounds a slice; later hits merge either way.", "breaks": "", "test": "", "change": ""}
```

### The report

````markdown
## Batch C: `search`, `files`, `locks` (34 missed)

Verdicts: 16 gap · 6 overkill · 8 equivalent · 4 not-worth

### Gaps to pin (16): 2 new tests, 8 widened

| # | Mutants | What breaks | Test |
|---|---|---|---|
| 2–4 | `search:132–134` | The 100-match cap holds within one file only, so several files show more than 100 | widen `search_stops_at_100_matches`: 2 files of 60 matches |
| 25 | `locks:58` `==`→`!=` | A release while a waiter waits drops the lock entry, so a third locker holds the file too | new `a_released_file_stays_held_from_a_third_locker` |
| 31 | `files:560` `close` → no-op | A copy of the handle keeps working after `close` instead of failing as closed | new `a_closed_handle_fails_on_every_copy` |

### Overkill (6): exclude

| # | Mutant | Why |
|---|---|---|
| 1 | `search:132` `>`→`>=` | The exact boundary of the 100-match constant |
| 16–17 | `files:147`, `files:156` | A file of exactly 16 MiB: the boundary of a constant, and a 16 MiB fixture |

### Not gaps (12): exclude

| # | Verdict | Mutant | Why |
|---|---|---|---|
| 5–6 | equivalent | `search:140` `-`→`+`, `/` | The context end past the last line only bounds a slice; later hits merge either way |
| 32, 34 | not-worth | debug text of two handle types | A debug string |

**Totals:** 2 new tests · 8 widened · 18 exclusions.

**Approve:** the numbers to pin (recommended: `2-4 7 8 14 18 21-23 25-27 29-31`), and **fast** or **slow**.
````

After the batch is committed, close it with one line per batch so far:

````markdown
| Batch | New tests | Widened | Gaps pinned | Exclusions |
|---|---|---|---|---|
| A | 2 | 1 | 42 | 1 |
| C | 2 | 8 | 16 | 18 |
````
