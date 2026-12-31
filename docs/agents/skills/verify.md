# Verification in keelrs

The user of keelrs is a Rust program, so an example is the user. The user of `keelrsd` is an ACP client, so a plain one, `scripts/verify-keelrsd.py`, is the user.

## Paths

- **The flow**, `review-loop`: a small program that uses most of keelrs: three agents, instance data, structured replies, a host tool, built-in tools in a sandbox, a skill, one conversation over many turns, live events.
- **One feature**: `hello-world` (one turn), `instructions` (templated and static instructions), `tools` (host, online and sandboxed tools), `skills` (embedded, discovered and built skills).
- **The daemon**, `keelrsd`: `keelrsd serve`, and one `keelrsd acp` for each client, over real sockets, signals and processes.
- **The crew**, `crew`: a keelrs investigator and a Claude Code builder in an agent-workspace crew, in an Emacs of its own and a throwaway repository, on the lines of `keelrsd/README.md`.

Leave out `build-review-loop`: it opens a real pull request, so it runs only when the user orders it.

## Cases

For `review-loop`, a case is a file of topics in `examples/review-loop/cases/`:

| Case | Proves |
|---|---|
| `two-rounds` | The picker leaves out the topic that is not ready. The writer does not know the house style, so the reviewer's finding goes back to the same conversation, and a later round is approved. |
| `one-round` | The brief has all that the reviewer needs, so the first round is approved. |
| `nothing-ready` | The structured reply is empty, and the flow stops with no writer. |

For `keelrsd`, a case is a function of `scripts/verify-keelrsd.py`. With no case given, all run at the same time, each with its own `HOME`, daemon and folders:

| Case | Proves |
|---|---|
| `talk` | A message is answered. The user sees a command and its output. Two sessions run in their own folders. A new client talks to the same daemon. The system prompt arrives. Only the user can open the socket. |
| `cancel` | A cancelled prompt ends as cancelled, and 3 seconds later its command is gone, also one that ignores SIGTERM. |
| `stop` | Ctrl-C, SIGTERM and SIGHUP stop the daemon and leave no process of a command. |
| `failure` | With a wrong key and with none, the client gets the reason and the daemon still answers. A wrong folder or session is refused. |
| `retry` | Against a mock provider on localhost: after a 429 or a dropped connection, the user gets the reply. The fourth 429, one that asks for 5 hours, a 400 and a 401 are errors. A cancel ends the wait. |
| `thinking` | On a question that needs it, the user sees the model's thinking before the answer. Claude Haiku 4.5, which takes no level, answers with one warning. Against the mock provider: empty or redacted thinking is not shown, the default model is asked for `low` and for readable thinking, and Haiku for neither. |
| `effort` | Against the mock provider: a session offers the seven levels, at `low`. One set before the first message reaches the model, also after a new model. A wrong name, and a level after the first message, are refused, and the session goes on. `max` on Claude Opus 4.5 is sent as `high`, with one warning. |
| `start` | A second daemon is refused, and the first still answers. A killed daemon's socket does not stop the next one. A pipe with no daemon says so. |
| `detach` | When the pipe closes or is killed, the command finishes and the daemon still answers. |
| `crew` | Each of two agents has its own four variables in `bash`, and no other of the pipe's. A model is taken before the first message, and refused after it. When a crew's pipe is killed, its command stops, and the other agent goes on. |
| `cleanup` | The end of a case kills a command that it left behind, and no unrelated job that runs the same command. |

A new feature joins the flow when it fits the note's story in a few lines. When it does not fit, it gets its own small example. Keep the flow in one file.

## Risk

| The change is in | Run |
|---|---|
| the agent loop, model connection, events, store, sandbox, built-in tools, structured replies, or the flow | every case |
| how a model call is retried, or fails | `keelrsd retry` too |
| `keelrsd` | `keelrsd`, and `crew` |
| how a sandbox runs or stops a command | every case, and `keelrsd` |
| one feature with its own example | that example, and `two-rounds` |
| anything else in `keelrs/src` | `two-rounds` |

## Harness

`scripts/verify.sh <example|keelrsd|crew> [case]` builds the program, runs it from an empty folder, and prints its evidence folder, `.verify/<UTC time>-<example>[-<case>]/` in the checkout it runs in. It takes the key from `ANTHROPIC_API_KEY`, else from `examples/.env` of the main checkout, and gives it only to the program. When both are missing, ask the user to create the file (`examples/README.md`).

## Look

- `answer.txt`: what the program prints. Is it what the example's doc comment and the case promise? The flow: the pick, each round, the findings, the note. `tools`: the time matches `started` in `facts.txt`, and the folder matches `tools_dir`.
- `stderr.log`: for the flow, every event of the three agents. Follow each tool call to its result. A failed call, a detour or a missing `Settled` is a finding. For the others, any line is a finding.
- For `keelrsd`, `answer.txt` holds only the checks. Read also: `<case>-client-<n>.jsonl` is a client's wire (`>` sent, `<` received), and `<case>-serve-<n>.log` a daemon's log. Follow each prompt to its stop reason and each `tool_call` to its `tool_call_update`. A warning in a daemon's log is a finding, except `model call failed, calling again` in `retry`, whose `retry-provider.log` has each request and its reply, and one of `keelrs::agent::rig::thinking` for each message to a model that does not take its level: Claude Opus 4.5 at `max` in `effort`, Claude Haiku 4.5 in `thinking`, and `no-such-provider/model` in `crew`.
- For `crew`: `issue.json` is the issue at each change, `status.json` the crew at its start, `<agent>.txt` the text of an agent's session, and `serve.log` and `emacs.log` the logs. `serve.log` has one expected warning for each message to the agent on Claude Haiku 4.5, which takes no thinking level. The investigator's role has `effort: high`, and her session shows it. Does the builder use what the investigator wrote?
- `build.log`: a compiler warning is a finding.
- `summary.json`: the checks.

## Limits

- Each run makes paid model calls. The flow uses a cheap model: a case takes 3 to 15 seconds and costs less than one cent (the events carry each reply's cost), and the cases can run at the same time. A cheap model can fail where keelrs is right: read the events before you call it a fault in keelrs.
- The run stops after `VERIFY_TIMEOUT` seconds (default 180, for the crew 420).
- `tools` prints no tool result, so its weather is NOT PROVEN by the answer.
- `keelrsd` uses the daemon's own model, Claude Sonnet: all cases take about 10 seconds. `retry` and `effort` make no paid call. At `low`, the model thinks only when a question is hard: for `thinking`, an easier question shows nothing.
- `crew` takes about one minute. It needs `bd`, a Claude Code that is logged in, and Emacs with agent-workspace: `EMACS_PACKAGES` is the folder of its packages, by default Doom's. It also needs a `crew.el` that makes agent-workspace read `effort:` in a role: `CREW_EL`, by default `.agent-workspace/crew.el` of the crew's project that runs it (`AGENT_WORKSPACE_PROJECT`). It reads the user's Claude Code settings, and never the user's Emacs.
- `keelrsd` finds the processes of a case with `lsof`, by their working folder. A command that changes to a folder outside its case is not found.
- For the library, restarts, locks, aborts and races are proven by `keelrs/tests/it/` with a scripted model, not here.
