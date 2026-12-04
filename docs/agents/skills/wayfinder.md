# Wayfinder in keelrs

Review rules are in [`CODING_STANDARDS.md`](../../../CODING_STANDARDS.md).

## The loop

Grill → task → implement → review, then the next grilling. A grilling's task is worked before the next grilling starts; the open grillings wait on it. Work a `wayfinder:task` with `/implement`, so `/code-review` runs on it.

## Freshness

Code moves between a ticket's last edit and its work, so a ticket can name types, files and flows that `main` no longer has. Before you resolve a ticket or implement a task, check it against `main`:

1. Take its last edit: `bd show <id> --json` → `updated_at`.
2. List the commits since: `git log --oneline --since=<updated_at> main`.
3. Grep `main` for each code name in the body: types, functions, files, ADRs.
4. Show each stale line beside the commit that made it stale, with its rewrite.

The ticket is fresh when every code name it uses exists on `main` and every claim matches the code. Rewrite the stale lines after the user's go (see Tracker writes), then start the work.

## The task ticket

The task body is the spec: standalone and the single source. The grilling's resolution comment links to it and holds no second copy. The body carries:

- the agreed code sketches;
- third-party signatures, from the pinned version's source;
- the examples before and after, and the call sites to migrate;
- the agreed test seams;
- the "No `X`" decisions, verbatim;
- the acceptance, with targets for the `AGENTS.md` success metrics (code lines, `pub` items, tests);
- a last line `Open: none`. A task with an open question goes back to its grilling.

A feature's last ticket is a task on the real codebase. A prototype comes first only for a new API whose Rust ergonomics are untested.

## Review and close

- A review that changes a decision rewrites the grilling resolution, the task body and the map's Decisions-so-far line in place, whole, to match the code, before the merge.
- A PR names the task it builds: `Closes #<n>`, where `<n>` is the task's GitHub number (its `external_ref`). A task not yet on GitHub is named by its bead id, and the user closes it after the merge.
- A metric that misses the ticket's target in the wrong direction is a question to the user before the merge.

## Tracker writes

Show a numbered plan and wait for a go before you create, close or edit a ticket or the map. The plan lists the `bd` commands. Pushing to GitHub is a separate step with its own go: say which ids it would push. Every new ticket names the Destination step it serves; a ticket that serves none goes to Out of scope.
