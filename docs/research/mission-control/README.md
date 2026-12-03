# Mission control, the keelrs library, tools and a flows DSL

Rough ideas, not decisions. Sources checked on 2026-12-03.

This folder keeps one long design conversation. It lives on the branch `research/mission-control-and-flows`, which is never merged. Nothing here is a ticket. A decision becomes a ticket only through the normal grilling.

## The four files

| File | What it keeps |
|---|---|
| [1-library-and-server.md](1-library-and-server.md) | The library structure (`keelrs` → `keelrs-flows` → `keelrs-axum` / `keelrs-acp` → `keelrs-server`), how to build the axum server on keelrs, sandboxes, isolation and scaling |
| [2-extensions-and-tools.md](2-extensions-and-tools.md) | How to run new code without a redeploy (execution models, the ABI), `AgentSpec`, the top 10 tools, host vs. sandboxed tools, MCP and tool search, sub-agents, approvals |
| [3-flows-yaml.md](3-flows-yaml.md) | Flow, Run and Step; what GitHub Actions and Archon teach; the 7-idea YAML DSL v1 with the build-review example |
| [4-mission-control.md](4-mission-control.md) | Emacs as mission control and keelrs as the scale-out layer; the doom / agent-ui findings; ACP, AG-UI, A2A and MCP; Telegram and approvals |

Read them in order: the library first, then what plugs into it, then the YAML that drives both, then the control surface on top.

## A proposed order (an idea, not the implementation plan)

This is one possible order that came out of the conversation. The real plan comes from the map issues and their grillings, and it may differ.

1. Merge PR #128 (the event bus: `subscribe`, `Subscription`, `Offset`), then #123 (typed public events).
2. #72: `Run`, `run.step` and step resume (with #49).
3. One pause primitive in core: a `paused` event with a pause id, an `answered` event, `answer(pause_id, value)`. Tool approval, YAML `approve:` and the raised hands in Emacs all use it.
4. Host tools on one credential-proxy base, starting with `forge` (gh).
5. An MCP client on `rmcp` (a run-time-schema `Tool` constructor, tool search), and a `delegate` tool.
6. `keelrs-axum` (HTTP, SSE, answers, run listing), then `keelrs-flows` (the YAML), then `keelrs-acp` (Emacs through agent-shell).

## Related

- Branch `research/agui-mission-control` (2026-11-20): AG-UI, A2UI and a crew for a keelrs mission control.
- Branch `research/archon-workflows` and issue #75: Archon's workflows as flow ideas.
- Issues: #43 (map: durable, observable instances), #72 (flow run), #49 (resume), #123 (typed events), #124 / PR #128 (event bus), #80 (macros), #62 (tool changes).

## Sources read

| Source | Version |
|---|---|
| Archon (`../Archon`) | commit `ee9c3c3a5` |
| Flue (`withastro/flue`) | commit `129c679` |
| pi (`../pi-mono`) | commit `f732f5e8` |
| doom / agent-ui / agent-workflow / agent-workspace (`smyrgeorge/*`) | `f4f7627` / `47b6a45` / `1089bac` / `0f20a60` |
| Rig | 0.47.1 (cargo registry) |
| Claude Code and Claude API docs | as of 2026-12 |
| AG-UI 1.0, A2A v1.0, ACP v1 (schema 1.35.0), MCP 2026-07-28 | official specs as of 2026-12-03 |
| GitHub Actions workflow syntax | docs.github.com, as of 2026-12-03 |
