# Domain Docs

One glossary, `GLOSSARY.md`, and one ADR folder, `docs/adr/`, at the repo root serve both `keelrs/` and `examples/`. Read the glossary, and the ADRs that touch the area you work in, before you explore.

## Use the glossary's vocabulary

When your output names a domain concept (in an issue title, a refactor proposal, a hypothesis, a test name), use the term as `GLOSSARY.md` defines it. Don't drift to synonyms the glossary lists under _Avoid_.

A concept the glossary lacks means one of two things: you are inventing language the project doesn't use (reconsider), or there is a real gap (note it for `/domain-modeling`).

## Flag ADR conflicts

If your output contradicts an ADR, say so explicitly rather than override it silently:

> _Contradicts ADR <n> (<title>), but worth reopening because…_
