-- Coherence reviews: a watched input changed and its target did not (yet).
-- Separate from `tasks` on purpose: a drift is not planned work, it is a
-- question that must be answered (update the target or acknowledge it).
CREATE TABLE IF NOT EXISTS drifts (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    link_id TEXT NOT NULL,
    source_hash TEXT NOT NULL,
    target_ref TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open',
    ack_reason TEXT,
    updated_at TEXT NOT NULL,
    UNIQUE (project_id, link_id)
);

CREATE INDEX IF NOT EXISTS idx_drifts_project_status ON drifts(project_id, status);
