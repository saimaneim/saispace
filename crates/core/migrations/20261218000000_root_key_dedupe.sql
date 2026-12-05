-- The root-key rewrite could map two old spellings onto one primary key. Build
-- the Windows-only mapping once, then keep one row per normalized key, move
-- anchors to it and normalize every table. Unix paths keep literal backslashes.
CREATE TEMP TABLE root_map AS
SELECT old_root,
       CASE
           WHEN old_root LIKE '_:%' OR old_root LIKE '\\?\%'
           THEN replace(replace(replace(old_root, '\\?\UNC\', '//'), '\\?\', ''), '\', '/')
           ELSE old_root
       END AS new_root
FROM (
    SELECT repo_root AS old_root FROM symbols
    UNION
    SELECT repo_root FROM symbol_parse_meta
    UNION
    SELECT repo_root FROM memory_anchors
);

CREATE TEMP TABLE duplicate_keys AS
SELECT m.new_root AS root, s.file_path
FROM symbols s
JOIN root_map m ON m.old_root = s.repo_root
GROUP BY m.new_root, s.file_path
HAVING COUNT(DISTINCT s.repo_root) > 1
UNION
SELECT m.new_root, p.file_path
FROM symbol_parse_meta p
JOIN root_map m ON m.old_root = p.repo_root
GROUP BY m.new_root, p.file_path
HAVING COUNT(DISTINCT p.repo_root) > 1
UNION
SELECT m.new_root, a.file_path
FROM memory_anchors a
JOIN root_map m ON m.old_root = a.repo_root
GROUP BY m.new_root, a.file_path
HAVING COUNT(DISTINCT a.repo_root) > 1;

-- A memory can hold different policies for the same logical symbol under
-- two spellings. Merging would keep one kind and lose the other, so leave
-- both rows and their anchors in place until they are re-anchored.
CREATE TEMP TABLE symbol_anchor_conflicts AS
SELECT a.memory_id,
       m.new_root AS root,
       s.file_path,
       s.qualified_name,
       s.kind
FROM symbol_anchors a
JOIN symbols s ON s.id = a.symbol_id
JOIN root_map m ON m.old_root = s.repo_root
GROUP BY a.memory_id, m.new_root, s.file_path, s.qualified_name, s.kind
HAVING COUNT(DISTINCT a.anchor_kind || ':' || a.anchor_hash) > 1;

CREATE TEMP TABLE symbol_conflict_ids AS
SELECT DISTINCT s.id
FROM symbols s
JOIN root_map m ON m.old_root = s.repo_root
JOIN symbol_anchor_conflicts c
  ON c.root = m.new_root
 AND c.file_path = s.file_path
 AND c.qualified_name = s.qualified_name
 AND c.kind = s.kind;

CREATE TEMP TABLE symbol_keep AS
SELECT MIN(s.id) AS keep_id,
       s.file_path,
       s.qualified_name,
       s.kind,
       m.new_root AS root
FROM symbols s
JOIN root_map m ON m.old_root = s.repo_root
WHERE NOT EXISTS (
    SELECT 1
    FROM symbol_anchor_conflicts c
    WHERE c.root = m.new_root
      AND c.file_path = s.file_path
      AND c.qualified_name = s.qualified_name
      AND c.kind = s.kind
)
GROUP BY m.new_root, s.file_path, s.qualified_name, s.kind;

UPDATE OR IGNORE symbol_anchors
SET symbol_id = (
    SELECT keep_id
    FROM symbol_keep k
    JOIN symbols s ON s.id = symbol_anchors.symbol_id
    JOIN root_map m ON m.old_root = s.repo_root
    WHERE k.root = m.new_root
      AND k.file_path = s.file_path
      AND k.qualified_name = s.qualified_name
      AND k.kind = s.kind
)
WHERE symbol_id NOT IN (SELECT keep_id FROM symbol_keep)
  AND symbol_id NOT IN (SELECT id FROM symbol_conflict_ids);

DELETE FROM symbol_anchors
WHERE symbol_id NOT IN (SELECT keep_id FROM symbol_keep)
  AND symbol_id NOT IN (SELECT id FROM symbol_conflict_ids);

DELETE FROM symbols
WHERE id NOT IN (SELECT keep_id FROM symbol_keep)
  AND id NOT IN (SELECT id FROM symbol_conflict_ids);

DELETE FROM symbol_parse_meta
WHERE rowid NOT IN (
    SELECT MIN(rowid)
    FROM symbol_parse_meta
    GROUP BY (SELECT new_root FROM root_map WHERE old_root = repo_root), file_path
);

DELETE FROM memory_anchors
WHERE rowid NOT IN (
    SELECT COALESCE(
               MIN(CASE WHEN origin = 'selected' THEN rowid END),
               MIN(rowid)
           )
    FROM memory_anchors
    GROUP BY memory_id,
             (SELECT new_root FROM root_map WHERE old_root = repo_root),
             file_path
);

DELETE FROM symbol_parse_meta
WHERE EXISTS (
    SELECT 1
    FROM duplicate_keys d
    JOIN root_map m ON m.old_root = symbol_parse_meta.repo_root
    WHERE d.root = m.new_root AND d.file_path = symbol_parse_meta.file_path
);

UPDATE symbols
SET repo_root = (SELECT new_root FROM root_map WHERE old_root = repo_root)
WHERE repo_root IN (SELECT old_root FROM root_map WHERE old_root <> new_root)
  AND id NOT IN (SELECT id FROM symbol_conflict_ids);

UPDATE symbol_parse_meta
SET repo_root = (SELECT new_root FROM root_map WHERE old_root = repo_root)
WHERE repo_root IN (SELECT old_root FROM root_map WHERE old_root <> new_root);

UPDATE memory_anchors
SET repo_root = (SELECT new_root FROM root_map WHERE old_root = repo_root)
WHERE repo_root IN (SELECT old_root FROM root_map WHERE old_root <> new_root);

DROP TABLE symbol_conflict_ids;
DROP TABLE symbol_anchor_conflicts;
DROP TABLE symbol_keep;
DROP TABLE duplicate_keys;
DROP TABLE root_map;
