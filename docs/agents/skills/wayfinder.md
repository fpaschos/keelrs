# Wayfinder in keelrs

## The loop

Grill → task → implement → review, then the next grilling. The open grillings wait until the task of the last one is merged. Here a `wayfinder:task` is a build ticket, not manual work: this overrides the skill. Build it with the `implement` skill.

## The task ticket

The task body is the spec: standalone and the single source. The grilling's resolution comment links to it and holds no second copy. The body carries:

- the agreed code sketches;
- third-party signatures, from the pinned version's source;
- the examples before and after, and the call sites to migrate;
- the agreed test seams;
- the "No `X`" decisions, verbatim;
- targets for the `AGENTS.md` success metrics;
- **Verification**: the examples and cases to run, and what each one shows, also a case to add;
- a last line `Open: none`. A task with an open question goes back to its grilling.

A feature's last ticket is a task on the real codebase. A prototype comes first only for a new API whose Rust ergonomics are untested.
