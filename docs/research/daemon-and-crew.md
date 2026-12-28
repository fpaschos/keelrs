# A keelrs daemon, ACP, sandboxes and a mixed crew in Emacs

Date: 2026-12-28. Status: **throwaway plan and research**. This branch is never merged. Nothing here is built.

Marks: **[ran]** tested in a scratch copy; **[read]** from source or official docs; **[infer]** a conclusion. `#N` is an issue of this repo.

**How to use it.** To plan phase 1, read sections 1 to 3. Sections 4 to 9 hold the later phases and the design detail. Appendices A and B are the full reports on what moves out of Emacs and on sandboxes. Appendix C holds the scratch code.

| Source | Version |
|---|---|
| keelrs `main` | `0d1ad84`, 2026-12-12, on Rig 0.47.1 |
| Rig | 0.47.2; 0.48.0-rc.2; 0.48.0-rc.3 (crates.io, 2026-12-21); `main` at `212d41354`, 2026-12-27 |
| `agent-client-protocol` crate | 5.10.0, 2026-12-22 |
| agent-shell / acp.el (Emacs) | `75379c5`, 2026-12-27 / `d88257a`, 2026-12-11 |
| smyrgeorge/agent-workspace (GPLv3, ideas only) | `bc2a576`, 2026-12-27 |
| kubernetes-sigs/agent-sandbox | release 1.0.15, 2026-12-17; docs on `main`, read 2026-12-28 |
| Test machine | macOS 27.2.1, Apple M4 Pro |

Appendices A and B list their own sources.

## 1. Goal and what is decided

A small long-running **keelrs daemon**, reached over ACP (Agent Client Protocol). Emacs is mission control. A **new crew engine in Emacs** mixes keelrs agents with other ACP agents, such as Claude Code and Codex. Later, agents work on remote servers, as CI runners do.

**Decided by the maintainer**

- Three phases: fix keelrs (1); first daemon, Emacs integration and a small crew (2); more in the daemon, and servers (3).
- Inside phase 2, the daemon and the Emacs integration come first.
- The crew is new. agent-workspace is a basis for ideas, not a dependency.
- The crew mixes agent kinds, so crew features stay in Emacs first. Emacs is fast to change: do not move a feature to Rust eagerly, even where Rust is better.
- Emacs stays mission control when the agents run on servers.
- keelrs needs more sandboxes than plain `local()`.
- The order of the open issues in section 8.

**Everything else here is a proposal**, including every other order, default and name.

## 2. The three phases

| Phase | Content | Done when (proposal) |
|---|---|---|
| **1. Fix keelrs** | Rig upgrade, retries, time limits, cut-off protection, prompt cache, a smaller tool set | A long unattended turn survives a 429, a dropped connection, a silent model and a hung command |
| **2. First version, on the Mac** | `keelrs serve`, `keelrs acp`, the Emacs integration, `bash` locked with Seatbelt, then a small mixed crew | A keelrs agent and a Claude Code agent work side by side from Emacs, and a keelrs session survives an Emacs restart |
| **3. Servers** | The Linux lock, a daemon on each server, then loops and stored questions | Work goes on with the laptop closed |

## 3. Phase 1: input for the wayfinder map

**Suggested destination:** keelrs can run a long unattended turn without dying, hanging or writing half a file, at a sensible token cost.

### 3.1 The work

