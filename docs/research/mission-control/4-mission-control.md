# Mission control: Emacs drives keelrs

Rough ideas, not decisions. Sources checked on 2026-12-03.

This file says how an Emacs "mission control" connects to a keelrs server. It covers the roles, the user's Emacs factory, the four agent protocols, a proposed architecture, Archon's chat and approval facts, and what keelrs is missing.

Status marks: **[today]** on keelrs `main`; **[PR]** on PR #128; **Proposal (an idea, not the plan)** marks every design idea. Nothing here is approved.

## 1. Roles

| | Emacs = mission control | keelrs = scale-out infrastructure |
|---|---|---|
| Where | The user's laptop | Servers (Hetzner first) |
| Owns | Panels, approvals, a view of many runs, Elisp tools on the laptop, quick local runs | Durable agent instances, flows, sandboxes, many parallel runs, resume after a crash |
| Like | The GitHub Actions UI plus a workstation | GitHub Actions runners |

## 2. The user's Emacs factory

Repos read only, at these commits: `smyrgeorge/doom` f4f7627, `agent-ui` 47b6a45, `agent-workflow` 1089bac, `agent-workspace` 0f20a60.

- `doom` is a thin config. The work is in three packages:
  - **agent-ui**: canvas panels for each session.
  - **agent-workflow**: YAML flows in the style of GitHub Actions (jobs, `needs`, steps).
  - **agent-workspace**: a crew of named agents, each in its own git worktree.
- Agents are Claude Code, Codex, Gemini and others. They run as **subprocesses over ACP**, through `agent-shell` (xenodium). There is no direct model API call.

### 2.1 Panels (agent-ui)

- A canvas is a read-only buffer for each session, with about 30 component types.
- The agent changes it with operations:

| Operation | Meaning |
|---|---|
| `show` | Put a whole component, keyed by id (a snapshot) |
| `update` | Shallow merge of fields; `null` resets a field |
| `append` | Add to a list; a keyed row is updated in place |
| `remove`, `clear` | Delete one component, or all |
| `batch` | Several operations in one round trip; one failure does not stop the others |
| `get --changed` | The user's edits since this reader's last read (ticked todos, filled forms) |

- Redraw is debounced at 0.1 s. Only the changed components are drawn again.
- A component can have a `source`: Emacs runs a command and updates the panel itself, for example a progress bar that follows `make`.
- The agent reaches Emacs in two ways. Both go through `emacsclient` into one dispatcher:
  - an **MCP server** (a batch Emacs over stdio),
  - a CLI (`bin/agent-ui`).
- The session is routed by the env var `AGENT_UI_SESSION`.
- Generative UI is gated by trust:
  - A layout is data. Emacs reads it and never evaluates it, so it draws before any trust decision.
  - Code that an agent writes (a new component type, dashboard fetch code) waits until the user approves it.

### 2.2 Events and state

- agent-shell has an event bus: `init-*`, `input-submitted`, `agent-message-chunk`, `tool-call-update`, `usage-update`, `permission-request`, `elicitation-request`, `turn-complete`, `error`, and others.
- **Agent state comes only from events, never from polling**: working, waiting on a human, done, stuck.
- agent-workflow stores each run as `runs/ISSUE/N/journal.jsonl`: one event per line, about 35 event names. `state.json` is a cache that it can rebuild. A resumed run never repeats a finished step. This is the same idea as keelrs: event sourcing.
- An inbox delivers outside events and agent-to-agent messages only when the agent is idle. It frames them as "data, not instructions".

### 2.3 What keelrs could take from it: Proposal (an idea, not the plan)

1. Store panel operations as normal events, and build the panel state from them. Then a replay restores the panels with no separate save.
2. Do not store text deltas, tool progress or spinner ticks. Send them live, and group them about every 0.1 s in the adapter.
3. Give agents a way to read back the user's edits (`get --changed`).
4. Check trust before running code that an agent wrote.
5. Take agent state from events only.

## 3. Comparison: panels, events, approvals

