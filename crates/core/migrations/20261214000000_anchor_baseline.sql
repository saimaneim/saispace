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
      -- A later explicit attach must stay explicit.
      AND memory_anchors.created_at <= (
          SELECT MIN(a2.created_at)
          FROM symbol_anchors a2
          JOIN symbols s2 ON s2.id = a2.symbol_id
          WHERE a2.memory_id = memory_anchors.memory_id
            AND s2.repo_root = memory_anchors.repo_root
            AND s2.file_path = memory_anchors.file_path
      )
);
