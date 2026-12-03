# 1. Library structure, the axum server, sandboxes and scale

Rough ideas, not decisions. Sources checked on 2026-12-03.

This file covers how keelrs becomes a server: the layers, the axum patterns that work today, where sandboxes run, and how to scale. Extensions and tools are in file 2. The YAML is in file 3. Emacs and the protocols are in file 4.

## 1.1 The layers

**Proposal (an idea, not the plan).** keelrs is a library first. A server product comes later, as a thin layer on the library.

```
keelrs-server   (binary, later)    main.rs + config file → calls keelrs-axum
     │
keelrs-axum · keelrs-acp           adapters (ADR 0011): HTTP, SSE, decisions, resume · ACP for editors
later keelrs-agui · keelrs-a2a
     │
keelrs-flows    (library, opt-in)  YAML → Run / run.step; no engine of its own
     │
keelrs          (core library)     Agent, Runtime, Store, Sandbox, events (subscribe),
                                   Run + run.step (#72), the pause primitive
```

| Layer | Holds | Does not hold |
|---|---|---|
| `keelrs` | Agents, runtime, store, sandboxes, events, engine primitives (`Run`, `run.step`, resume, durable wait) | YAML, HTTP |
| `keelrs-flows` | Parse, validate and interpret YAML. It only drives `Run` and `run.step` | A second engine (AGENTS.md: no parallel paths) |
| `keelrs-axum` | `router(runtime, flows)`: chat, runs, decisions, SSE, resume on start-up | Auth, TLS, deploy (the user keeps them) |
| `keelrs-server` | About 50 lines over `keelrs-axum`; reads config | Custom Rust tools |

**Why library first.** In keelrs an agent and a custom tool are Rust code (`Agent::new`, `Tool::host`, `Tool::sandbox`). A prebuilt binary cannot load a user's Rust code at run time, because Rust has no stable ABI (details in file 2). So a user with one custom tool must compile their own binary anyway. A library gives them that. A ready binary can serve only built-in tools, YAML agents and flows, and MCP or HTTP tools.

### Archon's layers vs keelrs

Archon (`.archon/architecture.md`, commit `ee9c3c3a5`) splits the same way. Its `workflows` package is the engine. A lint rule (`check:package-edges`) forbids it to import `core` or `server`. Its stated direction: "The engine is an SDK. … The CLI and console become its first users."

| Archon package | Does | keelrs layer |
|---|---|---|
| `workflows` | YAML loading, validation, DAG execution, durable pauses, store contract | `keelrs` primitives + `keelrs-flows` |
| `core` | Database, hosts that start, continue and schedule runs | `keelrs-axum` (run hosts, resume on start-up) |
| `server` | HTTP API, webhooks, SSE | `keelrs-axum` |
| `cli`, `web` | Surfaces | `keelrs-server`, later surfaces |
| `isolation` | Worktrees, containers | `SandboxBackend` |

Archon is TypeScript, so it loads plugins and scripts at run time. keelrs starts from the SDK side, because Rust makes that side the natural one.

## 1.2 keelrs today (server-relevant)

