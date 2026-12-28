# Verification in keelrs

The user of keelrs is a Rust program, so an example is the user.

## Paths

- **The flow**, `review-loop`: a small program that uses most of keelrs: three agents, instance data, structured replies, a host tool, built-in tools in a sandbox, a skill, one conversation over many turns, live events.
- **One feature**: `hello-world` (one turn), `instructions` (templated and static instructions), `tools` (host, online and sandboxed tools), `skills` (embedded, discovered and built skills).

Leave out `build-review-loop`: it opens a real pull request, so it runs only when the user orders it.

## Cases

A case is a file of topics in `examples/review-loop/cases/`:

| Case | Proves |
|---|---|
| `two-rounds` | The picker leaves out the topic that is not ready. The writer does not know the house style, so the reviewer's finding goes back to the same conversation, and a later round is approved. |
| `one-round` | The brief has all that the reviewer needs, so the first round is approved. |
| `nothing-ready` | The structured reply is empty, and the flow stops with no writer. |

A new feature joins the flow when it fits the note's story in a few lines. When it does not fit, it gets its own small example. Keep the flow in one file.

## Risk

| The change is in | Run |
|---|---|
| the agent loop, model connection, events, store, sandbox, built-in tools, structured replies, or the flow | every case |
| one feature with its own example | that example, and `two-rounds` |
| anything else in `keelrs/src` | `two-rounds` |

## Harness

`scripts/verify.sh <example> [case]` builds the example, runs it from an empty folder, and prints its evidence folder, `.verify/<UTC time>-<example>[-<case>]/` in the checkout it runs in. It takes the key from `ANTHROPIC_API_KEY`, else from `examples/.env` of the main checkout, and gives it only to the example. When both are missing, ask the user to create the file (`examples/README.md`).

## Look

- `answer.txt`: what the program prints. Is it what the example's doc comment and the case promise? The flow: the pick, each round, the findings, the note. `tools`: the time matches `started` in `facts.txt`, and the folder matches `tools_dir`.
- `stderr.log`: for the flow, every event of the three agents. Follow each tool call to its result. A failed call, a detour or a missing `Settled` is a finding. For the others, any line is a finding.
- `build.log`: a compiler warning is a finding.
- `summary.json`: the checks.

## Limits

- Each run makes paid model calls. The flow uses a cheap model: a case takes 3 to 15 seconds and costs less than one cent (the events carry each reply's cost), and the cases can run at the same time. A cheap model can fail where keelrs is right: read the events before you call it a fault in keelrs.
- The run stops after `VERIFY_TIMEOUT` seconds (default 180).
- `tools` prints no tool result, so its weather is NOT PROVEN by the answer.
- Restarts, locks, aborts and races are proven by `keelrs/tests/it/` with a scripted model, not here.
