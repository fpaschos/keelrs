# Code review in keelrs

Cite a rule of `CODING_STANDARDS.md` by its heading.

Give the Spec sub-agent these checks; each needs the ticket:

- **Design decisions**: it flags each [`AGENTS.md` "Code"](../../../AGENTS.md#code) decision the diff makes that nothing listed there settles, unless the PR shows the user's approval.
- **"No `X`" decisions**: every one in the ticket or its resolution holds; `X` is absent from the diff.
- **Metrics**: the PR reports the [`AGENTS.md` success metrics](../../../AGENTS.md#success-metrics) before and after. A result that moves away from the ticket's target, such as more lines where the ticket expects fewer, or more `pub` items than its sketch, is a question to the user before the merge.
