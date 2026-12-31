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

For `keelrsd`, a case is a function of `scripts/verify-keelrsd.py`: its docstring and its checks say what it proves. With no case given, all run at the same time. A case needs a real process, socket, signal or model; anything else is a test in `keelrsd/src/daemon/tests.rs`. `retry` stays, on a mock provider, until a Rust test covers its real HTTP errors: the `retry-after` header, a dropped connection, a cancel during a wait.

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

`scripts/verify.sh <example|keelrsd|crew> [case]`: its header gives the evidence folder, the key and the timeout. With no key, ask the user to create `examples/.env` (`examples/README.md`).

## Look

- `answer.txt`: what the program prints. Is it what the example's doc comment and the case promise? The flow: the pick, each round, the findings, the note. `tools`: the time matches `started` in `facts.txt`, and the folder matches `tools_dir`.
- `stderr.log`: for the flow, every event of the three agents. Follow each tool call to its result. A failed call, a detour or a missing `Settled` is a finding. For the others, any line is a finding.
- `keelrsd`: `answer.txt` holds only the checks. Read each client's wire (`<case>-client-<n>.jsonl`) and each daemon's log (`<case>-serve-<n>.log`). Follow each prompt to its stop reason, and each `tool_call` to its `tool_call_update`. A warning in a daemon's log is a finding, except `model call failed, calling again` in `retry`, and one of `keelrs::agent::rig::thinking` for the message to Claude Haiku 4.5 in `thinking`.
- `crew`: read `issue.json`, `status.json`, each `<agent>.txt` and both logs. `serve.log` has one expected warning for each message to the agent on Claude Haiku 4.5, which takes no thinking level. Does the builder use what the investigator wrote?
- `build.log`: a compiler warning is a finding.
- `summary.json`: the checks.

## Limits

- Each run makes paid model calls. The flow uses a cheap model: a case takes 3 to 15 seconds and costs less than one cent (the events carry each reply's cost), and the cases can run at the same time. A cheap model can fail where keelrs is right: read the events before you call it a fault in keelrs.
- `tools` prints no tool result, so its weather is NOT PROVEN by the answer.
- `keelrsd` uses the daemon's own model, Claude Sonnet: all cases take about 10 seconds. `retry` makes no paid call. At `low`, the model thinks only when a question is hard: for `thinking`, an easier question shows nothing.
- `crew` takes about one minute. Its needs are in the header of `scripts/verify-crew.py`. It reads the user's Claude Code settings, and never the user's Emacs.
- `keelrsd` finds the processes of a case with `lsof`, by their working folder. A command that changes to a folder outside its case is not found.
- For the library, restarts, locks, aborts and races are proven by `keelrs/tests/it/` with a scripted model, not here.
