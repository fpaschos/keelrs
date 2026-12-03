# Extensions and tools

Rough ideas, not decisions. Sources checked on 2026-12-03.

This file covers how keelrs gets new code without a redeploy, which tools a library needs, how MCP fits, how sub-agents work, and how approvals work. Each section has: what others do, what keelrs has today, and a proposal.

Sources: Archon at `ee9c3c3a5`, Flue (`withastro/flue`) at `129c679`, pi-mono at `f732f5e8`, Rig 0.47.1 (cargo registry), Claude Code and Claude API docs (2026-12), keelrs `main` at `186bf5c`.

## keelrs today

| Piece | Status | Where |
|---|---|---|
| `Tool::host`, `Tool::sandbox` with a static `Args: JsonSchema` | Built | `keelrs/src/tool.rs:103-183` |
| `Tool` stores its schema as JSON and its handler over `Value` (type-erased) | Built | `keelrs/src/tool.rs:61-76` |
| 8 sandboxed built-in tools (`read`, `write`, `edit`, `bash`, `grep`, `glob`, `delete`, `move`) | Built | `keelrs/src/builtin/`, `docs/builtin-tools.md` |
| Host tools that keelrs owns: `activate_skill`, `finish_structured` | Built | `keelrs/src/builtin/` |
| Agent function runs before every turn, so tools can change per turn | Built | `Agent::new`, `AgentContext` |
| Instance data (`instance_with`), frozen per instance | Built | `keelrs/src/runtime.rs:70-83` |
| Event bus (`subscribe`) | PR #128 | branch `worktree-event-bus-124` |
| Flows: `Run`, `run.step`, resume | Planned | #72, #49 |
| Tell the model when its tools changed | Planned | #62 |
| Tool from a run-time JSON schema | Missing | — |
| `ToolCall` with instance id and dispatch id | Missing | `ToolCall` holds only `data` and the provider call id (`tool.rs:23`) |
| MCP client (`use_mcp`) | Missing | GLOSSARY names "MCP servers"; no code, no issue |
| Approval or pause | Missing | — |
| `delegate` (sub-agent) tool | Missing | — |
| Artifacts | Missing | — |

## 1. Execution models: new code without a redeploy

### What "no stable ABI" means

- **API** is the contract in source code. **ABI** is the contract in machine code: how a function gets its arguments, how a struct is laid out, how symbols are named.
- Rust does not fix its ABI. The compiler can reorder struct fields and change layouts between versions and settings.
- So a plugin `.so` built with one Rust version can read a `String` or `Vec` at the wrong offsets in a host built with another. That is undefined behavior, not a clean error. Each side can also have its own allocator and its own tokio runtime.
- The only stable ABI is the C ABI (`extern "C"`, `#[repr(C)]`). Crates `abi_stable` and `stabby` help, but the boundary stays `unsafe` and gives no isolation.
- Result: a prebuilt keelrs binary cannot load a user's Rust code at run time.

### How Archon does it

- A `script:` node runs as a child process: `bun` for TypeScript, `uv` for Python (`packages/workflows/src/dag/nodes/exec/script.ts:248`). Output is JSON on stdout.
- Scripts import `archon:script`, a typed module (`packages/script-api`).
- Forge and chat plugins are separate executables. Archon installs them from GitHub (`.archon/direction.md` §community-plugins).
- So Archon gets new code from processes and files on disk, not from in-process plugins.

### The nine ways

| # | Way | How it works | Isolation | Languages | Good for in keelrs |
|---|---|---|---|---|---|
| 1 | Child process scripts (the Archon way) | `bun script.ts` or `uv run script.py`. JSON in, JSON out | A process, or a full sandbox | Any | Code steps. keelrs has this: `sandbox.exec` |
| 2 | Plugin processes over a protocol | A long-running process speaks JSON-RPC over stdio, or MCP | A process | Any | Tools |
| 3 | Remote services | HTTP or gRPC | A network | Any | Tools, webhooks, steps on other machines |
| 4 | WASM components | `wasmtime` + Component Model (WIT). Extism is a simpler layer | Strong, in process | Rust, TS, Python, Go, C | Untrusted tools in process |
| 5 | Embedded JS engine | `rquickjs` (small) or `deno_core` (V8). TS needs a transpile step | Medium | JS, TS | Flows written in TS, loaded from files |
| 6 | Embedded script language | `rhai`, `mlua`, `pyo3` | Medium (Rhai, Luau); low (Python) | Rhai, Lua, Python | Small rules, light flows |
| 7 | Native dynamic libraries | `libloading` + C ABI | None | Rust, C | Not recommended |
| 8 | Language SDK over FFI (Temporal model) | keelrs as a native addon: `napi-rs`, `pyo3` | The host language's | TS, Python | A TS-first or Python-first product |
| 9 | Restart quickly | Recompile Rust flows and restart. Durable runs resume | Rust's own | Rust | The plain Rust path |

