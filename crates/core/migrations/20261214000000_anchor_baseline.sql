-- Record how a file anchor was captured and where it came from. A working-tree
-- anchor must keep comparing raw bytes; an explicit attachment must not be
-- hidden by a symbol anchor for the same file.
ALTER TABLE memory_anchors ADD COLUMN baseline_kind TEXT NOT NULL DEFAULT 'commit';
ALTER TABLE memory_anchors ADD COLUMN origin TEXT NOT NULL DEFAULT 'explicit';

-- Rows that a backfill superseded with a symbol anchor for the same file.
UPDATE memory_anchors
SET origin = 'backfill'
WHERE EXISTS (
    SELECT 1
    FROM symbol_anchors a
    JOIN symbols s ON s.id = a.symbol_id
    WHERE a.memory_id = memory_anchors.memory_id
      AND s.repo_root = memory_anchors.repo_root
      AND s.file_path = memory_anchors.file_path
);
