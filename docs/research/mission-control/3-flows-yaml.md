# Flows and a YAML DSL

Rough ideas, not decisions. Sources checked on 2026-12-03.

This file covers how keelrs could describe and run flows, and a small YAML DSL for them. An idea for the DSL is in [section 6](#6-proposal-an-idea-not-the-plan-flows-dsl-v1). Everything else explains it.

Sources:
- keelrs `main` at `186bf5c`; issues #72, #49, #80; PR #128.
- Archon (`../Archon`) at `ee9c3c3a5`: `.archon/workflow-language-constitution.md`, `.archon/workflows/**`, `packages/workflows/src/schemas/*`.
- agent-workflow (Emacs, `smyrgeorge/agent-workflow` at `1089bac`): `docs/workflows.md`, `docs/agents.md`.
- GitHub Actions docs: [workflow syntax](https://docs.github.com/en/actions/writing-workflows/workflow-syntax-for-github-actions), [script injections](https://docs.github.com/en/actions/concepts/security/script-injections), [expressions](https://docs.github.com/en/actions/writing-workflows/choosing-what-your-workflow-does/evaluate-expressions-in-workflows-and-actions).

## 1. keelrs today

| Thing | Today on `main` | Planned |
|---|---|---|
| A flow | Plain async Rust that calls `ask`, `ask_structured`, `dispatch` (`examples/build-review-loop`) | `Run` + `run.step(name, future)` (#72, open) |
| Persistence | Only agent instance events, in the `Store` (SQLite) | Step outputs stored, so a resumed run skips finished steps (#72 + #49) |
| Flow position after a crash | Lost. A new `ask` sends a new message; it does not return the old answer | Resume by replay of stored steps |
| A person's decision | Nothing durable | A pause primitive (no issue yet) |
| Graph object | None | Recorded from step events; a static step list later through `#[keelrs::flow]` (#80) |
| YAML | None | An interpreter over `Run` / `run.step`, not a second engine (#72) |
| Tests without a model | `ScriptedModel` (feature `testing`) | Stubs keyed by step name |

What persists today: agent instance events, and a dispatch that was running at a crash (the next runtime settles it as `Aborted`). What does not: flow position, step outputs, receipts (not serializable), pending decisions.

A do-it-yourself bridge until #72: two tables (`flow_runs`, `flow_steps`) and a `step(run, name, future)` helper that returns a stored output or runs and saves. Rules: deterministic outside steps, side effects safe to run twice, stable step names.

## 2. Three words: Flow, Run, Step

| System | Definition | One execution | Node |
|---|---|---|---|
| Archon | workflow | run | node |
| Airflow | DAG | DAG run | task (task instance) |
| Temporal | workflow type | workflow execution | activity |
| Restate | service handler | invocation | `ctx.run` step |
| GitHub Actions | workflow | workflow run | job / step |
| keelrs (#72) | flow (a Rust fn or a YAML file) | `Run` | `run.step` |

- **Flow**: a definition. A Rust function or a YAML file.
- **Run**: one execution of a flow. It has an id, a directory, its sandboxes and instances.
- **Step**: one named node in a run. Its output is stored, so a resumed run skips it.

`GLOSSARY.md` has none of these three words yet.

## 3. Four ways to describe a graph

| Way | Example | Graph before the run? | Cost |
|---|---|---|---|
| 1. Data (YAML) | Archon, Airflow, GitHub Actions | Yes: validate, draw, resume by node id | Conditions need a small language, and it wants to grow |
| 2. Macro DSL | `graph! { ... }` | Yes, at build time | A language inside Rust; weak IDE support. #72 rejects it |
| 3. The code is the graph | Temporal, Restate, keelrs #72 path C | No: only the recorded path | None: plain Rust types, `if`, `for`, `join_all` |
| 4. Data for the shape, code for the nodes | Archon | Yes | Needs the rule "YAML does not compute" |

Fit for keelrs: path C is the engine. A YAML flow parses into a graph value, and one interpreter calls `run.step` for each node. Only YAML flows get a static graph. Every run, Rust or YAML, can be drawn from its step events.

## 4. What the three sources teach

### Archon

- Rule: "YAML coordinates. Code computes. Agents judge." (`.archon/workflow-language-constitution.md:9`)
- Node kinds: `prompt`, `command`, `bash`, `script`, `wait`, `loop`, `loop_group`, `include`, `workflow`, `fan_out`, `cancel`.
- `when:` has six comparisons, `&&` and `||`, and no parentheses (constitution `:121`). Arithmetic, regex, templating and dynamic include targets are rejected (constitution case law).
- Independence rule: "Parallel children are independent by default." No fail-fast; a join returns every outcome as data (constitution `:44-66`).
- A pause is stored state, never a waiting process. An answer only records data; a host resumes later.

### agent-workflow (your Emacs engine)

- GitHub-style `jobs` → `steps`, `needs`, `if` (a Lisp form) (`docs/workflows.md:105-120`).
- Exit-code contract for scripts: 0 next step, 1 an agent repairs and the step runs again, 3 fail, other codes ask the user (`docs/workflows.md:212-221`).
- `on-fail:` repair agent, `retries`, `retry-from` (`:295-339`).
- `outcomes:` word routing and `rerun JOB`, bounded by `max-rounds` (`:340-366`).
- `approve: true` on a step or job; `budget: {cost, tokens, time}` with a warning at 80% (`:368-415`).
- An agent ends its step with `agent-workflow done [OUTCOME] "notes"` (`docs/agents.md:131-156`).

### GitHub Actions

| Borrow | Why |
|---|---|
| `workflow_dispatch.inputs` (typed) and `workflow_call` (inputs, outputs) | A flow is a function with a contract |
| `steps`, `run`, `uses`, `with`, `id`, `env` | Familiar; `uses` makes every secret-holding action a visible step |
| `concurrency` keys, `timeout` | Simple, proven |
| `permissions` (deny by default) | Becomes a tool allow-list |
| Secrets by name | Never a value in the file |

| Reject | Why |
|---|---|
| `${{ }}` in `run:` | Script injection: the value becomes script text before the shell runs ([docs](https://docs.github.com/en/actions/concepts/security/script-injections)). Worse for agents, because model output is untrusted |
| The expression language | It keeps growing (`case` is new). Archon's constitution names it as the bad example (`:3`) |
| `matrix` with `fail-fast: true` by default | A static product; cancels siblings. Agents fan out over runtime data |
| Implicit `success()` in `if` | Hidden behavior |
| String outputs through `$GITHUB_OUTPUT` | Use typed JSON outputs |

## 5. Concepts, prioritized

| Concept | GitHub Actions | Archon | agent-workflow | Priority |
|---|---|---|---|---|
| Inputs and outputs | `workflow_dispatch.inputs`, `workflow_call` | `inputs`, `returns` | `inputs` (with `pattern`) | **Must** |
| Order | `steps` in order, `needs` | flat `depends_on` DAG | `jobs`, `needs`, ordered steps | **Must** (steps in order, `needs` for parallel) |
| Agent step | — | `prompt` + `output_format` | `agent:` + outcome word | **Must** |
| Script step | `run`, `shell` | `bash`, `script` | `run`, exit-code contract | **Must** |
| Host action with a secret | `uses` | — (agents run `gh`) | `uses: merge` | **Must** |
| Condition | `if: ${{ }}` | restricted `when` | Lisp `if` | **Must** (plain comparisons only) |
| Approval | `environment` reviewers | `wait: form: approval` | `approve: true` | **Must** |
| Bounded loop | — | `loop`, `loop_group` | `outcomes` + `rerun` | **Must** |
| Fan-out | `matrix` | `fan_out` | — | Later |
| Sub-flow | reusable workflow | `workflow:` / `include:` | — | Later |
| Triggers | `on:` events, `schedule` | pack bindings | — | Later |
| Timeout, retries, concurrency | yes | `retry`, `idle_timeout` | `timeout`, `retries`, `retry-from` | Later |
| Budget | — | `budget` | `budget` | Later |
| Asks, items, artifact types, model tiers, join rules | — | yes | — | Dropped for now |

## 6. Proposal (an idea, not the plan): flows DSL v1

An idea, not the plan: the smallest DSL that can write the build-review flow. keelrs runs none of it today. It needs #72 (`Run`, `run.step`, resume), a pause primitive and host tools first.

### Must have: 7 ideas

| # | Idea | Taken from | Why |
|---|---|---|---|
| 1 | `inputs` and `outputs` for a flow | GitHub (`workflow_dispatch`, `workflow_call`) | A flow is a function; Emacs, Telegram or another flow calls it |
| 2 | `steps` in order; `needs` for parallel steps | GitHub | Simple by default, a graph only when needed |
| 3 | Step kinds `agent`, `run`, `uses` | GitHub (`run`, `uses`) + Archon (`prompt`) | An agent judges, a script computes, a host tool acts |
| 4 | `output:` schema on an agent step | Archon | Later steps read typed fields |
| 5 | `if:` with plain comparisons only | GitHub name, Archon limits | No expression language, no injection |
| 6 | `approve:` on a step | GitHub environments, Archon `wait` | A durable pause before anything risky |
| 7 | `loop:` with `until` and `max` | Archon | The build-review loop |

### Safety rules

- A value reaches a script only through `env:`, never as text in the script.
- Secrets are used only by host tools (`uses:`), never in a prompt or a sandbox (ADR 0005).
- References are `${inputs.x}` and `${steps.id.output.field}`: no functions, no operators. They are allowed in prompts and `with:` only.
- Every step id is a `run.step` name: the key for resume and for test stubs.

### Later (v2)

Fan-out over a list, one flow calling another (`uses: flow/...`), triggers (schedule, run ended), `timeout` / `retries` / `concurrency`, budgets.

### Dropped (Archon-factory specific; add one only when a real flow needs it)

Asks, items, artifact types, model tiers, `fresh`, `if_skipped`, `always_run`, `include` flattening, join rules.

### Example

```yaml
name: build-review
inputs:
  repo:  { type: string, required: true }
  issue: { type: number, required: true }
outputs:
  pr_url: ${steps.pr.output.url}

steps:
  - id: show
    uses: emacs/show                         # host tool: draw a panel in Emacs
    with: { title: "Issue ${inputs.issue}" }

  - id: work
    loop:
      max: 3
      until: steps.review.output.verdict == 'approve'
      steps:
        - id: implement
          agent: implementer
          prompt: Implement issue ${inputs.issue}. Review notes so far: ${steps.review.output.notes}

        - id: test
          run: cargo test
          sandbox: work

        - id: review
          agent: reviewer
          prompt: Review the diff against main.
          output:
            verdict: [approve, changes]
            notes: string

  - id: push
    if: steps.review.output.verdict == 'approve'
    approve: Push and open a PR for issue ${inputs.issue}?   # pauses; answer from Emacs, Telegram or HTTP
    uses: git/push

  - id: pr
    uses: github/pr-create
    with:
      repo: ${inputs.repo}
      title: Fix issue ${inputs.issue}
      body: ${steps.review.output.notes}
```

How it maps to #72: each step id is a `run.step` name; a loop round is a pair such as `("implement", 2)`. The interpreter walks the steps and calls `run.step`; it has no engine of its own.

## 7. Checked against real Archon workflows

Two larger drafts (v1, v1.1) were tested against three real Archon workflows at `ee9c3c3a5`, then replaced by the short v1 above. The workflows:

| Workflow | Lines | What it does |
|---|---|---|
| `sdlc/deliver/archon-deliver.yaml` | 387 | Up to 4 rounds of implement → draft PR → review beside simplify → review threads → CI. No approval inside the run: "the human gate is PR review and merge on the forge" (`:17-18`) |
| `sdlc/build-queue/archon-build-queue.yaml` | 322 | One build round per issue. Anything unclear ends the run with an ask; the answer starts the next run |
| `sdlc/build-pick/archon-build-pick.yaml` | 271 | Chooses what to build; a `wait: form: select` with options from an agent (`:147-160`) |

Ideas they suggest for v2:

| Idea | Seen in | Why it may matter |
|---|---|---|
| Asks (a run ends with questions; the answer starts the next run) | build-queue `returns` (`:57`) | Nothing stays paused for days |
| Fresh agent per round | deliver `fresh_context`, `context: fresh` (`:88`, `:213`) | Each round starts clean |
| Join rules and reads of skipped steps | deliver `trigger_rule`, `{ from, if_skipped }` (`:216`, `:303`) | Real flows spend many lines on skipped and failed steps |
| A join step before the loop check | deliver `round` (`:288-330`) | "`until_bash` and the loop's output cannot read a skipped node" (`:288`) |
| Triggers with capacity, one run per item | `.pack/pack.yaml` bindings | The server layer, not `keelrs-flows` |
| Stub fixtures: canned output per node, `expect`, `reached` | `fixtures/*.stubs.yaml` | Tests with no model; keelrs has `ScriptedModel` already |

A finding: `archon-deliver.yaml` reads `$INPUTS.ci` (lines 251 and 311), but its `inputs:` block (lines 24-61) does not declare `ci`. How Archon resolves it was not checked. In keelrs, an undeclared input should be a load error.

## 8. Open points

- `${...}` inside a string is a small interpolation rule. v1 must state it exactly: whole-value references only, or simple interpolation.
- A missing value (`null`) in `if:` is not defined yet.
- If a flow `approve:` and a tool policy (`ask` on `pr.create`) both apply, does the flow approval satisfy the policy? Open.
- The Emacs bridge for `uses: emacs/show` does not exist (see `4-mission-control.md`).
