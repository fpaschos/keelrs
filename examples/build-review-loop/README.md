# build-review-loop

keelrs working on keelrs; `src/main.rs` describes the flow and how to run it.

Each agent instance keeps its event stream in `examples/build-review-loop/keel.db`. A store from
an older keelrs is not read again: delete `keel.db` after an upgrade, and the next run creates it.

## Read an instance's events

Every row is one event: its `type` and its fields as JSON. For the implementer of issue 42:

```sh
sqlite3 examples/build-review-loop/keel.db \
  "SELECT seq, type, event FROM keelrs_events
   WHERE agent = 'implementer' AND instance = 'implement-42' ORDER BY seq"
```