Precedents (from general knowledge, not checked in this session): Temporal's TS, Python and .NET SDKs wrap one Rust core over FFI (way 8). Restate's TS SDK talks to a Rust server over HTTP (way 3). Zed loads WASM extensions (way 4). Deno is Rust plus V8 (way 5).

### Flows are harder than tools

A tool runs once and returns. A durable flow replays after a restart. So a dynamic language that drives a flow must:

- call the host's `run.step` for every step;
- stay deterministic outside steps (time, random numbers, outside calls only inside steps);
- keep one flow version per run, so an edited file does not change a run in progress.

Ways 5 and 8 can expose `run.step`. Way 4 can, with young async support. Ways 1 to 3 run one step only.

### Proposal (an idea, not the plan): one way per layer

1. Code steps: child processes (way 1) through `sandbox.exec`. No new mechanism.
2. Tools: MCP (way 2). WASM components (way 4) later, for untrusted tools in process.
3. Flows in Rust: restart quickly (way 9). Safe once #72 gives durable runs.
4. Flows in TypeScript without a redeploy: an embedded JS engine (way 5) as an opt-in crate. `rquickjs` first.
5. Never native dynamic libraries (way 7).
6. A TS SDK through `napi-rs` (way 8) later. It changes who the user is.

## 2. Dynamic agents: what `AgentSpec` solves

The agent set is fixed at `Runtime::start` (`runtime.rs:144-152`). But one generic agent whose spec is instance data works today, with no core change:

```rust
#[derive(Serialize, Deserialize)]
struct AgentSpec { model: String, instructions: String, tools: Vec<String>, sandbox: String }

let generic = Agent::new("generic", |cx: &mut AgentContext<AgentSpec>| {
    let spec = cx.data();
    cx.use_model(&spec.model);
    cx.use_sandbox(&sandboxes.get(&spec.sandbox)).only(spec.tools.iter().map(String::as_str));
    spec.instructions.clone()
});
runtime.instance_with(&generic, InstanceId::new(id), spec)?;
```

| Kind of dynamic | Does `AgentSpec` solve it? | What solves it |
|---|---|---|
| New agent configuration from known parts (model, instructions, known tools, known sandboxes, skills) | Yes | `AgentSpec` |
| New tool code | No | Execution models + a run-time-schema `Tool` |
| Tools on the user's laptop | No | MCP over a channel the laptop opens |
| New flows | No | `keelrs-flows` or an embedded JS engine |
| Changing an existing instance | No: data is frozen, other data gives `InstanceDataConflict` | A template name + version in the spec |
| New sandbox kinds | No | A new `SandboxBackend` |
| Tools that change during a run | No | The agent function reads a live registry each turn; #62 |

Limits of `AgentSpec`:

- One agent name for every stream. Register a few named generic agents (`coder`, `reviewer`), or show a `role` field.
- The spec is frozen. Store a template name and version, and record the version in events.
- Security: a client that sends a spec can pick any tool or sandbox. Check specs against an allow list per user.

Four layers of dynamic:

| Layer | Dynamic by | Mechanism |
|---|---|---|
| Configuration | data | `AgentSpec`, templates, YAML agents |
| Composition | data, then code | `keelrs-flows` → `Run` / `run.step` |
| Capabilities | new code | execution models, MCP |
| Infrastructure | new backends | `SandboxBackend`, `StoreBackend` |

## 3. Host tools and sandboxed tools

In keelrs, the code of every tool runs on the host, in the agent's process (ADR 0005). The kind says what the tool can touch, not where its code runs.

