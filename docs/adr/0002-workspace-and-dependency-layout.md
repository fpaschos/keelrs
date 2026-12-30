# Two workspaces, one dependency table each

The repo has two Cargo workspaces, as axum does: the root (the `keelrs` library and `keelrsd`, the daemon that serves it over ACP) and `examples/` (its own `Cargo.lock`). Examples can pull in heavy runtime crates (such as `tokio` with `full`) without them entering the root's lock, its `cargo deny` graph, or the library's build. Each workspace keeps every version in a `[workspace.dependencies]` table and its crates use `workspace = true`, so a pin has one home per workspace; `cargo deny`'s `[bans.workspace-dependencies]` fails on a duplicate or unused entry.

`keelrsd` joined the root on 2026-12-30. It is a product, not an example, so it is checked and locked with the library. Its dependencies are in the root's lock and `cargo deny` graph, but not in `keelrs`'s own: a user of the library builds none of them. It is private (`publish = false`).

## Consequences

- `cargo add` can't write to `[workspace.dependencies]`: a new pin is seeded by hand, then `cargo add -p <crate> <name>` (no version) inherits it. `cargo remove` deletes every unused entry, so seed and add together.
- `cargo add` can't add the `keelrs` path dependency to an example (it resolves `keelrs`'s `*.workspace` keys against the examples workspace); `keelrs.workspace = true` is written by hand, in `keelrsd` too.
- Every command runs twice, the second time with `--manifest-path examples/Cargo.toml`.
