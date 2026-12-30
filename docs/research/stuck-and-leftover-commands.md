# Stuck and leftover commands: how agent harnesses handle them

Date: 2026-12-31. Status: **throwaway research**. This branch is never merged. Nothing here is built.

Question: when a shell command hangs, runs too long, or leaves a process behind, who notices, who stops it, and what should keelrs copy?

Marks: **[ran]** tested here; **[read]** from source or official docs; **[report]** a user's issue, not checked; **[infer]** a conclusion.

| Source | Version |
|---|---|
| keelrs `main` | `b32d286`, 2026-12-31, on Rig 0.47.1 |
| [Rig](https://github.com/0xPlaygrounds/rig) | `9c6b25104`, 2026-12-28; the ledger also checked at tag `v0.47.1` |
| [pi](https://github.com/earendil-works/pi) | `d5c6ac060b`, 2026-12-28 |
| [Flue](https://github.com/withastro/flue) | `d5a8bd94`, 2026-12-21. Its local sandbox is pi's; read in the pi checkout above, not in Flue's pin 1.10.0 |
| [Archon](https://github.com/coleam00/Archon) | `a10976218`, 2026-12-29 |
| Claude Code (closed source) | official docs read 2026-12-31; changelog to 2.1.354 |
| [Codex CLI](https://github.com/openai/codex/tree/rust-v0.180.0) | `rust-v0.180.0`, 2026-12-23 |
| [Gemini CLI](https://github.com/google-gemini/gemini-cli/tree/v0.74.1) | `v0.74.1`, 2026-12-17 |
| [OpenHands software-agent-sdk](https://github.com/OpenHands/software-agent-sdk/tree/v1.73.1) | `v1.73.1`, 2026-12-18 |
| Test machine | macOS (Darwin 27.2.0) |

## 1. Answer

- **No harness here relies on one mechanism.** They combine a time limit or an early return, a kill of the whole process group, and, in the stronger ones, an owner of processes that outlives the single tool call.
- **Three answers to a long command:** kill it (pi, Flue and Rig, when a timeout is given; Gemini after inactivity), give control back while it runs on (Codex, OpenHands), or move it to the background (Claude Code).
- **keelrs is good at cancel and weak at leftovers.** A process with redirected output survives a command that ends normally, and nothing knows of it (section 2).
- **Rig is the closest model.** It keeps a ledger of process groups until they are empty, and it is already in the version that keelrs pins.

## 2. keelrs today

The instance actor owns the run. Dropping the run drops the `bash` call, and that tells the sandbox to kill the command's group: SIGTERM, 2 s, SIGKILL (`keelrs/src/sandbox/local.rs`, `drive`) [read].

- Time limit: none unless the model gives `timeout`. It is total time from the start [read].
- Output limit: `bash` stops a command after 10 MB [read].
- Background commands, a list of running commands, crash cleanup: none found [read].

A scratch test ran `sleep 25` in the background of a shell line, through `Sandbox::exec`, and looked for the process for 5 s after the command ended [ran]:

| The command | The background process | After 5 s |
|---|---|---|
| ends normally | still holds the output | gone |
| ends normally | output redirected | **alive** |
| ends normally | in a session of its own (`setsid`), output redirected | **alive** |
| reaches its `timeout` | output redirected | gone |
| reaches its `timeout` | in a session of its own, output redirected | **alive** |

The reason: `drive` kills what is left only when the output pipes are still open after 100 ms. Otherwise it sets `seen_through`, and the `Drop` of the group does nothing [read].

## 3. Comparison

| Harness | Time limit | Background commands for the model | A leftover with redirected output | Owner of processes |
|---|---|---|---|---|
| keelrs | none by default; total | no | survives, unknown [ran] | the call, through the sandbox |
| pi | none by default; total | no | survives, unknown [infer] | the tool, and an in-memory set |
| Flue | none by default; total | no | local: survives, unknown [infer] | the sandbox of the instance |
| Rig | none by default; total | no tool; a message teaches `server > log 2>&1 &` | kept in the ledger, killed when Rig exits | a process-wide ledger, and the launcher |
| Archon (workflow nodes) | none by default; total. Agent steps: 30 min idle | no | kept, killed when the run ends | the workflow run |
| Claude Code | 2 min by default, 10 min maximum | yes: start, read, stop | reported to survive in one case [report] | a session-level task registry [infer] |
| Codex | no kill by default; returns after 10 s | yes: `session_id`, `write_stdin` | killed with the group when the handle drops [infer] | a process manager for each session |
| Gemini | 5 min of **inactivity** | yes: start, list, read | its pid is told to the model, then not tracked [infer] | a process-wide service |
| OpenHands | returns after 30 s without output, no kill | one terminal session: `&`, poll, Ctrl-C | lives on in the terminal session [infer] | the terminal session, then the container |

Cells without a mark are [read].

## 4. The harnesses

### Rig

- `timeout_secs` is optional (`crates/rig-tools/src/shell.rs:81`). Stop is SIGTERM, 2 s, SIGKILL to the group (`crates/rig-tools/src/process.rs:219`, `:742-769`) [read].
- "A group stays listed until it is empty, not until its leader exits" (`process.rs`, module doc). A leftover that still holds the output is killed after 100 ms, and the model is told why (`JOBS_ENDED`, `shell.rs:288`) [read].
- `record_groups` mirrors the ledger to a file. The launcher, which outlives the agent, kills the listed groups after a crash (`crates/rig-cli/src/run.rs:631-637`). Each process carries a mark in its environment, so a reused id is not killed by mistake (`process.rs:1088-1107`) [read].
- `setsid` escapes, and the doc says so [read].
- At `v0.47.1`, the keelrs pin, `rig_tools::process` already has the ledger and a public `record_groups` [read]. keelrs starts commands on `tokio::process`, not through Rig's `Process`, and takes only `NON_INTERACTIVE` from that module, so its commands are not in the ledger [read].

### pi and Flue

- pi: no default timeout, SIGKILL to the group with no SIGTERM (`packages/coding-agent/src/core/tools/bash.ts:23-43`, `src/utils/shell.ts:339-349`). The pid is untracked when the command ends (`bash.ts:206`) [read].
- Flue: the sandbox layer enforces the limit (`packages/runtime/src/sandbox.ts:1229-1236`). Closing the instance kills active commands only [read].

### Archon

- A small "keeper" process sits inside each command's group. When Archon dies, the keeper reads the end of its pipe and kills the tree (`packages/paths/src/owned-tree.ts:12-17`, `:59-60`, `:172-173`). This needs no cleanup at the next start [read].
- Leftovers belong to the workflow run and end with it (`packages/workflows/src/subprocess.ts:729-741`) [read].

### Claude Code

- Foreground: 2 minutes by default, up to 10, both changeable. At the limit, a command can move to the background ([tools reference](https://code.claude.com/docs/en/tools-reference.md)) [read].
- The model starts with `run_in_background`, reads the output file with `Read`, and stops with `TaskStop` (same page) [read].
- On macOS and Linux, a stop from `/tasks` and an exit also stop `setsid` children ([interactive mode](https://code.claude.com/docs/en/interactive-mode.md)) [read]. How is not documented.
- Users report a `nohup` leftover that was not tracked ([#93126](https://github.com/anthropics/claude-code/issues/93126)) and orphans after a crash ([#81210](https://github.com/anthropics/claude-code/issues/81210)) [report].

### Codex CLI

- `exec_command` returns after `yield_time_ms` (10 s by default, 30 s at most). A command that still runs gives a `session_id`, and `write_stdin` polls it or sends Ctrl-C ([shell_spec.rs](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/tools/handlers/shell_spec.rs)) [read].
- One manager for each session, with at most 64 processes ([unified_exec/mod.rs](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/unified_exec/mod.rs)) [read].
- An interrupted turn keeps the running commands; shutdown kills all ([handlers.rs](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/session/handlers.rs)) [read].

### Gemini CLI

- The limit is inactivity: any output event resets the timer ([shell.ts](https://github.com/google-gemini/gemini-cli/blob/v0.74.1/packages/core/src/tools/shell.ts)) [read]. So a server that logs forever is never stopped by it [infer].
- The kill walks the descendants as well as the group: SIGTERM, 200 ms, SIGKILL ([process-utils.ts](https://github.com/google-gemini/gemini-cli/blob/v0.74.1/packages/core/src/utils/process-utils.ts)) [read].
- It tells the model the pids that a command left in the background (`shell.ts`, "Background PIDs") [read].

### OpenHands

- After 30 s without output the tool returns, and the command runs on in the terminal session ([terminal/](https://github.com/OpenHands/software-agent-sdk/tree/v1.73.1/openhands-tools/openhands/tools/terminal)) [read].
- With the Docker workspace, the container is the last guard: it ends every process inside ([workspace.py](https://github.com/OpenHands/software-agent-sdk/blob/v1.73.1/openhands-workspace/openhands/workspace/docker/workspace.py)) [infer].

## 5. Processes that leave the group

- **Linux:** `cgroup.kill` ends a whole cgroup tree, also while it forks ([kernel docs](https://docs.kernel.org/admin-guide/cgroup-v2.html)). When the first process of a PID namespace dies, the kernel kills the rest ([pid_namespaces(7)](https://man7.org/linux/man-pages/man7/pid_namespaces.7.html)). A subreaper only adopts orphans; it kills nothing ([man page](https://man7.org/linux/man-pages/man2/PR_SET_CHILD_SUBREAPER.2const.html)) [read].
- **macOS:** no public equivalent found. What is left is to walk the descendants, to mark processes through their environment as Rig does, or to use a Linux VM or container [infer].

## 6. Recommendation for keelrs [infer]

In order, smallest first. Each one is a proposal, not a decision.

1. **A default time limit for `bash`, as total time.** An inactivity limit misses a command that prints forever. A longer `timeout` from the model covers a long build.
2. **End what is left in the group when a command ends**, also with redirected output, and tell the model, as Rig does with `JOBS_ENDED`. keelrs has no owner for background work, so nothing should survive by accident. This closes the second row of the table in section 2.
3. **Crash cleanup in the daemon.** Two models: Rig's ledger file, swept at the next start of the daemon, or Archon's keeper, which needs no next start. Decide it with the work on restarts.
4. **Background commands only when a use needs them.** Then copy the shape of Codex: one manager for each instance, an id, a cap on the count, and an end with the instance. The manager is new shared state, so it is a design decision.
5. **`setsid` escapes stay open** until `bash` runs in a cage. On Linux a cgroup or a PID namespace closes it.

## 7. Not proven

- Only keelrs was run. The other harnesses were read.
- `kill -9` of the keelrs daemon was not run here.
- How Claude Code finds `setsid` children, and the time it leaves between SIGTERM and SIGKILL for a foreground command.
- Whether keelrs could start its commands through Rig's `Process`: it is a blocking API, and keelrs uses `tokio::process`.
