# AGENTS.md

## Setup

Once per clone: `git config core.hooksPath .githooks`. Git then runs `scripts/checks.sh --if-changed` before each commit, and refuses the commit when it fails. It runs no tests: `scripts/checks.sh` does, and must pass before a merge or a push to `main`.

## Success metrics

Judge every API-shaping change on two metrics, before and after, and report both:

- **Example readability**: `examples/` is what an end user reads first. Count each example's **boilerplate**: lines every user's program would repeat (adapters, wrappers, wiring), which belong in the API.
- **Lean code**: count the code lines (`tokei keelrs/src` and `tokei examples`, the Code column) and the **public surface**: `pub` items in `keelrs` plus the `keelrs` names an example must use.

When they conflict, examples win: move boilerplate into `keelrs` as long as its public surface grows less than the boilerplate shrinks.

## Cargo

Change manifests and dependencies only through `cargo`, never by hand-editing `Cargo.toml` or `Cargo.lock`.

- Dependencies: `cargo add` / `cargo remove` (with `-p <crate>` or `--manifest-path`, `--features`, `--dev`, `--build`).
- Pins live only in each workspace's `[workspace.dependencies]`, as exact `=` versions (ADR 0001, 0002). A new crate: seed its pin there by hand, then `cargo add -p <crate> <name>` with **no version**, so it writes `workspace = true`. Seed and add together: `cargo remove` deletes every unused workspace entry.
- `keelrs` in an example or in `keelrsd`: hand-write `keelrs.workspace = true`; `cargo add` fails on it.
- New crates or examples: `cargo new` / `cargo init` (e.g. `cargo new --vcs none examples/<name>`).
- Lock file: `cargo update` / `cargo generate-lockfile`.
- Upgrades: `cargo upgrade --pinned --incompatible allow --dry-run` (from `cargo-edit`, installed) to see what's behind (`cargo outdated` reports an `=` pin as current); drop `--dry-run` to raise the pins; `cargo set-version` for crate versions. A version younger than the 14-day cooldown (ADR 0001) fails the next resolve: lower its pin to the version the error suggests.
- Two workspaces: the root and `examples/` (own `Cargo.lock`). Run each command for both, the second with `--manifest-path examples/Cargo.toml`.

## Code

Build what an approval or a prior decision settles: the ticket, an ADR, `GLOSSARY.md`, an earlier ticket's resolution. Within that, the code is yours: private functions, local refactors, the order of the work. Each of these, unless already decided, is a design decision: propose it with options before you write it, and build it once the user approves. Before the first edit, ask about every decision the ticket leaves open, and wait for the answers.

- **State**: a new field, or state moved or regrouped between types.
- **Concurrency**: who owns, writes or shares state: a new task, actor, channel, lock or shared value. An actor's state is the common case.
- **Types and names**: a new type, trait or module, or a renamed one.
- **Contracts**: the public API, `Error` variants, and serialized shapes (events, stored data). A changed doc comment on a `pub` item is a contract change.
- **Parallel paths**: a second way to do what a keelrs abstraction already does. Like things are built alike: a keelrs-owned tool is a plain `Tool` (`Tool::host` or `Tool::sandbox`) living with the other built-in tools, as `activate_skill` and `finish_structured` are. Generalize the abstraction, drop it, or propose a replacement.

[`CODING_STANDARDS.md`](CODING_STANDARDS.md) is the coding standard of this repo: follow it in every change and every review.

## References

Read-only clones next to this repo: `git clone https://github.com/<repo>.git ../<name>`.

| Clone | Licence | How we use it |
|---|---|---|
| `rig` ([`0xPlaygrounds/rig`](https://github.com/0xPlaygrounds/rig)) | MIT | The base of keelrs. Read a signature at the tag of our pin (`git -C ../rig show v<version>:<path>`), not on its main branch. |
| `flue` ([`withastro/flue`](https://github.com/withastro/flue)) | Apache-2.0 | The TypeScript harness whose API keelrs follows: agents, instructions, skills, events. |
| `Archon` ([`coleam00/Archon`](https://github.com/coleam00/Archon)) | MIT | YAML workflows from issue to merged pull request: ideas for flows. |
| `pi-mono` ([`earendil-works/pi`](https://github.com/earendil-works/pi)) | MIT | The agent loop under Flue: the model for turns and tool calls. |