| | Host tool (`Tool::host`) | Sandboxed tool (`Tool::sandbox`) |
|---|---|---|
| GLOSSARY | "acts on the machine the agent runs on; it is trusted, and it is where secrets are used, so the model sees only its arguments and result" | "acts only through the sandbox its turn declares" |
| Code runs | On the host | On the host |
| Touches | Secrets, network, store, other agents | The `Sandbox` handle: work-dir files, `exec` |
| Examples | `forge`, `web_search`, `ask_human`, `delegate`, `activate_skill` | The 8 built-ins |

A tool that needs both (for example `git_remote`: a token on the host, files in the sandbox) is a sandboxed tool with trusted code. The secret never goes into the sandbox.

### Flue's split

- Plain `defineTool`: "a pure function of its input: data in, result out". ≈ host tool.
- `harness: true`: gets `harness.sandbox` (`readFile`, `writeFile`, `exec`) and the model. ≈ sandboxed tool. keelrs avoids the name "harness tool" (GLOSSARY).
- Sandbox-provided file and shell tools. ≈ keelrs built-ins.
- MCP (`useMcpConnection`) is HTTP only and held by the runtime, so Flue MCP tools are always host-side.

### Where MCP sits

The MCP client in keelrs is always on the host. The trust of an MCP tool is the trust of the place where its **server** runs.

| Server runs | Transport | Kind | Secrets | Sandbox files |
|---|---|---|---|---|
| A remote service | HTTP | Host | Yes, added on the host | No |
| A child process on the host | stdio | Host | Yes, in its env | No |
| Inside the sandbox (`sandbox.exec`) | stdio | Sandboxed | Never | Yes |
| The user's Emacs, over a channel Emacs opens | HTTP or tunnel | Host, trusted as far as that client | Stay on the laptop | No |

### The test for a new tool

| Question | If yes |
|---|---|
| Needs a secret or token? | Host |
| Talks to the network? (the sandbox has none) | Host |
| Acts on work-dir files or runs commands there? | Sandboxed |
| Runs code that the model wrote or changed? | Sandboxed, never host |
| Needs a secret and sandbox files? | Sandboxed tool with trusted code; secret stays on the host side |

Note on pi's "CLI tools + skills instead of MCP": the CLI runs in the sandbox through `bash`, so it cannot hold a token safely. `gh` stays a host tool.

