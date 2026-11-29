# Good tests, and how to judge a candidate

The test rules adapt Matt Pocock's `tdd` skill (`tests.md`, `mocking.md`).

## The kill matrix

A **mutant** is one small change to production code: `==` becomes `!=`, a function body becomes `Ok(())`, a `+` becomes `-`. The mutation tool runs the suite against each mutant. A mutant is **caught** when at least one test fails, **missed** when every test passes, **unviable** when it does not build, and **timeout** when the suite hangs.

The **kill matrix** records, for every caught mutant, the tests that failed. A test's **kill set** is the mutants it caught:

| mutant | `parses_a_number` | `parses_a_negative_number` | `rejects_text` |
|---|---|---|---|
| `parse.rs:10 replace == with !=` | ✗ | ✗ | |
| `parse.rs:14 replace - with +` | | ✗ | |
| `parse.rs:20 replace parse -> Result with Ok(0)` | ✗ | ✗ | ✗ |

Here `parses_a_number` kills {10, 20} and `parses_a_negative_number` kills {10, 14, 20}, a strict superset: `parses_a_number` is **subsumed**. `find-candidates.sh` gives three candidate rules:

- **zero**: the test kills nothing.
- **subsumed**: another test kills a strict superset of its kill set.
- **equal**: other tests kill exactly the same set.

A candidate is a *hint*, never a verdict. The matrix sees only what the tool mutates, and a big integration test "subsumes" a small one just by running more setup.

## Judging a candidate

Read the candidate, its closest subsumers or twins, and the production code at its mutants' lines. Then pick one verdict:

- **delete**: another existing test asserts the *same behaviour* the candidate's name promises, every assertion included. Exact strings count: a mutation tool rarely mutates them, so a lost string assertion is a silent regression. Name that test as the target.
- **merge**: the candidate and a sibling check variants of one behaviour with the same setup. One table test (rows of input and expected result) keeps every assertion with less code. Name the receiving test, and its new name if the merged name must cover both.
- **keep**: the candidate is the only test of its behaviour. Tag why:
  - `setup-overlap`: the kill sets share setup code only.
  - `contract`: it pins a public promise: an exact message, an error variant, a serialized shape, an ordering.
  - `unmutated`: it guards a path the tool does not mutate: literals, timeouts, signals, destructors, platform-only code.

Prefer keep when unsure: a wrong keep costs a few lines, a wrong delete costs a regression. Expect most candidates to stay. In the first real run, 2 of 83 subsumed tests were deletions; equal twins were merges far more often than deletions.

**Zero** candidates: first find out *why* nothing is killed. Every mutant in the code it reaches may be unviable or a timeout, or the tool may not mutate that code at all (serde derives, match arms, literals). A zero test that asserts a contract stays.

## Judging a missed mutant

Read the code at the mutant, its callers, and the tests that reach it. Then pick one verdict:

- **gap**: callers depend on the behaviour, no test pins it, and a test of it is worth its lines. Name a concrete input that makes a public-interface test fail.
- **overkill**: observable, but a test of it costs more than it protects. Excluded, with the reason.
- **equivalent**: no input can change observable behaviour. Say why concretely (the value is never 0 there, a later step overwrites it). Excluded.
- **not-worth**: observable only in a detail no caller reads: a `Debug` string, a log line. Excluded.

A mutant is **overkill** when its test would:

- copy a table or literal from the code into a test, one row per match arm: the test pins data, not behaviour;
- hit the exact boundary of a tuning constant (exactly 10 MiB, exactly 100 matches);
- reach the code only through an internal or hidden helper;
- need timing tricks, or a fake that stalls, to show the mutant;
- test the test suite, unless the suite is public and one broken fixture catches several mutants.

Most gaps are new *inputs* to a behaviour a test already covers: they become rows or assertions in that test (`widen`). A gap is a `new` test only when its behaviour has no test yet. Prefer overkill when unsure: an exclusion keeps its reason and comes back on the next full run if the code moves.

## A good test

- Tests behaviour callers care about, through the public interface.
- Its name reads as a spec line: it says WHAT, not HOW.
- Survives a refactor that keeps the behaviour.
- Checks one logical behaviour; a table of rows is still one behaviour.
- Expects independent, known literals.

Red flags:

- Mocks an internal collaborator, or tests a private function.
- Asserts call counts or call order.
- Breaks on a refactor with no behaviour change.
- Verifies through a side door (a database query, a file read) instead of the interface.
- **Tautological**: the expected value is computed the way the code computes it, so the test passes by construction.

```text
BAD:  expected = items.map(price).sum();  assert total(items) == expected
GOOD: assert total([10, 5]) == 15
```

## Mocks

Mock at **system boundaries** only: external APIs, time, randomness, sometimes the database or file system. Code the project owns runs for real. A boundary is easy to replace when it is passed in (dependency injection) and has one function per operation (an SDK-style interface), so each fake returns one shape with no logic in it.
