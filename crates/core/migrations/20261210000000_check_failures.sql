-- Which deterministic checks fail, and how often: a rule that keeps firing
-- becomes a memory worth writing, and a memory can point at the check.
CREATE TABLE IF NOT EXISTS check_failures (
    check_id TEXT NOT NULL,
    file_path TEXT NOT NULL,
    failures INTEGER NOT NULL DEFAULT 0,
    first_seen TEXT NOT NULL,
    last_seen TEXT NOT NULL,
    PRIMARY KEY (check_id, file_path)
);
