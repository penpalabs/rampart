-- Multi-DB P1 (SQLite) — per-org ingest keys (multi-tenancy Phase 5).
--
-- Forked from PG 0110 (ingest_keys) + 0118 (hash at rest). Dialect: uuid→TEXT,
-- TEXT[] allowed_origins→TEXT (JSON array, NULL = unrestricted),
-- timestamptz→INTEGER unix-seconds.
--
-- Hash-only: PG/MySQL keep a plaintext `token` column for the hash-primary
-- lookup's fallback (keys minted before 0118). SQLite never stored plaintext
-- keys, so it only has `token_hash` — the end state 0118 describes.

CREATE TABLE ingest_keys (
  id              TEXT    PRIMARY KEY,
  org_id          TEXT    NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  token_hash      TEXT    NOT NULL UNIQUE,
  label           TEXT    NOT NULL DEFAULT '',
  kind            TEXT    NOT NULL DEFAULT 'all',
  allowed_origins TEXT,
  created_at      INTEGER NOT NULL DEFAULT (unixepoch()),
  last_used_at    INTEGER
);
CREATE INDEX ingest_keys_org_idx ON ingest_keys (org_id);
