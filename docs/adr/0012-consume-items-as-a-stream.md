# Consume items as a stream

A keelrs type that gives out items over time implements `futures::Stream` and has no method of its own to consume it: `Subscription` (`Item = Result<StoredEvent>`) and `sandbox::Execution` (`Item = Chunk`). A caller consumes it with `StreamExt` or `TryStreamExt`; `futures` is a well-known dependency, and keelrs already exposes it through `impl Stream` and `BoxFuture`. Every consumer is an adapter on the stream, never on the concrete type: a function over `impl Stream<Item = …>` (`pin!`, then `while let Some(item) = items.next().await`), so the same consumer takes a filtered or a merged stream, or a test's `stream::iter`. An adapter that keelrs or an adapter crate ships wraps that function in an extension trait with a blanket impl; `keelrs::trace::TraceExt` is the first, and the model for the next ones ([ADR 0011](0011-adapters-extend-the-subscription-stream.md)). A consumer inside an application, such as the example's `console::follow`, is only the function. Before writing stream code, use the existing combinators and libraries (`futures`, `tokio-stream`): `select` to merge, `filter`, `take_while`, `buffer_unordered` to limit, `try_next` to pass an error on. That keeps the code clean and the same everywhere. Decided in review on [Implement tracing via the bus](https://github.com/fpaschos/keelrs/issues/134) (2026-12-12, Q17 and Q18), which supersedes the "named `Unpin` type with its own `next()`" option of ADR 0011.

## Considered Options

- **An inherent `next()` beside the `Stream` impl** (ADR 0011's earlier choice; tonic's `Streaming`): callers need no `StreamExt` import, but there are two ways to consume, and consumers written on the concrete type cannot take a filtered, merged or test stream.
- **A private inherent `next()`**: nothing in keelrs would call it.
- **`pub use futures::StreamExt` from keelrs**: hides a well-known dependency behind a keelrs name.
- **A channel-like `recv()` with no `Stream` impl** (tokio's `broadcast::Receiver`): tokio avoids `futures` in its API; keelrs already depends on it, and every combinator would need a wrapper.

## Consequences

- One way to consume: the compiler stops a consumer from depending on a method only one type has.
- A program that consumes by hand imports `futures::StreamExt` and depends on `futures`; a generic consumer adds a `pin!`.
- New features are combinators or adapters, not methods: `Subscription` and `Execution` keep no public method of their own besides `Execution`'s constructor `new`, for backends, and its `kill`, `wait` and `run`, which act on the command, not its output.
