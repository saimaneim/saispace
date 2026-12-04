-- Symbols and parse metadata belong to one repository. A shared per-user
-- database indexes several checkouts, and two of them can hold the same
-- relative path and symbol name, so the unique keys include repo_root.
--
-- Rebuilding `symbols` would cascade into `symbol_anchors`, so the anchors
-- move to an unconstrained staging table first and come back once the new
-- table is in place. Ids are preserved on both sides.
CREATE TABLE symbols_v2 (
    id INTEGER PRIMARY KEY,
    repo_root TEXT NOT NULL DEFAULT '',
    file_path TEXT NOT NULL,
    lang TEXT NOT NULL,
    kind TEXT NOT NULL,
    qualified_name TEXT NOT NULL,
    start_byte INTEGER NOT NULL,
    end_byte INTEGER NOT NULL,
    start_line INTEGER NOT NULL,
    end_line INTEGER NOT NULL,
    content_hash TEXT NOT NULL,
    signature_hash TEXT NOT NULL,
    body_hash TEXT NOT NULL,
    last_seen_commit TEXT,
    removed_at TEXT NULL,
    UNIQUE (repo_root, file_path, qualified_name, kind)
);

-- A relative path does not prove which checkout a symbol came from: a legacy
-- file anchor for `src/lib.rs` may belong to another repository that holds
-- the same path. Keep every id, leave the root unknown ('') so no anchor is
-- reported fresh, and let the first index of a checkout rebuild the rows.
INSERT INTO symbols_v2
    (id, repo_root, file_path, lang, kind, qualified_name, start_byte, end_byte,
     start_line, end_line, content_hash, signature_hash, body_hash,
     last_seen_commit, removed_at)
SELECT
    s.id,
    '',
    s.file_path, s.lang, s.kind, s.qualified_name, s.start_byte, s.end_byte,
    s.start_line, s.end_line, s.content_hash, s.signature_hash, s.body_hash,
    s.last_seen_commit, s.removed_at
FROM symbols s;

CREATE TABLE symbol_anchors_stage AS SELECT * FROM symbol_anchors;
DROP TABLE symbol_anchors;
DROP TABLE symbols;
ALTER TABLE symbols_v2 RENAME TO symbols;

CREATE INDEX IF NOT EXISTS idx_symbols_repo_file ON symbols(repo_root, file_path);
CREATE INDEX IF NOT EXISTS idx_symbols_file_path ON symbols(file_path);
CREATE INDEX IF NOT EXISTS idx_symbols_qualified_name ON symbols(qualified_name);
CREATE INDEX IF NOT EXISTS idx_symbols_removed_at ON symbols(removed_at);

CREATE TABLE symbol_anchors (
    id INTEGER PRIMARY KEY,
    memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    symbol_id INTEGER NOT NULL REFERENCES symbols(id) ON DELETE CASCADE,
    anchor_kind TEXT NOT NULL CHECK (anchor_kind IN ('body', 'signature', 'file')),
    anchor_hash TEXT NOT NULL,
    staleness_state TEXT NOT NULL DEFAULT 'fresh',
    stale_reason TEXT NULL,
    checked_at TEXT NULL,
    observed_hash TEXT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (memory_id, symbol_id)
);

INSERT INTO symbol_anchors
    (id, memory_id, symbol_id, anchor_kind, anchor_hash, staleness_state, stale_reason,
     checked_at, observed_hash, created_at)
SELECT id, memory_id, symbol_id, anchor_kind, anchor_hash, staleness_state, stale_reason,
       checked_at, observed_hash, created_at
FROM symbol_anchors_stage;
DROP TABLE symbol_anchors_stage;

CREATE INDEX IF NOT EXISTS idx_symbol_anchors_symbol ON symbol_anchors(symbol_id);
CREATE INDEX IF NOT EXISTS idx_symbol_anchors_memory ON symbol_anchors(memory_id);

CREATE TABLE symbol_parse_meta_v2 (
    repo_root TEXT NOT NULL DEFAULT '',
    file_path TEXT NOT NULL,
    blob_sha TEXT NOT NULL,
    parser_version TEXT NOT NULL,
    parsed_at TEXT NOT NULL,
    PRIMARY KEY (repo_root, file_path)
);

-- An unknown root also drops the parse cache: the first index of each
-- checkout reparses the file instead of trusting a snapshot of unknown
-- ownership.
INSERT INTO symbol_parse_meta_v2 (repo_root, file_path, blob_sha, parser_version, parsed_at)
SELECT '', m.file_path, m.blob_sha, m.parser_version, m.parsed_at
FROM symbol_parse_meta m;

DROP TABLE symbol_parse_meta;
ALTER TABLE symbol_parse_meta_v2 RENAME TO symbol_parse_meta;
-- Search looks metadata up by path alone, without the repository.
CREATE INDEX IF NOT EXISTS idx_symbol_parse_meta_file ON symbol_parse_meta(file_path);