| | doom / agent-ui | Archon (ee9c3c3a5) | keelrs today |
|---|---|---|---|
| Panels | Canvas ops `show`/`update`/`append`, about 30 types | Web console; chat text | None |
| Event record | `journal.jsonl` per run + agent-shell events (live) | Run events in SQLite or Postgres | Stored events per instance [today]; `subscribe` [PR] |
| Live text deltas | Yes (`agent-message-chunk`, not stored) | Streams to chat | No: whole messages only, by decision (#92) |
| Approval of one tool call | Yes, ACP `permission-request` in agent-shell | No: providers run with no prompts | No |
| Approval of a whole step | `approve: true`, `ask:` steps | `wait:` forms, durable | No |
| Resume | By ACP session id; done steps never rerun | Replay of stored node outputs | Instance events persist [today]; flow resume is #72 / #49 |

## 4. The four protocols

Facts from the official specs, as of 2026-12-03.

| | AG-UI 1.0 | A2A v1.0 | ACP (Agent Client Protocol) | MCP 2026-07-28 |
|---|---|---|---|---|
| Connects | UI ↔ agent | Agent ↔ agent | Editor ↔ coding agent | Agent → tools |
| Transport | HTTP POST + SSE (or Protobuf) | JSON-RPC, gRPC or REST; SSE streaming | JSON-RPC over stdio. Remote HTTP/WebSocket is an Active RFD, **not final** | stdio or Streamable HTTP |
| Text deltas | Yes | Partial (chunked artifacts) | Yes (`agent_message_chunk`) | No (progress only) |
| Tool calls shown | Yes | No (the agent is opaque) | Yes, with status and diffs | Host's job |
| Approval | `RUN_FINISHED` with `outcome: interrupt`, then a new run with `resume` | `INPUT_REQUIRED`, `AUTH_REQUIRED` | `session/request_permission` | Elicitation |
| Resume / reconnect | Not defined | `SubscribeToTask` re-attaches; push webhooks | `session/load` | SSE resumability removed; re-issue the request |
| Auth | Not defined | In the Agent Card (API key, OAuth, OIDC, mTLS) | `authenticate` | OAuth 2.1 for HTTP |
| Rust | No official SDK (community `ag-ui-core`, third-party `ag-ui` 1.0.0) | Official `a2a-lf` 0.4.3 (pre-1.0) | Official `agent-client-protocol` 5.6.1 | Official `rmcp` 3.12.1 |
| Emacs | None found | None found | `acp.el`, `agent-shell` (the user's setup) | `mcp.el`, `mcp-server-lib.el`, `claude-code-ide.el`, gptel |

Notes:
- IBM's Agent Communication Protocol merged into A2A on 2025-08-29.
- MCP 2026-07-28 is stateless: no `initialize`, `server/discover` instead; multi round-trip requests replace server-initiated requests; a Tasks extension handles long work.
- **MCP-over-ACP** is a **draft** RFD: client-hosted MCP servers tunnelled through the ACP connection.

Sources: https://docs.ag-ui.com/concepts/events, https://a2a-protocol.org/latest/specification/, https://agentclientprotocol.com/protocol/overview, https://agentclientprotocol.com/rfds/streamable-http-websocket-transport, https://agentclientprotocol.com/rfds/mcp-over-acp, https://modelcontextprotocol.io/specification/2026-07-28/changelog

## 5. Architecture: Proposal (an idea, not the plan)

```
            EMACS (mission control)
  agent-shell  agent-ui  agent-workspace  agent-workflow
       │ ACP        ▲ MCP (Elisp tools)        │ REST + SSE
       │            │ channel Emacs opens      │ (list, watch, answer)
───────┼────────────┼──────────────────────────┼──────── network (ssh / HTTPS)
       ▼            │                          ▼
   keelrs-acp    keelrs MCP client         keelrs-axum
       └───────────────┬───────────────────────┘
                 keelrs runtime ── MCP (rmcp) ──► external tools
                       │ ── A2A (later) ─────────► other agents
                 sandboxes (local, docker, microVM)
```

### 5.1 Which protocol for which link

| Link | Protocol | Why |
|---|---|---|
| Emacs ↔ **one** agent instance | **ACP**, through a `keelrs-acp` adapter | agent-shell and acp.el already speak it. A keelrs instance then looks like Claude Code to Emacs, so agent-shell, agent-ui and agent-workspace work with remote agents **unchanged**. Mapping: `session/new` → instance, `session/prompt` → `dispatch`, `session/update` ← events, `session/load` → `subscribe(Earliest)`, `session/cancel` → `abort`. Transport: stdio through `ssh server keelrs-acp ...` today; the ACP remote transport later (not final) |
| Emacs ↔ **many** runs | keelrs's own REST + SSE (`keelrs-axum`) | No protocol gives a "list and watch many runs" view. Plain JSON: list instances and runs, SSE of `StoredEvent`, answer pauses |
| Server agent → **Elisp tools on the laptop** | **MCP**, over a channel that Emacs opens | The server cannot reach the laptop. Today: `ssh -R` and `mcp-server-lib.el`. Later: MCP-over-ACP (draft). agent-ui's MCP server is such a tool set, so remote agents can draw panels in Emacs |
| Agent → external tools | MCP (`rmcp`) | The standard; mature crate |
| Agent ↔ other agents | A2A, later | Tasks, `INPUT_REQUIRED`, re-attach, push; official Rust SDK |
| Web UI, later | AG-UI over SSE | `STATE_SNAPSHOT` / `STATE_DELTA` match `show` / `update`. No Emacs client, so not the Emacs path |

Blocker for the laptop-tools link: agent-ui's real MCP server is a stdio process on the laptop that calls `emacsclient`. A server agent reaches it only through a bridge that Emacs opens. **That bridge does not exist.**

### 5.2 Overlaps and owners

| Overlap | Emacs today | keelrs | Owner (proposal, an idea) |
|---|---|---|---|
| UI and panels | agent-ui canvas | None (only events) | **Emacs**. keelrs only sends events |
| Flow YAML | agent-workflow (jobs, `needs`, steps) | `keelrs-flows` (planned) | **One language.** agent-workflow gets an option like `runs-on: keelrs` that hands a job to the server |
| Several agents | agent-workspace crew (subprocesses in worktrees) | Many agent instances on the server | Emacs shows the crew. Crew members can be local or remote |
| Run journal | `journal.jsonl` + `state.json` | Event store + `subscribe` | **keelrs** for remote runs |
| Agent processes | Claude Code, Codex over ACP | Rig agents in keelrs | Both; ACP connects them |

## 6. Archon facts: chat, ACP, approvals

Archon commit `ee9c3c3a5`, read only.

| Topic | What Archon does |
|---|---|
| Telegram | Bundled adapter, **deprecated** (no maintainer). Text only: no buttons, no inline keyboard. The maintained path is chat plugins over `archon-chat/1`; Slack is the reference and has buttons |
| Commands | `/workflow list|run|status|get|cancel|resume|abandon|approve|reject`, plus `respond <id> <option> [text]`. A plain-language reply also works when it is clearly an answer |
| Pause notice | Text with the run id and the commands to type. `multi_select` points to the CLI |
| Answer path | One path for every surface: authorize first, check `{nodeId, pauseId}`, record the answer, continue the run. A stale answer is refused (HTTP 409) |
| Who may answer | Only the run's starter or an admin. Named approvers are not supported. Telegram allow-list `TELEGRAM_ALLOWED_USER_IDS`; empty = open to everyone |
| ACP | Archon **consumes** ACP-shaped provider plugins (subset: `initialize`, `session/new`, `session/prompt`, `session/cancel`, plus `_archon/*` extensions, protocol 4). It is **not** an editor-facing ACP agent |
| Permission requests | Refused mid-run (`-32601`). Providers run with no prompts. Human approval is at the workflow level only (`wait:`) |

What this could mean for keelrs. Proposal (an idea, not the plan):
- One answer API, `answer(pause_id, value)`, for every surface: Emacs, Telegram, HTTP, ACP. Buttons are only a nicer way to send the same answer.
- Authorization in core, not in each surface.
- keelrs as an editor-facing ACP agent is new ground: Archon does not do it. It needs per-tool-call approval, which Archon does not have.
- Telegram: an empty allow-list should refuse all, not open the bot to everyone.

## 7. keelrs today

From a read of `main` and PR #128 (`worktree-event-bus-124`).

| Area | State | Where |
|---|---|---|
| Agents | `Agent::new(name, fn)`; the set is fixed at `Runtime::start` | `runtime.rs:144-152` |
| Instances | `ask`, `ask_structured`, `dispatch`, `read`, `abort` | `agent/instance/mod.rs` |
| Stored events | `created`, `dispatched`, `user_message`, `assistant_message`, `tool_result`, `tool_results_committed`, `settled` | `event.rs:18-45` |
| Typed events for adapters | Not public: `Event` is `pub(crate)`; adapters read JSON | #123 |
| Live bus | `subscribe(Offset)` → `Subscription` (Stream); committed events only; 256-commit buffer; ends with the incarnation | PR #128 (open, no reviews) |
| Text deltas | None: the run asks the model for a whole completion | `run.rs:251,387`; decision #92 |
| Listing instances and runs | None: `StoreBackend` cannot list streams | `store/mod.rs:164` |
| Tool approval | None | — |
| Tools with a run-time schema | Constructors need a static `Args: JsonSchema`; the stored schema is already JSON | `tool.rs:61-76,103-183` |
| MCP client | None; no `use_mcp`; no issue | — |
| Leases | One runtime writes an instance; another gets `Held` | ADR 0007 |

## 8. How Emacs could create new agents: Proposal (an idea, not the plan)

The agent set is fixed at `Runtime::start`. One generic agent whose spec is instance data works **today, with no core change**:

```rust
#[derive(Serialize, Deserialize)]
struct AgentSpec { model: String, instructions: String, tools: Vec<String>, sandbox: String }

let generic = Agent::new("generic", |cx: &mut AgentContext<AgentSpec>| {
    let spec = cx.data();
    cx.use_model(&spec.model);
    cx.use_sandbox(&sandboxes.get(&spec.sandbox)).only(spec.tools.iter().map(String::as_str));
    spec.instructions.clone()
});

// From Emacs: POST /agents {id, spec}  →
runtime.instance_with(&generic, InstanceId::new(id), spec)?;
```

What it solves: new agent configurations from known parts (model, instructions, known tools, known sandboxes, skills).

Limits:

| Limit | Fix |
|---|---|
| It brings no new tool code | Dynamic tools with a run-time schema, the MCP client |
| Instance data is frozen; other data gives `InstanceDataConflict` | A template name and version in the spec, resolved each turn |
| One agent name for every stream | A few named generic agents (`coder`, `reviewer`), or a `role` field |
| A client can choose any tool or sandbox | Check the spec against an allow-list per user |
| The spec is in every `created` event | A reference for long instructions |

## 9. What keelrs is missing, in a proposed order

| # | Gap | Needed for |
|---|---|---|
| 1 | Merge PR #128, then #123 (typed public events) | Every adapter |
| 2 | Listing of instances and runs (a store method) | The many-runs view |
| 3 | A durable pause primitive and tool approval policy (allow, deny, ask) | ACP `request_permission`, raised hands in agent-workspace, `approve:` in flows |
| 4 | Tools with a run-time JSON schema; instance and dispatch ids in `ToolCall` | Elisp tools on the laptop |
| 5 | MCP client (`rmcp`) with tool search | Laptop tools, external tools |
| 6 | `keelrs-axum` (many runs) and `keelrs-acp` (one instance) | Mission control itself |
| 7 | `runs-on: keelrs` in agent-workflow | Flows that hand jobs to the server |
| 8 | Live deltas (revisits #92), A2A, AG-UI for a web UI | Later |

This is a proposed order, not a plan. Items 2 to 5 have no issue yet. Each is a design decision under `AGENTS.md`.
