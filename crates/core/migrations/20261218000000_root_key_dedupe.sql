-- The root-key rewrite could map two old spellings onto one primary key. Keep
-- one row per normalized key, move anchors to it, then normalize everything.
CREATE TEMP TABLE symbol_keep AS
SELECT MIN(id) AS keep_id,
       file_path,
       qualified_name,
       kind,
       replace(replace(replace(repo_root, '\\?\UNC\', '//'), '\\?\', ''), '\', '/') AS root
FROM symbols
GROUP BY root, file_path, qualified_name, kind;

UPDATE OR IGNORE symbol_anchors
SET symbol_id = (
    SELECT keep_id
    FROM symbol_keep k
    JOIN symbols s ON s.id = symbol_anchors.symbol_id
    WHERE k.root =
              replace(replace(replace(s.repo_root, '\\?\UNC\', '//'), '\\?\', ''), '\', '/')
      AND k.file_path = s.file_path
      AND k.qualified_name = s.qualified_name
      AND k.kind = s.kind
)
WHERE symbol_id NOT IN (SELECT keep_id FROM symbol_keep);

DELETE FROM symbol_anchors
WHERE symbol_id NOT IN (SELECT keep_id FROM symbol_keep);

DELETE FROM symbols
WHERE id NOT IN (SELECT keep_id FROM symbol_keep);

DELETE FROM symbol_parse_meta
WHERE rowid NOT IN (
    SELECT MIN(rowid)
    FROM symbol_parse_meta
    GROUP BY replace(replace(replace(repo_root, '\\?\UNC\', '//'), '\\?\', ''), '\', '/'),
             file_path
);

DELETE FROM memory_anchors
WHERE rowid NOT IN (
    SELECT MIN(rowid)
    FROM memory_anchors
    GROUP BY memory_id,
             replace(replace(replace(repo_root, '\\?\UNC\', '//'), '\\?\', ''), '\', '/'),
             file_path
);

UPDATE symbols
SET repo_root = replace(replace(replace(repo_root, '\\?\UNC\', '//'), '\\?\', ''), '\', '/')
WHERE repo_root LIKE '\\?\%' OR repo_root LIKE '%\%';

UPDATE symbol_parse_meta
SET repo_root = replace(replace(replace(repo_root, '\\?\UNC\', '//'), '\\?\', ''), '\', '/')
WHERE repo_root LIKE '\\?\%' OR repo_root LIKE '%\%';

UPDATE memory_anchors
SET repo_root = replace(replace(replace(repo_root, '\\?\UNC\', '//'), '\\?\', ''), '\', '/')
WHERE repo_root LIKE '\\?\%' OR repo_root LIKE '%\%';

DROP TABLE symbol_keep;
