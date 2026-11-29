# Core ships the in-memory and SQLite stores

`keelrs` core ships two `StoreBackend`s: the in-memory store and SQLite, each a constructor on `Store` (`Store::in_memory()`, `Store::sqlite(path)`), as core ships only the local sandbox. Every other database comes as an opt-in crate that hands its backend to `Store::new`, or later as a second core constructor. SQLite is always compiled. It usually serves one runtime, which hosts many agents and flows; several runtimes on one machine work, with one writer at a time; replicas on several machines use Postgres. Its queries are checked at run time: the store's tests run each one against a real database in `cargo test`, so no build needs a database, a `DATABASE_URL` or committed query data. Decided on [Storage: the sqlx event store](https://github.com/fpaschos/keelrs/issues/91).

## Considered Options

- **`Store::connect(url)`, the backend chosen by the URL's scheme**: core cannot dispatch a scheme to a crate outside it without a registry, so the scheme would choose nothing.
- **A constructor from an existing sqlx pool**: puts sqlx's types in keelrs's public API, so every sqlx major release breaks keelrs.
- **Compile-time-checked queries (`query!` with committed `.sqlx` data)**: each store has a handful of queries that the contract tests already run; the check costs a development database, a `sqlx-cli` that matches the library, a prepare step per query change and IDE setup, and for Postgres a server at prepare time.
- **SQLite and Postgres both in core, behind features**: Postgres needs a server in CI or skipped tests, and serves only replicas.

## Consequences

- An app with replicas waits for a Postgres store.
- Every build compiles the bundled SQLite.
- A SQL error shows in `cargo test`, not in `cargo build`; a query path that no test runs is unchecked.
- The SQL protocol (one conditional statement per lease operation, one transaction per append, the database's clock) is written so a Postgres backend reuses it.
