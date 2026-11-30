# Grilling in keelrs

- Mark each question ❓ and its recommendation ➡️, and name the recommendation's source: a ticket, an ADR, research, or "my reading of `<file>`". Cite a source only for a fact it states, with its file and line.
- When the user pushes back, name the new fact that changes the recommendation. With no new fact, keep the recommendation and restate its cost; the user decides.
- A tool, build or dependency choice lists its cost in each place it touches: the build, the checks, the IDE, and the user's local setup.
- Open each question with what the ticket and earlier resolutions already say, and the current code it touches.
- A question about an [`AGENTS.md` "Code"](../../../AGENTS.md#code) decision shows each option as a short code sketch: the type or signature, and the caller's side that uses it. A name or a yes/no question stays in prose.
- Recommend the least general option that serves the ticket now.
- Turn a recommendation with no source into a research ticket before it is decided.
- Record a hard "No `X`" decision (hard to reverse, a real trade-off) as an ADR, so `/tdd` reads it while it builds.
- The grilling is done when:
  - the user has approved the code that uses the design: the caller's loop, not only the library API;
  - every signature in the sketch is checked against `main` and the pinned crates' source;
  - every question asked has an answer;
  - the task body leaves no choice to the build: "if it has none", "choose while building" and "verify that" are open questions, so `Open: none` is false while they remain.

  A letter answer settles a name. State, concurrency, types and contracts (see `AGENTS.md` "Code") need approved code.
