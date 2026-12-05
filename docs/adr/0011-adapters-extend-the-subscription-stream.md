# Adapters extend the subscription stream

keelrs gives one way to watch an agent instance: `AgentInstance::subscribe`, which returns a `Subscription` that implements `Stream<Item = Result<StoredEvent>>`. The item became a `Result` in review (2026-12-05): an `Err` only when a catch-up fails, as the last item. That stream is the seam. Every adapter (tracing, SSE, AG-UI, an Axum module) is built on it with standard Rust tools (`StreamExt`, `TryStreamExt`, `scan` for stateful translation), as an extension trait with a blanket impl. keelrs adds no protocol-specific methods to `AgentInstance` or `Subscription`. Core ships a few adapters as defaults, as it ships the in-memory and SQLite stores and the local sandbox ([ADR 0009](0009-core-ships-memory-and-sqlite-stores.md)); the ticket that builds each one decides which. Every other adapter comes as an opt-in crate on the same seam. Adapters outside keelrs read typed events through the public event catalog ([Public event catalog: typed events for adapters](https://github.com/fpaschos/keelrs/issues/123)), so a change to an event's shape breaks their build, not their runtime. Decided on [Event bus: live events after commit](https://github.com/fpaschos/keelrs/issues/92).

## Considered Options

- **Protocol methods on `AgentInstance`** (`ag_ui()`, `sse()`): each protocol grows the core API and its dependencies.
- **Callbacks** (`observe(fn)`, Flue's in-process form): a callback runs on the writer's side, and a stream cannot be built from one without a channel and a buffer size; a callback is one `tokio::spawn` over the stream.
- **`impl Stream` or `BoxStream` as the return type**: `impl Stream` makes callers `pin!` and cannot be named in a struct; both make every caller import `StreamExt`. A named `Unpin` type with its own `next()` and a `Stream` impl serves the plain loop and the combinators alike (tonic's `Streaming`, keelrs's `sandbox::Execution`).
- **Adapters that read the JSON `event` by hand**: a shape change breaks them at run time.

## Consequences

- The core API stays one `subscribe`; a new protocol needs no keelrs change.
- Users find opt-in adapters by crate, not by method.
- Adapters outside keelrs wait for the public event catalog; until then, example code reads the JSON and says so.
