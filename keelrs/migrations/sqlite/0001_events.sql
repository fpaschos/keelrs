CREATE TABLE keelrs_streams (
  agent      TEXT    NOT NULL,
  instance   TEXT    NOT NULL,
  epoch      INTEGER NOT NULL,
  head       INTEGER NOT NULL,   -- last seq; the append checks it
  expires_at INTEGER,            -- ms since the Unix epoch, the database's clock; NULL: released
  PRIMARY KEY (agent, instance)
) STRICT;

CREATE TABLE keelrs_events (
  agent    TEXT    NOT NULL,
  instance TEXT    NOT NULL,
  seq      INTEGER NOT NULL,
  id       TEXT    NOT NULL UNIQUE,  -- EventId, hyphenated UUIDv7
  dispatch TEXT,                     -- DispatchId; NULL outside a dispatch
  type     TEXT    NOT NULL,         -- StoredEvent.kind
  at       INTEGER NOT NULL,         -- the writer's clock, ms
  event    TEXT    NOT NULL CHECK (json_valid(event)),
  PRIMARY KEY (agent, instance, seq)
) STRICT;
