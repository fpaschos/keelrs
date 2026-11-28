# Mutation testing, coverage and automated pruning for keelrs

Research date: 2026-11-29. Every claim has a source link. Section 10 lists all sources.

## 1. TL;DR

- cargo-mutants is a mutation testing tool for Rust. It changes your code in small ways and runs your tests. If no test fails, it reports the change as **missed**. [[mutants.rs]](https://mutants.rs/)
- A missed mutant shows code that the tests do not check well. It shows weak tests and missing tests.
- cargo-mutants does **not** tell you which tests are redundant. Its output only says that "a test failed", not which test. [[book]](https://mutants.rs/print.html) An open feature request asks for per-test kill data. [[#427]](https://github.com/sourcefrog/cargo-mutants/issues/427)
- You can still build a **kill matrix** (mutant × test) from cargo-mutants. Pass `--no-fail-fast` and read the per-mutant logs. A test whose kills other tests also make is a **removal candidate**. Section 5 gives the procedure.
- Coverage (cargo-llvm-cov) tells you which lines run. It does not tell you if a test checks the result. Use coverage as a cheap first pass. Use mutation testing for the real answer. [[book]](https://mutants.rs/print.html)
- keelrs today: 194 tests (76 unit, 118 in `tests/it`). The warm suite runs in about 3 s. A full mutation run is feasible on one machine. cargo-mutants is not installed here, so I did not get a mutant count.
- AI + mutation testing in the wild: good industrial evidence (Meta ACH, Meta TestGen-LLM, Google). Some good skills exist (thin-edge `mutants-review`, s3s `mutation-testing`, fallow `fallow-mutation`). Only **fallow** has a real "find redundant tests" mode, and only for TypeScript/JavaScript.
- The best adds for keelrs: (1) cargo-mutants on the diff of each PR, (2) a one-off kill-matrix run to find removal candidates, (3) cargo-llvm-cov as a cheap gate, (4) cargo-shear or cargo-machete for unused deps, (5) cargo-public-api to count the public surface. Section 8 covers other pruning techniques. Section 9 ranks them.

## 2. What cargo-mutants is

- A mutation testing tool for Rust. Its goal is to "be easy to run on any Rust source tree" and to show where "bugs might be lurking or where tests may be insufficient". [[mutants.rs]](https://mutants.rs/)
- Author: Martin Pool. Repo: [sourcefrog/cargo-mutants](https://github.com/sourcefrog/cargo-mutants). Latest release: v27.1.0 (2026-06-02). [[releases]](https://github.com/sourcefrog/cargo-mutants/releases)
- It needs no change to your code. Install: `cargo install --locked cargo-mutants`. [[install]](https://mutants.rs/installation.html)

## 3. How it works

### 3.1 Mutant generation

cargo-mutants parses the source and makes one **mutant** per change. The main patterns: [[book: mutations]](https://mutants.rs/print.html)

| Pattern | Example |
|---|---|
| Replace a function body with a value of its return type | `Default::default()`, `0`, `1`, `-1`, `true`, `false`, `Ok(())`, empty `Vec` |
| Swap binary operators | `==` → `!=`, `&&` → `\|\|`, `+` → `-` or `*` |
| Delete unary operators | `!a` → `a`, `-a` → `a` |
| Delete a match arm | only when a wildcard arm exists |
| Replace a match guard | with `true` and with `false` |
| Delete a struct literal field | only when a base expression (`..Default::default()`) exists |
| Return an error | opt-in, with `--error` or `error_values` |

It does not mutate macro calls or `macro_rules!` bodies. [[book]](https://mutants.rs/print.html) It does not mutate most `if` conditions, so "all caught" says nothing about them. [[thin-edge skill]](https://github.com/thin-edge/thin-edge.io/blob/main/.agents/skills/mutants-review/SKILL.md)

### 3.2 The run

1. Copy the tree to a temp directory (reflinks when the filesystem supports them). `--in-place` changes the real tree. [[book]](https://mutants.rs/print.html)
2. Run a **baseline**: build and test the unmutated tree. If the baseline fails, it tests no mutant.
3. For each mutant: apply it, build, run the tests, revert.
4. Record the outcome.

### 3.3 Outcomes

| Outcome | Meaning [[book]](https://mutants.rs/print.html) |
|---|---|
| caught | "A test failed with this mutant applied." Good. |
| missed | "No test failed with this mutation applied." A gap, or an equivalent mutant. |
| unviable | "The attempted mutation doesn't compile." No information. |
| timeout | The tests ran too long and were killed. Often an infinite loop. |

Exit codes: 0 all caught, 2 some missed, 3 some timed out, 4 the baseline failed. [[thin-edge skill]](https://github.com/thin-edge/thin-edge.io/blob/main/.agents/skills/mutants-review/SKILL.md), [[s3s skill]](https://github.com/s3s-project/s3s/blob/main/.agents/skills/mutation-testing/SKILL.md)

### 3.4 Options you need

All from the book [[mutants.rs]](https://mutants.rs/print.html) unless marked.

| Option | What it does |
|---|---|
| `--list`, `--list-files`, `--list --json`, `--diff` | Show the mutants. Builds nothing. Cheap. |
| `-f/--file GLOB`, `-e/--exclude GLOB` | Mutate only these files. Repeatable. |
| `-F/--re REGEX`, `-E/--exclude-re REGEX` | Filter by the full mutant name. |
| `-p/--package`, `--workspace` | Choose packages to mutate. |
| `--test-package`, `--test-workspace` | Choose which tests run on each mutant. |
| `--in-diff FILE` | Mutate only code that a diff changed. Changes to test code make no mutants. |
| `-j/--jobs N` | Parallel builds. The book says start at `-j2` or `-j3`; it warns above 8. |
| `--shard k/n` | Run part of the mutants. For CI matrices. The book suggests 8 to 32 shards. |
| `--test-tool nextest` | Use nextest. Nextest fails fast. Nextest does not run doctests. |
| `--timeout`, `--timeout-multiplier` | Default timeout: 5 × baseline test time, minimum 20 s. |
| `--baseline=skip` | Skip the baseline (then set `--timeout`). |
| `--iterate` | Skip mutants caught in earlier runs. A heuristic; confirm with a full run. |
| `-- ARGS` | Pass args to `cargo test`. A second `--` passes args to the test binary. |
| `--in-place` | Mutate the real tree. Recommended in CI. Not compatible with `--jobs`. |

### 3.5 Config, skips and output

- Config file: `.cargo/mutants.toml`. Keys include `examine_globs`, `exclude_globs`, `exclude_re`, `skip_calls`, `test_tool`, `features`, `all_features`, `profile`. `--emit-schema=config` prints the schema. [[book]](https://mutants.rs/print.html)
- Note: `examine_globs` makes cargo-mutants ignore `--file`. [[s3s skill]](https://github.com/s3s-project/s3s/blob/main/.agents/skills/mutation-testing/SKILL.md)
- Skip code with `#[mutants::skip]` (needs the `mutants` crate) or `#[cfg_attr(test, mutants::skip)]`. `#[mutants::exclude_re("...")]` skips only some mutations. [[book]](https://mutants.rs/print.html)
- Output in `mutants.out/`: `outcomes.json`, `mutants.json`, `caught.txt`, `missed.txt`, `timeout.txt`, `unviable.txt`, `previously_caught.txt`, `diff/`, and `log/` with one log per mutant plus the baseline. The old run moves to `mutants.out.old`. [[book]](https://mutants.rs/print.html)

### 3.6 Cost

- It runs the build and the tests once per mutant. [[book]](https://mutants.rs/print.html)
- Cost ≈ mutants × (incremental build + test time) ÷ jobs.
- Speed-ups: a profile with `debug = "none"`, a fast linker, a ramdisk, nextest, and on nightly `cargo mutants -- -- -Zunstable-options --fail-fast`. [[book]](https://mutants.rs/print.html)
- Results can change between versions, because the patterns change. [[book]](https://mutants.rs/print.html)

### 3.7 CI

- The book gives example GitHub Actions workflows: a sharded full run, and a PR run with `--in-diff`. [[book: CI]](https://mutants.rs/print.html)
- PR pattern: `git diff origin/main.. > pr.diff && cargo mutants --in-diff pr.diff --in-place`.

## 4. Coverage vs mutation testing

### 4.1 Coverage tools for Rust

| Tool | Notes |
|---|---|
| [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) | Uses rustc's LLVM source-based coverage. `cargo llvm-cov` runs `cargo test`; `cargo llvm-cov nextest` runs nextest. Formats: `--html`, `--lcov`, `--json`, `--cobertura`, `--codecov`, `--text`. Gates: `--fail-under-lines`, `--fail-uncovered-lines`. `--show-missing-lines`. `--branch` and `--mcdc` need nightly. Needs the `llvm-tools-preview` component. Excludes `tests/` and `tests.rs` from the report by default. |
| [cargo-tarpaulin](https://github.com/xd009642/tarpaulin) | Line coverage only; branch coverage is "NOT IMPLEMENTED". Ptrace engine on Linux x86_64; LLVM engine on macOS and Windows. |

For keelrs, use cargo-llvm-cov. It works on macOS, it is accurate, and it gives region coverage.

### 4.2 How they relate

- Coverage says which lines **ran**. It does not say whether a test **checks** anything. [[book]](https://mutants.rs/print.html)
- Mutation testing says whether a test **fails** when the code is wrong. It is the stronger check.
- Uncovered code makes only missed mutants. Coverage finds those gaps cheaply.
- Covered code can still have missed mutants. Only mutation testing finds those.
- Meta found that 49% of the tests ACH kept would have been thrown away by a coverage-only filter. [[ACH paper]](https://arxiv.org/abs/2501.12862)
- Order of use: coverage first (fast, finds untested files), then mutation testing (slow, finds weak tests).
- Feeding coverage into cargo-mutants is an open idea. [[#24]](https://github.com/sourcefrog/cargo-mutants/issues/24) One workaround: put the names of functions with 0 hits into `exclude_re`. [[#24 comment]](https://github.com/sourcefrog/cargo-mutants/issues/24)

## 5. Finding redundant tests (method)

### 5.1 The key limit

- A missed mutant shows **code** that is under-tested.
- It does not show a **test** that is useless.
- cargo-mutants stops at the first failing test target by default. The book says: "Do not pass `--no-fail-fast` to cargo test under cargo-mutants." [[book: fail-fast]](https://mutants.rs/print.html) So a normal run does not know all the tests that kill a mutant.
- The maintainer says per-test data is "more closely connected to a coverage tool" and would need each test to run separately. [[#427]](https://github.com/sourcefrog/cargo-mutants/issues/427)

### 5.2 What does find redundant tests

This is **test-suite minimization**: remove tests and keep the same requirement coverage. [[Yoo & Harman survey]](https://dspace.kaist.ac.kr/handle/10203/200853)

1. Build a **kill matrix** `K[mutant][test] = test fails on mutant`.
2. For each test `t`, compute `kills(t)`.
3. `t` is **subsumed** if every mutant in `kills(t)` is also killed by another test.
4. A test with `kills(t) = ∅` kills nothing. It is a strong removal candidate.
5. To find a minimal set, use greedy set cover: pick the test with the most new kills, repeat. Two tests with the same kill set: keep one, not both. [[fallow reference]](https://github.com/fallow-rs/fallow-skills/blob/main/fallow/skills/fallow-mutation/references/test-suite-changes.md)

A weaker form uses **per-test coverage** in place of kills. It is cheaper but less reliable: a test can cover a line and check nothing.

### 5.3 Rules before you delete

These rules come from the fallow skill, which has the most careful text I found. [[fallow reference]](https://github.com/fallow-rs/fallow-skills/blob/main/fallow/skills/fallow-mutation/references/test-suite-changes.md)

- A candidate is evidence, not a verdict. It covers only the mutated scope and the default operators.
- A test that checks an event, a call or an error can kill no mutant and still protect behaviour. cargo-mutants does not mutate most `if` conditions or macro bodies, so this happens often.
- Read each test before you remove it. Keep a test that records a requirement or a past bug.
- After the removal, prove that no caught mutant became missed (compare `caught.txt` before and after).

This matches the keelrs standard "Restating tests: two tests that cover one behaviour ... keep the one at the agreed seam". [CODING_STANDARDS.md](../../CODING_STANDARDS.md) The kill matrix gives evidence for that rule.

### 5.4 Kill matrix with cargo-mutants (practical)

cargo-mutants writes one log per mutant in `mutants.out/log/`. [[book]](https://mutants.rs/print.html) If you pass `--no-fail-fast` to `cargo test`, every test target runs. Then each log holds the names of **all** failing tests for that mutant (libtest prints a `failures:` list per target). That is one column of the kill matrix.

```sh
# One full run, no fail-fast. Slower than a normal run, same number of builds.
cargo mutants -p keelrs -j 3 -o target/killmatrix -- --no-fail-fast
# Each target/killmatrix/mutants.out/log/<mutant>.log lists failing tests under "failures:".
# Parse them into mutant -> {tests}. Invert to test -> {mutants}.
```

- Cost: the same number of builds as a normal run. Each caught mutant now runs the full suite (about 3 s here), not just until the first failing target.
- Do not use nextest for this run unless you also turn off its fail-fast (`-- --no-fail-fast`). Nextest stops soon after the first failure by default. [[book]](https://mutants.rs/print.html)
- The log format is not a stable API. The parse script is a throwaway tool. Check a few logs by hand first.
- Equivalent to the per-test loop (`cargo mutants -- --test it -- <name> --exact` for each test), but that loop costs tests × mutants builds. Do not do that.

### 5.5 Per-test coverage with cargo-llvm-cov (cheap first pass)

Build once with instrumentation, then run each test alone and keep its report. [[llvm-cov README: show-env]](https://github.com/taiki-e/cargo-llvm-cov)

```sh
source <(cargo llvm-cov show-env --sh)
cargo llvm-cov clean --workspace
cargo test -p keelrs --no-run
for t in $(cargo test -p keelrs -- --list --format terse 2>/dev/null | sed -n 's/: test$//p'); do
  find target -name '*.profraw' -delete          # drop the previous test's counters
  cargo test -p keelrs -q -- "$t" --exact >/dev/null
  cargo llvm-cov report --json --output-path "target/pertest/$t.json"
done
```

- Cost: 194 test runs, no rebuilds. Minutes, not hours.
- A test whose covered regions are a subset of another test's regions is a weak candidate. Confirm with the kill matrix.

## 6. Suggested keelrs plan

Facts about keelrs that shape the plan:

- One library crate, `keelrs`. About 7,300 code lines in `keelrs/src` (tokei) and about 414 non-test functions.
- 194 tests: 76 unit tests in `#[cfg(test)]` modules, 118 integration tests in the `it` target (`keelrs/tests/it/`).
- The warm suite runs in about 3 s (`cargo test --workspace`). A no-change test rebuild took 2.5 s on this machine. A real edit costs more (recompile + link).
- `examples/` is a separate workspace that depends on `keelrs`. Its code is not a mutation target. It may hold tests that kill keelrs mutants; add it later with `--test-package` if needed.
- Tools installed here: none of cargo-mutants, cargo-llvm-cov, cargo-nextest. I ran no mutation run and have no mutant count.

### Step 0. Install (user's machine, ask first)

```sh
cargo install --locked cargo-mutants cargo-llvm-cov
rustup component add llvm-tools-preview   # or add it to rust-toolchain.toml: ask first (manifest edit)
```

### Step 1. Size the run (seconds)

```sh
cargo mutants -p keelrs --list | wc -l
cargo mutants -p keelrs --list-files
```

Estimate: mutants × 5–15 s ÷ 3 jobs. Example: 1,000 mutants ≈ 30–80 minutes. This is a guess; measure with step 2.

### Step 2. Coverage baseline (minutes)

```sh
cargo llvm-cov -p keelrs --html --open
cargo llvm-cov -p keelrs --show-missing-lines --text | less
```

Report the line and region totals. Uncovered files need tests or are dead code.

### Step 3. One full mutation run (background, about an hour)

```sh
cargo mutants -p keelrs -j 3 -o target/mutants-full
```

Optional `.cargo/mutants.toml` so every run uses the same settings:

```toml
# .cargo/mutants.toml
exclude_globs = ["keelrs/src/test_support.rs", "keelrs/src/testing.rs", "keelrs/src/**/tests/**", "keelrs/src/**/tests.rs"]
all_features = true
```

Triage each line of `missed.txt` with the thin-edge verdicts: **Gap** (write a test at the agreed seam), **Equivalent** (record why), **Not worth pinning** (Display text, logs). [[thin-edge skill]](https://github.com/thin-edge/thin-edge.io/blob/main/.agents/skills/mutants-review/SKILL.md) Also ask the yaks question: does the design allow the mutant because it is too loose? [[yaks skill]](https://github.com/mattwynne/yaks/blob/main/.agents/skills/triaging-mutants/SKILL.md)

### Step 4. Kill matrix and removal candidates (one-off, about 1.5 × step 3)

Run section 5.4. Then for each test print `kills`, `unique kills`, and the tests that subsume it. Review candidates by hand with the rules in 5.3. Delete in small batches. After each batch run:

```sh
cargo mutants -p keelrs -j 3 -o target/mutants-after
diff <(sort target/mutants-full/mutants.out/caught.txt) <(sort target/mutants-after/mutants.out/caught.txt)
```

A line that left `caught.txt` is a regression. Restore that test.

### Step 5. Keep it going (CI, minutes per PR)

```sh
git diff origin/main... > target/pr.diff
cargo mutants -p keelrs --in-diff target/pr.diff --in-place
```

Add this to the TDD skill's extension file (`docs/agents/skills/tdd.md`) as a done-check: no new missed mutant in the diff, or each one has a verdict. This needs user approval (it changes a skill rule).

## 7. AI + mutation testing in the wild

### 7.1 Industry and research

| Work | What it does | Verdict for keelrs |
|---|---|---|
| **Meta ACH** (Automated Compliance Hardening), FSE 2025 [[paper]](https://arxiv.org/abs/2501.12862), [[blog]](https://engineering.fb.com/2025/09/30/security/llms-are-the-key-to-mutation-testing-and-better-compliance/) | LLM writes realistic mutants from a plain-text fault description, then writes tests that kill them. An LLM equivalence detector reached 0.95 precision and 0.96 recall with simple preprocessing. Engineers accepted 73% of tests. Kill rate 12–15% vs 2.0–2.4% for a coverage-led tool. Not open source. | Idea to copy: "write a test only if it kills a mutant". Use cargo-mutants as the mutant source. Do not build an LLM mutant generator. |
| **Meta TestGen-LLM**, FSE 2024 [[paper]](https://arxiv.org/abs/2402.09171) | "Assured LLM-based SE": a generated test is kept only if it builds, passes, passes repeatedly, and raises coverage. 75% built, 57% passed reliably, 25% raised coverage; 73% of recommendations accepted. | Copy the **filter**: an agent's change is accepted only through deterministic gates. Use "kills a new mutant" in place of "raises coverage". |
| **Google**, mutation testing at scale [[TSE 2021]](https://arxiv.org/abs/2102.11378), [[ICSE 2021]](https://arxiv.org/abs/2103.07189) | Mutants only on changed lines, shown in code review. Not whole-repo runs. Developers who saw mutants wrote more tests. | Matches `--in-diff` on each PR. Strong support for step 5. |
| **Google**, AI code migrations [[paper]](https://arxiv.org/abs/2501.06972) | LLM changes gated by builds and tests. 80% of the changed code was AI-written. | Shows the gate pattern at scale. Not about tests. |
| **GitHub Next LLMorpheus** [[paper]](https://arxiv.org/abs/2404.09952), [[repo]](https://github.com/githubnext/llmorpheus) | LLM proposes mutants (JavaScript, via a Stryker fork). | Research. Not for Rust. Skip. |
| **Stryker / PIT** | I found no official AI feature in either. Only blog posts that pair them with an agent. [[testdouble]](https://testdouble.com/insights/keep-your-coding-agent-on-task-with-mutation-testing) | Nothing to adopt. The testdouble loop (TDD, then mutate changed files) is the same as step 5. |

### 7.2 Agent skills (files read)

| Skill | What it does | Verdict |
|---|---|---|
| **thin-edge.io `mutants-review`** [[file]](https://github.com/thin-edge/thin-edge.io/blob/main/.agents/skills/mutants-review/SKILL.md) | Rust. Runs cargo-mutants on a PR diff, sizes with `--list`, reruns misses with caller crates (`--test-package`), gives each miss a verdict (Gap / Equivalent / Not worth pinning), writes a test, **verifies** it with a second cargo-mutants run, drafts pending review comments. | **Best Rust skill found.** Adapt steps 2–4 for keelrs. No pruning. |
| **s3s `mutation-testing`** [[file]](https://github.com/s3s-project/s3s/blob/main/.agents/skills/mutation-testing/SKILL.md) | Rust. Daily budgeted sweep with a file rotation; accepted equivalent mutants live in a reviewed table in code; forbids `exclude_re` to hide survivors. | Good for a later scheduled sweep. Too much machinery for keelrs now. No pruning. |
| **yaks `triaging-mutants`** [[file]](https://github.com/mattwynne/yaks/blob/main/.agents/skills/triaging-mutants/SKILL.md) | Rust. Treats a survivor as a question: missing test, **design weakness**, or equivalent. | Good triage text. Fits keelrs' "tests follow the design" rule. No pruning. |
| **fallow `fallow-mutation`** [[file]](https://github.com/fallow-rs/fallow-skills/blob/main/fallow/skills/fallow-mutation/SKILL.md), [[reference]](https://github.com/fallow-rs/fallow-skills/blob/main/fallow/skills/fallow-mutation/references/test-suite-changes.md) | TypeScript/JavaScript. `--kill-matrix`, `--kill-matrix-for`, `subsuming_tests`, `coverage_without_kills`, `--compare` that reports regressed mutants and the test that used to kill them. | **The only real "find redundant tests" workflow found.** Not for Rust. Copy its removal rules (section 5.3). |
| **cargo-fallow** [[skill]](https://github.com/fallow-rs/fallow-skills/blob/main/fallow/skills/cargo-fallow/SKILL.md), [[repo]](https://github.com/fallow-rs/cargo-fallow) | Rust: unused deps, unused files, `pub` that can be narrower, dupes, complexity, API changes, `mutants --in-diff`. v0.5.0, created 2026-11-04, 4 stars, 95 downloads. Its skill shows no kill-matrix mode for Rust. | Promising, too new. Watch it. Do not adopt yet. |
| **Trail of Bits `mutation-testing`** [[file]](https://github.com/trailofbits/skills/blob/main/plugins/mutation-testing/skills/mutation-testing/SKILL.md) | For mewt/muton, not cargo-mutants. Good severity table for survivors. | Wrong tool. Reference only. |
| Other `SKILL.md` hits (andreibesleaga, laurigates, metabase, many generic ones) [[skillsdirectory]](https://www.skillsdirectory.com/skills/andreibesleaga-mutation-testing), [[GitHub code search]](https://github.com/search?q=path%3ASKILL.md+%22mutation+testing%22&type=code) | Generic "run the tool, kill survivors" text, or other languages. | Not read in full. Nothing better than the ones above. |

Honest summary: skills that **add** tests from survivors are common. Skills that **remove** tests with evidence are rare. Only fallow does it, and not for Rust. For keelrs, the kill matrix in 5.4 plus the fallow rules is the practical path.

## 8. Other automated pruning and maintenance techniques

"Deterministic" means the same input gives the same output. "Semi-deterministic" means an AI proposes and a deterministic gate decides.

### 8.1 Dead code and visibility

| Technique | Facts | Verdict for keelrs |
|---|---|---|
| rustc `dead_code`, `unreachable_pub` | Built in. `unreachable_pub` flags `pub` items not reachable from the crate root. [[rustc lints]](https://doc.rust-lang.org/rustc/lints/listing/allowed-by-default.html#unreachable-pub) | **Already on** (`unreachable_pub = "warn"` in the workspace lints). Nothing to add. |
| clippy groups (`pedantic`, `nursery`), `redundant_*` lints [[clippy lints]](https://rust-lang.github.io/rust-clippy/master/index.html) | Many lints find dead or redundant code (`redundant_clone`, `redundant_closure`, `needless_*`, `unused_self`). | keelrs already picks about 40 lints by hand, including `redundant_clone` and `unused_self`. Try a one-off `cargo clippy -- -W clippy::pedantic -W clippy::nursery` and adopt the lints that find real issues. Low cost. |
| `cargo-public-api` [[repo]](https://github.com/cargo-public-api/cargo-public-api) | Lists and diffs the public API from rustdoc JSON. Needs a nightly toolchain installed. | **Adopt.** It counts the "public surface" metric in AGENTS.md exactly: `cargo public-api -p keelrs \| wc -l`, and `cargo public-api -p keelrs diff main..HEAD` on a PR. |
| `cargo-semver-checks` [[repo]](https://github.com/obi1kenobi/cargo-semver-checks) | Finds semver breaks against a published version. | Not yet. keelrs is 0.1.0 and breaks its API on purpose. |

### 8.2 Unused dependencies and features

| Tool | Facts | Verdict |
|---|---|---|
| `cargo-machete` [[repo]](https://github.com/bnjbvr/cargo-machete) | Fast, text search of sources. Stable toolchain. Can report false positives (e.g. macro-only use). | Good, cheap check. |
| `cargo-shear` [[repo]](https://github.com/Boshen/cargo-shear) | Removes unused dependencies; parses the code. Stable toolchain. | **Adopt one of machete/shear.** Run in both workspaces. `cargo shear --fix` edits manifests: per AGENTS.md, apply its findings with `cargo remove`, not its auto-fix. |
| `cargo-udeps` [[repo]](https://github.com/est31/cargo-udeps) | Uses compiler output. Needs nightly. More exact, slower. | Use only to confirm a doubtful machete/shear result. |
| `cargo-unused-features` [[repo]](https://github.com/TimonPost/cargo-unused-features) | Tries to drop each enabled feature and rebuilds. Last push 2025-02. | keelrs enables many tokio features. A one-off try is fine. Not for CI (unmaintained). |
| `cargo-hack` [[repo]](https://github.com/taiki-e/cargo-hack) | `--feature-powerset` checks each feature combination. | Low value: keelrs has one feature (`testing`). Skip. |
| `cargo deny` | Already in the checks. | Keep. |

### 8.3 Coverage-guided pruning and test impact analysis

| Technique | Facts | Verdict |
|---|---|---|
| Per-test coverage diff | Section 5.5. Cheap. Weaker than kills. | Use as a first pass before the kill matrix. |
| Test-suite minimization (greedy set cover on coverage or kills) | Classic regression-testing topic. [[Yoo & Harman]](https://dspace.kaist.ac.kr/handle/10203/200853) | Use on the kill matrix, then a human review. Do not delete automatically. |
| Test impact analysis (run only tests a change affects) | Asked for in cargo-mutants [[#427]](https://github.com/sourcefrog/cargo-mutants/issues/427); not built. | Not needed. The keelrs suite runs in 3 s. |

### 8.4 Duplicate code and complexity

| Tool | Facts | Verdict |
|---|---|---|
| `jscpd`, PMD CPD | Token-based copy-paste detectors, many languages (not checked against their docs for this report). | Optional one-off on `keelrs/src` and `examples/`. Good for the "boilerplate" metric in examples. |
| `cargo fallow dupes`, `complexity`, `size` [[skill]](https://github.com/fallow-rs/fallow-skills/blob/main/fallow/skills/cargo-fallow/SKILL.md) | Rust-aware. Tool is very new. | Watch. |
| `rust-code-analysis` (Mozilla) [[repo]](https://github.com/mozilla/rust-code-analysis) | Metrics: cyclomatic and cognitive complexity, Halstead, LOC. | Optional. tokei already covers the line metric in AGENTS.md. |

### 8.5 Deterministic rewrites

| Tool | Facts | Verdict |
|---|---|---|
| `ast-grep` [[repo]](https://github.com/ast-grep/ast-grep) | Structural search, lint and rewrite. Supports Rust. Rules in YAML. | **Useful** to encode a repeated review finding (e.g. a banned pattern from CODING_STANDARDS.md) as a rule with an autofix. Adopt when the same finding appears twice. |
| Comby [[repo]](https://github.com/comby-tools/comby) | Structural search and replace, many languages. | ast-grep covers the same need with Rust-aware parsing. Skip. |
| semgrep autofix | Rule-based with autofix. | Overlaps ast-grep. Skip. |
| rust-analyzer assists | IDE refactors (inline, extract, rename). | Already in the editor. Not a pipeline. |
| Uber Piranha [[repo]](https://github.com/uber/piranha) | Removes stale feature-flag code. | keelrs has no feature flags. Skip. |
| Meta SCARF [[blog]](https://engineering.fb.com/2023/10/24/data-infrastructure/automating-dead-code-cleanup/) | Symbol-level dead-code graph, daily auto change requests; over 100 million lines deleted. Not open source. | Monorepo scale. For keelrs, rustc `dead_code` + `unreachable_pub` do the same job. |

### 8.6 Semi-deterministic AI (agent proposes, gate decides)

The pattern from TestGen-LLM and Google migrations: let the agent change code; accept the change only if deterministic checks pass. [[TestGen-LLM]](https://arxiv.org/abs/2402.09171), [[Google migrations]](https://arxiv.org/abs/2501.06972)

For keelrs, the gates for a **test removal** batch:

1. `cargo test` passes.
2. `caught.txt` keeps every mutant it had (section 6, step 4).
3. Region coverage does not drop (`cargo llvm-cov --json` totals).
4. The AGENTS.md checks pass (fmt, clippy, deny).
5. A human reads each deleted test (rule from 5.3).

For a **test addition** batch: the new test must kill at least one mutant that was missed (the thin-edge verify step), or it is a restating test.

## 9. Ranked shortlist for keelrs

1. **cargo-mutants on each PR diff.** Finds weak and missing tests where the agent just wrote code. Cheap.
   `git diff origin/main... > target/pr.diff && cargo mutants -p keelrs --in-diff target/pr.diff -j 3`
2. **One-off kill matrix to find redundant tests.** The only method that answers the user's main question.
   `cargo mutants -p keelrs -j 3 -o target/killmatrix -- --no-fail-fast`, parse `mutants.out/log/*.log`, review candidates, delete in batches, diff `caught.txt`.
3. **cargo-llvm-cov baseline and gate.** Cheap first view; finds untested files and dead code.
   `cargo llvm-cov -p keelrs --html` then, once known, `cargo llvm-cov -p keelrs --fail-under-lines <N>`.
4. **cargo-public-api to measure the public surface.** Makes the AGENTS.md metric a command.
   `cargo +nightly public-api -p keelrs | wc -l` (install: `cargo install --locked cargo-public-api`).
5. **cargo-shear (or cargo-machete) for unused deps, in both workspaces.**
   `cargo shear` and `cargo shear --manifest-path examples/Cargo.toml` (check the flag name with `cargo shear --help`); apply with `cargo remove`.

## 10. Sources

- cargo-mutants home: https://mutants.rs/
- cargo-mutants book (all pages): https://mutants.rs/print.html
- cargo-mutants install: https://mutants.rs/installation.html
- cargo-mutants repo: https://github.com/sourcefrog/cargo-mutants
- cargo-mutants releases: https://github.com/sourcefrog/cargo-mutants/releases
- Issue #427, per-test map: https://github.com/sourcefrog/cargo-mutants/issues/427
- Issue #24, use coverage data: https://github.com/sourcefrog/cargo-mutants/issues/24
- cargo-llvm-cov: https://github.com/taiki-e/cargo-llvm-cov
- cargo-tarpaulin: https://github.com/xd009642/tarpaulin
- Meta ACH paper: https://arxiv.org/abs/2501.12862
- Meta ACH blog: https://engineering.fb.com/2025/09/30/security/llms-are-the-key-to-mutation-testing-and-better-compliance/
- Meta TestGen-LLM paper: https://arxiv.org/abs/2402.09171
- Google, Practical Mutation Testing at Scale: https://arxiv.org/abs/2102.11378
- Google, Does mutation testing improve testing practices?: https://arxiv.org/abs/2103.07189
- Google, AI code migrations: https://arxiv.org/abs/2501.06972
- LLMorpheus: https://arxiv.org/abs/2404.09952 and https://github.com/githubnext/llmorpheus
- testdouble, agent + mutation testing: https://testdouble.com/insights/keep-your-coding-agent-on-task-with-mutation-testing
- Yoo & Harman survey record: https://dspace.kaist.ac.kr/handle/10203/200853
- thin-edge `mutants-review`: https://github.com/thin-edge/thin-edge.io/blob/main/.agents/skills/mutants-review/SKILL.md
- s3s `mutation-testing`: https://github.com/s3s-project/s3s/blob/main/.agents/skills/mutation-testing/SKILL.md
- yaks `triaging-mutants`: https://github.com/mattwynne/yaks/blob/main/.agents/skills/triaging-mutants/SKILL.md
- fallow `fallow-mutation`: https://github.com/fallow-rs/fallow-skills/blob/main/fallow/skills/fallow-mutation/SKILL.md
- fallow test-suite changes: https://github.com/fallow-rs/fallow-skills/blob/main/fallow/skills/fallow-mutation/references/test-suite-changes.md
- cargo-fallow skill: https://github.com/fallow-rs/fallow-skills/blob/main/fallow/skills/cargo-fallow/SKILL.md
- cargo-fallow repo: https://github.com/fallow-rs/cargo-fallow
- Trail of Bits `mutation-testing`: https://github.com/trailofbits/skills/blob/main/plugins/mutation-testing/skills/mutation-testing/SKILL.md
- Skills directory entry: https://www.skillsdirectory.com/skills/andreibesleaga-mutation-testing
- rustc lints (unreachable_pub): https://doc.rust-lang.org/rustc/lints/listing/allowed-by-default.html#unreachable-pub
- clippy lint list: https://rust-lang.github.io/rust-clippy/master/index.html
- cargo-public-api: https://github.com/cargo-public-api/cargo-public-api
- cargo-semver-checks: https://github.com/obi1kenobi/cargo-semver-checks
- cargo-machete: https://github.com/bnjbvr/cargo-machete
- cargo-shear: https://github.com/Boshen/cargo-shear
- cargo-udeps: https://github.com/est31/cargo-udeps
- cargo-unused-features: https://github.com/TimonPost/cargo-unused-features
- cargo-hack: https://github.com/taiki-e/cargo-hack
- rust-code-analysis: https://github.com/mozilla/rust-code-analysis
- ast-grep: https://github.com/ast-grep/ast-grep
- Comby: https://github.com/comby-tools/comby
- Uber Piranha: https://github.com/uber/piranha
- Meta SCARF dead code blog: https://engineering.fb.com/2023/10/24/data-infrastructure/automating-dead-code-cleanup/
