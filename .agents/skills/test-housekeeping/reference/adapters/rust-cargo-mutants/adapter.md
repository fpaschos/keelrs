# Seed adapter: Rust, cargo-mutants

Tested on a crate with unit tests in `src/` and integration tests in `tests/it/`. Copy `mutants-to-matrix.sh`, `mutants-guard.sh` and `mutants-exclusions.sh` from this folder into the repo's `scripts/`, set the crate name and job count in the guard, and write the adapter from the template below.

## Notes from the first real run

- `--no-fail-fast` after `--` makes each mutant's log list every failing test. The cargo-mutants book advises against it for speed only: a run takes longer, and a mutant that hangs a later test binary can end as `timeout` instead of `caught`.
- `-- --lib --tests` leaves doc tests out: they are never candidates, and the run is faster.
- A full run of ~1000 mutants took about an hour at `-j 3`. Endpoint security software that scans each new binary can halve that; keep `-j` low on such machines.
- Each test name carries its target: unit tests the crate name (`<crate>::`), an integration-test binary its file name (`it::`).
- *Coverage* needs `cargo-llvm-cov`; it leaves `tests/` files out by itself. Inline `#[cfg(test)]` modules still count as covered lines.
- cargo-mutants skips `#[cfg(test)]` code, so editing test modules in `src/` never shifts mutant names. Test support compiled without `#[cfg(test)]` (a `testing` feature) is mutated, and editing it does shift them.

## Template: `docs/agents/skills/test-housekeeping.md`

```markdown
# test-housekeeping: <repo>

1. **Run**
   - Full: `cargo mutants -p <crate> -j <jobs> -o target/mutants-full -- --lib --tests --no-fail-fast` (about <time>). Output: `target/mutants-full/mutants.out`.
   - Diff: `git diff <base>... > target/housekeeping.diff`, then `cargo mutants -p <crate> -j <jobs> -o target/mutants-diff --in-diff target/housekeeping.diff -- --lib --tests --no-fail-fast`. Output: `target/mutants-diff/mutants.out`.
   - File: `cargo mutants -p <crate> -j <jobs> -o target/mutants-refresh --file <path> [--file <path> ...] -- --lib --tests --no-fail-fast`, one `--file` per listed file that still exists. Output: `target/mutants-refresh/mutants.out`. Source paths: `<crate dir>/src`.
2. **Parser**: `scripts/mutants-to-matrix.sh <mutants.out> <out dir>`.
3. **Guard**: `scripts/mutants-guard.sh <mutants.txt> [out dir]`.
4. **Test locator**: `<crate>::a::b::c` is fn `c` under `src/a/b.rs`, `src/a/b/mod.rs` or `src/a/b/tests.rs`; `it::m::f` is fn `f` in `tests/it/m.rs`.
5. **Variables**: `INTERNAL_RE='^<crate>::'`, `MAX_KILLERS=<about 5% of the test count>`, `MIN_LINES=<percent>`, `MIN_STRENGTH=<percent>`, `MAX_STALE_FILES=0`.
6. **Exclusions**: `.cargo/mutants.toml`, `exclude_re = [...]`: one anchored regex per mutant, with a `#` comment above it giving the verdict (`Equivalent:`, `Not worth pinning:`, `Overkill:`) and reason. Printer: `scripts/mutants-exclusions.sh > <scratch>/exclusions.jsonl`.
7. **Limits**: at most `-j <jobs>`; doc tests left out with `--lib --tests`; a guard takes about <time> per mutant.
8. **List**: `cargo mutants -p <crate> --list`.
9. **Coverage**: `cargo llvm-cov -p <crate> --lib --tests --lcov --output-path <scratch>/coverage.lcov` (about <time>).

Matrix dir: `.test-housekeeping/`. Scratch dir: `target/test-housekeeping/`. Default branch: `<main>`.
```
