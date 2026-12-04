-- Symbol-level anchors. The legacy memory_anchors table stays as the
-- file-level model. A v0.2.0 binary rejects this database with a
-- newer-schema error.
CREATE TABLE IF NOT EXISTS symbols (
    id INTEGER PRIMARY KEY,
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
    UNIQUE (file_path, qualified_name, kind)
);

CREATE INDEX IF NOT EXISTS idx_symbols_file_path ON symbols(file_path);
CREATE INDEX IF NOT EXISTS idx_symbols_qualified_name ON symbols(qualified_name);
CREATE INDEX IF NOT EXISTS idx_symbols_removed_at ON symbols(removed_at);

CREATE TABLE IF NOT EXISTS symbol_anchors (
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

CREATE INDEX IF NOT EXISTS idx_symbol_anchors_symbol ON symbol_anchors(symbol_id);
CREATE INDEX IF NOT EXISTS idx_symbol_anchors_memory ON symbol_anchors(memory_id);

CREATE TABLE IF NOT EXISTS symbol_parse_meta (
    file_path TEXT PRIMARY KEY,
    blob_sha TEXT NOT NULL,
    parser_version TEXT NOT NULL,
    parsed_at TEXT NOT NULL
);
