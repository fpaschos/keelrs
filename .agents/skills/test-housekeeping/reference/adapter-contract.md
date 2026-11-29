# Adapter contract

The skill names no language and no tool. Each repo supplies an **adapter**, `docs/agents/skills/test-housekeeping.md`, with the items below. The skill's scripts read only the files this contract defines.

## Items

1. **Run**: the commands for a full mutation run, a diff run (mutants in lines changed since a base commit), and a file run (every mutant in a list of source files, for a refresh), plus the **source paths** a refresh watches. All three must record, for each caught mutant, *every* failing test, not just the first: turn fail-fast off, or use the tool's full-matrix mode.
2. **Parser**: a repo script that turns the tool's output into `matrix.jsonl` and `tests.txt` (formats below).
3. **Guard**: a repo script that takes a mutant list (one name per line, as `matrix.jsonl` names them), runs the tool on those mutants only, and exits 0 when every one is caught. With a one-line list it proves a single new test.
4. **Test locator**: the rule from a test name to its file.
5. **Variables** for `find-candidates.sh`:
   - `INTERNAL_RE`: a regex on test names that marks internal (unit) tests; public tests win over internal ones.
   - `MAX_KILLERS`: a mutant more than this many tests kill is setup, ignored when kill sets are compared. Start at about 5% of the test count.
   - For `report.sh`: `MIN_LINES` and `MIN_STRENGTH` (percent; the report fails below them) and `MAX_STALE_FILES` (source files changed since the matrix; default 0). `SOURCE_PATHS` comes from *Run*.
6. **Exclusions**: the file and syntax that keep a mutant out of future runs, with a comment that gives the reason; plus a repo script that prints them as `exclusions.jsonl` (format below).
7. **Limits**: parallel jobs, which test kinds to leave out (doc tests, slow suites), and how long a full run takes.
8. **List**: the command that lists every mutant the tool would run, after exclusions, one name per line, without running any. Step 7 takes exclusion names from it and checks that each exclusion removes exactly one mutant.
9. **Coverage**: the command that runs the same tests as *Run* under a line-coverage tool and writes `coverage.lcov` in lcov format, with test files left out; plus how long it takes. Most coverage tools write lcov, natively or through a converter.

Plus the **matrix dir** (default `.test-housekeeping/`, committed), the **scratch dir** (ignored by the repo, for candidates, verdicts, reports and lists), and the **default branch** for diff mode.

## Files

All files in the matrix dir are committed, like a lock file. Only this skill writes them.

`matrix.jsonl`: one line per mutant, sorted by `mutant`; `killed_by` sorted.

```json
{"mutant": "src/parse.rs:10:5: replace == with != in parse", "outcome": "caught", "killed_by": ["parse::tests::parses_a_number"]}
```

`outcome` is one of `caught`, `missed`, `timeout`, `unviable`. `killed_by` is empty unless `caught`.

`tests.txt`: every test the matrix judges, one name per line, byte-order sorted (`LC_ALL=C`). Test names carry their target or module prefix so they are unique.

`meta.json`:

```json
{"commit": "ca12407", "date": "2026-11-29", "tool": "cargo-mutants 27.1.0", "full_run_commit": "ca12407", "unknown_tests": []}
```

`unknown_tests` lists tests added or changed since the full run: their kills are unknown, so they are neither candidates nor subsumers until the next full run.

`kept.jsonl`: one line per test a review kept, sorted by `test`; those tests are not candidates again.

```json
{"test": "parse::tests::rejects_text", "batch": 2, "tag": "contract", "why": "Only test of the exact refusal message."}
```

The report inputs live in the scratch dir, never committed:

`coverage.lcov`: standard lcov; `report.sh` reads its `SF` and `DA` records.

`exclusions.jsonl`: one line per excluded mutant; `verdict` is `equivalent`, `not-worth` or `overkill`.

```json
{"re": "^src/parse\\.rs:10:5: replace == with != in parse$", "verdict": "equivalent"}
```

A full run rewrites `matrix.jsonl`, `tests.txt` and `meta.json` and empties `unknown_tests`. It leaves `kept.jsonl`, minus tests that no longer exist. On a merge conflict in any of these files, take either side and run the update again.
