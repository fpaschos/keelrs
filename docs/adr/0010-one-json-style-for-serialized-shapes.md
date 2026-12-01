# One JSON style for serialized shapes

Every shape keelrs serializes (stored events, `StoredEvent`, and later the bus, napi and flow shapes) follows one JSON style. A store keeps it, and JavaScript and YAML read it, so it is a contract that is hard to change once data exists. The rules:

- **A. snake_case** for every name: types, tags, fields and enum values. Each serde enum sets `rename_all = "snake_case"` explicitly.
- **B. Empty values are left out (implicit presence, as in proto3).** A field that is `None`, `false` or an empty list is not written, and a reader gets the default back: one `#[serde(skip_serializing_if = ...)]` per field (`Option::is_none`, `std::ops::Not::not`, `Vec::is_empty`) and one `#[serde(default)]` per struct. When a reader must tell "not recorded" from the default, the field is an `Option` (explicit presence). A value that is data stays, even when it looks empty, such as tool arguments `{}`.
- **C. No JSON cleanup after serde.** A shape that holds foreign data (tool arguments, instance data, structured values, provider items) is never walked to remove keys: there, `false` and `{}` have meaning, and a provider item carries a signature.
- **D. Every enum has a tag key** (`type`, `outcome`, `unit`), never serde's default external form (`{"Ok": …}`).
- **E. A payload is always a JSON object**, never `null`: a variant with no fields is an empty struct variant and writes `{}`.
- **F. Ids are transparent newtypes**: `derive_more` `Display`, `From`, `Into` and `#[serde(transparent)]`, as `DispatchId` and `EventId` are.
- **G. No third-party type is serialized directly** into a stored or public shape. keelrs mirrors it with its own types and converts at the edge, so a dependency upgrade cannot change keelrs's JSON. This makes ADR 0004 rule 1 general.
- **H. An exception needs a written reason** in its ticket or an ADR, such as a shape that an external protocol fixes.

Decided on [The agent instance's events](https://github.com/fpaschos/keelrs/issues/47).

## Considered Options

- **A cleanup pass after serde** that removes every `null`, `false` and `[]`: one function, no attributes, but it also enters foreign data and changes its meaning (rule C).
- **`serde_with::skip_serializing_none`**: one attribute per struct, but it covers only `Option`, not `bool` or lists, and it is a new crate.
- **serde's defaults**: external enum tags and `null` for unit variants. They are less code, but a reader in JavaScript or YAML gets shapes such as `event.Ok.text` and must check for `null`.
- **Storing a dependency's own serde form** (Rig's `Message`): no mirror code, but every Rig upgrade can change stored and public JSON, and Rig's names do not follow rule A (`"toolcall"`, `"fileId"`).

## Consequences

- Each optional field carries one attribute; a review checks it (`CODING_STANDARDS.md`, "Serialized shapes").
- Mirror types and converters cost code at each third-party edge.
- A missing `#[serde(default)]` makes short JSON unreadable; a round-trip test of each shape catches it.
- Adding an optional field is safe; renaming or removing one is a schema change.
- A field's default is part of the stored contract: old rows hold nothing for it, so it never changes.
- SQL reads a missing key as `NULL`: a query on a stored flag uses `coalesce(json_extract(event, '$.is_error'), 0)`.
- Shapes that exist before this ADR are not audited by it; each follows the rules when a ticket changes it.
