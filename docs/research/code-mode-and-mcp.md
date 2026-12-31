# MCP and code mode: what keelrs should support, and where each thing runs

Date: 2026-12-31

Status: throwaway research. This branch is never merged. Nothing here is built.

Marks:

- **[ran]**: I ran it on this date (macOS on arm64, Rust 1.101.0).
- **[read]**: read in the linked source, at the version in the table below.
- **[claim]**: a vendor's own number or statement, not checked by anyone else that I found.
- **[infer]**: my conclusion. No source says it.

Part of the reading was done by helper agents. Section 13 lists the claims I checked again myself.

Words used here:

- **Code mode**: the model writes one program that calls tools. Only what the program returns goes back to the model.
- **Nested call**: a tool call that a program makes.
- **Host**: the process of the application that uses keelrs. It holds the secrets.

| Source | Version or date |
|---|---|
| keelrs | [`b32d286`](https://github.com/fpaschos/keelrs/tree/b32d286148205f8375971d3f5182e24e2852ee35), 2026-12-31, Rig `=0.47.1` |
| MCP specification | revision 2026-07-28, repo [`b01915d`](https://github.com/modelcontextprotocol/modelcontextprotocol/tree/b01915d4bbce59b39f65a36a89282f40e72921a4), 2026-12-28 |
| `rmcp`, the official Rust SDK | [3.17.1](https://github.com/modelcontextprotocol/rust-sdk/tree/rmcp-v3.17.1), 2026-12-28 |
| Rig | [v0.48.0-rc.5](https://github.com/0xPlaygrounds/rig/tree/v0.48.0-rc.5), 2026-12-30, and its history |
| pi | [`6549fef`](https://github.com/earendil-works/pi/tree/6549fef836a13f6e9e8a073761c809616e5dd19a), 1.12.0, 2026-12-30 |
| Flue | `d5a8bd9`, runtime 3.0.0-beta.4, 2026-12-21 |
| Docker MCP Gateway | [`4b5180c`](https://github.com/docker/mcp-gateway/tree/4b5180c5ba8e1b456c53b36b7f90f17964131a16), 2026-11-19; last release v0.44.3, 2026-10-26 |
| Cloudflare codemode | [`d7f3982`](https://github.com/cloudflare/agents/tree/d7f3982ef27e57119630d9b613fbd45ad2dbfe14), `@cloudflare/codemode` 0.5.12, 2026-12-30 |
| Codex | [`cfbdbdc`](https://github.com/openai/codex/tree/cfbdbdcc4a6308425c91e70d30fca332f1bdd530), 2026-12-28 |
| Monty, a Python subset in Rust | [1.7.0](https://github.com/pydantic/monty/tree/46a2daa8a6273216bd3969d23576bfcfa998b460), 2026-11-24 |
| rquickjs, QuickJS for Rust | [0.15.0](https://github.com/DelSkayn/rquickjs/tree/65683b3eb73a1818287357ddf2c3fddd23d281d4), 2026-11-27 |
| Vendor docs and papers | read 2026-12-31, linked where used |

## 1. The answer

1. **Build MCP first, code mode second.** Both need one new thing: a `Tool` whose schema is known only at run time.
2. **MCP: a small client on `rmcp`, in a private module.** Each remote tool becomes one plain `Tool`, named `mcp__<server>__<tool>`.
3. The application opens the connection and passes its tools to `use_tools`. No turn owns a connection.
4. Start with HTTP. Add stdio servers on the host next. Do not make keelrs an MCP server.
5. **Code mode: one opt-in tool, built from an explicit list of tools.** Direct calls stay the default.
6. **The program holds nothing.** It has no files, network or secrets. Its only power is to call the tools on its list.
7. **Run the engine in its own worker process on the host**, not in the application's process and not in the sandbox.
8. Every nested call goes through the same checks as a direct call, and is written to the store before it starts.
9. First engine to try: Monty through `monty-pool`. Fallback: QuickJS in a worker of our own. A prototype must decide.
10. Code mode saves a lot with many calls or large results. It saves nothing, or costs more, with one or two calls in a row.
11. Many tools is a separate problem. Tool search solves it without any program.

## 2. Older research

| Research | What it settled | What changed since |
|---|---|---|
| [mission-control, part 2](https://github.com/fpaschos/keelrs/blob/research/mission-control-and-flows/docs/research/mission-control/2-extensions-and-tools.md) (2026-12-03) | `rmcp` directly in a private module. One `Tool` constructor with a run-time schema. The name `mcp__server__tool` and an allow list. The client is always on the host. One pause primitive for approvals. | The design holds. Four facts do not. "pi has no MCP": it has had MCP and code mode since 2026-09-29. `rmcp` 3.12.1 is now 3.17.1 and speaks all five revisions. `Mcp::in_sandbox` cannot work with today's `exec` (section 7). "`rquickjs` first" is unsafe in the application's process (section 8). |
| [mission-control, part 1](https://github.com/fpaschos/keelrs/blob/research/mission-control-and-flows/docs/research/mission-control/1-library-and-server.md) (2026-12-03) | Patterns for one sandbox per instance. | Nothing that matters here. |
| [daemon-and-crew](https://github.com/fpaschos/keelrs/blob/research/daemon-and-crew/docs/research/daemon-and-crew.md) (2026-12-28) | An OS lock around `bash` first, a remote backend later. MCP later, on `rmcp`. | Holds. |
| [stuck-and-leftover-commands](https://github.com/fpaschos/keelrs/blob/research/stuck-and-leftover-commands/docs/research/stuck-and-leftover-commands.md) (2026-12-31) | Nobody in keelrs owns a long-lived process. | Holds. A stdio MCP server is such a process, so it needs an owner. |
| [tool-call-ordering](https://github.com/fpaschos/keelrs/blob/research/tool-call-ordering/docs/research/tool-call-ordering.md) (2026-10-27) | A remote server's own hints never make a call "read only". After a restart, a call "may have partly run". | Holds. Both rules apply to nested calls too. |
| [canonical-event-contents](https://github.com/fpaschos/keelrs/blob/research/canonical-event-contents/docs/research/canonical-event-contents.md) (2026-10-27) | Write to the store before a side effect. | Holds. It has no event for a nested call. |
| [sandboxes](https://github.com/fpaschos/keelrs/blob/research/sandboxes/docs/research/sandboxes.md) (2026-10-27) | Streaming `exec`; stdin is given once. | Built that way. It rules out a live conversation with a process in the sandbox. |
| [sandbox-server](https://github.com/fpaschos/keelrs/blob/worktree-research-sandbox-server/docs/research/sandbox-server/README.md) (2026-10-29) | Credentials are added by a proxy on the host side. | Holds. The same idea keeps credentials out of programs. |
| [rig-tools](https://github.com/fpaschos/keelrs/blob/research/rig-tools/docs/research/rig-tools.md) | How Rig's tools work. | Replaced: keelrs has its own `Tool` now. |

## 3. What code mode is, and what it gains

### 3.1 Four variants

| Variant | Who runs the program | Examples |
|---|---|---|
| Embedded engine, tools as functions | The harness, on the host or beside it | pi, Codex, Goose, Pydantic AI, Cloudflare |
| Program in the agent's sandbox | The sandbox, with a channel back to the host | Anthropic's post on [code execution with MCP](https://www.anthropic.com/engineering/code-execution-with-mcp) |
| Provider's container | The model provider | [Anthropic](https://platform.claude.com/docs/en/agents-and-tools/tool-use/programmatic-tool-calling), [OpenAI](https://developers.openai.com/api/docs/guides/tools-programmatic-tool-calling) |
| Program inside an MCP server | A server that offers `search` and `execute` | [Cloudflare's API server](https://blog.cloudflare.com/code-mode-mcp/), Docker's gateway |

Two separate savings are often mixed together **[infer]**:

- **Discovery**: the model does not see every tool definition. Tool search gives this without a program.
- **Results**: intermediate results stay out of the model's context. Only a program gives this.

### 3.2 The size of a tool list, measured

I counted the tokens of a public catalog in pi's repo: [42 MCP servers, 1,230 tools](https://github.com/earendil-works/pi/tree/6549fef836a13f6e9e8a073761c809616e5dd19a/packages/evals/lab/catalog). The tokenizer is OpenAI's `o200k_base`, so other models will differ. **[ran]**

| What the model sees | All 1,230 tools | GitHub (91 tools) | Filesystem (14 tools) |
|---|---|---|---|
| JSON schemas | 375,585 | 23,497 | 1,762 |
| TypeScript signatures, all descriptions | 267,842 (−29%) | 18,874 | 1,162 |
| Signature and first sentence only | 75,778 (−80%) | 6,721 | 451 |
| Names only | 14,216 (−96%) | 852 | 120 |

- The syntax saves little. Leaving out the descriptions saves a lot.
- Only 465 of the 1,230 tools (38%), in 14 of the 42 servers, declare an output schema. For the rest, the program's author does not know what a call returns.

### 3.3 Independent studies

| Study | Conditions | Result |
|---|---|---|
| [CodeAct](https://arxiv.org/html/2402.01030v4), 2024 | GPT-4 of 2023 | 74.4 against 52.4, in 5.5 turns against 7.6. Worse on single API calls: 76.7 against 82.7. **[read]** |
| [Bitter Lesson of Tool Calling](https://arxiv.org/html/2608.06370v1), 2026 | 14 models, BFCL v4, Python | Code is equal or better in 11 of 14. It breaks some models: GPT-4o falls from 81.9 to 55.0. Tokens break even near 26 tools. **[read]** |
| [Beyond Plain MCP](https://arxiv.org/html/2611.19123v1), 2026 | Small open models | Qwen3.8-27B: 26,602 to 4,362 tokens, success 0.857 to 0.992. Describing what tools return moved success by up to 39.5 points. **[read]** |
| [Six Pitfalls](https://arxiv.org/html/2612.15434v1), 2026 | Six models, two suites, usage as reported by the providers | No reliable saving on suite 1. On suite 2 only two of six were cheaper (−21.8%, −16.6%). Cache prices changed the sign for three models. **[read]** |
| [execute_code ablation](https://arxiv.org/html/2607.10569v1), 2026 | A coding agent | Pass rates tied. Tokens: −24.6%, −19.9%, and two results that are not significant (−6.7%, +14.4%). **[read]** |

### 3.4 Vendors' own numbers

- Anthropic: 150,000 to 2,000 tokens, "98.7%". This is [one worked example](https://www.anthropic.com/engineering/code-execution-with-mcp), not a benchmark. **[claim]**
- Anthropic: [43,588 to 27,297 tokens](https://www.anthropic.com/engineering/advanced-tool-use) on research tasks. Tool search alone raised Opus 4.5 from 79.5% to 88.1% on an MCP evaluation. **[claim]**
- Anthropic: about 38% fewer billed input tokens with 75 tools. But on τ²-bench, with one or two calls in a row per turn, [the same scores and about 8% more cost](https://platform.claude.com/docs/en/agents-and-tools/tool-use/programmatic-tool-calling). **[claim]**
- Cloudflare: [2,500 endpoints in about 1,000 tokens](https://blog.cloudflare.com/code-mode-mcp/) instead of 1.17 million. Definitions only. Its [README](https://github.com/cloudflare/mcp) uses a fairer baseline of 244,047. **[claim]**
- pi: one task, two to six runs per model, [method in the repo](https://github.com/earendil-works/pi/blob/6549fef836a13f6e9e8a073761c809616e5dd19a/packages/evals/evals/codemode-tools.eval.ts). Opus 5.5 used 7.4k input tokens against about 18.5k with tool search. The task (many pages of invoices) suits code mode. **[claim]**
- pi also found that one line saying what tools return cut Opus 5.5 from 2.6 scripts per run to 1.1–1.5 (commit `3b308631dd`). **[claim]**

### 3.5 When it helps

| Helps | Does not help |
|---|---|
| Many calls of the same kind (pages, files, ids) | One call, or two in a row |
| Large results of which little is needed | Results the model must read anyway |
| Joins, sums, filters | Steps where the model must judge after each one |
| Parallel calls with one summary | Writes that a person should approve one by one |

Latency falls because there are fewer model turns. I found no independent latency study with enough detail to quote.

New kinds of error appear: wrong guess of a return shape, wrong tool name, use of an API that is not there (pi saw models call `process.cwd()`).

## 4. What others do

### 4.1 Docker

**The main change: Docker archived both repos this month.** [`docker/mcp-registry`](https://github.com/docker/mcp-registry) on 2026-12-16 and [`docker/mcp-gateway`](https://github.com/docker/mcp-gateway) on 2026-12-17, by GitHub's own `archivedAt`. **[read]** I found no announcement. The docs still describe both as current. Do not build on them.

| Part | State | Facts |
|---|---|---|
| Gateway | Repo archived | A `docker mcp` plugin. One endpoint in front of many servers. |
| Catalog | In the docs as current | [Over 300 servers](https://docs.docker.com/ai/mcp-catalog-and-toolkit/) **[claim]** |
| Toolkit | In the docs as current | The user interface in Docker Desktop, [classic UI only](https://docs.docker.com/ai/mcp-catalog-and-toolkit/toolkit/) |
| Dynamic MCP | [Experimental](https://docs.docker.com/ai/mcp-catalog-and-toolkit/dynamic-mcp/) | The model can find, add and remove servers during a session |
| Code mode | Experimental | See below |
| Signing | Shipped | Checked [only for `docker.io/mcp/*`](https://github.com/docker/mcp-gateway/blob/4b5180c5ba8e1b456c53b36b7f90f17964131a16/pkg/gateway/pull.go#L69-L108) |

- **Isolation per server is the good idea.** Each stdio server runs in a container with [1 CPU, 2 GB and no new privileges](https://github.com/docker/mcp-gateway/blob/4b5180c5ba8e1b456c53b36b7f90f17964131a16/pkg/gateway/clientpool.go#L324-L350). The network is open by default. **[read]**
- **Secrets**: Docker Desktop fills them in. The server's process still sees its own secret in plain text. **[read]**
- **Interceptors** run [before and after a tool call](https://github.com/docker/mcp-gateway/blob/4b5180c5ba8e1b456c53b36b7f90f17964131a16/pkg/interceptors/interceptors.go#L58-L145), as a command, container or HTTP request. One can block a call. **[read]**
- **Its code mode is a warning.** The JavaScript runs [inside the gateway's process](https://github.com/docker/mcp-gateway/blob/4b5180c5ba8e1b456c53b36b7f90f17964131a16/pkg/codemode/exec.go#L13-L48), with no time or memory limit. The [blog post](https://www.docker.com/blog/dynamic-mcps-stop-hardcoding-your-agents-world/) says it runs in a container; the source does not. **[read]**
- Interceptors, the secret scan and the call log wrap [only the outer call](https://github.com/docker/mcp-gateway/blob/4b5180c5ba8e1b456c53b36b7f90f17964131a16/pkg/gateway/run.go#L312-L322). So nested calls skip them. **[infer]** from the source, not run.
- Docker Sandboxes (`sbx`) has [a separate MCP gateway](https://docs.docker.com/sandboxes-cli/mcp-gateway/). Its docs warn: "Local stdio servers run on the host, outside sandbox isolation." **[read]**

### 4.2 Cloudflare

- Still marked [Experimental](https://github.com/cloudflare/agents/blob/d7f3982ef27e57119630d9b613fbd45ad2dbfe14/packages/codemode/README.md). JavaScript in a fresh Worker. The network is off by default; calls go back over RPC. Output is cut at 24,000 characters. **[read]**
- [Restart](https://github.com/cloudflare/agents/blob/d7f3982ef27e57119630d9b613fbd45ad2dbfe14/docs/codemode/runtime.md): it runs the program again and answers finished calls from a log. A crash after the call but before the log entry makes the call run twice. It asks for calls one after the other, because `Promise.all` breaks this. **[read]**
- [Approvals](https://github.com/cloudflare/agents/blob/d7f3982ef27e57119630d9b613fbd45ad2dbfe14/docs/codemode/approvals.md) use the same method: stop, wait, run again. The older `createCodeTool` leaves out tools that need approval. **[read]**

### 4.3 Anthropic and OpenAI

- Anthropic's programmatic tool calling is stable. The Python program runs in **Anthropic's container**. A nested call comes to the client as a normal `tool_use` with a `caller` field. **[read]**
- Its `allowed_callers` setting is ["not a hard API-level block"](https://platform.claude.com/docs/en/agents-and-tools/tool-use/programmatic-tool-calling). The client must check for itself. MCP connector tools are not supported in it. **[read]**
- [Tool search](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool) is stable: up to 10,000 deferred tools. Anthropic suggests it from about 10 tools or 10,000 tokens. **[read]**
- OpenAI's hosted version runs JavaScript. An MCP tool's `require_approval` [can pause the program](https://developers.openai.com/api/docs/guides/tools-programmatic-tool-calling). It asks for idempotent functions. **[read]**
- Rig 0.47.1 has no field for `allowed_callers`, so keelrs could not use the provider versions without work in Rig. **[infer]**

### 4.4 Codex

- V8, a new isolate per program, no files or network, in [a separate host process](https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/features/src/lib.rs#L1568-L1616). **[read]**
- Most bundled models are set to use only code mode: 14 of 15 in `models.json`. **[read]**
- Nested calls enter [the same tool runtime as direct calls](https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/core/src/tools/code_mode/mod.rs#L354-L459), marked with their source and their own id. The code tool cannot call itself. **[read]** This is the model to copy.

### 4.5 pi and Flue

- pi runs JavaScript in [QuickJS compiled to WebAssembly](https://github.com/earendil-works/pi/blob/6549fef836a13f6e9e8a073761c809616e5dd19a/packages/codemode/README.md), in a worker thread: 256 MB, 60 s, 10,000 tokens of output. **[read]**
- Each tool has an [exposure level](https://github.com/earendil-works/pi/blob/6549fef836a13f6e9e8a073761c809616e5dd19a/packages/coding-agent/docs/mcp.md): `codemode` (default for MCP), `deferred` (found by `tool_search`), `direct` or `hidden`. **[read]**
- Nested calls go through the normal tool pipeline with a `parentToolCallId`. The record keeps up to 256 calls and their arguments, but not their results. **[read]**
- [`pi-durable`](https://github.com/earendil-works/pi/blob/6549fef836a13f6e9e8a073761c809616e5dd19a/packages/durable/src/codemode/codemode.ts) can continue a program after a restart: fixed clock and random seed, a journal of results, and the program run again. It refuses if the engine version changed. **[read]**
- Flue 3 gets both from pi: HTTP MCP only, code mode opt-in, and the same hooks for direct and nested calls. **[read]**

### 4.6 Rig: code mode is gone

Rig tried several forms in ten weeks, then [removed them all on 2026-12-18](https://github.com/0xPlaygrounds/rig/pull/3757). **[read]**

1. October: Monty, replaced the same day by Steel (a Scheme), because Monty did not build on stable Rust.
2. 9 December: [Rust compiled to WebAssembly](https://github.com/0xPlaygrounds/rig/pull/3639) in a sandbox with limits.
3. 10 December: [native Rust with cargo](https://github.com/0xPlaygrounds/rig/pull/3652), with no sandbox and no limits.
4. December: JavaScript in a browser frame, and a `cargo` tool with a kept workspace.
5. 18 December: "remove workflows, code-mode plugins, and legacy helpers (-15.5k lines)". The PR gives no deeper reason.

So the next Rig release has no code mode to reuse. The October reason against Monty no longer holds: 1.7.0 builds on stable Rust 1.101. **[ran]**

Rig's MCP client (`rig-rmcp`) fills Rig's own tool registry. keelrs does not use that registry, so it would be a second path. Its [interop notes](https://github.com/0xPlaygrounds/rig/blob/v0.48.0-rc.5/plugins/rig-mcp-client/INTEROP.md) are useful: offering the newest revision in `initialize` broke GitHub's server. **[read]**

### 4.7 Others with something different

- LangChain Deep Agents: `interrupt_on` approval is [not applied to each nested call](https://docs.langchain.com/oss/python/deepagents/interpreters). **[read]**
- [Pydantic AI](https://pydantic.dev/docs/ai/harness/code-mode/index) runs Monty. Tools that need approval stay direct calls. Limits: 30 s, 256 MiB, 100 calls. **[read]**
- [Goose](https://goose-docs.ai/docs/guides/managing-tools/code-mode) suggests code mode from about five extensions. **[read]**

## 5. MCP today

### 5.1 The protocol

- The current revision is [2026-07-28](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/b01915d4bbce59b39f65a36a89282f40e72921a4/docs/specification/2026-07-28/changelog.mdx?plain=1#L10-L131). The next one is planned for 2027-03-30. **[read]**
- **It has no session.** There is no `initialize`. Each request carries its version and capabilities. `server/discover` replaces the handshake.
- **Servers no longer send requests.** A server that needs input answers `input_required`, and the client sends the call again with the answer.
- **Roots, sampling and logging are [deprecated](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/b01915d4bbce59b39f65a36a89282f40e72921a4/docs/specification/2026-07-28/deprecated.mdx?plain=1#L26-L31)**, with removal not before 2027-07-28. Elicitation stays, through `input_required`.
- Transports: stdio and Streamable HTTP. The old HTTP+SSE transport is deprecated.
- [Authorization](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/b01915d4bbce59b39f65a36a89282f40e72921a4/docs/specification/2026-07-28/basic/authorization/index.mdx?plain=1) is optional, and for HTTP only. It is OAuth with PKCE and a token bound to one server. stdio servers take credentials from their environment.
- [Tool results](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/b01915d4bbce59b39f65a36a89282f40e72921a4/docs/specification/2026-07-28/server/tools.mdx?plain=1#L503-L522) can carry `structuredContent`, any JSON value, described by an optional `outputSchema`. This is what a program needs.
- Tool hints such as "read only" [must be treated as untrusted](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/b01915d4bbce59b39f65a36a89282f40e72921a4/docs/specification/2026-07-28/server/tools.mdx?plain=1#L311-L314), unless the server is trusted.
- Tool lists have a lifetime (`ttlMs`). A client can also subscribe to changes.

### 5.2 `rmcp`

- Official, Apache-2.0, all five revisions. **[read]** It moves fast: 29 stable releases since July, two of them major.
- `serve()` still starts with the old handshake. [`ClientLifecycleMode::Auto`](https://github.com/modelcontextprotocol/rust-sdk/blob/rmcp-v3.17.1/crates/rmcp/README.md) tries `server/discover` first, then falls back after 10 s. pi and Rig do the opposite, because some servers break on unknown requests. **[read]**
- Dropping a call's future sends a cancel message, best effort. There is no default time limit, and no check of output schemas. **[read]**
- Dropping a stdio connection only [spawns a task that kills the child](https://github.com/modelcontextprotocol/rust-sdk/blob/rmcp-v3.17.1/crates/rmcp/src/transport/child_process.rs#L68-L80). If the runtime is stopping, that task may never run. `close()` is the safe way. **[read]**
- Weight: client, stdio and HTTP features add only 8 crates that keelrs does not already have. **[ran]**
- With keelrs's 14-day wait, 3.17.1 is too new today. 3.15.0 (2026-12-15) is old enough.

### 5.3 The least a keelrs client needs

| Needed at first | Can wait | Leave out |
|---|---|---|
| Streamable HTTP | stdio on the host | HTTP+SSE |
| Old and new handshake | Subscription to list changes | Roots, sampling, logging |
| `tools/list` with pages, `tools/call` | OAuth sign-in helpers | Prompts and resources |
| A token given by the application | Elicitation, with approvals | Retry of a tool call |
| Allow list, name rules, time limit, size limit | Tasks | |
| Cancel on drop | | |

Results map to what keelrs has: `structuredContent` to a JSON part, text to a text part, `isError` to a failed result. keelrs has [no image part](https://github.com/fpaschos/keelrs/blob/b32d286148205f8375971d3f5182e24e2852ee35/keelrs/src/event.rs), so an image must become a line that says it was left out.

### 5.4 Should keelrs be an MCP server?

**No, not now.** An application can already put `rmcp`'s server in front of an agent. An agent run is long, has a stream and can be cancelled; that needs the Tasks extension, which is young. ACP already covers "drive this agent" in `keelrsd`. **[infer]**

One gap is real: `keelrsd` [ignores the `mcpServers`](https://github.com/fpaschos/keelrs/blob/b32d286148205f8375971d3f5182e24e2852ee35/keelrsd/README.md) that an ACP client sends. stdio support closes it.

## 6. Where each thing runs

### 6.1 Today

```text
 HOST PROCESS (secrets, model keys)                SANDBOX (local, or remote)
 +-----------------------------------+             +------------------------+
 | keelrs run -> Tool::host          |             | commands, files        |
 |            -> Tool::sandbox ------|-- exec ---->|                        |
 +-----------------------------------+             +------------------------+
```

### 6.2 MCP servers

```text
 HOST PROCESS
 +------------------------------+
 | keelrs run -> Tool           |-- HTTPS + token --> (a) remote server
 |               (MCP client)   |-- stdin/stdout ---> (b) child process on the host
 |                              |-- stdin/stdout ---> (c) `docker run -i`, own container
 |                              |-- needs live exec -> (d) process in the sandbox
 +------------------------------+
```

| | Who holds the credential | What a bad server can reach | Works with a remote sandbox |
|---|---|---|---|
| (a) HTTP | Host adds the token | Only what is sent to it | Yes |
| (b) stdio on host | The server's process | **Everything the user can** | Yes, but it sees the host's files, not the sandbox's |
| (c) own container | The container | The network, and its mounts | Yes, same remark |
| (d) in the sandbox | The sandbox, so the model can read it | The sandbox | Yes, once `exec` supports it |

- (c) needs no code in keelrs: the command is `docker run --rm -i ...`. Document it as the advice for servers that are not trusted. **[infer]**
- (d) is right for servers that must see the sandbox's files, such as a language server.

### 6.3 Option A: engine in a worker on the host (recommended)

```text
 HOST PROCESS (secrets)               WORKER PROCESS             SANDBOX
 +----------------------------+       (empty environment)        +--------------+
 | code tool                  |       +------------------+       |              |
 |   program ---------------- | ----> | engine           |       |              |
 |   check, record, run  <--- | ----- | "call X(args)"   |       |              |
 |     Tool::host             | ----> | result           |       |              |
 |     MCP tool --> HTTPS     |       | no files         |       |              |
 |     Tool::sandbox ---------|-------| no network ------|-exec->| commands     |
 +----------------------------+       +------------------+       +--------------+
```

- The line to the sandbox starts at the host. The worker cannot reach it.
- Calls cross the worker's stdin and stdout. No port, no token.
- **A remote sandbox changes nothing**, because only finished tool calls go there.
- An engine bug gives an attacker a process with no secrets in its environment. It is still a process of the same user, so an OS lock should be added later. **[infer]**

### 6.4 Option B: engine inside the application's process

Same picture without the worker. Fastest and simplest. But one engine bug is then code execution next to the secrets, and a crash ends the application. Section 8 shows this is not theory.

### 6.5 Option C: program in the sandbox

```text
 HOST PROCESS                           SANDBOX
 +---------------------------+          +---------------------------+
 | broker: check, record, run|<= calls =| python program.py         |
 |   host and MCP tools      |== data =>|   + small tool library    |
 +---------------------------+          +---------------------------+
```

- Gives a real language with packages and files, and the isolation the sandbox already has.
- Needs Python or Node in every sandbox image.
- **Needs a channel that keelrs does not have.** `ExecRequest.stdin` is [bytes given once](https://github.com/fpaschos/keelrs/blob/b32d286148205f8375971d3f5182e24e2852ee35/keelrs/src/sandbox/exec.rs#L51). Nothing can be written to a running command. **[read]**
- Other channels: a unix socket (local only), HTTP back to the host (needs a port, a token and an open network), or files that both sides poll (slow, works everywhere).
- Any process in the sandbox could use the channel, not only the program. **[infer]**
- Without host tools it exists today: the model writes a script with `bash`.

### 6.6 Option D: the provider's container

```text
 HOST PROCESS  <== tool_use / tool_result ==>  PROVIDER (model + container with program)
```

- No engine to run, and nested calls arrive as normal calls.
- Works with one provider at a time. Tool results go to that provider's container. Needs new fields in Rig.

### 6.7 Comparison

| | A: worker | B: in process | C: sandbox | D: provider |
|---|---|---|---|---|
| Secrets away from the program | Yes | Only while the engine has no bug | Yes | Yes |
| Host and MCP tools | Yes | Yes | After a new channel | Yes |
| Remote sandbox | Yes | Yes | Hard | Yes |
| Any model | Yes | Yes | Yes | No |
| Hard stop | Kill the worker | Engine must cooperate | Kill the command | Provider's limit |
| Packages, files | No | No | Yes | Some |
| Continue after restart | Possible | Possible | No | While the container lives |
| New work in keelrs | Medium | Small | Large | Medium, in Rig |

## 7. How the program calls a tool

One rule for every option: **the program sends a name and JSON; the host decides.** The [MCP client guide](https://modelcontextprotocol.io/docs/2026-07-28/develop/clients/client-best-practices) says the same: credentials stay with the host, each nested call is authorized, and the channel is in-process or stdio so that the network can stay closed. **[read]**

| Channel | Local | Remote sandbox | Remark |
|---|---|---|---|
| Functions in the engine | Yes | Not needed | Option B |
| stdin/stdout of a worker | Yes | Not needed | Option A |
| stdin/stdout of `Sandbox::exec` | Not today | Not today | Needs a live stdin in the `SandboxBackend` contract |
| Unix socket | Yes | No | |
| HTTP to the host | Yes | Needs a route and a token | The sandbox needs network |

A live stdin would open two doors at once: option C, and MCP servers in the sandbox. That makes it worth its own decision later. It is not needed for the recommended path.

## 8. The runtime for the program

### 8.1 Engines

| Engine | Language | Parallel tool calls | Limits | Save and continue | Main problem |
|---|---|---|---|---|---|
| **Monty** 1.7.0, with `monty-pool` | Python subset | Yes **[ran]** in process | Memory, time, depth, number of calls | **Yes [ran]** | Needs a worker binary; 37 new crates in the application **[ran]** |
| **rquickjs** 0.15.0 | JavaScript | Yes **[ran]** | Memory, stack, interrupt **[ran]** | No | C code; no advisories from upstream |
| boa 0.22.0 | JavaScript | Yes **[infer]** | No memory limit found | No | [Calls itself experimental](https://github.com/boa-dev/boa/blob/337a3668a0dc86dd401ea20906e782249a64a228/README.md) |
| deno_core 0.415.0 | JavaScript | Yes **[infer]** | Heap, stop from another thread | No | V8 download of about 40 MB; not `Send` |
| wasmtime 52.0.1 | What the guest offers | Yes | Fuel, time, memory | No | A language must still be put inside; 30 advisories in Nov–Dec 2026 |
| rhai 1.28.0 | Its own | [No async](https://rhai.rs/book/patterns/blocking.html) | Operations, sizes | No | Models do not know it |
| starlark 0.14.3 | Python-like | No async found | Best effort | No | ["Not … secure against truly malicious code"](https://github.com/facebook/starlark-rust/blob/e6bcc4effd909c006e3843ce2f82167c22f2d909/starlark/src/eval/runtime/evaluator.rs) |
| RustPython 0.6.0 | Python | No bridge found | Depth only found | No | "Not totally production-ready" |
| mlua, Luau 0.12.3 | Luau | Needs a helper | Memory, interrupt | No | C++ code; little model data |
| Compiled Rust | Rust | Yes | From outside only | No | Needs a toolchain and seconds per run; Rig dropped it |

"No" and "not found" mean that no such API was found in the source or docs.

### 8.2 Do not run the engine beside the secrets

- [RUSTSEC-2026-0709](https://api.osv.dev/v1/vulns/RUSTSEC-2026-0709) (2026-12-21): `rquickjs` before 0.15.0 has memory bugs. Two can be reached from under 300 bytes of plain JavaScript. The advisory says bugs of this class were exploited against a production service this month, with native code execution in the host. **[read]**
- 0.15.0 has the fixes. But [upstream no longer accepts private reports or issues CVEs](https://github.com/quickjs-ng/quickjs/blob/v0.19.0/SECURITY.md), so the next bug may come with no warning. **[read]**
- Monty's own docs say the same about Monty: [the pool is for untrusted code](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/docs/quickstart/rust.md); the in-process crate is for code you control. **[read]** Its first bounty round [was broken in under 48 hours](https://pydantic.dev/articles/hack-monty-postmortem.md), since fixed.
- A program is untrusted code. The model writes it after reading web pages, files and tool results. **[infer]**

### 8.3 What I ran

**rquickjs 0.15.0, in process [ran]:**

- New engine and one small program: 89 µs on average.
- 20 parallel tool calls of 100 ms each: 103 ms in total.
- `while (true) {}` stopped at 500 ms by the engine's interrupt. **A `tokio` timeout of 100 ms around it did not stop it**: the program ended at 700 ms, at the engine's own limit.
- 32 MiB memory limit: an error after 56 ms.
- Dropping the run dropped all three open tool calls.
- A promise that never settles waits for ever, until an outer timeout.
- `process`, `require`, `fetch`, `setTimeout` and `console` do not exist. `eval` does. TypeScript syntax is refused.

**Monty 1.7.0, in process [ran]:**

- 20 parallel tool calls of 100 ms each, with `asyncio.gather`: 107 ms in total.
- `while True: pass` stopped at a 300 ms limit. Endless recursion gives an error.
- **The memory limit did not work in process.** A program that grows a list passed its 32 MiB limit. Only the 5 s time limit stopped it, and macOS reported a peak footprint of 47 GB. The limit counts through [Monty's own allocator](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-alloc/src/lib.rs), which the worker binary installs and my test did not.
- **Saving works.** I paused a program at its second tool call, saved 1,774 bytes, loaded them and finished with the right answer. This was in one process; the docs say other processes work too.
- Release build of the engine: 43 s, 13.9 MB binary.

I did not run `monty-pool`.

### 8.4 Which language

- Models write both Python and JavaScript well. In [McEval](https://arxiv.org/html/2406.07436) (2024), GPT-4o passed 76% in Python and 62% in JavaScript. The tasks may not be equally hard. **[read]**
- I found no test that compares languages inside code mode.
- A subset is a risk. Monty has [no `yield`, `del` or `async with`](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/docs/limitations/language.md), and about 30 standard modules. Short glue programs rarely need them. **[infer]**

### 8.5 Recommendation

**Prototype `monty-pool` first.** It gives the worker, the async calls, the limits and the saved state that we would otherwise build. The costs:

- The application must ship a second binary, from a Python package or built from source.
- `monty-pool` adds 37 crates that keelrs does not have (`rmcp` adds 8). **[ran]** So it belongs in its own crate, not in `keelrs`.
- The engine, with 163 crates, is only in the worker binary. That binary also carries the `Python-2.0.1` licence. The crates that the application links are MIT.
- A saved program can be read only by a compatible Monty version.

**Fallback: rquickjs in a small worker of our own.** Fewer crates and full JavaScript, but we own the protocol, the pool and the patching.

## 9. Security

### 9.1 What code mode changes

| Risk | Better | Worse |
|---|---|---|
| Prompt injection in a result | Text that only the program sees never reaches the model | The model does not see what happened, so it cannot notice either |
| Injection through generated code | | A result pasted into code or `eval` becomes code |
| Secrets | The program never holds them | A tool that returns a secret can pass it to another tool |
| Data leaving | No network in the program | One program can read from one server and write to another in milliseconds |
| Approvals | | A person sees a program, not the calls. Loops make many calls. |
| Record | | Nested calls are invisible unless recorded |
| Compute abuse | | Endless loops, memory, thousands of calls |

### 9.2 Rules for keelrs

1. **Same path.** A nested call uses the same schema check, time limit and record as a direct call. Docker and LangChain show what happens otherwise.
2. **Approval is per nested call.** The MCP guide: ["Approving the script does not grant blanket approval"](https://modelcontextprotocol.io/docs/2026-07-28/develop/clients/client-best-practices). **[read]** Until keelrs has approvals, leave such tools out of the program's list.
3. **The list is the permission.** Start with tools that only read. This limits the confused deputy, where a harmless looking call uses the host's rights for someone else.
4. **Hints from a server never remove a check.** They may add one.
5. **The name comes from the application**, not from what the server calls itself. The [specification](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/b01915d4bbce59b39f65a36a89282f40e72921a4/docs/specification/2026-07-28/server/tools.mdx?plain=1#L316-L339) says so too.
6. **Changed definitions.** A server can [change a tool after it was approved](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/b01915d4bbce59b39f65a36a89282f40e72921a4/docs/docs/2026-07-28/tutorials/security/local-server-security.mdx?plain=1#L93-L100). Read the list once at connect. A new list is used only when the application asks for it. Later: compare hashes and report the change.
7. **Descriptions are untrusted text in the prompt.** The allow list is the first defence.
8. **A token goes to one server only.** Never pass a user's token through.
9. **A stdio command is code execution on the host.** It comes from the application, never from a file in the project or from the model.
10. **Hard limits**: time, memory, output, number of calls, calls at once. No program inside a program.

## 10. Fit with keelrs

### 10.1 What already fits

- `Tool` is [a plain value](https://github.com/fpaschos/keelrs/blob/b32d286148205f8375971d3f5182e24e2852ee35/keelrs/src/tool.rs#L73) that holds a JSON schema and a function from JSON to JSON. An MCP tool fits with no new kind of tool. Only a constructor is missing.
- [`call()`](https://github.com/fpaschos/keelrs/blob/b32d286148205f8375971d3f5182e24e2852ee35/keelrs/src/agent/rig/call.rs#L68) already does the schema check, the run and the time limit for one call. A nested call can reuse it.
- A handler receives the turn's sandbox. The code tool passes it on, so `Tool::sandbox` works inside a program, on any backend.

### 10.2 API sketches

None of this exists. Names are open.

```rust
// SKETCH: a tool whose schema is known only at run time.
Tool::dynamic(name, description, schema, |args: Value, call: ToolCall| async move { /* Value */ })

// SKETCH: the application connects once and keeps the handle.
let docs = Mcp::http("docs", "https://example.com/mcp")
    .token(token)
    .allow(["search", "read_page"])      // a missing name is an error here
    .connect()
    .await?;

// SKETCH: in the agent function, MCP tools are plain tools.
cx.use_tools(docs.tools());

// SKETCH: code mode is one tool, made from a list of tools.
let programs = Programs::new(limits)?;   // owns the workers, lives in the application
cx.use_tool(programs.tool(docs.tools()));
```

Why this shape:

- **No `use_mcp` and no `use_code_mode`.** `use_tool` and `use_tools` already declare tools. A second way to do it would be a design decision with no gain.
- **An explicit list** answers three questions at once: what the program may do, what the model sees directly, and how to leave out dangerous tools.
- It differs from pi, where the program sees all tools of the turn. The cost: built-ins such as `read` are not values today, so they cannot be on the list at first.
- The connection is opened outside the agent function, because that function is not async and runs again for each turn.

### 10.3 Point by point

| Topic | Fit |
|---|---|
| **Names** | `mcp__<server>__<tool>`. Cut to the provider's limit with a short hash, as Flue does (64 characters). A clash with a reserved name fails, as today. The code tool's own name becomes a normal declared name. |
| **`only([...])`** | It narrows built-ins only. The program's list is separate, so neither changes the other. If built-ins join the list later, a tool left out by `only` must also be missing in programs. |
| **Structured output** | `finish_structured` must not be callable from a program. It ends the turn, and a program is one call inside it. |
| **Time** | keelrs sets no time limit by default. MCP tools and programs need one: 60 s is common. |
| **Output** | Use the limits of `bash`: 2,000 lines or 50 KB. Say in the result that it was cut. |
| **Cancel by drop** | Works for nested calls. A compute loop does not notice a drop, so the worker must be killed. Test this. |
| **Parallel calls** | A program can start many at once. Set a maximum. Conflicts between writes are not solved for direct calls either. |
| **Errors** | A failed nested call becomes an exception in the program. The program may catch it, so the record must show it. |

### 10.4 Events

Today a tool call has [no parent](https://github.com/fpaschos/keelrs/blob/b32d286148205f8375971d3f5182e24e2852ee35/keelrs/src/event.rs#L30), and every tool result becomes part of the model's history.

- **Needed**: two new events, "nested call started" and "nested call finished", with the parent call's id, name and arguments. They must stay out of the model's history.
- The first must be stored **before** the call runs. Otherwise a crash hides a side effect.
- **The hard part**: the run holds the only right to write (`&mut` sink), and one write happens at a time. A tool cannot write from inside its handler. It needs a channel to the run, and an answer back when the write is done. This is a concurrency decision.
- `Event` is not `non_exhaustive`, on purpose. New variants break every adapter's build, and each adapter must choose what to show.
- pi records nested calls only with the final result. That is simpler, but a crash loses the record.

### 10.5 Restart halfway through a program

Today a restart [settles the dispatch as aborted](https://github.com/fpaschos/keelrs/blob/b32d286148205f8375971d3f5182e24e2852ee35/keelrs/src/agent/instance/actor.rs#L292) and answers open calls with "aborted".

| Level | What it needs | Result |
|---|---|---|
| 0. No record | Nothing | Nobody knows which nested calls ran |
| 1. **Abort with a record** | The two events | The log shows what finished and what "may have partly run" |
| 2. Run again from a journal | Fixed clock and random numbers, stored results, same engine version | Continues. A call without a stored result is still uncertain |
| 3. Saved engine state | Monty's snapshot at each call | Continues without running again. Tied to a Monty version |

Level 1 is enough for now. Levels 2 and 3 make sense only when keelrs can continue any dispatch after a restart. A long approval needs one of them too.

## 11. Open decisions

1. **Which comes first, MCP or code mode?**
   Options: MCP; code mode; both. Recommended: **MCP**. Code mode has little to call without it. Blocks: the order of all work here.
2. **How does a tool get a run-time schema?**
   Options: a public constructor; a private one used only by MCP. Recommended: **public**, because applications have the same need. Blocks: everything.
3. **Who owns an MCP connection?**
   Options: the application; the runtime; each instance. Recommended: **the application**, with a handle that is cheap to clone. The earlier research said one per instance. That fits servers with a session, which the new revision removes. Blocks: the MCP API.
4. **HTTP or stdio first?**
   Options: HTTP; stdio; both. Recommended: **HTTP**. It needs no process owner. stdio comes next, for `keelrsd`. Blocks: the first cycle.
5. **Which handshake first?**
   Options: `initialize`, then `server/discover`; or the reverse, as `rmcp` does with a 10 s wait. Recommended: **settle by a run** against about ten public servers. Blocks: nothing at first.
6. **What happens when a server changes its tools?**
   Options: keep the list from connect; refresh between turns; refresh and ask. Recommended: **keep**, with an explicit refresh. Blocks: long-lived applications.
7. **Which tools can a program call?**
   Options: an explicit list; all tools of the turn; a level on each tool, as in pi. Recommended: **an explicit list**. Blocks: the code mode API.
8. **Where does the engine run?**
   Options: worker process; the application's process; the sandbox. Recommended: **worker process**. Blocks: the engine choice.
9. **Which engine and language?**
   Options: `monty-pool`; rquickjs in our own worker; QuickJS inside wasmtime. Recommended: **settle by a prototype**. Same three tasks on both, with a scripted model first. Measure install steps, build time, kill on drop, memory limit. Then a small paid run for the error rate of real models. Blocks: code mode.
10. **How does a nested call reach the store?**
    Options: a channel to the run, stored before the call; a list added to the final result; not stored. Recommended: **a channel**. A prototype can show its cost. Blocks: any program that writes.
11. **Tool search: ours or the provider's?**
    Options: a keelrs tool; the provider's; none. Recommended: **none until an agent has more than about 10,000 tokens of tools**, then a keelrs tool, because it works with every model. Blocks: large catalogs only.
12. **Does `exec` get a live stdin?**
    Options: yes, in the backend contract; no. Recommended: **not now**. Decide it with the first remote backend. Blocks: MCP servers in the sandbox, and option C.
13. **How do approvals work inside a program?**
    Options: keep such tools out; hold the worker open while waiting; save and continue. Recommended: **keep them out** until keelrs has approvals for direct calls. Blocks: writes in programs.

A run or prototype can settle 5, 9 and 10. The others are matters of design.

## 12. Smallest useful first cycle

These are recommendations. Nothing is decided.

**Cycle 1: an agent uses one MCP server over HTTP.**

- `Tool` constructor with a run-time schema.
- `Mcp::http(..).token(..).allow(..).connect()` and `.tools()`.
- Text, JSON and error results. A 60 s time limit. An output limit. Cancel on drop.
- An example of about 40 lines that asks a question of a public documentation server.
- Tests against a small `rmcp` server on localhost, in the same test process, with a scripted model.

A user can try it, and it needs no new event, process or engine.

**Cycle 2: stdio servers on the host.** A clear owner that calls `close()`, the whole process group killed, a small environment by default, and `mcpServers` in `keelrsd`.

**Cycle 3: code mode, tools that only read.** The engine prototype first (decision 9), then the nested events (decision 10), then the opt-in tool. Show in an example that it uses fewer tokens than direct calls on one task with many calls. If it does not, stop.

**Wait:** tool search, OAuth sign-in, elicitation, MCP servers in the sandbox, approvals inside programs, continuing a program after a restart, provider-hosted code mode, keelrs as a server.

## 13. What was checked, and what was not proven

**Checked again at the source, by me:** the archive dates of Docker's repos; Docker's in-process code mode and container flags; the removal in Rig; the missing live stdin and the abort on restart in keelrs; `rmcp`'s `Drop`; the MCP rules on hints, results and nested approval; the QuickJS advisory; Monty's advice on untrusted code; Codex's nested call path; Anthropic's 38% and 8% numbers.

**Not proven:**

- **No model was called.** I have no numbers of my own on tokens, cost, errors or latency in code mode.
- **`monty-pool` was not run.** Its worker, kill on drop, memory limit and start time are from its docs.
- The memory result for Monty is from one test without its allocator. It is not a statement about the pool.
- No MCP server was contacted. How real servers react to the new handshake is known only from the notes of Rig and pi.
- That nested calls in Docker's gateway skip its interceptors comes from reading the code.
- Why Docker archived the repos, and why Rig removed code mode, is not stated anywhere I found.
- The channel from a tool to the run (section 10.4) is not designed or tried.
- Windows was not looked at.
- The token counts use one OpenAI tokenizer and one catalog.
