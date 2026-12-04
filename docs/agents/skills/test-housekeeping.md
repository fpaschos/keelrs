# test-housekeeping: keelrs

The adapter for the `test-housekeeping` skill (see its `reference/adapter-contract.md`). Built from the Rust seed.

1. **Run**
   - Full: `cargo mutants -p keelrs -j 3 -o target/mutants-full -- --lib --tests --no-fail-fast` (about 1 hour for ~980 mutants). Output: `target/mutants-full/mutants.out`.
   - Diff: `git diff $(git merge-base main HEAD) > target/housekeeping.diff`, then `cargo mutants -p keelrs -j 3 -o target/mutants-diff --in-diff target/housekeeping.diff -- --lib --tests --no-fail-fast`. Output: `target/mutants-diff/mutants.out`.
   - File: `cargo mutants -p keelrs -j 3 -o target/mutants-refresh $(grep -v '^$' <list> | while read -r f; do [ -e "$f" ] && printf -- '--file %s ' "$f"; done) -- --lib --tests --no-fail-fast`. Output: `target/mutants-refresh/mutants.out`. Source paths: `keelrs/src`.
   - Run a mutation run in the background; it outlasts a foreground command.
2. **Parser**: `scripts/mutants-to-matrix.sh <mutants.out> <out dir>`.
3. **Guard**: `CRATE=keelrs scripts/mutants-guard.sh <mutants.txt> [out dir]` (~100 mutants take about 10 minutes).
4. **Test locator**: `keelrs::a::b::tests::c::f` is fn `f` in `keelrs/src/a/b/tests/c.rs`; `keelrs::a::tests::f` is fn `f` in `keelrs/src/a/tests.rs`; `it::m::f` is fn `f` in `keelrs/tests/it/m.rs`. When a path misses, `grep -rn "fn f\b" keelrs/src keelrs/tests`.
5. **Variables**: `INTERNAL_RE='^keelrs::'`, `MAX_KILLERS=10`; report: `MIN_LINES=90`, `MIN_STRENGTH=85`, `MAX_STALE_FILES=0`.
6. **Exclusions**: `.cargo/mutants.toml` (create it on the first exclusion), `exclude_re = [...]`: one anchored regex per mutant, with a `#` comment above it giving the verdict (`Equivalent:`, `Not worth pinning:`, `Overkill:`) and reason. Printer: `scripts/mutants-exclusions.sh > target/test-housekeeping/exclusions.jsonl`.
7. **Limits**: at most `-j 3`: this machine runs endpoint security that scans every new test binary, so more jobs only queue. Doc tests are left out with `--lib --tests`.
8. **List**: `cargo mutants -p keelrs --list` (no build; 903 mutants after the first strengthen run's 76 exclusions).
9. **Coverage**: `cargo llvm-cov -p keelrs --lib --tests --lcov --output-path target/test-housekeeping/coverage.lcov` (about 70 seconds).

Matrix dir: `.test-housekeeping/`. Default branch: `main`. Scratch files (candidates, verdicts, reports, guard lists) go in `target/test-housekeeping/`.

Commits go through `/commit`; the checks in `AGENTS.md` must pass first.
