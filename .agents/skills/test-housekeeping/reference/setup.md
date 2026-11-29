# Setup: write the repo's adapter

Run this when `docs/agents/skills/test-housekeeping.md` does not exist. It is prompt-driven: explore, present what you found, confirm with the user, then write. Done when the adapter covers every item of [`adapter-contract.md`](adapter-contract.md) and its parser and guard work on a real run.

## 1. Explore

Read what exists; assume nothing:

- The language, build tool and test runner (manifests, build files, CI config, `AGENTS.md`).
- A mutation tool already in use (config files, build plugins), and whether it is installed.
- How the suite is split (unit, integration, doc, slow) and how long it takes.
- The default branch (`git symbolic-ref refs/remotes/origin/HEAD`).

## 2. Propose

Propose the mutation tool that gives a full per-test kill matrix for this stack, and say how it records every failing test:

| Stack | Tool | Every failing test per mutant |
|---|---|---|
| Rust | cargo-mutants | pass `--no-fail-fast` to `cargo test`; parse each mutant's log |
| JVM, Kotlin (KMP: the JVM target) | PIT (pitest), with Arcmutate for Kotlin if licensed | `fullMutationMatrix=true`, XML output: `killingTests` per mutation |
| JavaScript, TypeScript | Stryker | `coverageAnalysis: "perTest"`, JSON report: `killedBy` per mutant |
| Python | mutmut | per-mutant results; check that the version records every failing test |

A seed adapter exists for: [Rust, cargo-mutants](adapters/rust-cargo-mutants/adapter.md). For any other stack, write the adapter from the contract and the tool's own docs.

Present the proposed adapter, item by item, with your recommendation first. Wait for the user's confirmation or edits.

## 3. Write

- `docs/agents/skills/test-housekeeping.md`: the adapter.
- The parser, the guard and the exclusions printer as scripts in the repo (for example under `scripts/`), so later runs run them instead of writing them again.
- The matrix dir, created and committed (`adapter-contract.md`, Files); the mutation tool's output dir and the scratch dir in the repo's ignore file.

## 4. Prove

Run the tool on one small source file, parse the output, and check the result against the contract. Fix the adapter until every check holds:

- every caught mutant has a non-empty `killed_by`, and test names match `tests.txt`;
- the guard, given two of those mutants, exits 0; record its time per mutant in *Limits*;
- *List* names the same mutants the run did;
- one exclusion, written as *Exclusions* says, drops the *List* count by exactly 1, and the exclusions script prints it with its verdict; then remove it;
- *Coverage* writes lines for the source file, and none for test files; record its time.

Then go back to the skill's steps.
