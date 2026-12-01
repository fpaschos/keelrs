# Coding standards

Judgement rules a reviewer applies to a diff. `/code-review` reads this file; so do `/trim` and `/walkthrough`'s hunt, on top of their own smell lists. Mechanical rules live in tooling (`.clippy.toml`, `deny.toml`, the `AGENTS.md` checks); the rules for how to build live in `AGENTS.md`. Cite a rule by its heading.

## Ticket fidelity

The diff builds what the ticket and the decisions it links settle ([`AGENTS.md` "Code"](AGENTS.md#code)).

- Flag every design decision in [`AGENTS.md` "Code"](AGENTS.md#code) that the ticket, an ADR, `GLOSSARY.md` or a linked resolution does not settle, unless the PR shows the user's approval.
- Flag every item of the ticket's code sketch that the diff leaves out.
- Every "No `X`" decision in the ticket or its resolution holds: `X` is absent from the diff.
- A changed doc comment on a `pub` item is a contract change.

## Own abstractions

Flag a parallel path, as [`AGENTS.md` "Code"](AGENTS.md#code) defines it.

## Ownership

One layer owns each piece of data.

- **Duplicated work across layers**: two layers build or hold the same data (a caller stamps a record and the callee checks the stamp; the same struct built in code and in tests). Fix: one layer owns it, so the check has nothing to catch.
- **Round trips**: a value converted and converted back (an error wrapped in a wider type, then unwrapped by its only reader). Fix: return the narrow type.

## Guards

**Over-protection**: a guard for a state no path reaches (an early return for a case the caller already ruled out, a branch only another guard keeps alive, an error invented for what would be a bug). Fix: let the types carry it, or state the invariant once.

## Layout

**Out of line**: a file, name or layout that differs from its siblings without reason (one module laid out unlike the rest, one file holding several concerns). Fix: follow the siblings; split by what the code holds.

## Tests

Tests follow the design, never shape it.

- Flag a type, field or seam that exists so a test can reach state; a behaviour no agreed seam reaches waits for one, or goes untested for now.
- **Copied logic in tests**: a test helper that reimplements production code (a loop, a fold), so the test checks the copy. Fix: call the production code; share one helper between test modules.
- **Restating tests**: two tests that cover one behaviour, a test that restates the code, or a test of a setter or a derive. Fix: keep the one at the agreed seam that reaches the behaviour.
- New tests sit where their siblings do: `keelrs/tests/it/` for behaviour through the public API, `#[cfg(test)]` in the module only for a `pub(crate)` seam the user agreed.

## Serialized shapes

Every type that serde writes to a store or a public shape follows [ADR 0010](docs/adr/0010-one-json-style-for-serialized-shapes.md). Flag a break that its ticket or an ADR does not give a reason for:

- **A.** A name that is not snake_case, or a serde enum without an explicit `rename_all = "snake_case"`.
- **B.** An optional field (`Option`, `bool`, list) without `skip_serializing_if`, or a struct with skipped fields and no `#[serde(default)]`. A `bool` or list added to a shape that already has stored rows, where old rows must read as "not recorded", not as the default: it is an `Option`. A changed default of a stored field.
- **C.** JSON cleaned after serde where it holds foreign data.
- **D.** An enum in serde's external form, with no tag key.
- **E.** A payload that can be `null`.
- **F.** An id that is not a transparent newtype.
- **G.** A third-party type serialized directly into a stored or public shape.

## Third-party edges

A dependency's types stay behind one converter at its edge ([ADR 0004](docs/adr/0004-keelrs-drives-rigs-agentrun.md) rule 4; the convention is in `agent/rig/convert/mod.rs`). Each module ADR 0004 rule 2 names is its own edge: `agent::rig` has the converter, while `builtin` and `sandbox::local` keep their own small mappings. Flag:

- A conversion between a Rig type and a keelrs event or tool type in `agent::rig` outside `convert/`. A test double's own projection (`scripted.rs` to `testing::Request`) is not one.
- A dependency's type imported without its prefix (`Rig…`) in its edge's module, or a keelrs type renamed to make room for one.
- A `From` or `TryFrom` impl between keelrs and Rig types inside `agent::rig`, where `ToEvent` / `ToRig` apply.
- A fold or cache that holds a dependency's values where other modules can see them, or one that is stored.

## Metrics

The PR reports the `AGENTS.md` success metrics before and after. Flag a result that moves away from the ticket's target, such as more lines where the ticket expects fewer, or more `pub` items than its sketch.

## Words

Names and docs use `GLOSSARY.md` terms as it defines them. Flag a term the glossary lists under _Avoid_ in code, docs or ADRs.
