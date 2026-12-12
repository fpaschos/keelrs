# Adapters extend the subscription stream

keelrs gives one way to watch an agent instance: `AgentInstance::subscribe`, which returns a `Subscription` that implements `Stream<Item = Result<StoredEvent>>`. The item became a `Result` in review (2026-12-05): an `Err` only when a catch-up fails, as the last item. That stream is the seam. Every adapter (tracing, SSE, AG-UI, an Axum module) is built on it with standard Rust tools (`StreamExt`, `TryStreamExt`, `scan` for stateful translation), as an extension trait with a blanket impl. keelrs adds no protocol-specific methods to `AgentInstance` or `Subscription`. Core ships a few adapters as defaults, as it ships the in-memory and SQLite stores and the local sandbox ([ADR 0009](0009-core-ships-memory-and-sqlite-stores.md)); the ticket that builds each one decides which. Every other adapter comes as an opt-in crate on the same seam. Each `StoredEvent` carries its event typed (`event: Event`, from the public `keelrs::event`), so a change to an event's shape breaks an adapter's build, not its runtime; the stored JSON does not change. Decided on [Event bus: live events after commit](https://github.com/fpaschos/keelrs/issues/92); the typed event was added on [Tracing via the bus: logs a run in the examples](https://github.com/fpaschos/keelrs/issues/93) (2026-12-08), which also ships the first default adapter, `keelrs::trace`.

## Considered Options

- **Protocol methods on `AgentInstance`** (`ag_ui()`, `sse()`): each protocol grows the core API and its dependencies.
- **Callbacks** (`observe(fn)`, Flue's in-process form): a callback runs on the writer's side, and a stream cannot be built from one without a channel and a buffer size; a callback is one `tokio::spawn` over the stream.
- **`impl Stream` or `BoxStream` as the return type**: `impl Stream` makes callers `pin!` and cannot be named in a struct; a `BoxStream` exposes a `futures` alias as the type. A named `Unpin` type with a `Stream` impl can be stored in a field and needs no `pin!`. Every caller imports `StreamExt` for any of them: the named type once had its own `next()` to avoid that, dropped by [ADR 0012](0012-consume-items-as-a-stream.md), since a `Stream` is the one way to consume it.
- **Adapters that read the JSON `event` by hand**: a shape change breaks them at run time.

## Consequences

- The core API stays one `subscribe`; a new protocol needs no keelrs change.
- Users find opt-in adapters by crate, not by method.
- Every adapter, inside keelrs or outside, matches on `Event`; none reads the JSON.
