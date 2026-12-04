# Research: tracing via the bus

Date: 2026-12-05. Input for [Tracing via the bus: logs a run in the examples](https://github.com/fpaschos/keelrs/issues/93) (beads `klr-93`).

Sources and versions:

| Source | Version |
| --- | --- |
| keelrs bus | branch `worktree-event-bus-124`, commit `86fa41fef7e42806b05cc6331f280ee810edf68a` (PR #128, not merged). `main` is `bf69a2103734fc1d211bc805282ac0d700754196`. |
| Flue | `withastro/flue` commit `129c6796fca8ea9b64fcfc86211b0dff5cfe05df` (2026-11-18), packages at 2.3.1 |
| `tracing` | 0.1.44 (`tracing-core` 0.1.36), pinned in `examples/Cargo.toml:18` |
| `tracing-subscriber` | 0.3.23, default features, pinned in `examples/Cargo.toml:19` |
| `tracing-opentelemetry` | 0.34.0 (latest on crates.io; not a keelrs dependency), on `opentelemetry` 0.33.0 |
| OTel GenAI conventions | `open-telemetry/semantic-conventions-genai` tag `v0.1.0` (commit `d0e74ba6`, 2026-11-21), status Development. The pages on opentelemetry.io now only point to this repo. |
| Rig | `rig-core` / `rig-agent` 0.47.1, the pin in `Cargo.toml:23-25` on `main` and on the bus branch (not 0.46.0-rc.1) |

Paths without a repo prefix are in the keelrs bus worktree. Flue paths start with `flue/`. Semconv paths start with `semconv/`.

## Summary

1. **Flue's tracer reads a live stream, not the durable one.** `@flue/opentelemetry` subscribes to `observe()`: global, in-process, live-only, no replay (`flue/packages/runtime/src/runtime/events.ts:19-52`). It opens each span on a live *start* event (`operation_start`, `turn_request`, `tool_start`) and ends it on the end event (`flue/packages/opentelemetry/src/index.ts:109-330`). keelrs's bus has stored events only, so it has no start events. The CLI's console view is the only Flue consumer of the durable stream.
2. **`tracing` cannot give a span a past start or end time.** No `tracing` 0.1.44 API takes a timestamp. `tracing-opentelemetry` 0.34.0 stamps `now()` when a span opens and when it closes (`layer.rs:1148`, `layer.rs:1249`). So a span built from a stored event lasts as long as the adapter keeps it open, not `elapsed_ms`. Exact past times need the OTel SDK directly (as Flue does with `startTime`), which is #36's question.
3. **Live spans are possible from the previous commit.** A model call starts after the commit before it (`dispatched`, `user_message` or `tool_results_committed`) and ends with its `assistant_message`. A tool call starts after the `assistant_message` that holds its `tool_call` part and ends with the `tool_result` that has the same `call` id. An adapter that opens spans at those points gets wall-clock spans that are close to the real ones while it follows live. In catch-up the spans are wrong, so the adapter needs a rule for recorded events.
4. **The bus has no runtime-wide stream, and `subscribe` has side effects.** `subscribe` starts the actor and takes the lease (`keelrs/src/agent/instance/subscription.rs:44-48`). A subscription ends with the incarnation (`subscription.rs:74-79`). A logger for every instance must find each instance, subscribe again after each incarnation, and must not start instances only to log them. Flue's answer is one global in-process callback (`observe`), which ADR 0011 rejected as the core seam.
5. **Actor lifecycle is not on the bus.** Start, start failure, lease loss, store failure and stop happen in `keelrs/src/actors/mod.rs:331-354` and `keelrs/src/agent/instance/actor.rs:90-230`, and no event records them. Flue puts its equivalents (`submission_queued`, `submission_recovery`, `log`) on the live `observe()` stream, not in the durable record (`flue/packages/runtime/src/types.ts:1300-1330`).
6. **Rig already emits a live `chat` span for each model call.** `rig-core` 0.47.1 opens an `info` span named `chat`, target `rig::completions`, with `gen_ai.*` fields, around each completion (`rig-core/src/operation/completion.rs:62`, `src/telemetry/mod.rs:31-80`). keelrs calls the model through that path (`keelrs/src/agent/rig/run.rs:387-411`). A keelrs `chat` span would double it for a subscriber that enables `rig`. Rig's `invoke_agent` and `execute_tool` spans come only from `AgentRunner`, which keelrs does not use (ADR 0004).
7. **The example's `--logs` path ignores `RUST_LOG`.** `tracing_subscriber::fmt().init()` without the `env-filter` feature filters at a fixed `INFO` (`tracing-subscriber/src/fmt/mod.rs:349`, `:470`). Only the free function `tracing_subscriber::fmt::init()` reads `RUST_LOG`, through `Targets` (`fmt/mod.rs:1215-1236`). The ticket's acceptance line (`RUST_LOG=keelrs=info`) needs one of these.
8. **Names, not timings, are the OTel contract.** Semconv v0.1.0: `invoke_agent {gen_ai.agent.name}` (INTERNAL), `chat {gen_ai.request.model}` (CLIENT), `execute_tool {gen_ai.tool.name}` (INTERNAL). Tool spans are children of `invoke_agent`, siblings of `chat`. Content attributes are Opt-In. `tracing` span names are `&'static str`, so a dynamic name needs the `otel.name` field.
9. **Flue's console view waits for settlement before exit.** `flue run` awaits the observation to the settlement and then calls `presenter.flush()` (`flue/packages/cli/src/commands/run.ts:160-163`). keelrs's example prints from detached tasks, so `main`'s lines and the printers' lines interleave, and the last lines can be lost at exit.
10. **Flue's receipt carries an offset; keelrs's does not.** Flue's attached receipt holds `offset` (`flue/packages/runtime/src/runtime/agent-submissions.ts:140-148`), and the CLI observes from it (`flue/packages/cli/src/lib/run-bootstrap.ts:341-373`). keelrs's `Receipt` holds only `dispatch_id` (`keelrs/src/agent/instance/mod.rs:263-266`).

## Flue

### Two surfaces

Flue has two event surfaces (`flue/apps/docs/src/content/docs/guide/observability.md:9-16`):

- The **conversation stream**: durable, per conversation, read over HTTP or from the store. `flue run` tails it.
- The **runtime event stream**: live, in process, every agent. `observe()` reads it. "Telemetry, metering, and error reporting belong on the runtime stream" (line 16).

### `observe()`: the runtime-wide view

- `observe(subscriber)` adds a callback to one module-level `Set` (`flue/packages/runtime/src/runtime/events.ts:19`, `:47-52`). One registration sees every agent in the process (observability.md:35, :43).
- Delivery is synchronous on the emit path. A throwing subscriber is logged and skipped. Async work is not awaited, but in-flight deliveries are kept for a drain at invocation end (`events.ts:61-94`).
- It is live-only: "no durable replay and no cross-process aggregation" (observability.md:43). On Cloudflare each Durable Object isolate has its own subscribers.
- Each event carries `v: 3`, a per-context `eventIndex`, a `timestamp`, and the ids that apply: `agentName`, `conversationId`, `instanceId`, `submissionId`, `operationId`, `turnId`, `taskId` (observability.md:47).
- Families: `agent_start`/`agent_end`, `submission_settled`, `operation_start`/`operation`, `turn_start`/`turn_request`/`turn`, `tool_start`/`tool`, `task_start`/`task`, `compaction_start`/`compaction`, `log` (observability.md:49-59). Start and end are separate events.
- Live-only extras: normalized tool arguments, results and `errorInfo` with the stack are never persisted. `turn_request` (the full request) is never persisted or served (observability.md:63-66).
- Runtime-level events go through a context-free emitter that "must never throw": `submission_queued`, `submission_recovery` and the recovered `submission_settled` (`events.ts:106-159`, `types.ts:1306-1330`). `log` events carry `info | warn | error` (`types.ts:1300-1304`).

### The OpenTelemetry adapter

- `@flue/opentelemetry` pairs an observer with an execution interceptor: `instrument(createOpenTelemetryInstrumentation())` (observability.md:166-173; `flue/packages/opentelemetry/src/index.ts:88-89`, `:583-584`). The interceptor makes spans active around live agent, model, tool and task work (`flue/apps/docs/src/content/docs/ecosystem/tooling/opentelemetry.md:78`). It does not configure an SDK or exporter (opentelemetry.md:10).
- Spans and their sources (`index.ts:124-330`):
  - `operation_start` (prompt or skill) → `invoke_agent <agent>`, INTERNAL, with `gen_ai.operation.name`, `gen_ai.agent.name`, `gen_ai.conversation.id`.
  - `turn_request` → `chat <requested-model>`, CLIENT, with provider, model, request settings and opt-out content.
  - `tool_start` → `execute_tool <name>`, INTERNAL, with `gen_ai.tool.name`, `gen_ai.tool.call.id`, `gen_ai.tool.type = function`.
  - The end events (`turn`, `tool`, `operation`) set the response attributes and usage, then `span.end(time)`.
- Each span takes `startTime = new Date(event.timestamp)` (`index.ts:597-618`) and ends at the end event's time (`index.ts:806`). The timestamps come from the live events, so the spans have real durations.
- Parents come from maps keyed by `operationId` and `taskId` (`index.ts:102-106`, `:639-648`). Tool spans are siblings of `chat` under the agent span (opentelemetry.md:43).
- Flue ids go under `flue.*` attributes: `flue.instance.id`, `flue.submission.id`, `flue.turn.id`, `flue.event.index` (`index.ts:658-673`). `gen_ai.conversation.id` "is not a submission, dispatch, operation, trace" id (opentelemetry.md:45).
- Recovery emits no span: "Stored stream chunks create no chat spans or usage observations" (opentelemetry.md:80; `index.ts:111-122`).
- Content is on by default. The `instrument(...)` call is the consent, "a deliberate deviation" from the convention (opentelemetry.md:49). Two controls: `content: false` and `content: { transform }`. A 56 KiB content budget per span (opentelemetry.md:66).
- The vocabulary is pinned to semconv commit `4c8addb5…` with revision stamps (`flue/packages/runtime/src/telemetry/semconv.ts:19-30`). It uses `gen_ai.usage.cache_creation.input_tokens` (`flue/packages/opentelemetry/src/semconv.ts:31`). Semconv v0.1.0 names this `gen_ai.usage.cache_write.input_tokens` (`semconv/docs/gen-ai/client-inference.md:107`).

### The CLI: durable stream to console

- `flue run` admits the message and gets a receipt with `submissionId` and `offset` (`flue/packages/cli/src/lib/run-bootstrap.ts:345-349`; receipt type `flue/packages/runtime/src/runtime/agent-submissions.ts:140-148`).
- It observes the conversation stream from that offset until the submission settles (`run-bootstrap.ts:366-372`). The loop reads, waits for new data, projects the batch, and calls `onEvent` for each chunk (`flue/packages/runtime/src/runtime/conversation-observer.ts:169-208`). A start at the head reuses a shared fold, an older offset replays the prefix (`conversation-observer.ts:178-185`).
- The presenter is a stateful object with an injected `write(line)`, plus `present` and `flush` (`flue/packages/cli/src/lib/line-event-presenter.ts:3-13`). The command writes to stderr, awaits the run, then flushes (`flue/packages/cli/src/commands/run.ts:117-130`, `:160-163`). Output order at exit is safe because the caller awaits the observation.
- No debug or log environment variable exists in the packages (no `process.env.*DEBUG|LOG|TRACE` in `packages/**/*.ts`).

## keelrs's bus as built

### What a subscriber gets

- `AgentInstance::subscribe(Offset) -> Result<Subscription>` (`keelrs/src/agent/instance/subscription.rs:48`). `Offset::{Earliest, Latest, After(Seq)}` (`:26-33`). `Subscription` is a named `Unpin` `Stream<Item = StoredEvent>` with its own `next()` (`:77-94`).
- The actor answers `Subscribe` in one step with the recorded chunks, a broadcast receiver and the head (`keelrs/src/agent/instance/actor.rs:185-194`). Each append publishes one chunk after the store commit (`actor.rs:354-366`).
- Lag: the channel holds 256 chunks (`subscription.rs:22`). On `Lagged` the subscription subscribes again from `After(last)` by itself. If the actor stopped meanwhile, this starts a new incarnation, "a known race" (`subscription.rs:135-142`).
- The stream ends (`None`) when the incarnation ends (`subscription.rs:143`).
- `subscribe` starts the actor and takes the lease. It fails with `StoreError::Held` where another runtime holds it (`subscription.rs:44-47`).

### What each event carries for spans

`StoredEvent` (`keelrs/src/store/mod.rs:111-129`): `id`, `agent`, `instance`, `seq`, `dispatch: Option<DispatchId>`, `at` (ms since the epoch), `kind`, `event` (JSON).

- `at` is one value for a whole append (`store/mod.rs:309`), taken from the writer's clock before the backend write. It is the commit time of the chunk, not the time of each event.
- The catalog is `pub(crate)` (`keelrs/src/event.rs:24`). Inside keelrs an adapter can read `Event::of(stored)` (`event.rs:372-378`). Outside it reads JSON until [Public event catalog](https://github.com/fpaschos/keelrs/issues/123) (ADR 0011, line 3).

| Event | Span data | Source |
| --- | --- | --- |
| `created` | instance data; no dispatch | `event.rs:26` |
| `dispatched` | `text`, `structured`; start of a dispatch | `event.rs:28-33`, committed in `actor.rs:243-257` |
| `user_message` | the prompt or a re-ask | `event.rs:36` |
| `assistant_message` | `content` parts (`text`, `reasoning`, `tool_call` with `id`, `name`, `arguments`), `origin` (`api`, `provider`, `model`, `response_model`, `response_id`), `stop`, `usage` (`input`, `output`, `cached_input`, `cache_creation_input`, `reasoning`, `cost`), `elapsed_ms` | `event.rs:100-257` |
| `tool_result` | `call` (the call id), `name`, `content`, `is_error`, `elapsed_ms`, `failure` | `event.rs:335-349` |
| `tool_results_committed` | end of one answer's batch of calls | `event.rs:42` |
| `settled` | `outcome`: `replied`, `failed { reason }` or `aborted` | `event.rs:47-61` |

When each event commits (`keelrs/src/agent/rig/run.rs:120-230`):

- A model answer is persisted right after the call, unless it is the last one (`run.rs:146-162`). `elapsed_ms` measures only the provider call (`run.rs:258-260`), not the turn setup before it.
- One answer's tool calls run at the same time (`FuturesUnordered`). Each `tool_result` commits when it finishes, in finish order, not call order (`run.rs:163-199`). Tools start only after the guarded write of the answer (`actor.rs:168-171`). `elapsed_ms` measures the tool run (`keelrs/src/agent/rig/call.rs:53-60`).
- The last batch result commits with `tool_results_committed` (`run.rs:182-185`).
- The final answer, or the last result of a structured dispatch, commits in one chunk with `settled` (`run.rs:187-196`, `:201-208`; `actor.rs:322-334`).
- Abort and recovery add an `aborted` `tool_result` for each unanswered call, then `settled` (`actor.rs:322-350`, `:281-288`).

What follows for a tracing adapter:

- **Ids.** `instance`, `agent`, `seq` and `dispatch` are on every event. Model calls and tool calls have no id of their own. A tool call has the provider's `call` id.
- **Starts.** No event marks a start, except `dispatched` for the dispatch (decided on #92: stored events only). A model call's start is the previous commit; a tool's start is the commit of its `assistant_message`.
- **Pairing.** A `tool_result` names its call by `call` id only. The adapter must keep the open `tool_call` parts of the last answer to pair them. The [#124 map note](https://github.com/fpaschos/keelrs/issues/124) records this gap.
- **Durations.** `elapsed_ms` for model and tool calls. The dispatch has no stored duration: `settled.at - dispatched.at` gives it.

### What is not on the bus

The actor's own happenings go nowhere today. keelrs has no `tracing` or `log` dependency and no `println!` (`keelrs/Cargo.toml`, grep of `keelrs/src`).

| Happening | Where | What the caller sees today |
| --- | --- | --- |
| actor started, lease taken, stream recovered | `actor.rs:90-109` | nothing |
| start failed (for example `Held`) | `actors/mod.rs:334-339`, `actor.rs:216-230` | the first command's error |
| lease renewal failed, lease lost (`Fenced`) | `actor.rs:195-198`, `:170` | parked reads get the cause (`actor.rs:205-212`) |
| store append failed | `actor.rs:354-362` | `InstanceUnavailable` on the caller |
| incarnation stopped, lease released | `actors/mod.rs:350-354`, `actor.rs:205-212` | the subscription ends with `None` |
| recovery settled an unsettled dispatch as aborted | `actor.rs:281-288` | the `tool_result` and `settled` events (stored) |

### The runtime and its instances

- `Runtime::instance_with` returns a handle and "takes no lease and starts nothing" (`keelrs/src/runtime.rs:66-96`).
- The runtime keeps every instance's actor in `Entities`, a `HashMap` by key (`keelrs/src/actors/entity.rs:14-39`). The map is private. No public API lists instances or tells when one starts.

### The example

- `examples/build-review-loop/src/main.rs:171-190`: with `--logs` it calls `tracing_subscriber::fmt().init()`. It subscribes `Offset::Latest` to two instances and spawns one detached task each. Each event becomes one flat `tracing::info!(instance, seq, kind, "event")` or one `console::show` call.
- `console.rs` reads the JSON by hand and prints with `println!` (`console.rs:26-65`). It shows tool name and arguments, `✓`/`✗` and `elapsed_ms`, and the outcome. It does not pair results with calls.
- `main` prints its own lines with `println!` (`main.rs:153`, `:194-217`). The printer tasks are not joined, so the order of lines is not fixed, and lines can be lost when `main` returns (#124 map note).

## `tracing` crate facts

All from the pinned sources in `~/.cargo/registry`.

- **No past timestamps.** No span API in `tracing` 0.1.44 takes a time (`tracing/src/span.rs`). Times belong to the subscriber.
- **Static names.** `Metadata::name` is `&'static str` (`tracing-core/src/metadata.rs:59`, `:252-253`). A name such as `invoke_agent planner` cannot be a `tracing` span name. `tracing-opentelemetry` reads an `otel.name` field to rename the exported span, and `otel.kind`, `otel.status_code`, `otel.status_description` (docs.rs `tracing-opentelemetry` 0.34.0, crate docs).
- **Fields are fixed at creation.** `Span::record` sets only fields declared at creation, for example with `field::Empty`; other names are dropped silently (`tracing/src/span.rs:1156-1197`). Usage known only at the end must be declared `Empty` when the span opens.
- **Explicit parents.** `span!(parent: …, …)` and `Span::child_of` set the parent without entering it (`tracing/src/macros.rs:21-91`, `span.rs:485`). `Span::new_root` makes a root (`span.rs:461`). `follows_from` links a span to an earlier one that did not cause it (`span.rs:1310`). An adapter task can build a tree without entering spans.
- **Events in a span.** `info!(parent: &span, …)` attaches an event to a span. `fmt` prints the span chain with its fields before each event.
- **`fmt` span timings are live.** With `FmtSpan::CLOSE`, `fmt` adds a close event with `time.busy` and `time.idle`, measured with `Instant` around enter and exit (`tracing-subscriber/src/fmt/fmt_layer.rs:938-1000`, `:1277-1290`). A span that the adapter never enters shows `busy ≈ 0` and `idle` equal to its open time. To show `elapsed_ms`, record it as a field.
- **Filtering.** `tracing-subscriber` 0.3.23 default features: `smallvec`, `fmt`, `ansi`, `tracing-log`, `std`; no `env-filter` (`Cargo.toml:64-70`). The builder `fmt().init()` uses `LevelFilter::INFO` and ignores `RUST_LOG` (`fmt/mod.rs:349`, `:470`, `:518`). The free function `fmt::init()` reads `RUST_LOG` as `Targets` without `env-filter` (`fmt/mod.rs:1215-1236`, `:1262`). `with_env_filter` needs `env-filter` (`fmt/mod.rs:955-957`).
- **`tracing-opentelemetry` 0.34.0 times.** The layer starts the OTel span `with_start_time(now())` in `on_new_span` (`src/layer.rs:1144-1148`) and sets `end_time = now()` on close (`src/layer.rs:1249`). `OpenTelemetrySpanExt` has `set_parent`, `add_link`, `add_link_with_attributes`, `context`, `set_attribute`, `set_status`, `add_event`, `add_event_with_timestamp` (`src/span_ext.rs:60-220`). It has no way to set a span's start or end time. Through this layer, a span built after the fact has the wrong times. The OTel SDK's own `SpanBuilder` takes a start time and `end_with_timestamp` takes an end time (used by the layer itself, `layer.rs:1536-1549`).
- **Rig's spans (0.47.1).**
  - `rig-core` opens `chat` (or `generate_content`) at `info`, target `rig::completions`, with `gen_ai.operation.name`, `gen_ai.provider.name`, `gen_ai.request.model`, usage fields (`gen_ai.usage.cache_creation.input_tokens`, `gen_ai.usage.reasoning_tokens`) and `gen_ai.input.messages` / `gen_ai.output.messages` (`rig-core/src/telemetry/mod.rs:31-80`, `:355-357`; opened in `src/operation/completion.rs:62`). No `otel.name` field anywhere in Rig.
  - Content recording is off unless the caller enables it (`telemetry/mod.rs:636-645`).
  - The span is a child of the current span. If the current span declares the marker field `rig.completion_parent` and the required `gen_ai.*` fields, Rig records into that span and opens none (`telemetry/mod.rs:137-145`, `:299-302`, `:384-400`).
  - `rig-agent` opens `invoke_agent` (target default, `parent: None` when no ambient span), `chat` (target `rig::agent_chat`) and `execute_tool` only inside `AgentRunner` (`rig-agent/src/agent/telemetry.rs:16-70`; used in `runner.rs:500`, `engine.rs:309`, `engine.rs:522`). keelrs drives `AgentRun` and calls `RigDynModel::call` (`keelrs/src/agent/rig/run.rs:387-411`), so only the `rig::completions` `chat` span applies.
  - The run task is spawned with `pipe_to_self` (`actor.rs:311-317`), so no keelrs span is current, and Rig's `chat` span is a root span. Confirm on a real run.

## OTel GenAI semantic conventions (v0.1.0)

Status: Development (`semconv/docs/gen-ai/gen-ai-agent-spans.md:7`). v0.1.0 is the first release in its own repo and depends on semantic-conventions v1.45.0 (`semconv/CHANGELOG.md`, "v0.1.0").

| Span | Name | Kind | Key attributes | Source |
| --- | --- | --- | --- | --- |
| Invoke agent (in process) | `{gen_ai.operation.name} {gen_ai.agent.name}`, so `invoke_agent planner` | INTERNAL | `gen_ai.operation.name` (Required: `invoke_agent`); `gen_ai.agent.name`, `gen_ai.conversation.id` (Conditionally Required); `gen_ai.request.model`, `gen_ai.usage.input_tokens`, `gen_ai.usage.output_tokens`, `gen_ai.response.finish_reasons` (Recommended); `error.type` on error | `gen-ai-agent-spans.md:168-260` |
| Inference | `{gen_ai.operation.name} {gen_ai.request.model}`, so `chat claude-sonnet-5-5` | CLIENT (INTERNAL allowed) | `gen_ai.provider.name` (Required); `gen_ai.request.model` (Cond. Req.); `gen_ai.response.id`, `gen_ai.response.model`, `gen_ai.response.finish_reasons`, `gen_ai.usage.input_tokens`, `gen_ai.usage.output_tokens` (Recommended); `gen_ai.usage.cache_read.input_tokens`, `gen_ai.usage.cache_write.input_tokens`, `gen_ai.usage.reasoning.output_tokens` (Recommended when non-zero) | `client-inference.md:42-126` |
| Execute tool | `execute_tool {gen_ai.tool.name}` | INTERNAL | `gen_ai.tool.name` (Required); `gen_ai.tool.call.id` (Cond. Req., when the provider gave one); `gen_ai.tool.type` (Recommended: `function`); `error.type` on error; `gen_ai.tool.call.arguments`, `gen_ai.tool.call.result` (Opt-In) | `execute-tool.md:28-83` |

- `gen_ai.usage.input_tokens` "SHOULD include cached tokens" (`client-inference.md:245`). keelrs copies Rig's `input_tokens` into `usage.input` (`keelrs/src/agent/rig/convert/to_event.rs:184-196`). Whether that number includes cached tokens for each provider is not checked here.
- Tool spans are children of `invoke_agent` in the agent example (`semconv/docs/gen-ai/non-normative/examples-agent-calls.md:20-45`). "The parent of an `execute_tool` span depends on the active context" of the layer that runs the tool (`non-normative/examples-llm-calls.md:1112-1114`).
- Content (`gen_ai.input.messages`, `gen_ai.output.messages`, `gen_ai.system_instructions`, tool arguments and results) is Opt-In. If an environment variable controls it, its name MUST be `OTEL_INSTRUMENTATION_GENAI_CAPTURE_CONTENT`, values `NO_CONTENT` (default), `SPAN_ONLY`, `EVENT_ONLY`, `SPAN_AND_EVENT` (`gen-ai-spans.md:548-565`).
- The convention has no attribute for keelrs's dispatch id or `seq`. Flue uses its own `flue.*` names for these (see above). A `keelrs.*` namespace (`keelrs.instance.id`, `keelrs.dispatch.id`, `keelrs.event.seq`) is the same pattern.
- `gen_ai.conversation.id` means one conversation; in keelrs that is the agent instance, not the dispatch (compare Flue, opentelemetry.md:45).

## klr-93 decision → what the evidence says → options

| klr-93 decision | What the evidence says | Options |
| --- | --- | --- |
| 1. Facade | keelrs has no logging dependency today. Rig already depends on `tracing` 0.1 and emits spans (`rig-core` `Cargo.toml:170`), so `tracing` is in keelrs's build already. Flue's adapter "does not configure an SDK, exporter, sampling" (opentelemetry.md:10). | (a) `tracing` only, no subscriber in keelrs (the ticket's recommendation). (b) (a) plus a `tracing` Cargo feature, so the adapter is opt-in. (c) No facade in core; the adapter in an opt-in crate (ADR 0011 allows both). |
| 2. The adapter, and how a logger finds every instance | `subscribe` starts the actor and takes the lease (`subscription.rs:44-48`); it ends with the incarnation (`:74-79`, `:143`); lag recovery can start a new incarnation (`:135-142`). The instance map is private (`entity.rs:14-39`). Flue: one global live callback (`events.ts:19-52`), which ADR 0011 rejected as the core seam. | (a) The application subscribes per instance, as the example does now. (b) A runtime-level stream of "instance started" (or "incarnation started / stopped") items, so a logger subscribes to each new incarnation from the last `seq` it saw. (c) A runtime-wide subscription that merges every live instance's chunks (the #92 Q3 option not taken). (d) A builder hook (`RuntimeBuilder::on_instance(...)`) that runs per started incarnation. For (b)-(d): the logger must not start instances itself. |
| 3. Spans | `tracing` cannot set past times (`span.rs`; `tracing-opentelemetry` `layer.rs:1148`, `:1249`). Starts can be inferred live: model call from the previous commit to `assistant_message`; tool from its `assistant_message` to the `tool_result` with the same `call`. `elapsed_ms` excludes turn setup. Results commit in finish order (`run.rs:163-199`). The last answer commits with `settled` (`run.rs:201-208`). Rig opens its own live `chat` span (`completion.rs:62`). Static names need `otel.name`. | (a) Live spans: open on the inferring commit, close on the end event, record `elapsed_ms` and usage as fields. Real wall times while live; wrong in catch-up. (b) Spans opened and closed at once on the end event, with `elapsed_ms` as a field: simple, no state, zero-length spans. (c) One dispatch span (`dispatched`→`settled`) with model and tool calls as events (`info!(parent: &span, …)`), not child spans. (d) Exact times only in #36, with the OTel SDK and `at - elapsed_ms`. For any option: either skip Rig's `chat` (filter `rig::completions`) or adopt it as a child through `rig.completion_parent` (needs the dispatch span current in the run task). |
| 4. Runtime events not on the bus | Lifecycle happenings are in `actors/mod.rs:331-354` and `actor.rs:90-230`; none is an event. Flue keeps such events (`submission_queued`, `submission_recovery`, `log`) on the live stream only, never in the durable record (`events.ts:106-159`). | (a) Direct `tracing` calls in the actor (`warn!` on lease loss, `error!` on store failure, `debug!` on start and stop), fields `agent`, `instance`, `epoch`. (b) New stored events: changes the catalog and the stream, and a failed store cannot store its own failure. (c) A live-only runtime channel (the Flue form), which #92 decided against for the bus. |
| 5. Levels | Default `fmt()` level is `INFO` (`fmt/mod.rs:349`). Rig's `chat` span is `info` (`telemetry/mod.rs:44`). Flue's `log` has `info`/`warn`/`error` only (`types.ts:1301`) and its OTel failure event is WARN (opentelemetry.md:74). A tool error is a result the model reads, not a failed run (`call.rs:20-23`). | (a) The ticket's recommendation: `info` for admitted, settled and tool results; `debug` for model answers; `warn`/`error` for failures. (b) Spans at `info`, events inside them at `debug`, a `failed` settle at `warn`, store and lease failures at `error`. (c) Targets per kind (`keelrs::dispatch`, `keelrs::model`, `keelrs::tool`) so `RUST_LOG` selects them. |
| 6. Content | Semconv: content is Opt-In; env var name `OTEL_INSTRUMENTATION_GENAI_CAPTURE_CONTENT` (`gen-ai-spans.md:548-565`). Flue: content on by default with `instrument()` as consent, a stated deviation (opentelemetry.md:49), plus `content: false` and `transform`. Rig: content off unless enabled (`telemetry/mod.rs:636-645`). keelrs events hold full text, reasoning, `native` items and tool payloads (`event.rs:100-187`). | (a) Ids, names, counts, durations by default; text and payloads at `trace` (the ticket's recommendation). (b) Content behind an adapter option (`content: bool`), off by default, as semconv. (c) Content cut to N characters, as `console.rs` does (`LINES`, `ARGUMENTS`, `console.rs:16-19`). Redaction stays in the map's fog in all cases. |
| 7. The console view | Flue's presenter is a 113-line stateful object with an injected `write`, `present` and `flush`, used only by `flue run` (`line-event-presenter.ts:3-13`; `run.ts:117-163`). keelrs's `console.rs` prints with `println!` (`console.rs:26-86`), reads JSON by hand, and does not pair results with calls. ADR 0011: core may ship default adapters; the ticket that builds one decides. The acceptance line forbids `println!` in keelrs. | (a) Move it into keelrs as a second default adapter with an injected writer (`impl Write` or `FnMut(&str)`), testable as Flue's is. (b) Keep it in the example until the public catalog (#123) lands. (c) Make it a `tracing` formatter (a `fmt` layer) over the spans of decision 3, so there is one adapter. |
| 8. Receipt carrying its seq | keelrs `Receipt` holds only `dispatch_id` (`mod.rs:263-266`). The actor knows the `seq` of `dispatched` after `admit` (`actor.rs:243-257`), but `respond_to` answers `()` (`mod.rs:220`). Flue's receipt carries `offset`, and `flue run` observes from it (`agent-submissions.ts:140-148`; `run-bootstrap.ts:366-372`). A subscription has no dispatch filter (#124 spec, "One instance, every dispatch"). | (a) `Receipt` gains `seq()` (the `dispatched` event's `seq`), so a caller can `subscribe(Offset::After(seq - 1))` and read from its own dispatch. (b) No change: the caller subscribes `Latest` before it dispatches, as the example does. (c) A helper that follows one receipt to its `settled` (Flue's `observeSubmissionSettlement`), which also fixes the exit order of decision 9. |
| 9. Example boilerplate | `fmt().init()` ignores `RUST_LOG` without `env-filter` (`fmt/mod.rs:470`, `:518`); `fmt::init()` reads it (`:1215-1236`). The example spawns two detached tasks with a loop each (`main.rs:176-190`); output order at exit is not fixed (#124 map note). Flue awaits the observation, then flushes (`run.ts:160-163`). | (a) Switch to `tracing_subscriber::fmt::init()` (reads `RUST_LOG`, no new feature). (b) Add the `env-filter` feature and `fmt().with_env_filter(EnvFilter::from_default_env())`. (c) A keelrs one-line helper (for example `instance.trace()` returning a `JoinHandle`, or an extension trait on `Subscription`), so the example joins the handles before exit. Count the lines under the AGENTS.md metrics in each case. |