Proposal (an idea, not the plan): the declaration names the place, never an inference (Archon's rule):

```rust
cx.use_mcp(Mcp::http("github", url).auth(token_fn));             // host
cx.use_mcp(Mcp::stdio("postgres", ["postgres-mcp"]).env(..));     // host
cx.use_mcp(Mcp::in_sandbox("lsp", ["some-lsp-mcp"]));             // sandboxed (imaginary command)
```

## 4. Top 10 generic tools

| # | Tool | Kind | Holds on the host | Why |
|---|---|---|---|---|
| 1 | `forge` (gh; later GitLab, Gitea) | Host | Forge token | Issues, PRs, comments, CI. Typed operations, not raw `gh api` |
| 2 | `git_remote` (fetch into, push from the sandbox) | Host + sandbox | SSH key or token | Only the host talks to the remote. `build-review-loop` does this by hand with bundles |
| 3 | `http_fetch` | Host | Auth per domain | The sandbox has no network; allow-listed domains |
| 4 | `web_search` | Host | Search API key | Research, docs |
| 5 | `ask_human` (approval, choice, form) | Host | — | Durable pause (section 7) |
| 6 | `delegate` (sub-agent) | Host | — | Section 6 |
| 7 | `plan` (todo) | Host | — | Maps to ACP `plan` updates and agent-ui todo panels |
| 8 | `ui` (`show`, `update`, `append`) | Host | — | Mission-control panels, stored as events |
| 9 | `notify` (Slack, Telegram, email) | Host | Bot tokens | "Done", "stuck", "needs you" |
| 10 | `artifact` (put, get, list) | Host + sandbox | Storage credentials | Files out of the sandbox before it closes (section 8) |

Next in line: `sql_query` (read-only), `cloud`, `memory`.

### Proposal (an idea, not the plan): a credential-proxy base (for 1, 2, 3, 4, 9)

```
model → host tool → policy check → add secret → call → redact → stored event → model
```

Rules:

1. Typed operations, not raw CLIs. `forge.comment(issue, body)` is safe; `gh api <anything>` gives the model the whole token.
2. The smallest token: fine-grained, per repo, read and write split.
3. Writes can need approval (`pr.merge`, push to `main`).
4. The secret never leaves the host: not in the sandbox env, the prompt, the result or the events.
5. Audit: each call is an event with operation and arguments, never the secret.
6. Rate limits and timeouts per tool.

### Proposal (an idea, not the plan): placement and a proposed order

| Place | Tools |
|---|---|
| `keelrs` core | `ask_human`, `delegate`, `plan`, `ui`, `artifact`, the proxy base |
| Opt-in crates | `forge` (`keelrs-github`), `http_fetch` + `web_search` (`keelrs-web`), `notify` (`keelrs-notify`) |
| MCP, not keelrs code | `sql`, `cloud`, Jira, Linear |

A proposed order: proxy base + `forge` → `ask_human` → `git_remote` + `artifact` → `delegate`, `plan`, `ui` → `http_fetch`, `web_search`, `notify`.

## 5. MCP

### What it does

MCP connects an agent (client) to tools (server). A server lists its tools with JSON Schemas. The client gives the list to the model and forwards calls. Transports: stdio or HTTP. It is not a UI protocol (AG-UI) and not agent-to-agent (A2A).

Current revision 2026-07-28 (from the protocol research): stateless (`server/discover`, no `initialize`), multi round-trip requests replace server-initiated requests, SSE resumability removed, a Tasks extension for long work. Rust SDK: `rmcp` 3.12.1. Which revision `rmcp` supports was not checked.

### Three uses for keelrs and Emacs

1. keelrs as client of existing servers (GitHub, Postgres, Jira). Needs `use_mcp`.
2. A server agent uses tools in the user's Emacs: agent-ui's MCP server (`show`, `update`, `append`) and `mcp-server-lib.el`. The server cannot reach the laptop, so Emacs opens the channel: `ssh -R` today, MCP-over-ACP (draft) later.
3. Optional, later: keelrs agents offered as MCP tools.

Uses 1 and 2 need the same thing: an MCP client plus tools with a run-time schema.

### Many tools, one meta-tool, or a tool search

| System | How MCP tools reach the model |
|---|---|
| Claude Code | One tool per MCP tool, but **deferred**: names visible, schemas loaded by `ToolSearch` on demand. `ENABLE_TOOL_SEARCH`: unset/`true` = defer all; `auto` = defer when tool definitions use ≥ 10% of context; `auto:N`; `false` = off. Per server or tool `alwaysLoad: true`. ([mcp.md](https://code.claude.com/docs/en/mcp.md)) |
| Claude API | Server tools `tool_search_tool_regex_20251119`, `tool_search_tool_bm25_20251119`. `defer_loading: true` per tool; all definitions still sent; default 5 results; up to 10,000 deferred tools; deferred tools cannot carry `cache_control`. MCP connector: `defer_loading` on `mcp_toolset` `default_config` or `configs`. ([tool-search-tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool)) |
| Flue | One tool per MCP tool, all visible, `mcp__<server>__<tool>`, allow list, eager listing, HTTP only, one connection per instance, `optional: true` (`mcp.ts:322`, `mcp-types.ts:65-79`) |
| pi | No MCP: "Build CLI tools with READMEs (see Skills)" (README.md:442) |
| Archon | Through the provider (Claude Code) |
| Rig 0.47.1 | One `DynamicTool` per MCP tool, in the separate `rig-rmcp` crate. No meta-tool, no client-side tool search. Vector-store tool selection exists (`retrieved_tools`) |

Unverified: the `ToolSearch` query forms (`select:A,B`, keywords, `+word`) come from the tool's own description in Claude Code, not from the public docs.

### Rig and keelrs

- Rig 0.47.1 core has no MCP. MCP is in `rig-rmcp` (`rig-agent-0.47.1/src/lib.rs:18-19`). It was not downloaded, so its rmcp version and transports were not checked.
- Rig hooks: `DynamicTool` (raw JSON schema + `Value` callback, `rig-core-0.47.1/src/tool/contextual.rs:148-215`), `ManagedToolSink` / `ToolServerHandle` (`rig-agent-0.47.1/src/tool/server.rs:612-632`).
- keelrs does not use Rig's tool server. Its `Tool` already stores `schema: Arc<Value>` and a `Value` handler (`keelrs/src/tool.rs:61-76`). Rig sees only a definition from name, description and schema (`agent/rig/convert/to_rig.rs:262-271`).
- So `rig-rmcp` would be a parallel path (it targets Rig's tool server).

### Proposal (an idea, not the plan)

1. Depend on `rmcp` directly, in a private keelrs module. ADR 0004 is unchanged, because rmcp is not Rig.
2. Add one `Tool` constructor that takes a run-time JSON schema and a `Value` handler. No Rig change.
3. Map each MCP tool to one keelrs `Tool`, named `mcp__server__tool`, with an allow list.
4. Few tools: show all. Above a threshold (Claude's 10%): names in the prompt, schemas behind a keelrs-owned `tool_search` tool. Works with every provider.
5. Later: Anthropic's server-side search (`defer_loading`) when the model is Claude.
6. One MCP connection per instance, reused across turns (Flue). This is a concurrency decision.
7. MCP annotations may require approval, never skip it (Flue's rule).
8. stdio and HTTP (Flue has only HTTP; local servers need stdio).

Open: multimodal results need a richer keelrs result type than `Result<Value, Failed>` (`to_rig.rs:38-48`).

## 6. Sub-agents

### Comparison

| | Claude Code | Flue | pi | Archon |
|---|---|---|---|---|
| Built in? | Yes, `Agent` tool (was `Task`) | Yes, `task` tool | No; an example extension | Yes, as flow nodes |
| Definition | `.claude/agents/*.md`, frontmatter + body | `useSubagent({ name, description, agent, model? })` | Markdown + frontmatter (`name`, `description`, `tools`, `model`) | `workflow:` child run, `include:`, `agents:` (provider-native) |
| Context | Fresh; a `fork` copies the parent | Fresh; shares the sandbox | A new `pi` process, `--no-session` | Child run has its own run row |
| Result | Final message only | Final text only | Last assistant text | Child's `returns:` contract |
| Continue | `SendMessage` to the agent id | — | No (no session) | Parent resumes a failed child once |
| Limits | Depth 3, ≥ 20 concurrent | Depth 4, no concurrency cap | 8 tasks, 4 concurrent | Depth 5, `max_parallel` 5 |
| Modes | Foreground, background, fork | Parallel tool calls | single, parallel, chain (`{previous}`) | `fan_out` with `join: all_done` |

Claude Code built-in types are capability profiles: `Explore` (read-only: no Edit, Write, NotebookEdit; Bash and MCP allowed; quick / medium / very thorough), `Plan` (same tools, for design), `general-purpose` (all tools), `web-fetch` and `claude-code-guide` (Haiku). Frontmatter: `tools` (allow), `disallowedTools` (deny, applied first), `model`, `permissionMode`, `maxTurns`, `isolation: worktree`, `background`, `effort`, `skills`, `mcpServers`, `hooks`, `memory`. ([sub-agents.md](https://code.claude.com/docs/en/sub-agents.md))

Archon's rule for choosing (constitution, line 102): "how many things a human can approve, inspect or abandon independently". Independence rule: parallel children are independent; a failure does not cancel siblings; the join reports every outcome as data.

### Proposal (an idea, not the plan): two kinds, not mixed

| Kind | Who decides | Identity | For |
|---|---|---|---|
| `delegate` tool (Claude `Agent`, Flue `task`) | The model, at run time | A child agent instance with its own event stream | Exploration, research, parallel reading |
| Child run (Archon `workflow:`) | The flow (code or YAML) | A run with its own id, pauses, audit | Work a person approves, inspects or cancels alone |

`delegate` details:

- A plain keelrs `Tool` beside `activate_skill`. Agent name as a plain string; unknown name → a plain miss (Flue).
- Agent definitions: Markdown + frontmatter (same format as Claude Code and pi) → `AgentSpec`.
- Built-in profiles: `explore` (`.only(["read", "grep", "glob"])`), `plan`, `general`.
- Fresh context; only final text returns; depth cap; parallel through parallel tool calls.
- Continue a child: `dispatch` to the same instance id. keelrs instances are durable already, so this is almost free (pi cannot do it).
- Fork: a child that starts from a copy of the parent's events. Needs a new store copy operation. Later.

Patterns: orchestrator and workers; fan-out and join (outcomes as data); builder and reviewer loop (`build-review-loop`); router (small model classifies); planner and executor.

## 7. Approvals

### Comparison

| | What is gated | How a run pauses | How the answer arrives | How it resumes |
|---|---|---|---|---|
| Archon | Whole nodes only. Providers run without prompts; permission requests fail fast | Stored state: `status=paused`, wait, event in one transaction. No process waits | CLI, HTTP, chat, console → `answerRun`: authorize, check `{nodeId, pauseId}` (stale → 409), record | A continuation host replays stored node outputs |
| Flue | Nothing built in. A documented pattern | Tool stores args by `toolCallId`, returns `pending_approval` + `terminate: true` | An app route sends a `tool-approval` signal | `useAgentStart` runs the stored args first |
| pi | Nothing by default ("run in a container") | — | — | An extension's `tool_call` handler can return `{ block: true }`; an error blocks (fail-safe) |
| Claude Code | Per tool call | Permission modes (`default`, `acceptEdits`, `auto`, `dontAsk`, `bypassPermissions`, `plan`) and hooks | Prompt in the session | — |
| Emacs (agent-shell) | Per tool call (ACP `session/request_permission`) | Live wait | A button | The process continues |

Archon wait forms: `message`, `approval`, `select`, `multi_select`, with `options`, `recommendation`, `other`. Approval output is `{decision, text}`. `reject` is only an answer; a `cancel:` node ends the run (`packages/workflows/src/schemas/wait-node.ts:15,217-275`). Only the starter or an admin may answer; named approvers are not supported.

### Proposal (an idea, not the plan): one pause primitive at four levels

```
tool policy (allow / deny / ask)  ─┐
flow: run.wait("review", Approval) ├─► paused event (pause_id) ─► answered event (CAS on pause_id) ─► resume by replay
YAML: approve: / wait:             ┘
server: POST /pauses/{pause_id}/answer, list of open pauses
```

- Core: `paused` and `answered` events, an `answer(pause_id, value)` command that refuses stale or duplicate answers, typed forms, one validator.
- A pause is stored data, never a waiting future. Recording an answer and resuming are two steps (Archon).
- Tool level (opt-in): pi's hook idea, with "ask" as a durable pause. Emacs needs it for ACP permission. On a policy error, deny.
- Flow level: `run.wait` returns `{decision, text}`.
- Server level: answer route + open-pause list (Archon's attention queue); Emacs shows raised hands, Telegram shows buttons.

In a proposed order this comes first: tool approval, `run.wait`, YAML `approve:`, and Emacs raised hands all depend on it.

## 8. Artifacts

| | How files leave a run |
|---|---|
| Archon | `$ARTIFACTS_DIR` per run, outside the repo (`packages/paths/src/run-paths.ts:93-104`). Pointer `{type: "archon_artifact", run_id, path}`, checked once where it is made, passed on unchanged. Served by `GET /api/artifacts/{runId}/{filename}` |
| Flue | None. "Store large artifacts in the sandbox and record a pointer" (`guide/tools.md:163`) |
| keelrs | None |

Proposal (an idea, not the plan): an `artifact` tool copies a file from the sandbox into run storage before the sandbox closes and returns a pointer. The event stores the pointer. `keelrs-axum` serves the files. Emacs opens them from a panel link.

## Open design decisions (each is a design decision under AGENTS.md; listed in a proposed order)

1. The pause primitive (events, `answer`, forms).
2. Tool policy (allow, deny, ask) on top of it.
3. A run-time-schema `Tool` constructor; instance and dispatch ids in `ToolCall`.
4. MCP client on `rmcp`, with tool search.
5. `delegate` tool and agent definition files; child runs belong to #72.
6. `artifact` and the pointer type.
7. The credential-proxy base and `forge`.
