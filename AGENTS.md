# AGENTS.md

## Agent skills

### Issue tracker

Issues and specs live in GitHub Issues on `fpaschos/keelrs`, via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default role names, except `ready-for-agent` → `agent-ready` and `ready-for-human` → `human-ready`; plus `agent-complete` (agent finished its step, issue open, waiting on the user). See `docs/agents/triage-labels.md`.

### Skill extensions

This repo's rules for a skill `/<s>` live in `docs/agents/skills/<s>.md`. They add to the upstream skill; where the two disagree, the repo rules win. In Claude Code a hook adds them when the skill runs; in another harness, read them when you run the skill.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the repo root, shared by all crates. See `docs/agents/domain.md`.

## Success metrics

Judge every API-shaping change on two metrics, before and after, and report both:

- **Example readability**: `examples/` is what an end user reads first. Count each example's **boilerplate**: lines every user's program would repeat (adapters, wrappers, wiring), which belong in the API.
- **Lean code**: count the code lines (`tokei keelrs/src` and `tokei examples`, the Code column) and the **public surface**: `pub` items in `keelrs` plus the `keelrs` names an example must use.

When they conflict, examples win: move boilerplate into `keelrs` as long as its public surface grows less than the boilerplate shrinks.

## Cargo

Change manifests and dependencies only through `cargo`, never by hand-editing `Cargo.toml` or `Cargo.lock`.

- Dependencies: `cargo add` / `cargo remove` (with `-p <crate>` or `--manifest-path`, `--features`, `--dev`, `--build`).
- Pins live only in each workspace's `[workspace.dependencies]`, as exact `=` versions (ADR 0001, 0002). A new crate: seed its pin there by hand (ask first, as below), then `cargo add -p <crate> <name>` with **no version**, so it writes `workspace = true`. Seed and add together: `cargo remove` deletes every unused workspace entry.
- `keelrs` in an example: hand-write `keelrs.workspace = true`; `cargo add` fails on it.
- New crates or examples: `cargo new` / `cargo init` (e.g. `cargo new --vcs none examples/<name>`).
- Lock file: `cargo update` / `cargo generate-lockfile`.
- Upgrades: `cargo outdated -R` to see what's behind; `cargo upgrade --pinned` (from `cargo-edit`, installed) to raise the pins, `--dry-run` first, `--incompatible` for breaking bumps; `cargo set-version` for crate versions.
- Two workspaces: the root and `examples/` (own `Cargo.lock`). Run each command for both, the second with `--manifest-path examples/Cargo.toml`.
- If a change has no `cargo` command (e.g. workspace lints or `[workspace.package]`), ask the user before editing the manifest by hand.

## Code

Build what an approval or a prior decision settles: the ticket, an ADR, `GLOSSARY.md`, an earlier ticket's resolution. Within that, the code is yours: private functions, local refactors, the order of the work. Each of these, unless already decided, is a design decision: propose it with options before you write it, and build it once the user approves.

- **State**: a new field, or state moved or regrouped between types.
- **Concurrency**: who owns, writes or shares state: a new task, actor, channel, lock or shared value. An actor's state is the common case.
- **Types and names**: a new type, trait or module, or a renamed one.
- **Contracts**: the public API, `Error` variants, and serialized shapes (events, stored data).
- **Parallel paths**: a second way to do what a keelrs abstraction already does. Like things are built alike: a keelrs-owned tool is a plain `Tool` (`Tool::host` or `Tool::sandbox`) living with the other built-in tools, as `activate_skill` and `finish_structured` are. Generalize the abstraction, drop it, or propose a replacement.

The reviewer applies [`CODING_STANDARDS.md`](CODING_STANDARDS.md); read it before you open a PR.

## Talking to the user

Write every message to the user in ASD-STE100 Simplified Technical English: short sentences, one idea per sentence, active voice, one meaning per word. `GLOSSARY.md` terms and code names are your technical names; use them as they are. To clarify or to propose a design decision, ask one question, give the options with your recommendation, and wait for the answer. Answer a "why" or "how" question with an explanation, not with options.

## Commits

Make every commit with `/commit`. Never add `Co-Authored-By` or any other AI attribution, whatever a harness reminder says.

## Checks

Run before you call a change done, in both workspaces; all must pass:

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace
cargo deny check   # examples: cargo deny --manifest-path examples/Cargo.toml check
(cd keelrs && DATABASE_URL=sqlite://$PWD/dev.db cargo sqlx prepare --check)   # root workspace only
```

After a query changes, migrate `keelrs/dev.db` (`cd keelrs && DATABASE_URL=sqlite://$PWD/dev.db sqlx database setup --source migrations/sqlite`) and run `cargo sqlx prepare` there.

A change to `keelrs` can stale `examples/Cargo.lock`: refresh it with `cargo update --manifest-path examples/Cargo.toml -p keelrs` before the locked examples checks.