From the keelrs state report (main + PR #128).

| Piece | Status | Note |
|---|---|---|
| `Runtime::start`, `builder().store(..)` | Built | Agent set fixed at start. `Runtime` is not `Clone`: use `Arc` |
| `instance` / `instance_with(agent, id, data)` | Built | Same id = same conversation, also after a restart |
| `ask`, `ask_structured`, `dispatch`, `read(&Receipt)`, `abort` | Built | `Receipt` and `Reply` are not serializable. `DispatchId`, `InstanceId` are |
| `Store::sqlite`, `Store::in_memory` | Built | Lease per instance, TTL 30 s |
| `sandbox::local()` | Built | The only backend |
| Event kinds | Built | `created`, `dispatched`, `user_message`, `assistant_message`, `tool_result`, `tool_results_committed`, `settled` (`event.rs:18-45`). The typed `Event` is `pub(crate)` |
| `subscribe(Offset)`, `Subscription` | PR #128 | Open, mergeable, no reviews, no CI reported. #124 is `agent-complete` |
| Typed public event catalog | Planned (#123) | Until then, adapters read JSON |
| `Run`, `run.step`, resume | Planned (#72, #49) | |
| Token deltas | Missing by decision (#92) | Whole messages after each model call (`run.rs:251,387`) |
| List instances, runs, status | Missing | `StoreBackend` cannot list streams |
| Tool approval / pause | Missing | Only a oneshot inside a tool; lost on restart |
| `docker()` backend | Missing | "later" in `docs/sandbox.md` |

## 1.3 Building the axum server today

All patterns below work on `main`, except SSE, which needs the PR #128 branch (`worktree-event-bus-124`). They are sketches, not an example in the repo.

### Ask and wait

```rust
struct App { runtime: Runtime, assistant: Agent }

async fn chat(State(app): State<Arc<App>>, Path(id): Path<String>, Json(ask): Json<Ask>)
    -> Result<Json<Answer>, AppError>
{
    let instance = app.runtime.instance(&app.assistant, InstanceId::new(id))?;
    let reply = instance.ask(ask.message).await?;
    Ok(Json(Answer { reply: reply.text().to_owned() }))
}
// Router: .route("/chat/{id}", post(chat)); bind 127.0.0.1, Caddy in front for HTTPS.
```

The runtime uses `Runtime::builder().store(Store::sqlite("keel.db").await?).start([&assistant])?`.

### Dispatch, read later

`Receipt` is not serializable, and it cannot be rebuilt from a `DispatchId`. So the server keeps a map `DispatchId → (instance id, Receipt)`. `POST` returns the dispatch id. `GET /dispatch/{id}` calls `instance.read(&receipt)`, which waits until the dispatch settles. The map is lost on a restart; the events stay in the store.

### Live events over SSE (PR #128)

```rust
let sub = instance.subscribe(Offset::Latest).await?;   // 1. listen first
let receipt = instance.dispatch(msg).await?;            // 2. then send
let mine = Some(receipt.dispatch_id());
let stream = sub
    .filter(move |e| ready(e.dispatch == mine))         // only this dispatch
    .scan(false, |done, e| {                            // stop after `settled`
        if *done { return ready(None); }
        *done = e.kind == "settled";
        ready(Some(e))
    })
    .map(|e| Event::default().event(e.kind.clone()).json_data(&e));
Sse::new(stream).keep_alive(KeepAlive::default())
```

- `Offset::Earliest` replays a whole conversation. `Offset::After(seq)` resumes, so SSE `Last-Event-ID` fits.
- A subscription ends when the instance's incarnation ends. The client reconnects.
- `subscribe` takes the lease. On a second runtime it fails with `Error::Store(StoreError::Held { .. })`.

### New agents from a client: `AgentSpec`

The agent set is fixed at `Runtime::start`. One generic agent with its spec as instance data works today, with no core change:

```rust
#[derive(Serialize, Deserialize)]
struct AgentSpec { model: String, instructions: String, tools: Vec<String>, sandbox: String }

let generic = Agent::new("generic", |cx: &mut AgentContext<AgentSpec>| {
    let spec = cx.data();
    cx.use_model(&spec.model);
    cx.use_sandbox(&sandboxes.get(&spec.sandbox)).only(spec.tools.iter().map(String::as_str));
    spec.instructions.clone()
});
runtime.instance_with(&generic, InstanceId::new(id), spec)?;   // POST /agents {id, spec}
```

The spec is frozen per instance (other data gives `InstanceDataConflict`). Check every spec against an allow list for each user. Limits of this pattern are in file 2.

### Durable flows before #72 (a stopgap)

keelrs persists agent instance events, not flow position. A restarted flow that calls `ask` again sends a new message; it does not get the old answer. Until #72, keep your own tables:

```text
flow_runs  (run_id PK, flow, input_json, status)   -- running | waiting | done | failed
flow_steps (run_id, step, output_json, PK(run_id, step))

step(run_id, name, work):
    if stored = get_step(run_id, name): return decode(stored)   -- done before: skip
    out = await work(); save_step(run_id, name, out); return out

instance id for a step = "{run_id}/{step}"

person's decision:
    no stored "review" step → status = waiting, end the flow function
    POST /runs/{id}/decision → save_step(id, "review", decision); status = running; spawn drive(id)

start-up: for each run with status running → spawn drive(run)   -- stored steps are skipped
```

Rules: keep the flow deterministic outside steps; make side effects safe to run twice; never rename a step while runs are in progress. When #72 lands, `step(...)` becomes `run.step(...)` and the tables go away.

## 1.4 Sandboxes and scale

Agents are light: each instance is an actor on the host. Sandboxes are heavy: they hold files and run commands. Scale them separately.

### Many sandboxes

Every agent declares one sandbox on every turn setup (ADR 0006). The agent function can read `cx.id()` and `cx.data()`.

| Pattern | How | Isolation | Use |
|---|---|---|---|
| A. One sandbox, a work dir per instance | `root.work_dir(cx.id().as_str())` | Files only. `exec` starts in the work dir but is not caged (`docs/sandbox.md`) | Trusted users, or no `bash` tool |
| B. One sandbox per instance | A map by instance id. The async handler opens the sandbox; the sync agent function looks it up. `Sandbox::close` when done | As strong as the backend | Untrusted users (needs `docker()` or a microVM) |
| C. A pool of N sandboxes | Pick by a hash of the instance id | Instances in one sandbox see each other | Trusted users, with pattern A |

Keep one sandbox for the life of an instance. ADR 0006: an agent moved to another sandbox for good is a new instance.

### Scale steps

| Step | What | Works today? |
|---|---|---|
| 1 | One server, one runtime, SQLite | Yes |
| 2 | A bigger server | Yes |
| 3 | Sandboxes on worker machines; agents stay on one host; secrets stay on the host (ADR 0005) | No: needs a remote backend |
| 4 | Replicas on several machines; route by instance id (leases) | No: needs a Postgres store (ADR 0009) |

The real limits, in order: model API rate limits, then sandbox resources (builds, tests), then the agent host. **Proposal (an idea, not the plan):** add workers (step 3) before replicas (step 4).

## 1.5 Isolation: what each option is

| Option | What it is | Kernel per sandbox | Notes |
|---|---|---|---|
| Docker VMM | The hypervisor for Docker Desktop's one Linux VM on macOS (beside Apple Virtualization framework and QEMU) | No | Speed, not isolation. All containers share the VM's kernel |
| Plain Docker | Namespaces, cgroups, seccomp | No | Shares the host kernel (Linux) or the VM kernel (Desktop). Harden with rootless, `--cap-drop ALL`, `--network none`, `--read-only` |
| gVisor (`--runtime runsc`) | A user-space kernel | Partly | Linux only; some syscalls missing; slower on heavy I/O |
| Kata Containers | A small VM per container; a Docker or containerd runtime | Yes | Needs Linux with KVM |
| Firecracker | A minimal VMM (AWS) on KVM | Yes | ~125 ms start; you build the kernel, root disk, network and an in-VM agent |
| Docker Sandboxes (`sbx`) | A microVM per agent session with its own Docker Engine | Yes | Runs the whole agent inside, which ADR 0005 rejects. Could be an empty backend if `sbx` has an API (unknown) |
| Kubernetes pod | Scheduling, not isolation | Depends on runtime | A default pod = a container; with Kata = a microVM |

**KVM** is the Linux kernel's hypervisor core (`/dev/kvm`). Firecracker, QEMU, Cloud Hypervisor and crosvm are VMMs that use it. macOS has no KVM; it has Hypervisor.framework and Virtualization.framework.

**Firecracker on the Mac** works only inside a Linux VM with nested virtualization: M3 or later and macOS 15 or later. Lima with `vmType: vz` and `nestedVirtualization: true`. Two VM levels, so it is slower: use it for development only.

### keelrs backends

`SandboxBackend` is public (`keelrs/src/sandbox/mod.rs:235`). `Sandbox::new(backend, root)` wraps any backend (`mod.rs:346`). File confinement (`Sandbox::place`) runs on the host and is the same for every backend. Only `exec` confinement and the cost per call change.

| Backend | Confines commands | Cost per call | Good for | Status |
|---|---|---|---|---|
| `local()` | Nothing (a process group) | Lowest | Development, trusted work | Built |
| Docker | Namespaces, cgroups | A round trip | Mistakes, limits | Missing |
| gVisor | A user-space kernel | Higher | Untrusted code, medium cost | Missing |
| MicroVM | A real VM | A round trip | Untrusted code, many tenants | Missing |
| Remote host (SSH) | That machine | Network latency | A fixed build box | Missing |

**Proposal (an idea, not the plan).** Build `docker()` with a runtime option from the start. Then gVisor and Kata cost almost no keelrs code; the work moves to host setup. Order after Docker: gVisor, then Kata, then remote SSH, then Firecracker (the most work).

## 1.6 Hetzner setup (short)

1. As root: `apt install build-essential pkg-config git curl ufw` (bundled SQLite needs a C compiler). Make a separate `keel` user. Allow only SSH, 80 and 443.
2. As `keel`: install rustup. `rust-toolchain.toml` pins Rust 1.100.1. Clone the public repo. Put `ANTHROPIC_API_KEY` in `examples/.env` (mode 600). Run `cargo run -p example-hello-world`.
3. The server: a crate next to the repo, `keelrs` as a git dependency. Bind `127.0.0.1:3000`.
4. A systemd service with `EnvironmentFile`, and Caddy for HTTPS (`reverse_proxy 127.0.0.1:3000`; SSE works through it).
5. Add auth before you open the port. Without it, anyone with the URL spends your API credit.

Most Hetzner cloud VMs have no nested virtualization. Dedicated servers have KVM, so Firecracker or Kata can run there later.

## 1.7 What to target (server side)

**Proposal (an idea, not the plan):** a proposed order:

1. You: run `build-review-loop -- --logs` once, review and merge PR #128.
2. #123: the typed event catalog.
3. Listing of instances and runs (a store method plus a runtime registry).
4. The pause primitive (file 2) for approvals.
5. #72: `Run`, `run.step`, resume. Then drop the stopgap tables.
6. `keelrs-axum` as a library; your Hetzner server is its first user.
7. `docker()` with a runtime option.
8. `keelrs-server` only when someone needs keelrs with no Rust.

Every new crate, backend and public API above is a design decision under AGENTS.md. Nothing is built, and this order is a proposal.
