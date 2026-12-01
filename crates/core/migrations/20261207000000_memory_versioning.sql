-- Versioning: a superseded memory keeps its row for audit and points at the
-- memory that replaced it. `superseded_at` dates that moment.
ALTER TABLE memories ADD COLUMN superseded_at TEXT NULL;

-- Rows superseded before this migration: date them from their last edit.
UPDATE memories
SET superseded_at = updated_at
WHERE superseded_by IS NOT NULL AND superseded_at IS NULL;

-- Active-memory listings (search, context, recent) filter on superseded_by.
CREATE INDEX IF NOT EXISTS idx_memories_active ON memories(project_id, updated_at)
WHERE superseded_by IS NULL;
