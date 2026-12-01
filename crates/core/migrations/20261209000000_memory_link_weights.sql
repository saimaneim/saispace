-- One-hop memory expansion: links already exist, a weight lets the graph say
-- how strong a connection is (shared file, explicit relation).
ALTER TABLE memory_links ADD COLUMN weight REAL NOT NULL DEFAULT 1.0;

CREATE INDEX IF NOT EXISTS idx_memory_links_from ON memory_links(from_id);
