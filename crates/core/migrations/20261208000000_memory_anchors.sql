-- Git anchors: a memory that talks about files records the commit it was
-- written at, so a read can tell whether those files changed since.
CREATE TABLE IF NOT EXISTS memory_anchors (
    memory_id BLOB NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    repo_root TEXT NOT NULL,
    file_path TEXT NOT NULL,
    anchor_commit TEXT NOT NULL,
    blob_sha TEXT NULL,
    staleness_state TEXT NOT NULL DEFAULT 'fresh',
    created_at TEXT NOT NULL,
    PRIMARY KEY (memory_id, repo_root, file_path)
);

CREATE INDEX IF NOT EXISTS idx_memory_anchors_path
    ON memory_anchors(repo_root, file_path);
