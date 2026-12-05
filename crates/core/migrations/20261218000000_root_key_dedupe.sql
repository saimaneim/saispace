-- The root-key rewrite could map two old spellings onto one primary key. Build
-- the Windows-only mapping once, then keep one row per normalized key, move
-- anchors to it and normalize every table. Unix paths keep literal backslashes.
CREATE TEMP TABLE root_map AS
SELECT old_root,
       CASE
           WHEN old_root LIKE 'UNC/%'
           THEN '//' || substr(old_root, 5)
           WHEN (substr(old_root, 1, 1) GLOB '[A-Za-z]'
                 AND substr(old_root, 2, 1) = ':'
                 AND (substr(old_root, 3, 1) = '\' OR substr(old_root, 3, 1) = '/'))
                OR old_root LIKE '\\?\%'
           THEN replace(replace(replace(replace(old_root, '\\?\UNC\', '//'), '\\?\unc\', '//'), '\\?\', ''), '\', '/')
           WHEN old_root LIKE '\\%'
           THEN '//' || replace(substr(old_root, 3), '\', '/')
           ELSE old_root
       END AS new_root
FROM (
    SELECT repo_root AS old_root FROM symbols
    UNION
    SELECT repo_root FROM symbol_parse_meta
    UNION
    SELECT repo_root FROM memory_anchors
);

-- Union the raw roots by file first: an old symbol and current metadata can
-- sit under different spellings without either table duplicating the file
-- on its own. Its parse cache is then discarded so the merged root reparses.
CREATE TEMP TABLE duplicate_keys AS
SELECT m.new_root AS root, f.file_path
FROM (
    SELECT repo_root, file_path FROM symbols
    UNION
    SELECT repo_root, file_path FROM symbol_parse_meta
    UNION
    SELECT repo_root, file_path FROM memory_anchors
) f
JOIN root_map m ON m.old_root = f.repo_root
GROUP BY m.new_root, f.file_path
HAVING COUNT(DISTINCT f.repo_root) > 1;

-- Same logical symbol under two spellings. Fill missing provenance from the
-- duplicates that have it before rows collapse (a parser upgrade needs it).
-- When complete duplicates disagree, keep the empty value: the group stays a
-- conflict, and picking one capture would make the result order-dependent.
UPDATE symbol_anchors AS a1
SET file_blob = COALESCE((
        SELECT CASE WHEN COUNT(DISTINCT a2.file_blob) = 1
                    THEN MIN(a2.file_blob) END
        FROM symbol_anchors a2
        JOIN symbols s2 ON s2.id = a2.symbol_id
        JOIN root_map m2 ON m2.old_root = s2.repo_root
        JOIN symbols s1 ON s1.id = a1.symbol_id
        JOIN root_map m1 ON m1.old_root = s1.repo_root
        WHERE a2.memory_id = a1.memory_id
          AND a2.anchor_kind = a1.anchor_kind
          AND a2.anchor_hash = a1.anchor_hash
          AND a2.file_blob <> '' AND a2.parser_version <> ''
          AND m2.new_root = m1.new_root
          AND s2.file_path = s1.file_path
          AND s2.qualified_name = s1.qualified_name
          AND s2.kind = s1.kind
    ), a1.file_blob),
    parser_version = COALESCE((
        SELECT CASE WHEN COUNT(DISTINCT a2.parser_version) = 1
                    THEN MIN(a2.parser_version) END
        FROM symbol_anchors a2
        JOIN symbols s2 ON s2.id = a2.symbol_id
        JOIN root_map m2 ON m2.old_root = s2.repo_root
        JOIN symbols s1 ON s1.id = a1.symbol_id
        JOIN root_map m1 ON m1.old_root = s1.repo_root
        WHERE a2.memory_id = a1.memory_id
          AND a2.anchor_kind = a1.anchor_kind
          AND a2.anchor_hash = a1.anchor_hash
          AND a2.file_blob <> '' AND a2.parser_version <> ''
          AND m2.new_root = m1.new_root
          AND s2.file_path = s1.file_path
          AND s2.qualified_name = s1.qualified_name
          AND s2.kind = s1.kind
          AND (a1.file_blob = '' OR a2.file_blob = a1.file_blob)
    ), a1.parser_version)
WHERE a1.file_blob = '' OR a1.parser_version = '';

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
HAVING COUNT(DISTINCT a.anchor_kind || ':' || a.anchor_hash) > 1
    OR COUNT(DISTINCT CASE WHEN a.file_blob <> '' THEN a.file_blob END) > 1;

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

-- One legacy file anchor survives per memory, checkout and file. A recent
-- explicit/selected attachment wins over inferred rows; a baseline in the
-- discarded row cannot be reconstructed, so re-anchor that memory if the
-- survivor reads stale.
DELETE FROM memory_anchors
WHERE rowid NOT IN (
    SELECT COALESCE(
               (
                   SELECT a2.rowid
                   FROM memory_anchors a2
                   WHERE a2.memory_id = a.memory_id
                     AND a2.file_path = a.file_path
                     AND (SELECT new_root FROM root_map WHERE old_root = a2.repo_root)
                       = (SELECT new_root FROM root_map WHERE old_root = a.repo_root)
                     AND a2.origin IN ('selected', 'explicit')
                   ORDER BY a2.created_at DESC, a2.rowid DESC
                   LIMIT 1
               ),
               MIN(a.rowid)
           )
    FROM memory_anchors a
    GROUP BY a.memory_id,
             (SELECT new_root FROM root_map WHERE old_root = a.repo_root),
             a.file_path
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
