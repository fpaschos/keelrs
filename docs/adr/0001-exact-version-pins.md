# Exact `=` version pins

Every dependency in both workspaces is pinned with an exact `=` requirement, including in the `keelrs` library, where caret ranges are the norm. The pin is a reviewed choice: a version changes only when someone runs `cargo upgrade --pinned` and reads the result, never as a side effect of `cargo update` or a fresh lock. The cost falls on downstream users, who can't unify a pinned crate with a different version of it, so the library's pins are revisited before keelrs is first published.

A pin guards only the direct dependencies, and only from the day it is raised. So every new version, direct or transitive, also waits out a 14-day cooldown: `.cargo/config.toml` sets Cargo's `registry.global-min-publish-age` (stable since Rust 1.100), and the resolver takes no version published more recently, unless it is already in `Cargo.lock`. Most bad releases on crates.io are found and yanked within days; `cargo deny` fails a yanked version still in a lock.

## Consequences

- `cargo update` leaves pinned crates alone but still moves their transitive dependencies; `Cargo.lock` stays the real lock and is committed.
- `cargo upgrade` skips pins unless given `--pinned`.
- `cargo upgrade --pinned` ignores the cooldown and writes a too-new pin; the next resolve then fails, naming the version's age. Lower the pin to the version it suggests.
- An urgent fix overrides the cooldown for one update: `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p <crate> --precise <version>`. There is no lasting exception for one crate.
