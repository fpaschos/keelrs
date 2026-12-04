# Grilling in keelrs

- A question about an [`AGENTS.md` "Code"](../../../AGENTS.md#code) decision shows each option as a short code sketch: the type or signature, and the caller's side that uses it. A name or a yes/no question stays in prose.
- The grilling is done only when the user has approved the code that uses the design (the caller's loop, not only the library API), and every signature in the sketch is checked against `main` and the pinned crates' source.
