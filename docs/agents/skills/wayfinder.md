# Wayfinder in keelrs

## The loop

Grill → task → implement → review, then the next grilling. A grilling's task is worked before the next grilling starts; the open grillings wait on it. In keelrs a `wayfinder:task` is a build ticket, not manual work: this overrides the skill. Work it with `/implement`, so `/code-review` runs on it.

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