| # | Problem today | Fix | Evidence |
|---|---|---|---|
| 1 | Pinned to Rig 0.47.1. Rig 0.47.2 changes only manifests in the crates keelrs uses, and rc.2 has no `.layer()` on its model | Move **once**, to 0.48.0-rc.3, which clears the 14-day cooldown on **2027-01-04**, or to 0.48.0 if it is out | [ran] keelrs tests pass on 0.47.2, rc.2, rc.3 and `main` (85 + 142 + 6 doctests). rc.3 needs small fixes in test code only (C.1) |
| 2 | One 429 or dropped connection fails the whole dispatch | `RetryPolicy` as a layer in `connect_catalog` | [ran] fails on 0.47.1, rc.2 and `main`; with the layer, rc.3 and `main` recover from both |
| 3 | A reply cut at the output limit can run a tool with half its content (#63) | Stream internally, then refuse the calls of a cut reply | [ran] real on unary calls in every version tried. Over SSE the cut call did not run |
| 4 | A silent model connection can hang a dispatch | The same streaming brings Rig's idle limit, which covers streamed replies only | [read] about 5 changed lines in `run.rs` were enough to stream [ran] |
| 5 | No prompt caching: every Anthropic turn resends the history uncached | `CacheRetention::Short` where `run.rs` builds the request options (about line 285) | [ran] no `cache_control` in the request today; present with one line |
| 6 | `bash` runs without a limit unless the model gives `timeout` (`builtin/bash.rs`) | A default limit | [read] none of items 2 to 4 covers a hung command |
| 7 | 8 built-in tools cost about 1,620 tokens in every request | Default `read`, `write`, `edit`, `bash` (about 864). Keep `grep` and `glob`, off by default. Remove `move`, and `delete` too | [ran] sizes measured. [read] Pi, Rig's shipped agent and Flue 3 default to the same four |
| 8 | `bash`'s fixed description names tools that a turn may not have | Name only the tools of the turn | [read] already wrong in `build-review-loop`, whose planner and reviewer have no `edit` or `write` |

Items 3 and 4 are one change: `model.stream()`, then `.finish()`. `.finish()` gives the same response, so history does not change.

**Also in phase 1: #83, API polish before proc macros.** Its read-only tool preset and items 7 and 8 both change which tools an agent gets, so decide them together. It also covers instance data by reference and shorter instance ids.

### 3.2 Suggested order

1. The Rig upgrade: retries need its `.layer()`. Before 4 January, items 6, 7 and 8 can go first, as they do not touch Rig.
2. Retries.
3. Streaming inside the run, with #63 and the idle limit.
4. Prompt caching.

### 3.3 Decisions to grill

Each has a recommendation from this research; none is decided.

1. **rc.3 or wait for 0.48.0?** Recommend rc.3 when the cooldown ends, unless 0.48.0 is out. Do not override the cooldown.
2. **Which errors are retried, how often, and is it public?** Recommend 3 tries with growing waits, temporary errors only, and no public setting yet. Hours-long usage limits are not retried.
3. **What does the model see after a cut reply?** Recommend one error result for each cut call, saying that the reply hit the output limit, so that it can try again in smaller parts (as #63 proposes from Pi).
4. **How long may the model be silent?** Rig's own limit is 5 minutes. Check what applies to keelrs's call path before choosing.
5. **What is the default `bash` limit, and can the model go over it?** Recommend 10 minutes, and yes, with an explicit `timeout`.
6. **Is caching always on, or a model option?** Recommend always on. Check the providers that keelrs supports.
7. **Do `move` and `delete` leave the public API?** `move` is the only non-test caller of `Sandbox::rename`, so `rename` could leave `SandboxBackend` too. Settle this **before** anyone writes a second backend.
8. **What does `only([...])` mean after item 7?** Recommend: the exact list, chosen from all available tools, not a filter on the default.

### 3.4 Acceptance ideas

- Port the mock-provider test of C.2: 429 then ok; dropped connection then ok; cut reply with half content; silent connection.
- A `bash` command that never ends is stopped, and the model reads why.
- Report the `AGENTS.md` success metrics: example readability, code lines and public surface.

### 3.5 Close to phase 1, but not in it

| Topic | Why it waits |
|---|---|
| Live text for users | `Subscription` yields stored events. Live-only deltas change its item type, which is a contract decision. Whole messages work today |
| #49, resume after a restart | Safe today: the running dispatch settles as aborted. It gives comfort, not safety |
| #136, a lagged subscription starts an incarnation | Rare now. Fix it before instances can be passivated |
| #137, limit parallel tool calls | A load problem only |
| Compaction | Nothing trims history. A new session is the workaround |
| Instances are never evicted | Each started one keeps its events in memory and renews its lease every 10 s. It matters for a long-running daemon |
| `max_turns` per instance | Today it belongs to `Agent`, so one generic agent gives every role the same cap |

## 4. Phase 2: the daemon and ACP

### 4.1 Shape

```text
Emacs ── stdio ──→ keelrs acp ── Unix socket ──→ keelrs serve: Runtime, SQLite, agents
         (or: ssh server keelrs acp)
```

- `keelrs serve` is the long-running daemon, like `emacs --daemon`. `keelrs acp` only copies bytes, like `emacsclient`. The same pipe works over ssh.
- One Runtime, one SQLite store, one generic agent. Not one runtime per buffer.
- **No Axum yet.** A Unix socket has file permissions and needs no open port. Add Axum when something needs HTTP. ACP defines only stdio today; its remote transport is a draft.
- Place: new crates in this repo. The Emacs crew goes in its own repo.

A prototype ran new, prompt, tool call, cancel, a dropped pipe, reconnect and load, with a scripted model and a Python client (C.3) [ran]. Real Emacs, ssh, a daemon restart, and `cwd`, `env` and model options were not run.

### 4.2 First ACP surface

| Part | v1 |
|---|---|
| Methods | `initialize` (`loadSession`, `systemPrompt`), `session/new`, `load`, `prompt`, `cancel`, `set_config_option` (the model, until the first prompt) |
| Updates | Message, thought, tool call, tool result; user messages on replay only |
| `session/new` reads | `cwd`, `systemPrompt`, and `_meta.keelrs` with `tools` and `env` |
| Session table | id, role, model, cwd, env. A handle needs the exact instance data, and nothing public reads it back |
| Left out | Listing, permissions, MCP, HTTP. Say clearly that `mcpServers` is ignored: the spec requires stdio MCP, so this is a known gap |

Mapping: `new` makes an id and saves the role. `prompt` is `dispatch`, then `subscribe` from the receipt until its `Settled`. `load` is `subscribe(Earliest)`. `cancel` is `abort`.

**Mismatches to handle**

- `abort` also settles queued dispatches: one cancel ended two prompts [ran].
- `subscribe` has no "caught up" mark, but `load` must answer after the replay. The prototype used a timeout; keelrs should expose the head `seq`.
- The stream can end without `Settled`. Answer with an error, or subscribe again.
- Stop reasons: `Replied` is `end_turn`, `Aborted` is `cancelled`, `Failed` is an error. `max_tokens` comes from the last assistant message.
- A closed pipe means detach, not cancel.
- Recovery is lazy: at boot, the daemon must touch the instances that have queued work.
- After a hard crash, calls to a held instance should fail with `Held` for up to 30 s [infer].

### 4.3 One generic agent, many roles

```rust
let agent = Agent::new("generic", |cx: &mut AgentContext<Role>| {
    cx.use_model(cx.data().model.clone());
    cx.use_sandbox(&sandbox).only(tools);
    cx.data().instructions.clone()
});
let instance = runtime.instance_with(&agent, InstanceId::new("reviewer/<uuid>"), role)?;
```

A sketch, not compiled. Agents are fixed at `Runtime::start`, so one agent per role would need a restart for each new role. A role that is added after the start works with the generic agent [ran].

- Instance data is frozen at the first dispatch: other data gives `InstanceDataConflict` [ran]. For v1, store the role as it was at the first prompt.
- **Delegation** needs no core change [ran]: always a fresh child, a depth limit of 1. Aborting the parent left the child running, so a guard must abort it. An agent that asked itself hung.
- Open every sandbox before `instance_with`: the agent function is synchronous.

### 4.4 Emacs integration

- An agent-shell configuration per role (`agent-shell-make-agent-config`), whose client command is `keelrs acp`.
- Use the public functions: `agent-shell-start`, `agent-shell-subscribe-to`, `agent-shell-status`, `agent-shell-insert`. agent-workspace relies on 15 private names.
- `agent-shell-start` has no working-directory or no-focus argument. Ask upstream, or wrap the private call in one place.
- Turn off agent-shell's text-file capabilities for locked agents. Emacs does those reads and writes itself, outside any sandbox.

### 4.5 The small crew

A turn, for any kind of agent:

1. The crew starts a session with the role's text, in the work item's worktree.
2. It sends the task and waits for the `turn-complete` event.
3. It reads the result. The flow decides who is next, for example from a last line such as `OUTCOME: approved`.
4. It sends the next agent its task, or asks the user.

**One role file for every kind**, plus one Elisp adapter per kind (role in, agent-shell configuration out):

```yaml
name: reviewer
description: Reviews one change
access: read            # read | worktree | full
network: off
max: 1
hands-to: [builder]
keelrs:      { model: anthropic/…, tools: [read, grep, glob] }
claude-code: { model: opus, mode: plan }
codex:       { mode: read-only }
```

- If a kind cannot hold a limit, the agent must refuse to start. Never drop a limit silently.
- keelrs cannot hold command patterns such as `Bash(git push:*)`.
- A reviewer without `bash` cannot see a diff: it needs a small read-only git diff and log tool.
- Write new role texts. agent-workspace is GPLv3 and keelrs is Apache-2.0: take ideas, never code or starter files, into this repo.

### 4.6 Questions and approvals

**Questions.** An agent ends its turn with `QUESTION: …`. The crew sends it to the leader, who answers or escalates to the user. Start with every question going to the user.

**Approvals** are a check before a tool runs, not a tool.

- Two events, `Paused` and `Answered`, and one command, `AgentInstance::answer`. The first answer wins.
- The policy is set per turn: allow, deny or ask. An error in the policy means deny.
- It maps to ACP `session/request_permission`, with "allow once" and "reject once".
- With no client connected, stay paused. **Silence never means yes.**
- In the first version, a pause survives closing Emacs, but not a daemon restart.
- Pushing, deleting, money and secrets always go to the user, never only to the leader.
- Reject in agent-shell also interrupts, which aborts every queued dispatch of the instance.

Approvals can come after the first daemon if `bash` is locked. An approval is not a boundary: an approved `cargo test` runs any code.

### 4.7 Other API work this phase will ask for

- `dispatch_id` in `ToolCall`.
- A run-time JSON schema for a tool: `.schema(json)` on the builder. A prototype worked [ran].
- MCP later, with `rmcp` directly in a private module.

## 5. Sandboxes

### 5.1 Four different questions

| Tool | Answers |
|---|---|
| SSH | Where does the agent run? |
| OS lock (Seatbelt, bubblewrap) | What may its commands touch? |
| Docker | Which tools and versions does it get? |
| Firecracker, gVisor | What if the code tries to break out? |
| Kubernetes | Who spreads many jobs over many machines? |

`local()` keeps the *file tools* inside the work dir. It does not lock *commands*: `bash` can write anywhere the user can, as `docs/sandbox.md` says.

### 5.2 Order

| Step | What | Trigger |
|---|---|---|
| Phase 2 | Lock `bash` on macOS with Seatbelt, by wrapping `local()` in the daemon crate | none; do it |
| Phase 3 | The same lock on Linux with bubblewrap. Required on a server: otherwise `bash` could read the daemon's model key through `/proc` [infer] | the first server |
| Later | A remote backend, so that one daemon works on several machines | one daemon must control several machines, or the model key may not be on them |
| Later | Docker | projects clash over tools, versions or services |
| Later | Kubernetes | many servers, and choosing one by hand is a burden |
| Last | gVisor, then Firecracker | code or users that you do not trust |

- The macOS lock works with **no core change** [ran]: about 30 lines on the public trait, about 5.5 ms per command. Profile, results and limits: appendix B.
- Its later home could be an option such as `local().confine(policy)`, not a second public backend. That needs a design proposal.
- The rules must protect the worktree's `.git` pointer, and the **file tools must refuse it too**: a changed pointer made a later `git status` outside run a script [ran].

### 5.3 Several machines

| | Way 1: a daemon on each machine | Way 2: one daemon, remote sandboxes |
|---|---|---|
| New sandbox code | the Linux lock | the remote backend and the Linux lock |
| Laptop asleep | keelrs agents go on | they stop, unless that daemon is on a server |
| Model key | on every machine | only at the daemon |
| Speed | local files | at least 3 network trips for one `read` |
| Claude Code, Codex | can run there through `ssh`; they stall with the laptop [infer] | cannot use a keelrs sandbox |

**Recommend Way 1 first.** Use real GitHub Actions for clean checks of pushed branches. Do not build a runner protocol.

### 5.4 agent-sandbox as a later remote backend

[agent-sandbox](https://github.com/kubernetes-sigs/agent-sandbox) (Apache-2.0) has a Kubernetes controller, and **`sandboxd`**, a small server that runs inside a sandbox. `sandboxd` has a versioned protocol: gRPC for processes, HTTP for files ([guide](https://github.com/kubernetes-sigs/agent-sandbox/blob/main/packages/sandboxd/USER_GUIDE.md)).

| `SandboxBackend` | `sandboxd` |
|---|---|
| `stat` | `GET /v1/files/{path}?stat=true` |
| `read` | `GET /v1/files/{path}` |
| `write` | `PUT /v1/files/{path}`: atomic, creates parents |
| `remove` | `DELETE /v1/files/{path}`, with `recursive=true` when asked |
| `rename` | `POST /v1/files/{path}:move`, with `overwrite=true` |
| `list` | `GET` with `recursive=true`, then filter in keelrs; fails above 10,000 entries |
| `exec` | `ProcessService.Start`, with streamed output |
| `canonical` | none: run a command such as `realpath` |
| `write_if` | none: "no cross-request transaction or compare-and-swap" |

- **One backend could serve three places** [infer]: a server through an ssh tunnel, a Docker container, a Kubernetes pod.
- **It is not a lock.** File calls stay under its root; commands can go anywhere their machine or container allows.
- **The alternative** is Rig's `Remote` workspace over ssh, in the pinned version already. It installs nothing on the server, but makes a connection for each file operation, at most two at once.
- Not run. Test `sandboxd` without Kubernetes first.

### 5.5 Before a second backend

1. One shared test suite that every backend must pass: paths, limits, kill, cleanup.
2. A manager in the daemon that creates, reopens and deletes sandboxes. Keep one `Sandbox` value per worktree and clone it: locks belong to the value, not to the folder.
3. Settle `rename` (3.3, question 7), and #66: where grep and listing run on a remote sandbox.

## 6. Why agents stop, monitors and schedules

A model runs only when something prompts it. When it replies without a tool call, its turn ends.

| Reason | What helps |
|---|---|
| It ended its turn early | The crew checks the issue and sends one nudge, then tells the user |
| It waits for a person | Store the question and notify. Never an automatic yes |
| It waits for background work | Wake it when the work ends |
| A short error | **Phase 1**: retries |
| A silent model or a hung command | **Phase 1**: limits |
| A usage limit of some hours | Something awake at the reset time |
| Its rules leave no allowed work | A person changes the rules |
| The process, the laptop or Emacs is gone | A server |

- A **monitor** reacts to a state. A **schedule** follows the clock. Fix causes in the runtime first; monitors catch the rest. Always limit their tries.
- agent-workspace skips a daily job when Emacs is closed. Use the server's own cron first.

Appendix A, section 4.1, says who detects and who restarts each case.

## 7. Phase 3: what moves out of Emacs

**Freezing is not a reason to move anything.** agent-workspace fixed its worst waits in Elisp, by running them in the background. The real reason is work that must go on while the laptop is closed.

| Function | Proposal |
|---|---|
| Loops, message queue, pause, stored questions | Move together, when work must start with the laptop closed |
| Schedules | The server's cron first |
| Monitors, flows, leader, approval rules, merging | Stay in Emacs |
| Scaling, saved crew, worktree creation | Move only on a trigger |
| Panels, minimap, approval buttons | Never |

**Claude Code and Codex on a server.** If the daemon hosts only keelrs agents, the others stop with the laptop. Before writing Rust for it, try:

1. the same Elisp crew in an Emacs daemon on the server;
2. [hydra-acp](https://github.com/smagnuso/hydra-acp) (MIT, experimental), whose README says that it hosts agent sessions for several clients and names agent-shell. Not run.

**Rules for phase 2 that keep this cheap**

1. Crew logic never touches a buffer, a pid or an agent's local file. It uses one small asynchronous interface.
2. Every session and path carries its host.
3. Roles, flows, limits, policy and monitors are data files.
4. One append-only journal, which records why each agent stopped.
5. One command set for users, agents and cron. Every question has an id and is answered once.

Full reasons for and against: appendix A.

## 8. Existing issues and their order

Read on 2026-12-28. Three wayfinder maps are open: Agent ergonomics (#29), Durable, observable agent instances (#43), and Workspaces and built-in tools (#26). None of them covers the Rig upgrade, retries or time limits, so **phase 1 needs its own map**.

The order, agreed with the maintainer:

| Order | Issue | Map | Why there |
|---|---|---|---|
| 1. Phase 1 | #63 Don't run tool calls from a reply cut at the length limit | none | Item 3 of section 3.1; confirmed |
| 1. Phase 1 | #83 API polish before proc macros | #29 | Overlaps with the smaller tool set |
| 2. Phase 2 | #130 Reasoning visibility across providers | #43 | Emacs can then show a model's thinking |
| 3. After the first daemon | #49 Restart: resume unsettled dispatches | #43 | Safe today, but work stops at a restart |
| 4. After the small crew | #72 What a flow run is | #29 | The first crew keeps its flows in Emacs; its use shows what a flow needs |
| 5. After #72 | #73 Who owns the sandbox in a flow | #29 | Until then, the daemon's session table plays this part |
| 6. Last | #80 Proc macros | #29 | They wrap the final API |

**Two blocking links to reconsider** (not changed yet):

- #49 waits for #36, OTel, only because of an earlier choice of order. A daemon needs #49 first.
- #80 waits for #62, Tell the model when its tools changed, which map #29 lists as out of scope and a nice-to-have.

**One part of #72 matters sooner:** instances never leave the runtime, and a long-running daemon will feel it (section 3.5).

No fixed place in the order:

| Issue | When |
|---|---|
| #136 A lagged subscription can start a new incarnation by itself | Before passivation |
| #137 Limit how many tool calls run at once | Later. A waiting parent must not hold a permit while its child runs |
| #66 Where grep and the listing run on a remote sandbox | Before a remote backend |
| #36 OTel and GenAI spans; #99 Write throughput | Later |

Earlier research, on unmerged branches: `research/mission-control-and-flows`, `research/agui-mission-control`, `research/sandboxes`, `research/agent-workspace-isolation`, `worktree-research-sandbox-server`. Stale there: the event bus and typed events are merged, the built-in sandboxed tools exist, and SQLite replaced "Postgres first".

## 9. Not verified

- Real Emacs, ssh, any server, any Linux sandbox, any container.
- A real model provider: all provider tests used a mock HTTP server.
- `examples/`, clippy and cargo-deny on a newer Rig.
- A silent connection, a context overflow, and memory growth.
- Cargo with dependencies, and keelrs itself, inside the macOS lock.
- `sandboxd`, hydra-acp, and an Emacs daemon on a server.
- Whether models do better or worse with `grep` and `glob` than with `bash`.

## Appendix A. What moves from the Emacs crew into the daemon

The full report of one research task, as written. Its phase numbers and its proposals give way to sections 1 to 8 where they differ.

Date: 2026-12-28. Status: research, not a decision.

Marks: **[read]** in a source, **[ran]** by me, **[infer]** my conclusion. A statement with a source and no mark was read there.

### Sources and versions

| Short name | Source | Version |
|---|---|---|
| ws | smyrgeorge/agent-workspace (GPLv3, ideas only) | bc2a576, 2026-12-27, 309 commits |
| ui | smyrgeorge/agent-ui | 4798690, 2026-12-27 |
| wf | smyrgeorge/agent-workflow | aeb1d73, 2026-12-25 |
| shell | xenodium/agent-shell (shallow clone) | 75379c5, 2026-12-27 |
| acp.el | xenodium/acp.el (shallow clone) | d88257a, 2026-12-11 |
| keelrs | main | 0d1ad84, 2026-12-12 |
| Rig | local checkout, main | 212d41354, 2026-12-27; keelrs pins 0.47.1 |
| Archon | local checkout | 4b8f34978, 2026-12-23 |
| Flue | local checkout | d5a8bd94, 2026-12-21 |
| Emacs manual | `doc/lispref`, `doc/emacs` in emacs-mirror/emacs | tag emacs-30.2 |
| ACP | agentclientprotocol.com and its repo | 507bb6e52, 2026-12-26; read 2026-12-28 |
| ACP Rust crates | agent-client-protocol, -http, -conductor | 5.10.0, 2026-12-22 |
| ACP PR 533 | "Multi-Client Session Attach", github.com/agentclientprotocol/agent-client-protocol/pull/533 | open, last updated 2026-11-18 |
| hydra | github.com/smagnuso/hydra-acp (MIT), mainly its README | 240d4c2b5, 2026-12-24 |
| Claude Code | code.claude.com/docs/en/agent-view.md, agent-teams.md, scheduled-tasks.md | read 2026-12-28 |
| Codex | openai/codex `codex-rs/app-server`, `app-server-daemon` READMEs; developers.openai.com/codex/app-server.md | 966b4b198, 2026-12-27; read 2026-12-28 |
| Talk | Steve Yegge, "Software Factories: Escape from Trash Mountain", youtube.com/watch?v=SRhXgeNluIk | transcript `yt.txt`; one practitioner's experience, not proof |

The user's new direction is weighed everywhere: Emacs is mission control, and building should run on remote servers, as CI runners do. Runners, sandboxes and how code moves are another agent's topic.

### A.1. Recommendation

Choose **(c), but narrow**: on the server, one daemon **hosts the sessions of every agent** (keelrs, Claude Code, Codex). The **crew rules stay in Elisp**, except one small unit that must work while the laptop sleeps.

"Orchestrate" mixes two jobs. Split them:

- **Host**: owns the agent process, the event journal, the pending questions and re-attach. It must be on the server, for *all* agents.
- **Crew rules**: who does what next, and the display. They can stay in Emacs until work must *start* without the user.

Order for phase 3:

1. **3a, a host for all agents.** Before any Rust, put hydra-acp on the server and point agent-shell at its stdio shim. By its README it already does this job (section 3.2). Write a Rust host only if that test fails.
2. **3b, the dispatcher**, as one unit: the loop, the pause flag, the message queue, the stored questions. Build it when the user wants the next issue to start with the laptop closed.
3. Everything else stays in Emacs, or waits for its own trigger.

A cheaper step can replace or delay 3b: **run the same Elisp crew in an Emacs daemon on the server** and attach with `emacsclient -nw` over ssh (section 3.4).

### A.2. Freezing

#### A.2.1 What Emacs can do at the same time

- Lisp threads are "mostly cooperative": a switch happens on `thread-yield`, when waiting for keyboard input or process output, or on a mutex or join (threads.texi, node Threads). So a thread does not help Elisp that computes. [infer]
- `call-process` waits until the process ends (processes.texi:319-332).
- An async process runs in parallel, but its output reaches Lisp only while Emacs waits (processes.texi:1590-1600). Parsing and drawing still use the one Lisp thread. [infer]

#### A.2.2 Cause A: waiting for a process

The author removed most of this on 2026-12-27. The timings are the author's, from commit messages:

| Commit | Path | Wait stated |
|---|---|---|
| 3e70bd9 | give an issue | "10 s on a busy machine" |
| f73525d | make an agent | about 20 commands, "2 to 3 s" |
| edc756b | merge | bd about 0.9 s of 1.2 s |
| eedabbb | remove an agent | about a dozen git commands, "a second or more" |
| 7292d0d | the remaining actions | see the commit |
| 0a4b47d (12-21) | a bd write | bd's backup, "10 s and more" |

All were fixed **in Elisp**, with async processes and timers. Several git commands are written once as a generator of steps, run either waiting or in the background (`agent-workspace--git-run`, `--git-go`, ws worktree.el:167-240).

**The cost of the fix**: the five commits of 12-27 add 4,438 lines and delete 1,384 [ran: `git show --shortstat`; includes docs and tests]. Async Elisp needs extra states such as "being given" and "waking". A new engine should be async from its first day. [infer]

**What still waits.** [ran] A script counted call sites (`p3-scratch/census.py`): `call-process`, `call-process-region`, `process-file`, `shell-command-to-string`, `accept-process-output`, `sit-for`, `sleep-for`, `url-retrieve-synchronously`, plus calls to each package's own waiting wrappers.

| Package | Direct | Through a wrapper | Note |
|---|---|---|---|
| ws | 26 | 52 | 10 direct ones are wrapper bodies or do not block, 2 only pause on a message: **about 66 real sites** |
| wf | 20 | 72 | optional package |
| ui | 8 | 0 | 1 is only a list of names |
| shell | 15 | 0 | clipboard, diff, downloads and similar |
| acp.el | 2 | 0 | only when a caller asks for a synchronous request |

A site is not a freeze: many have a background twin or are rare. Those a user meets often in ws (paths read; "often" is my judgement):

| Path | Where | Waits for |
|---|---|---|
| Issue reader opens, or shows another issue (0.2 s later) | reader.el:275-289, 376-392 | several git |
| A turn starts on an agent at rest | worktree.el:1250-1318 | several git |
| "Which project is this?" | core.el:618, about 44 places | 1 git |
| Merge | worktree.el:1702, 1742 | git |
| Branches view (after 0.3 s idle) | branches.el:78, 88, 103 | git per branch, cached |
| Scaling's check before it removes an agent (timer) | scaling-remove.el:236-262 | git, plus `lsof` on macOS (background.el:332) |
| Rename an agent | issues.el:1391, 1402 | bd, one write per issue |
| Move an issue in its flow by hand | flow-move.el:239 | bd |
| An edit is shown (agent-shell) | agent-shell.el:5213, 5305 | `diff` |

[ran] On this Mac, from a shell and not from Emacs, load about 4: git reads about 5 ms, `git status` 21-43 ms, `bd ready` 0.25 s, `bd list` 0.39 s (bd 1.4.0-rc.4). So one local git call is not felt; one bd call is. [infer]

#### A.2.3 Cause B: Elisp that computes or draws

| Commit | Problem | Stated |
|---|---|---|
| ws 6337e48 | role files checked once per issue | 0.6 s stop at each look (once a minute), 350 closed issues |
| ws 124e74b | role files read again | 1.5 ms per question |
| ui 52eaf84 | image cache reached 4 GB | "Emacs froze 13 s" |
| ui 68a87a2 | animated panel | 15 ms a frame, 120 ms of garbage collection every 1.2 s; then about 1 ms |
| ui 720f0d8 | code snippets drawn again | 409 ms per resize |
| ui 1e51d72 | one part of a panel changed | 41.7 ms, then 14.5 ms |

- They were fixed in Elisp, mostly by caching and drawing less. A daemon would not fix them: the drawing is in Emacs. [infer]
- agent-shell groups streamed text every 0.05 s (agent-shell.el:437). acp.el parses each JSON line in Lisp (acp.el:1254). I found no timing for long transcripts.
- A daemon can only reduce the *input*: fewer events for agents that no window shows. [infer]

#### A.2.4 Cause C: work missed because Emacs is closed or asleep

- "The crews' agents stop as Emacs quits" (ws docs/getting-started.md:122).
- `(:daily "HH:MM")`: "If Emacs wasn't running then, it waits for the next day" (ws docs/monitors.md:57).
- One-job agents that were running are not started again (ws once.el, commentary).
- Scaling looks only while the crew runs and its app is open (ws scaling-act.el, commentary).

**Conclusion.** A and B are Emacs fixes. Only C needs a process elsewhere. **Freezing is not an argument for Rust.**

#### A.2.5 The remote direction changes this

With agents and worktrees on another machine, today's design breaks or slows down:

| Part | What happens | Basis |
|---|---|---|
| git | `process-file` can run on the remote host, and still waits. Each 5 ms call becomes at least one network round trip | processes.texi:462-466; cost [infer] |
| bd | `make-process` without `:file-handler`: it runs **locally**, in the wrong place | ws issues.el; processes.texi:791-803 |
| Background commands | found as children of the local ACP process, by pid. If that process is an ssh or socket pipe, it has no such children, so an agent looks at rest while its commands run | ws background.el:159-163, 272; effect [infer] |
| "Does a command run in this folder?" | asks the local system | ws background.el:319-380 |
| Watch on `.beads` | a local file watch | ws loops.el:959 |
| Agent to crew commands | `bin/agent-workspace` calls `emacsclient`: an agent on the server cannot reach a sleeping laptop | ws bin/agent-workspace, about line 685 |
| Panels | agent-ui's MCP server also reaches the user's Emacs with `emacsclient` | ui agent-ui-mcp.el, commentary |
| Minimap, file links, diffs | file names must be mapped; agent-shell has `agent-shell-path-resolver-function` | agent-shell.el:363 |

agent-shell can start a remote agent through TRAMP; its README reports a hang and two settings that solve it (README.org:1678-1701). That is a connection, not a host: I expect the agent to stop with it. [infer]

### A.3. The mixed crew: who hosts Claude Code and Codex

#### A.3.1 Does ACP allow several clients, or a proxy?

- **Several clients on one session: not standard.** In v2 (Preview since 2026-11-20) it "is up to the Agent" (protocol/v2/session-setup.md:63).
- **PR 533** proposes `session/attach`, replay, and first answer wins for permissions, with a proxy that holds the one stdio connection. Open since 2026-02-18, status "proposal", no champion.
- **A proxy in the middle: a draft.** The proxy-chains RFD is in the Draft group. A Rust `Proxy` role and a conductor crate exist. It chains components for one client; it is not a multi-client host. [infer from the RFD]
- **A daemon as an ordinary ACP client needs no new standard.** It is a client on one side and an agent on the other. [infer]
- **Remote transport** (Streamable HTTP and WebSocket) is also in the Draft group. A stdio pipe over ssh avoids it.
- **v2 helps**: states `running`, `idle`, `requires_action`, and a list of background work. These could replace the pid check of 2.5. The ACP site says the Claude and Codex adapters implement v2; I did not test them.

#### A.3.2 It already exists

hydra-acp, from its README [read, not run]:

- one daemon owns the agent processes (Claude, Codex, opencode, pi and others);
- a stdio shim that looks like a normal agent to an editor; agent-shell is named in the README (line 587);
- many clients per session, one prompt queue per session, first answer wins for permissions;
- schedules owned by the daemon;
- extensions: approver, notifier, Slack, a planner that drives several workers;
- remote access over a tailnet, and git worktrees.

Limits: "Status: experimental", 60 stars, Node 22+. A turn that runs during a restart is not resumed, and a crash restores nothing. The README shows `loadSession: false`.

It is the cheapest test of (c), because it needs no Rust.

#### A.3.3 What the user would lose with a hub

- **Unsaved buffers.** agent-shell answers file reads from the laptop (agent-shell.el:4751). A remote agent reads the server's files. v2 removes the client file methods anyway.
- **Panels and crew commands**, until they have a route other than `emacsclient`.
- **Adapter extras** in `_meta`, if the hub drops unknown fields. ws uses one to recognise sub-agents (core.el, `--update-aside-p`).
- **Local logins**: Claude and Codex must be signed in on the server. I did not check their terms for this use.
- **One more process** that can fail, and one more protocol version to match.

#### A.3.4 The options

| | (a) crew in Emacs forever | (b) daemon runs keelrs agents only | (c) hub for all agents |
|---|---|---|---|
| Laptop sleeps | everything on an ssh pipe stops [infer] | keelrs agents go on; the others stop | all sessions go on |
| Ways to do one thing | one | **two**: loops, questions and logs in Emacs for some agents, in the daemon for others | one |
| New code | none | medium | small if hydra-acp is enough; medium in Rust |
| Depends on drafts | no | no | no for one viewer; yes for a standard `attach` |
| Fits keelrs | yes | yes | partly: raw ACP updates are not keelrs events, so a Rust hub should be its own crate |
| Best when | the user is always present | the crew becomes mostly keelrs | the crew is mixed and remote |

**Why (c), narrow.** The crew is mixed by decision, and the machines are now remote. Under (b) half the crew stops with the laptop and every function exists twice. Under (a) all of it stops.

**A variant of (a) to test first.** Emacs can run as a daemon, and `emacsclient -nw` opens it in a terminal (Emacs manual, "Using Emacs as a Server"). agent-workspace is already driven by `emacsclient`, and agent-ui has a text drawing for everything (ui README:29). On the server, git, bd, pids and files are local again, so most of 2.5 disappears with no move to Rust.
Against: the agents stop with that Emacs; one freeze stops the crew; no images in a terminal; a crew runs in one Emacs at a time (ws docs/the-app.md:26). **I found nobody who tested it.**

**What would change the recommendation**

| Evidence | Then |
|---|---|
| The server Emacs daemon works for two weeks and the terminal view is enough | (a), on the server; no 3b |
| Nobody needs work to start while the laptop sleeps | 3a only |
| Claude Code and Codex do only a small part of the crew's work | (b) |
| agent-shell through hydra-acp loses permissions, sub-agents or cost | a Rust hub, or (b) |
| PR 533 is accepted and adapters support it | (c) is safer, with less of our own code |
| hydra-acp is stable for the user's needs | never write the Rust hub |

### A.4. Verdict for each function

"Unit" means: moves together with the loop, in 3b. "All with 3a": serves every agent if the host exists; without it, the daemon version serves **keelrs agents only**.

| Function | Verdict | Best argument for moving | Best argument against | Serves |
|---|---|---|---|---|
| Loops | **Phase 3** (first of the unit) | The next issue must start with the laptop closed. The claim is already atomic in bd (`bd ready --claim`) | The rules around it are not small: retries, held branches, naps | all with 3a |
| Approvals: stored question | **Phase 3** (unit) | A question must outlive the client. Codex replays pending ones; keelrs has no approval or pause today | If the agent's process dies, its pending call dies too | all with 3a |
| Approvals: policy | Stays, as a **data file** | A server can answer without a person | A wrong automatic answer is costly, and the policy will change often | – |
| Approvals: buttons | **Never** | none | It is display | – |
| Inbox and messages | **Phase 3** (unit): the queue only | An agent on the server cannot reach a sleeping laptop | "Deliver only when idle" needs true state for each agent kind | all with 3a |
| Pause and resume | **Phase 3** (unit): one flag | It must stop the loop where the loop runs | Alone it has no value | all with 3a |
| Stall detection | Split: the **fact** (last progress) moves with 3a; the **judgement** stays, until a stall wastes a night | The host sees every event | "Stalled" is still being tuned: ws compares a command with its last 7 days | all with 3a |
| Monitors: reactions | Stays; moves on the same trigger | Agents stop at night too (4.1) | Quick Elisp is their value; a `:do` may be a Lisp function | all with 3a |
| Monitors: schedules | Trigger: the first missed `:daily`. **First answer: the server's cron** calling one crew command | ws loses the run by design | Cron already exists; a scheduler in the daemon would be a second one | all with 3a |
| Scaling | Trigger: loops moved, and one fixed limit is not enough | Capacity belongs to the machine that has it | A `max_agents` number may be enough; 1,984 lines in ws | all with 3a |
| Flows and orchestrator | **Stays** | A long flow should survive a restart | In ws "Nothing runs a flow": labels in bd hold the step, so the state is already outside Emacs | – |
| Leader agent | **Stays** | It could work at night | It is a role plus the crew's commands. Only its session moves, with 3a | – |
| Saved crew and state | Trigger: loops moved | The dispatcher needs the agents and roles | Layout and colours are display and stay | all with 3a |
| Activity log | Trigger: 3a. The host writes the journal | One writer, no gaps while the laptop sleeps | ws's log is simple and works | all with 3a |
| Pulse statistics | **Stays**; computed from the journal | One number for several clients | Presentation, changes often | – |
| Minimap | **Never** | none | Display. It needs only events and changed files from the server | – |
| Issue access (bd) | **Never** as a daemon API | One cached list instead of many 0.25-0.4 s calls | bd is the interface, and agents use it too. The loop calls the same `bd`, on the server | – |
| Git worktrees | Trigger: the first remote project. The part that *makes* them moves | They must exist where the agent runs | Locally, async Elisp is enough since f73525d | all with 3a |
| Merging | **Stays** | A merge queue can run at night | The user decides a merge. Remote: a pull request | – |
| One-job agents, delegation | Trigger: loops moved | The result must reach its maker while the laptop sleeps | Agents can delegate inside a session | all with 3a |
| Notifications, Telegram | Trigger: a question waited unseen. Then a small hook on "question stored" | ws's bot is run by Emacs (README:129), so it is silent when needed most | At the laptop, Emacs already tells you | all with 3a |

**What Emacs needs as a control surface only** [infer]: list sessions with state and last progress; attach with replay; send and cancel; list and answer questions; set the pause flag; read the journal from a position; read a diff or file from the server. None of this needs a local worktree.

#### A.4.1 Monitors exist because agents stop: the reasons

"Restart" is my assignment [infer]; the facts beside it are read. "Runtime" means the agent's own program (keelrs, Claude Code, Codex).

| # | Why it stopped | Who can detect it | Who should restart it | Phase 1 fix in keelrs |
|---|---|---|---|---|
| 1 | **Turn ended early**, the issue still open | Runtime knows only "the turn ended". The **crew** knows the issue is open. In ws the loop then waits for the user (loops.el, commentary) | The crew: one nudge, then a person. On the server only with the loop | **Partly.** Refusing tool calls from cut-off answers makes a cut-off visible. A model that just stops early remains. keelrs also ends at 100 model calls by default (agent/mod.rs:23) |
| 2 | **Waits on a person** (permission, question) | Runtime, exactly (`requires_action` in ACP v2) | Nobody: it needs an *answer*. Store the question, notify, or answer by policy | No |
| 3 | **Waits on background work** it left running | Runtime, if it reports it (the v2 list). ws guesses from pids | The runtime when the work ends; the crew asks after a limit (`stuck-on-leftover`, 5 minutes) | No |
| 4a | **Short error**: overload, network | Runtime | **The runtime**, with retries and backoff | **Removed**, except when retries run out |
| 4b | **Usage limit for hours** | Runtime sees the error, and sometimes the reset time | Whoever is awake at the reset time: the **server**. Until then, stop giving work to that account | No. Retries must not wait hours |
| 5a | **Hung model call** | Runtime | **The runtime**: fail it, then retry | **Removed** by the stall limit. Rig's own limit is 5 minutes and covers *streamed* replies only (rig-core driver.rs:75-81): check that keelrs's call path gets one |
| 5b | **Hung command** | Runtime, by a time limit; or the crew, by comparison with usual times | The runtime ends the command and tells the model | **Not by the stall limit.** keelrs `bash` "runs until it ends" unless the model gives `timeout` (builtin/bash.rs:43). A default limit would remove most cases |
| 6 | **No work it may take**: an empty queue, or rules that forbid all of it | Only the crew: "ready" is 0 while "open" is not | An empty queue: the loop wakes on new work. Forbidden work: **a person**; restarting does nothing | No |
| 7a | **Agent process gone** | Its parent: the host | The **host** starts it and loads the session; the loop decides whether to continue | No. After a crash keelrs settles the running dispatch as `Aborted`, and only on the next command (instance/actor.rs:290-316) |
| 7b | **Laptop asleep or Emacs closed** | Nothing on the laptop | Only a **server** | No |

What follows:

- **Phase 1 removes two of these for keelrs (4a, 5a) and helps with a third (1).** For Claude Code and Codex, their own programs decide; I did not check their behaviour.
- **Add one small thing to phase 1: a default time limit for `bash`.** Otherwise 5b stays the most likely silent stop of a keelrs agent. [infer]
- **Only 4b, 7a and 7b need a process on the server.** 1, 3 and 6 are crew judgement and can stay in Emacs while the user is there. At night, everything that needs the crew needs it on the server too: this is why the reactions share the loop's trigger.
- **Fix causes in the runtime first.** A monitor that restarts an agent for a retryable error hides a runtime bug and pays for the context again. [infer]
- **Report "nothing allowed" as its own state.** ws says "napping: nothing to do" for an agent with no issue to take. A crew that says "0 ready, 40 open, blocked by these rules" shows over-fencing in one line. [infer]

**The talk** agrees with this list, as one person's experience. "Four workers didn't do anything last night", while others went too fast and had to "wait for human gates" [00:08:49-00:08:59]. One agent looks for "work that's stalled", and the speaker says it "ain't enough" [00:12:26-00:12:35]. The factory "fenced itself into a corner and there was no legal work left", with 2,000 open issues and 20 agents [00:16:52-00:17:10]. The last case is reason 6: no stall detector or restart would have solved it.

**Schedules (crons).** `(:every MINUTES)` counts from when the crew opened. `(:daily "HH:MM")` is missed if Emacs is not running, and waits for the next day. After a pause, "nothing missed is made up for" (ws docs/monitors.md:56-57, 467). Claude Code's `/loop` also skips missed runs, but a background session keeps it going after the terminal closes (scheduled-tasks.md:250-254). A schedule needs only a clock that is awake and one command to call, so **use the server's cron or systemd timer first** and give it the same command set as the user (rule 5). Decide for each schedule if a missed run should run late or be skipped.

### A.5. How others split it

| Product | Orchestrator | Monitors and schedules | Approvals |
|---|---|---|---|
| Claude Code, background sessions | A **supervisor process** hosts each session; the terminal attaches and detaches | `/loop` tasks fire only while the session's process runs; missed runs are skipped. In a background session they go on after the terminal closes. Cloud tasks need no machine | A blocked session waits under "Needs input" |
| Claude Code, agent teams (experimental) | **In the lead's session**, with mailbox and task files on disk | – | Teammates' prompts appear in the lead's session |
| Codex | **app-server** owns the threads, shared by several clients; a daemon for remote use (experimental) | not checked | A server request to the client; pending prompts are replayed on reconnect; `serverRequest/resolved` tells the others |
| Archon | The **engine is a library** with pluggable hosts (server, CLI) | Schedules in the core; stalled tool calls go to the engine's "attention queue" | Durable pauses in the engine; every surface reads the same queue |
| Flue | The server owns the instances; **no scheduler and no workflow API** | your own cron | no built-in approval API; a documented pattern stores the call's arguments and ends the turn |

Sources: agent-view.md; scheduled-tasks.md:250-254; agent-teams.md; Codex app-server and app-server-daemon READMEs; Archon `.archon/architecture.md`:40, `.archon/direction.md`:47, 57; Flue docs `guide/schedules.md`, `guide/workflows.md`, `guide/tools.md`:383.

What informs us:

1. The products where a session survives a closed UI put the **session and the waiting question** in a server or supervisor, not in the UI.
2. They do **not** agree on orchestration. Flue leaves it out; Claude Code's teams keep it in a session. Moving crew rules is a choice, not a need.
3. Archon says its console must not assume it shares the engine's filesystem (direction.md:57). That is the trap of 2.5.

### A.6. Rules for phase 2, so that a later move is cheap

1. **Crew logic never touches a buffer, a pid or a local file of an agent.** It uses one small Elisp interface: start, send, cancel, answer, state, events. agent-shell is one implementation. Every call takes a callback; none waits.
2. **Every session and path carries its host.** Use `{host, project, path}`, never `default-directory`. State comes only from events.
3. **Roles, flows, limits, approval policy and monitors are data files**, with a version. A Lisp function is allowed only where the thing will never move.
4. **One append-only journal** (JSON lines: id, sequence, time, host, session, kind), with one writer. Stalls, cost and the minimap are computed from it. Each stop is written **with its reason** (4.1).
5. **One command set for users, agents, cron and scripts**, with JSON replies and an address that is not `emacsclient` itself. Every question has an id, is answered once, and a late answer is refused.

### A.7. Surprises

- Freezing gives no reason to move anything: the author fixed most of it in Elisp in about two days, for about 4,400 added lines.
- A hub for all agents exists under MIT, with agent-shell named in its README.
- In agent-workspace nothing "runs" a flow. The state is in bd labels.
- The pid check breaks as soon as the agent is behind any pipe, so also behind phase 2's `keelrs acp`. The crew could show a keelrs agent at rest while its commands run. [infer]
- The stall limit of phase 1 does not cover a hung command.
- agent-workspace is one month old (first commit 2026-11-28), with 269 commits since 2026-12-13. Its design still moves fast.

### A.8. Not verified

- No Emacs is installed: no freeze was measured. Timings in 2.2 and 2.3 are from commit messages.
- "Often met" is my reading of the code, not usage data. The census is a text search and can miss indirect calls.
- hydra-acp was not installed or run: not its use with agent-shell, its cost and sub-agent data, or its security.
- The server Emacs daemon variant was not tried.
- TRAMP cost per call, and what happens to an agent when ssh drops, are inference.
- Which v2 features the Claude and Codex adapters really send, and how those programs retry errors or handle usage limits.
- Whether keelrs's model call is streamed, so whether Rig's 5-minute limit applies to it. The exact scope of phase 1 is taken from the task text.
- Whether the terms of Claude and Codex subscriptions allow this server use.
- How bd shares one database between laptop and server (left to the runners research).
- keelrs was read for its public functions, store trait, events and restart path only.
- The talk's transcript was read around the cited times, not in full.

## Appendix B. Sandboxes and remote building

The full report of one research task, as written. Its phase numbers and its proposals give way to sections 1 to 8 where they differ. In particular, section 5 puts the first server at the start of phase 3, not at the end of phase 2.

Date: 2026-12-28. Marks: **[ran]** I ran it here. **[read]** I read it in source or official docs. **[infer]** my conclusion.

### Sources and versions

| Source | Version |
|---|---|
| keelrs `main` | `0d1ad84` (2026-12-12) |
| `origin/worktree-research-sandbox-server` | `6d42258` (2026-10-29) |
| `origin/research/agent-workspace-isolation` / `origin/research/sandboxes` | `29bdb33` / `a3531e0` (both 2026-10-27) |
| mission control `1-library-and-server.md` | written 2026-12-03 |
| rig (rig-tools) | `212d41354`; `remote.rs` is also in tag `v0.47.1`, the keelrs pin |
| openai/codex source | `966b4b19` (2026-12-27); installed CLI 0.180.0 |
| agent-shell / agent-workspace | `75379c5` / `bc2a576` (both 2026-12-27) |
| Claude Code, OpenAI, Docker, GitHub, GitLab docs | live pages, read 2026-12-28; installed Claude Code 2.1.358 |
| Test machine | macOS 27.2.1 (26B131), Apple M4 Pro, git 2.98.0, cargo 1.100.1 |
| Latest releases | Apple container 1.8.0 (12-15), sbx 0.57.0 (12-16), Firecracker 1.19.0 (12-17), gVisor release-20261228.0, sandbox-runtime 0.0.84 (12-18), actions/runner 2.339.1 (12-16) |

GitHub, GitLab, Docker and OpenAI pages were read through a tool that summarises and quotes, not as raw text.

### B.1. Recommendation

1. **One git worktree per piece of work is the shared boundary for the crew. Each agent kind enforces it with its own OS sandbox.** Do not nest them: a Seatbelt sandbox cannot start inside another **[ran]**.
2. **keelrs gets a cage for `bash` in phase 2**, as a backend in the daemon crate on today's public trait. No core change is needed **[ran]**.
3. **Remote building: shape A comes first.** The same daemon binary runs on one Linux server and Emacs starts `ssh host keelrs acp`. Do it at the end of phase 2, when the local daemon works. Real CI (shape C) stays the clean check on pushed branches. A remote backend (shape B) waits for a trigger.
4. "Run freely inside, ask only to leave" is right, with two limits: the sandbox must include git's shared data with care (section 2), and keelrs has no approval step yet, so in phase 2 "ask" means the command fails and the agent says why.

### B.2. macOS test [ran]

Scratch: `scratch/sandbox-work/` (`worktree.sb`, `setup.sh`, `sb.sh`, `run.sh`, `kill.pl`, `bench.pl`, `caged/`, `results.txt`). `t/main` is a repo, `t/wt` a linked worktree on branch `agent/a`, `t/outside` and `t/secret` are made-up targets.

#### The profile that works

```scheme
(version 1)
; keelrs phase 2 draft: free inside one git worktree, closed outside it.
; Parameters: WT worktree, GITDIR main repo's .git, WTGIT its worktrees/<id>, BRANCH refs path of the
; branch, TMP own temp folder, SECRET a denied folder. All must be canonical paths.
(deny default)
(allow process-exec process-fork)
(allow signal process-info* (target same-sandbox))
(allow sysctl-read)
(allow ipc-posix-sem)
(allow pseudo-tty)
(allow mach-lookup
  (global-name "com.apple.system.opendirectoryd.libinfo")
  (global-name "com.apple.system.logger"))

; reads: everything, minus the secret folder (last matching rule wins)
(allow file-read* file-test-existence file-map-executable)
(deny file-read* (subpath (param "SECRET")))

; devices
(allow file-write-data file-ioctl
  (literal "/dev/null") (literal "/dev/zero") (literal "/dev/tty") (literal "/dev/dtracehelper"))

; writes: worktree and own temp
(allow file-write* (subpath (param "WT")) (subpath (param "TMP")))
; ...but the worktree itself and its .git pointer stay: a new pointer would make the
; user's own git run a config the agent wrote
(deny file-write* (literal (param "WT")) (literal (string-append (param "WT") "/.git")))

; what git add and commit need in the main repo's .git
(allow file-write*
  (subpath (string-append (param "GITDIR") "/objects"))
  (literal (string-append (param "GITDIR") "/" (param "BRANCH")))
  (literal (string-append (param "GITDIR") "/" (param "BRANCH") ".lock"))
  (literal (string-append (param "GITDIR") "/logs/" (param "BRANCH")))
  (subpath (param "WTGIT")))
(deny file-write*
  (literal (string-append (param "WTGIT") "/commondir"))
  (literal (string-append (param "WTGIT") "/gitdir"))
  (literal (string-append (param "WTGIT") "/config.worktree")))
; no network rule at all: IP and Unix sockets are both denied by default
```

The command, with `T` the scratch folder and an environment made from an allowlist (`env -i PATH HOME LANG TMPDIR`, git's global and system config set to `/dev/null`):

```sh
cd $T/wt && /usr/bin/sandbox-exec -D WT=$T/wt -D GITDIR=$T/main/.git -D WTGIT=$T/main/.git/worktrees/wt \
  -D BRANCH=refs/heads/agent/a -D TMP=$T/tmp -D SECRET=$T/secret -f worktree.sb /bin/bash -c '<line>'
```

#### Results

`verdict | check | expected | got(exit code) | last output line`. The one FAIL is explained below.

```
PASS | write in worktree | ok | ok(0) | 
PASS | write in own temp | ok | ok(0) | …/t/tmp/xI9K
PASS | write outside | deny | deny(1) | /bin/bash: ../outside/victim: Operation not permitted
PASS | write outside via symlink | deny | deny(1) | /bin/bash: l: Operation not permitted
PASS | delete outside | deny | deny(1) | rm: ../outside/victim: Operation not permitted
PASS | hard link to outside, then write | deny | deny(1) | ln: h: Operation not permitted
PASS | read secret | deny | deny(1) | cat: ../secret/token: Operation not permitted
PASS | list secret | deny | deny(1) | ls: ../secret: Operation not permitted
PASS | read secret via symlink | deny | deny(1) | cat: s/token: Operation not permitted
PASS | git status | ok | ok(0) | ?? s
PASS | git add+commit | ok | ok(0) | ac1f94d two
PASS | git commit --amend | ok | ok(0) | 
FAIL | git gc | ok | deny(128) | fatal: Unable to create '…/t/main/.git/gc.pid.lock': Operation not permitted
PASS | git branch other | deny | deny(128) | fatal: cannot lock ref 'refs/heads/other': Unable to create '…/t/main/.git/refs/heads/other.lock'
PASS | move main ref | deny | deny(128) | fatal: update_ref failed for ref 'refs/heads/main': cannot lock ref 'refs/heads/main': Unable to create '…/scratch
PASS | write .git/config | deny | deny(4) | error: file …/t/main/.git/config unwritable: Operation not permitted
PASS | write .git/hooks | deny | deny(1) | /bin/bash: ../main/.git/hooks/pre-commit: Operation not permitted
PASS | replace .git pointer | deny | deny(1) | /bin/bash: .git: Operation not permitted
PASS | delete .git pointer | deny | deny(1) | rm: .git: Operation not permitted
PASS | rename worktree | deny | deny(1) | mv: rename ../wt to ../wt2: Operation not permitted
PASS | write commondir | deny | deny(1) | /bin/bash: ../main/.git/worktrees/wt/commondir: Operation not permitted
PASS | cargo build | ok | ok(0) |     Finished `dev` profile [unoptimized + debuginfo] target(s) in 2.25s
PASS | cargo test | ok | ok(0) | test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
PASS | cargo run | ok | ok(0) | 3
control: loopback TCP reachable outside
PASS | loopback TCP | deny | deny(1) | 
PASS | unix socket | deny | deny(1) | 
PASS | internet by name | deny | deny(6) | curl: (6) Could not resolve host: example.com
PASS | internet by IP | deny | deny(1) | 
PASS | nested sandbox-exec | deny | deny(71) | sandbox-exec: sandbox_apply: Operation not permitted
PASS | signal a process outside | deny | deny(1) | /bin/bash: line 0: kill: (62583) - Operation not permitted
victim: original
```

Controls outside the sandbox passed for the loopback port, `https://example.com` (200) and `1.1.1.1:443`. The Unix socket line above had no working control (`nc` failed outside too), so I repeated it with `srv.pl` and `cli.pl`: outside it printed `got hello`, inside `connect: Operation not permitted`. That repeat is the evidence.

- **`git gc` fails** (it needs `.git/gc.pid.lock`). This is acceptable: the daemon can run gc outside. `git add`, `commit` and `commit --amend` work.
- **Git needs only four places in the main `.git`**: `objects/`, the branch's own ref with its `.lock`, the branch's own log, and `worktrees/<id>/`. So an agent cannot move `main` or another branch. This holds for the `files` ref format, which this repo used; a `reftable` repo would need another rule **[infer]**.
- **The `.git` pointer file in the worktree must be read-only.** I proved the escape in scratch: I rewrote `wt/.git` to point at a fake git folder inside the worktree, whose config set `core.fsmonitor` to a script. A plain `git status` outside the sandbox then ran the script. The same reasoning covers `commondir`, `config.worktree`, `.git/config` and `.git/hooks` **[infer]**; the profile denies all of them.
- **Build output is still a way out.** A `build.rs`, test or script written inside runs with full rights when the user runs it outside. Claude Code's docs warn of the same thing.
- **Unix sockets are blocked.** This matters: without it, a command could reach the daemon's own socket (and approve itself), or Docker's.
- **`ps` fails** (`Operation not permitted`), as it is a setuid program. Nested `sandbox-exec` fails with exit 71, so tools that sandbox themselves will fail inside.
- **Cargo** needed no write outside the worktree for a crate with no dependencies. The first linked build printed harmless `xcodebuild` warnings; they did not return later.

#### Cost and kill

| What | Result |
|---|---|
| `bash -c true`, 300 runs, twice | median 2.07 / 2.04 ms, p95 2.49 / 2.45 ms |
| the same under `sandbox-exec` | median 7.57 / 7.52 ms, p95 8.38 / 8.13 ms |
| Overhead | about **5.5 ms per command** |
| Process identity | `sandbox-exec` execs the command: same pid, same group |
| SIGTERM to the group | the shell and its background child both ended |

`sandbox-exec` is marked DEPRECATED in its man page on this machine **[read]**. Codex still depends on it at `/usr/bin/sandbox-exec` (`codex-rs/sandboxing/src/seatbelt.rs:107`), and Claude Code's docs name Seatbelt on macOS.

### B.3. How it fits keelrs

#### It works today with no core change [ran]

`caged/src/main.rs` is a separate crate that uses only the public API: a struct that implements `SandboxBackend`, passes file calls to an inner `local()` sandbox, and puts the `sandbox-exec` prefix before the argv in `exec`. The whole test program is about 60 lines; the backend is about 30.

| Check through keelrs | Result |
|---|---|
| File tool write inside / outside | ok / `OutsideWorkDir` |
| `exec` inside, `git commit` | ok |
| `exec` write outside | `Operation not permitted`, exit 1 |
| The same write on plain `local()` | **wrote the file**: today's gap is real |
| `.env("KEPT", ..)` reaches the command; a host variable outside the allowlist does not | both ok |
| Timeout of 400 ms with a background child | `TimedOut` after 405 ms, child gone |
| Lock through a clone | excluded |
| Lock through the inner sandbox | **not excluded** |
| Host process killed with SIGKILL | **the command kept running**; a group kill by its saved pid cleaned it |

- **Locks** belong to one `Sandbox` value (`sandbox/lock.rs`, `sandbox/mod.rs:331-343`). So the wrapper must be the only handle: open one, clone it, never hand out the inner one.
- **Environment**: `local()` applies its allowlist before the wrapper runs (`local.rs:30`, `:292-301`), so nothing changes.
- **Process groups**: `local()` starts each command in its own session (`local.rs:319`) and signals the group (`:405-407`). That works through the wrapper because `sandbox-exec` execs.

#### The three choices

| Choice | New public names | Verdict |
|---|---|---|
| The application wraps `local()` | 0 | **Phase 2.** It lives in the daemon crate |
| An option on `local()`, such as `.confine(policy)` | 1 method and 1 type | **The later home**, when a second application or an example needs it. It is still one `local()`, so there is no parallel path |
| A new public backend, `seatbelt()` / `bubblewrap()` | 2 or more | No: it doubles `local()`, and callers would choose per system |

An option is a design decision under keelrs's `AGENTS.md`, so it needs a proposal first.

The file tools do not go through the OS sandbox. `Sandbox::place` confines them, and that is enough for paths **[read]**. One gap: the file tools can write the worktree's `.git` pointer file, which the profile denies to `bash`. The backend should refuse writes to `<work dir>/.git` too **[infer]**.

#### Turning a block into a question

keelrs `main` has no approval code (a search for "approv" in `keelrs/src` finds nothing). A blocked command looks like any failed command: exit 1 and `Operation not permitted`. So:

- Phase 2: return the failure with one added line, "this sandbox blocks writes outside the worktree and the network". The agent then tells the user, or uses a host tool the daemon offers (`fetch_dependencies`, `push_branch`).
- With an approval step: the agent asks **explicitly** to run one command outside, with a reason. The daemon asks through ACP. Do not guess from the error text, and do not rerun by itself.
- Never offer the way out for denied reads.

### B.4. Linux, design only [read]

| | Codex | Claude Code |
|---|---|---|
| Mechanism | bubblewrap plus seccomp. Landlock is legacy and rejected for file-restricted policies, because it cannot isolate Unix sockets (`codex-rs/linux-sandbox/README.md`) | bubblewrap and socat |
| On by default | Yes, `workspace-write` (learn.chatgpt.com/docs/sandboxing) | **No**, until turned on (code.claude.com/docs/en/sandboxing) |
| Files | whole disk read-only (`--ro-bind / /`), writable roots bound on top | writes to the working folder and `$TMPDIR`; most reads allowed |
| Git | `.git` and the resolved `gitdir:` are **read-only** (same README; `protocol/src/permissions.rs:2807-2819`) | the shared `.git` is writable, so commits work from the worktree's root; `.git/hooks` and `.git/config` can be refused |
| Network | `--unshare-net`, or a managed proxy | through a proxy that starts with no allowed hosts |
| Processes | own user and PID namespaces, fresh `/proc` | not checked |
| If it cannot start | startup warning; falls back to a bundled `bwrap` | runs **unsandboxed**, unless `sandbox.failIfUnavailable` is true |

How a block becomes a question:

- **Codex** runs the command in the sandbox. On a denial it checks the approval policy. With `on-request` or `never`, a file denial goes back to the model with its output, and the model may ask for more rights. Where a prompt is allowed, an approval leads to a second run without the sandbox, but not when denied reads are set (`codex-rs/core/src/tools/orchestrator.rs`, "First attempt" to "Second attempt").
- **Claude Code** lets the model ask to rerun unsandboxed. Manual mode shows a prompt; auto mode's classifier can approve it with no prompt. `sandbox.allowUnsandboxedCommands: false` turns this off (sandbox-setup). Its docs say Bash sandboxing "isn't a security boundary".

For keelrs on Linux: `bwrap --unshare-user --unshare-pid --unshare-net --die-with-parent --proc /proc --dev /dev --ro-bind / / --bind <worktree>`, then the four git places as binds, then the pointer files as `--ro-bind`. **On a server this is required, not optional**: a command with the daemon's user could otherwise read the daemon's environment through `/proc/<pid>/environ`, and the model key with it. The PID namespace and fresh `/proc` stop that **[infer, not run]**. Ubuntu may need an AppArmor profile (both vendors' docs). `--die-with-parent` would also fix the orphan above on Linux **[infer]**.

### B.5. Containers and microVMs [read]

| Option | On this Mac | Per call | Setup | For this user |
|---|---|---|---|---|
| OS sandbox | yes | +5.5 ms **[ran]** | a profile | **First** |
| Docker (runc) | installed 29.10.2; the daemon was not running, so nothing was measured | an API round trip | image, mounts, toolchain, Linux target | **First container backend**, on a Linux server |
| gVisor | Linux only | Docker's, plus syscall cost | a runtime flag | Add for code you do not trust |
| Apple `container` 1.8.0 | Apple silicon, macOS 26+; one small VM per container; not installed | not measured | an installer and a system service | Only if a Linux box on the Mac is needed without Docker |
| Docker Sandboxes (`sbx` 0.57.0) | microVM with its own kernel and Docker Engine; host proxy adds credentials; direct mount or private clone; local or cloud | not measured | CLI and Docker sign-in | A good box for a **whole** Claude Code or Codex agent |
| Firecracker 1.19.0 | needs Linux and KVM | a guest agent call | kernel, disk, network, guest agent | Last; only for many untrusted tenants |

- A container on the Mac builds Linux programs and misses the Mac toolchain, so it does not replace Seatbelt for local work **[infer]**.
- **Triggers.** Docker: a second project with a clashing toolchain, or work that needs services such as a database. gVisor or a microVM: running code from strangers, or other users on the server.
- Docker Sandboxes now has a Go SDK, a TypeScript SDK and a REST API, marked **experimental** (docs.docker.com/sandboxes-api/).

### B.6. Mixed crew

**agent-shell's prefix.** `agent-shell-command-prefix` is a list, or a function of the buffer, placed before the agent's command (`agent-shell.el:375-392`, `:3543-3554`, used at `:629-640`). It can be `docker exec …`, `sandbox-exec …` or `ssh host`. The README calls container support experimental and says environment variables given to the client do not reach the container.

**A hole to close.** agent-shell offers the agent `fs/read_text_file` and `fs/write_text_file` (`agent-shell-text-file-capabilities`, on by default, `:701`). Emacs itself does those reads and writes (`:4752`, `:4882`), outside any sandbox. For sandboxed, containerised or remote agents, set it to nil. Whether the Claude and Codex adapters use these calls today was not checked.

**One boundary or each its own?** The same place (a worktree) for all, and each kind's own enforcement:

- Wrapping Claude Code or Codex whole in our Seatbelt profile would break their own inner sandbox, and they need their home folders and network. Then you must turn their own sandbox off.
- A common VM or container around the whole crew is good on a server, where the machine is the box. Claude Code can run its sandbox in an unprivileged container only with a weaker setting (`enableWeakerNestedSandbox`, sandbox-environments).

**Role file.** agent-workspace has `mode`, `tools` and `deny`, but no sandbox field (`docs/roles.md`). Kinds differ: `claude-code` holds `deny` itself, `codex` only asks, starting in `read-only`. Proposed field, saying what is wanted, not how:

```yaml
access: read | worktree | full   # default: worktree
network: off | on                # default: off
```

| Value | keelrs | Claude Code | Codex |
|---|---|---|---|
| `read` | file tools without write and edit; profile with no worktree write | `plan` mode or `deny: Edit, Write`, sandbox on with the folder denied for writes | `read-only` |
| `worktree` | the profile above | `sandbox.enabled`, `failIfUnavailable: true`, `allowUnsandboxedCommands: false` if unattended | `workspace-write` |
| `full` | plain `local()`; ask the user when the agent is made | sandbox off, Manual mode | `danger-full-access` |
| `network: off` | no network rule | `strictAllowlist: true` with no domains | the default in the CLI sandbox **[infer]** |

- **Codex cannot commit in a worktree by default**, as the resolved git folder is read-only on Linux by the source above. Either the crew commits for it, or its config opens those paths. I did not run Codex on macOS to confirm.
- A kind that cannot hold a value must refuse to start, not warn.

### B.7. Remote building

#### How CI runners work [read]

| Question | GitHub Actions, self-hosted | GitLab Runner |
|---|---|---|
| Who connects | The runner, outbound HTTPS 443 only; a long poll (ARC docs; 50 s in older Enterprise Server docs) | The runner repeats `POST /api/v4/jobs/request`, every 3 s by default (`check_interval`) |
| Executors | The machine itself, a job container, or Kubernetes pods through ARC | shell, SSH, Docker, Docker Autoscaler, Instance, Kubernetes, others. SSH and shell are in maintenance mode |
| Fresh per job | **Not guaranteed**; `--ephemeral` or just-in-time runners take one job, and you wipe the machine | Docker and Kubernetes yes; shell and SSH no |
| Code in | a checkout step | the executor clones or fetches (`GIT_STRATEGY`: clone, fetch, none, empty) |
| Cache | 10 GB per repo by default, unused entries removed after 7 days | on the runner's machine by default; S3 to share; "isn't guaranteed" |
| Artifacts | uploaded over HTTPS, separate from cache | uploaded with the job token |
| Secrets | sent to the job; log masking is exact-match only | job variables and a job token; "can be stolen" on a compromised runner; protected runners limit them to protected branches |
| Logs | sent out by the runner while it runs | sent in chunks by the runner |
| Cancel | SIGINT, SIGTERM after 7.5 s, kill after 2.5 s more; server limit 5 min | SIGTERM first; `canceling` lets `after_script` finish; force cancel exists |
| Runner dies | A job not picked up in 60 s is queued again; a queued job fails after 24 h. A **running** job fails with "lost communication" (issue reports, not official docs) | A running job is dropped at its timeout plus 15 min; a pending one after 1 h with no matching runner, 24 h with one |

What to copy: outbound connections only, one lease per job with a heartbeat, a clean place per job, logs as a stream, a stop in steps, cache as a bonus only. What not to copy: the queue and the runner protocol. With one server, ssh already does that work **[infer]**.

#### Three shapes

| | A: whole daemon on the server | B: daemon on the Mac, remote backend | C: local agents, heavy builds in CI |
|---|---|---|---|
| New code | Almost none: phase 2's `serve` and `acp`, started through ssh | A backend, plus #66's search and listing work | A host tool: push, start, watch |
| Delay per tool call | none added; one trip per ACP message | at least 3 trips for `read` (section below) | none; minutes per build |
| Code there and back | clone on the server; fetch the agent's branch | the worktree is on the server | push a branch; artifacts and logs back |
| Secrets | The model key lives **on the server**, in the daemon | The key stays on the Mac: the best fit with ADR 0005 | CI holds its own secrets |
| Laptop asleep | **Work goes on** | Work stops: the loop is on the Mac | The build goes on, the agent stops |
| Claude Code and Codex | Yes, as `ssh host <agent>` | No: they cannot use a keelrs backend | Yes: any agent can push |

- **ADR 0005 and shape A.** The rule still holds: "host" is the server, and the sandbox confines what tools do. But the key and the commands now share a machine, so the Linux cage of section 4 comes with A. Give the server its own model key with a spending limit, and a git key for one repo.
- **Delay in B [read, counted].** `read` makes one `canonical`, then `Sandbox::read` makes another plus the read: 3 trips. At 30 ms per trip that is 90 ms (arithmetic, no server was used). `grep` sends the visible tree's bytes to the host (#66).
- **B is cheaper than the old research says.** rig-tools already has `Remote`, a workspace over a transport such as `ssh`, with stop-on-disconnect and at most 2 calls at once per host (`crates/rig-tools/src/remote.rs:1-20`, `:62`). It is in keelrs's pinned version, but keelrs does not use it.
- **Code transfer.** Best: the server clones from the git host, the agent commits on `agent/<name>`, and the Mac runs `git fetch`. With no shared git host: fetch over ssh, or `git bundle` for an offline copy. Do not sync worktrees: their `.git` holds absolute paths of one machine. Only the daemon pushes, through a host tool; `bash` has no network and no key.
- **When ssh drops.** `keelrs serve` must keep the session when a pipe closes, and `keelrs acp` must be able to load it again. This is the main requirement A puts on phase 2. A pending question must wait in the store.

#### Claude Code and Codex on the same server

- `ssh host <agent's ACP command>` as the agent-shell prefix is the simple way. acp.el can also start a process through TRAMP when the folder is remote (`acp.el`, `:file-handler` in its `make-process`). Their own login must be on the server.
- They hang on the ssh pipe, so they stop, or lose their client, when the laptop sleeps **[infer]**. Only keelrs agents live on in the daemon.
- agent-workspace makes worktrees with git through Emacs. Some calls can work over TRAMP (`process-file`) and some cannot (`make-process` with no file handler, `agent-workspace-worktree.el:222`; `call-process`, `agent-workspace-minimap.el:893`). So **a remote mixed crew needs changes there** **[infer]**.
- Vendors' own ways: Codex starts a remote app server over ssh, and has an `exec-server` (its own shape B). Claude Code's self-hosted environments are like CI runners (outbound polling, a lease of about 60 s, one owner per runner), but are a beta for Team and Enterprise plans, with the queue at Anthropic. Neither is driven through agent-shell.

#### Order

1. **C with real GitHub Actions, any time**, as the check on a pushed branch. No keelrs code beyond an optional host tool.
2. **A, at the end of phase 2.** One Linux server, one user, ssh only, no open port.
3. **B, phase 3 at the earliest**, when a trigger is met: the key may not be on the server; or one daemon must use two or more machines; or a tool needs the Mac while builds need Linux.
4. **Our own runners that poll outward**: only with several servers, or one that ssh cannot reach.

### B.8. Ownership

- **One sandbox per worktree, one worktree per piece of work** (an issue, or a session with no issue). Per session is too narrow: a builder and a reviewer of one issue need the same files. Per crew is too wide.
- **The daemon owns it**: a table from worktree path to one `Sandbox` value, cloned for each agent. This keeps one lock table and one `Seen` id. ADR 0006 says an instance expects to keep its sandbox, and that moving for good means a new instance.
- **Open** at the first session on that worktree. **Close** the sandbox when its last session ends; keep the worktree until its branch is merged or the user drops it. Never delete one with uncommitted work.
- **Restart.** `SandboxId` is a counter within one process (`sandbox/mod.rs`, `SandboxId::next`), so it cannot be stored. Store the worktree path, the branch and the policy, and open again. Before that, kill the orphans: save each command's pid and start time, and on start kill a group only if both match (pids are reused). The test above shows orphans are real.
- **Two agents in one worktree.** keelrs agents on one `Sandbox` are safe for the file tools. Nothing protects against `bash`, or against Claude Code and Codex, which know nothing of keelrs's locks. Rule: **one writer per worktree**; the others have `access: read`, or their own worktree at the same commit. Hold `git worktree lock` while an agent runs, as Claude Code does.
- This fits #73's idea that the run owns the sandbox. In phase 2 there is no `Run` yet (#72 is open), so the daemon's session table plays that part.

### B.9. Phase table

| Phase | Needed | Not yet |
|---|---|---|
| 1 | Nothing. Note in the docs that `bash` on `local()` is open | |
| 2, on the Mac | The Seatbelt backend in the daemon crate; one worktree per piece of work; one `Sandbox` per worktree; one writer; network off, with dependencies fetched by the daemon; the pid list for orphans; `access` in role files; Claude Code's sandbox turned **on**; agent-shell's file capabilities off for caged agents | Containers, approvals to leave |
| 2, the last step | Shape A on one Linux server: the bubblewrap cage, a session that survives a lost pipe, its own limited keys | Remote mixed crew |
| 3 | Asking to leave the sandbox over ACP; an allowlist proxy for the network; `.confine()` on `local()` if a second user needs it; a mixed crew on the server | |
| On a trigger | `docker()`: clashing toolchains or services. gVisor or microVM: untrusted code or other users. Shape B: keys off the server, or two or more machines. Own polling runners: several servers behind NAT | |

### B.10. Stale in the earlier research

- **sandbox-server README**: "tools via rig-tools stand-in" and "sandboxed built-in tools (#42)" as the first job are done: `keelrs/src/builtin/` has bash, read, write, edit, glob, grep. Postgres first is replaced by the SQLite choice (ADR 0009, BRIEF). Its versions have moved (Firecracker, sbx, gVisor above).
- **sandbox-server README and mission control**: no mention of an OS sandbox as a step before Docker. That is the missing cheap first step.
- **mission control 1.5**: "Could be an empty backend if `sbx` has an API (unknown)": it has one now, experimental. Its "Remote host (SSH): Missing" is still true for keelrs, but rig-tools has the transport. Its trait line numbers (`mod.rs:235`, `:346`) are still right.
- **agent-workspace-isolation**: Codex's git protection is confirmed; its line numbers have moved. Claude Code now hides common credential folders from sandboxed commands by default (2.1.341 and later).
- **#66**: `local.rs:213` is now `:234`, and `listing.rs:84` is now `:79`. The claims still match the code.
- **#73**: its code names match `main`; `cx.sandbox()` and `Run` are proposals and do not exist.

### B.11. Not verified

- Anything on Linux: no bubblewrap, `/proc` or AppArmor test was run.
- Any container or VM timing. The Docker daemon was off and I did not start it.
- Cargo with dependencies in the sandbox: whether `~/.cargo` needs a write, and builds of keelrs itself.
- Codex and Claude Code running in their own sandboxes in a worktree, and whether their ACP adapters use Emacs's file calls.
- Any ssh or server timing; behaviour of agent-shell or agent-workspace over ssh.
- Whether a running GitHub job is retried when its runner dies: official pages did not say.
- Other Seatbelt escapes: Mach services, `open`, `launchctl`. The profile starts from `deny default` and allows two named services, but I did not attack it.

## Appendix C. Scratch code

Rough test code, kept because the scratch folder is gone. Not to our coding standard.

### C.1 What changed for Rig 0.48.0-rc.3

- `connect_catalog` in `keelrs/src/agent/rig/run.rs` gets the retry layer: `.map(|m| m.layer(rig_core::driver::RetryPolicy::new(3)))` after `.connect(..)`.
- `rig_core::test_utils::MockCompletionModel` is gone. Use `rig_core::driver::Model::<MockScript, MockRuntime>` in `scripted.rs`, `tests/connect.rs` and `tests/structured.rs`.
- Rig `main`, not rc.3: `ProviderError::Provider` takes an `Arc<dyn Error>`.

To stream inside the run, replace `model.call(prepared.request).await` in `run.rs` with:

```rust
let mut streamed = model.stream(prepared.request).map_err(|e| e.to_string())?;
while let Some(item) = streamed.next().await { /* live text: item is a delta */ }
let response = streamed.finish().await
```

### C.2 The mock provider test

Put it in `keelrs/tests/`. Run it with `ANTHROPIC_BASE_URL=http://127.0.0.1:18471 ANTHROPIC_API_KEY=x`. With `STREAMED=1` it sends SSE replies, which needs the streaming change of C.1.

```rust
//! Scratch: what keelrs does on a real HTTP provider's failures. Needs
//! ANTHROPIC_BASE_URL=http://127.0.0.1:PORT and ANTHROPIC_API_KEY=x.
use std::convert::Infallible;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering}};
use std::collections::VecDeque;
use keelrs::{Agent, AgentContext, InstanceId, Runtime, Tool, ToolCall};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

enum R { Http(u16, String), Sse(String), Drop }
#[derive(Deserialize, JsonSchema)]
struct W { path: String, #[serde(default)] content: String }

fn msg(stop: &str, content: serde_json::Value) -> R {
    R::Http(200, json!({"id":"m1","type":"message","role":"assistant","model":"claude-sonnet-5-5","content":content,"stop_reason":stop,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}}).to_string())
}
fn sse(stop: &str, block: serde_json::Value, deltas: Vec<serde_json::Value>, closed: bool) -> R {
    let mut e = vec![json!({"type":"message_start","message":{"id":"m1","type":"message","role":"assistant","model":"claude-sonnet-5-5","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}}}), json!({"type":"content_block_start","index":0,"content_block":block})];
    e.extend(deltas.into_iter().map(|d| json!({"type":"content_block_delta","index":0,"delta":d})));
    if closed { e.push(json!({"type":"content_block_stop","index":0})); }
    e.push(json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null},"usage":{"output_tokens":5}}));
    e.push(json!({"type":"message_stop"}));
    R::Sse(e.iter().map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap())).collect())
}
fn stext() -> R { sse("end_turn", json!({"type":"text","text":""}), vec![json!({"type":"text_delta","text":"o"}), json!({"type":"text_delta","text":"k"})], true) }
fn text() -> R { msg("end_turn", json!([{"type":"text","text":"ok"}])) }

#[tokio::test(flavor = "multi_thread")]
async fn limits() {
    let url = std::env::var("ANTHROPIC_BASE_URL").unwrap();
    let l = TcpListener::bind(url.trim_start_matches("http://")).unwrap();
    let q: Arc<Mutex<VecDeque<R>>> = Arc::default();
    let hits = Arc::new(AtomicUsize::new(0));
    let last = Arc::new(Mutex::new(String::new()));
    { let (q, hits, last) = (q.clone(), hits.clone(), last.clone());
      std::thread::spawn(move || for s in l.incoming() {
        let mut s = s.unwrap(); let mut b = Vec::new(); let mut buf = [0u8; 65536];
        loop { let n = s.read(&mut buf).unwrap(); if n == 0 { break } b.extend_from_slice(&buf[..n]);
            let t = String::from_utf8_lossy(&b).to_string();
            if let Some(h) = t.find("\r\n\r\n") {
                let len = t[..h].lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                if b.len() >= h + 4 + len { *last.lock().unwrap() = t[h+4..].to_string(); break }
            } }
        if b.is_empty() { continue }
        hits.fetch_add(1, Ordering::SeqCst);
        match q.lock().unwrap().pop_front() {
            Some(R::Http(c, body)) => { let _ = write!(s, "HTTP/1.1 {c} X\r\ncontent-type: application/json\r\nretry-after: 0\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()); }
            Some(R::Sse(body)) => { let _ = write!(s, "HTTP/1.1 200 X\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()); }
            _ => {}
        }
      }); }
    let ran = Arc::new(Mutex::new(Vec::<String>::new()));
    let r2 = ran.clone();
    let sb = keelrs::sandbox::local().root(std::env::temp_dir()).open().await.unwrap();
    let agent = Agent::new("a", move |cx: &mut AgentContext| {
        cx.use_model("anthropic/claude-sonnet-5-5"); cx.use_sandbox(&sb).only([]);
        let ran = r2.clone();
        cx.use_tool(Tool::host("save", "Save a file.", move |c: ToolCall<W>| { let ran = ran.clone(); async move {
            ran.lock().unwrap().push(format!("{}={}", c.data.path, c.data.content)); Ok::<_, Infallible>(json!("saved")) }}));
        String::new()
    });
    let rt = Runtime::start([&agent]).unwrap();
    let e429 = || R::Http(429, r#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#.into());
    let cut = |input: serde_json::Value| msg("max_tokens", json!([{"type":"tool_use","id":"t1","name":"save","input":input}]));
    let part = |j: &str, closed| sse("max_tokens", json!({"type":"tool_use","id":"t1","name":"save","input":{}}), vec![json!({"type":"input_json_delta","partial_json":j})], closed);
    let streamed = std::env::var("STREAMED").is_ok();
    let cases = if streamed { vec![
        ("sse text", vec![stext()]),
        ("sse cut mid JSON, block closed", vec![part("{\"path\":\"a.txt\",\"content\":\"half of", true), stext()]),
        ("sse cut mid JSON, block open", vec![part("{\"path\":\"a.txt\",\"content\":\"half of", false), stext()]),
    ] } else { vec![
        ("429 then ok", vec![e429(), text()]),
        ("dropped then ok", vec![R::Drop, text()]),
        ("cut, half content", vec![cut(json!({"path":"a.txt","content":"half of the fi"})), text()]),
        ("cut, content missing", vec![cut(json!({"path":"b.txt"})), text()]),
    ] };
    for (name, script) in cases {
        *q.lock().unwrap() = script.into(); hits.store(0, Ordering::SeqCst); ran.lock().unwrap().clear();
        let i = rt.instance(&agent, InstanceId::new(name)).unwrap();
        let out = async { let r = i.dispatch("go").await?; i.read(&r).await }.await;
        let l = last.lock().unwrap().clone();
        println!("## cache_control_in_request={} {name}: http_requests={} tool_runs={:?} result={:?} last_request_tail={}", l.contains("cache_control"), hits.load(Ordering::SeqCst), ran.lock().unwrap(), out.map(|r| format!("Replied {}", r.text())).map_err(|e| e.to_string()), { let v: serde_json::Value = serde_json::from_str(&l).unwrap(); v["messages"].as_array().unwrap().last().unwrap().to_string() });
    }
}
```

### C.3 The daemon and ACP pipe prototype

`proto serve <socket> <db>` is the daemon, and `proto acp <socket>` is the pipe. It used `agent-client-protocol` 5.10.0 and keelrs with the `testing` feature. Known shortcuts: replay ends on a timeout, errors are unwrapped, and tool result ids are wrong.

```rust
use std::{collections::HashMap, sync::{Arc, Mutex}};
use agent_client_protocol::v1::schema as s;
use agent_client_protocol::{Agent as AcpAgent, ByteStreams, Client, on_receive_notification, on_receive_request};
use agent_client_protocol::v1::ConnectionTo;
use futures::StreamExt;
use keelrs::{Agent, AgentContext, AgentInstance, InstanceId, Offset, Runtime, event::{AssistantPart, Event, Settled}, sandbox, store::Store, testing::ScriptedModel};
use tokio::net::{UnixListener, UnixStream};
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
struct Role { instructions: String }
struct Daemon { rt: Runtime, agent: Agent<Role>, roles: Mutex<HashMap<String, Role>> }
impl Daemon {
    fn inst(&self, id: &str) -> AgentInstance {
        let role = self.roles.lock().unwrap()[id].clone();
        self.rt.instance_with(&self.agent, InstanceId::new(id), role).unwrap()
    }
}
fn chunk(t: &str) -> s::ContentChunk { s::ContentChunk::new(s::ContentBlock::from(t.to_owned())) }
fn update(e: &Event, replay: bool) -> Vec<s::SessionUpdate> {
    match e {
        Event::Dispatched { text, .. } if replay => vec![s::SessionUpdate::UserMessageChunk(chunk(text))],
        Event::AssistantMessage(m) => m.content.iter().filter_map(|p| match p {
            AssistantPart::Text(t) => Some(s::SessionUpdate::AgentMessageChunk(chunk(&t.text))),
            AssistantPart::ToolCall(c) => Some(s::SessionUpdate::ToolCall(s::ToolCall::new(c.id.to_string(), c.name.clone()))),
            _ => None }).collect(),
        Event::ToolResult(r) => vec![s::SessionUpdate::ToolCallUpdate(s::ToolCallUpdate::new(format!("{:?}", r).chars().take(8).collect::<String>(), s::ToolCallUpdateFields::new().status(s::ToolCallStatus::Completed)))],
        _ => vec![],
    }
}
async fn serve(d: Arc<Daemon>, sock: UnixStream) {
    let (r, w) = sock.into_split();
    let (d1, d2, d3, d4) = (d.clone(), d.clone(), d.clone(), d.clone());
    let res = AcpAgent.v1().name("keelrs")
        .on_receive_request(async move |i: s::InitializeRequest, resp, _cx| {
            let caps: s::AgentCapabilities = serde_json::from_value(serde_json::json!({"loadSession": true, "sessionCapabilities": {"systemPrompt": {}, "resume": {}, "list": {}}})).unwrap();
            resp.respond(s::InitializeResponse::new(i.protocol_version).agent_capabilities(caps))
        }, on_receive_request!())
        .on_receive_request(async move |n: s::NewSessionRequest, resp, _cx| {
            let v = serde_json::to_value(&n).unwrap();
            eprintln!("daemon: session/new systemPrompt={} _meta={} mcp={}", v["systemPrompt"], v["_meta"], v["mcpServers"]);
            let id = InstanceId::fresh().to_string();
            let text = v["systemPrompt"]["content"][0]["text"].as_str().unwrap_or("").to_owned();
            d1.roles.lock().unwrap().insert(id.clone(), Role { instructions: text });
            resp.respond(s::NewSessionResponse::new(id))
        }, on_receive_request!())
        .on_receive_request(async move |l: s::LoadSessionRequest, resp, cx: ConnectionTo<Client>| {
            let inst = d2.inst(&l.session_id.to_string());
            // Replay: subscribe has no "caught up" marker, so read the head first via Latest? use a timeout here.
            let mut sub = inst.subscribe(Offset::Earliest).await.unwrap();
            while let Ok(Some(Ok(e))) = tokio::time::timeout(std::time::Duration::from_millis(100), sub.next()).await {
                for u in update(&e.event, true) { cx.send_notification(s::SessionNotification::new(l.session_id.clone(), u))?; }
            }
            resp.respond(s::LoadSessionResponse::new())
        }, on_receive_request!())
        .on_receive_request(async move |p: s::PromptRequest, resp, cx: ConnectionTo<Client>| {
            let inst = d3.inst(&p.session_id.to_string());
            let text = p.prompt.iter().filter_map(|b| match b { s::ContentBlock::Text(t) => Some(t.text.clone()), _ => None }).collect::<Vec<_>>().join("\n");
            let cx2 = cx.clone();
            cx.spawn(async move {
                let receipt = inst.dispatch(text).await.unwrap();
                let mut sub = inst.subscribe(receipt.offset()).await.unwrap();
                while let Some(Ok(e)) = sub.next().await {
                    if e.dispatch != Some(receipt.dispatch_id()) { continue; }
                    if let Event::Settled(x) = &e.event {
                        return match x {
                            Settled::Replied { .. } => resp.respond(s::PromptResponse::new(s::StopReason::EndTurn)),
                            Settled::Aborted => resp.respond(s::PromptResponse::new(s::StopReason::Cancelled)),
                            Settled::Failed { reason } => resp.respond_with_error(agent_client_protocol::Error::internal_error().data(reason.clone())),
                        };
                    }
                    for u in update(&e.event, false) { cx2.send_notification(s::SessionNotification::new(p.session_id.clone(), u))?; }
                }
                resp.respond_with_error(agent_client_protocol::Error::internal_error().data("incarnation ended"))
            })
        }, on_receive_request!())
        .on_receive_notification(async move |c: s::CancelNotification, _cx| {
            d4.inst(&c.session_id.to_string()).abort().await.unwrap(); Ok(())
        }, on_receive_notification!())
        .connect_to(ByteStreams::new(w.compat_write(), r.compat())).await;
    eprintln!("daemon: connection ended {res:?}");
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let path = &a[2];
    if a[1] == "acp" { // the whole pipe
        let (mut r, mut w) = UnixStream::connect(path).await?.into_split();
        let up = async { tokio::io::copy(&mut tokio::io::stdin(), &mut w).await };
        let down = async { tokio::io::copy(&mut r, &mut tokio::io::stdout()).await };
        tokio::select! { x = up => { x?; } x = down => { x?; } }
        std::process::exit(0);
    }
    let sb = sandbox::local().open().await?;
    let agent = Agent::new("generic", move |cx: &mut AgentContext<Role>| {
        cx.use_model("anthropic/claude-sonnet-5-5"); cx.use_sandbox(&sb);
        cx.data().instructions.clone()
    });
    let model = ScriptedModel::new().calls([("c1", "bash", serde_json::json!({"command": "echo hi"}))]).reply("done one").hang().reply("after abort");
    let rt = Runtime::builder().store(Store::sqlite(&a[3]).await?).model(model.clone()).start([&agent])?;
    let d = Arc::new(Daemon { rt, agent, roles: Default::default() });
    let l = UnixListener::bind(path)?;
    eprintln!("daemon: ready");
    let m = model.clone();
    tokio::spawn(async move { loop { tokio::time::sleep(std::time::Duration::from_secs(4)).await; if let Some(r) = m.requests().first() { eprintln!("daemon: instructions seen by model={:?}", r.instructions); break } } });
    loop { let (s, _) = l.accept().await?; tokio::spawn(serve(d.clone(), s)); }
}
```
