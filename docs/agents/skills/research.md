# Research in keelrs

- Put the research on a new branch `research/<topic>`, cut from `main`, in its own worktree.
- Write it in one file, `docs/research/<topic>.md`.
- Start the file with the date and the version of each source.
- Commit with `/commit`. Use the subject `docs(research): <topic>`.
- Push the branch. Do not open a PR. The branch stays unmerged.
- Add one row to the top of the table in the research index (the home's `docs/agents/issue-tracker.md`, "Research index"): date, linked topic, branch, ticket.
- Close the research's ticket, if any, in beads only (this overrides the tracker's "Do not close it"): `bd comments add <id> "Findings: <link to the file on the branch>"`, then `bd close <id> --reason "<one-line answer>"`. The user syncs the mirror.
- The research is done when the branch is pushed, its row is in the research index, and its ticket is closed.
