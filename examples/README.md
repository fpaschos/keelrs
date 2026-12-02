# Examples

Each folder is a small, self-contained flow. They call a real model through Rig, so they need
`ANTHROPIC_API_KEY`. Put it in `examples/.env` (ignored by git):

```sh
ANTHROPIC_API_KEY=sk-ant-...
```

Then run one from this directory, exporting the file's variables first (`set -a` exports them;
a plain `source .env` does not, unless each line starts with `export`):

```sh
set -a; source .env; set +a; cargo run -p example-hello-world
```

| Example | Flow |
|---|---|
| [`hello-world`](hello-world) | Smallest agent: one turn, no tools, a real reply from Claude Sonnet 5.5 |
| [`instructions`](instructions) | Templated returned instructions plus a static `use_instruction` style guide, a real reply |
| [`tools`](tools) | Two host tools (`current_time` with no arguments, `get_weather` online) and a sandboxed `pwd` that answers with the sandbox's work dir, a real reply |
| [`skills`](skills) | A skill folder embedded with `skill!` (with a resource the model reads) and one built with `Skill::new`, real replies |
| [`build-review-loop`](build-review-loop) | keelrs on keelrs through a sandbox reached only by bytes: seed `main` as a bundle, a planner picks the next `agent-ready` issue, an implementer and a reviewer loop in the clone; harvest the branch, push and open a PR from the host (needs `gh`; opens a real PR) |

`build-review-loop` runs from the repository root. It needs `gh` logged in with push rights, and it opens a real PR on
the remote. It takes the next unblocked `agent-ready` issue, so label only the issue you mean it to take.

```text
 (\_/)
 (^.^)
 c(")(")
```
