-- One checkout must have one key. Earlier rows stored Git's `C:/...` form on
-- Windows while the canonical path is `\\?\C:\...`; normalize both sides to
-- forward slashes without the extended-length prefix.
-- Older builds can spell the extended UNC prefix in lowercase.
-- A file can have symbols under one spelling and parse metadata under another.
-- The rewrite below merges both keys, after which the deduplication migration
-- can no longer see the split; drop that metadata now so the next index
-- reparses the file instead of keeping a symbol the cache says was deleted.
DELETE FROM symbol_parse_meta
WHERE EXISTS (
    SELECT 1 FROM symbols s
    WHERE s.file_path = symbol_parse_meta.file_path
      AND s.repo_root <> symbol_parse_meta.repo_root
);
UPDATE OR IGNORE symbols SET repo_root = replace(repo_root, '\\?\unc\', '\\?\UNC\') WHERE repo_root LIKE '\\?\unc\%';
UPDATE OR IGNORE symbol_parse_meta SET repo_root = replace(repo_root, '\\?\unc\', '\\?\UNC\') WHERE repo_root LIKE '\\?\unc\%';
UPDATE OR IGNORE memory_anchors SET repo_root = replace(repo_root, '\\?\unc\', '\\?\UNC\') WHERE repo_root LIKE '\\?\unc\%';

UPDATE OR IGNORE symbols
SET repo_root = replace(replace(repo_root, '\\?\UNC\', '//'), '\', '/')
WHERE repo_root LIKE '\\?\UNC\%';

UPDATE OR IGNORE symbols
SET repo_root = replace(replace(repo_root, '\\?\', ''), '\', '/')
WHERE repo_root LIKE '%\%' AND repo_root NOT LIKE '\\?\UNC\%'
  AND ((substr(repo_root, 1, 1) GLOB '[A-Za-z]'
        AND substr(repo_root, 2, 1) = ':'
        AND (substr(repo_root, 3, 1) = '\' OR substr(repo_root, 3, 1) = '/'))
       OR repo_root LIKE '\\?\%');

UPDATE OR IGNORE symbol_parse_meta
SET repo_root = replace(replace(repo_root, '\\?\UNC\', '//'), '\', '/')
WHERE repo_root LIKE '\\?\UNC\%';

UPDATE OR IGNORE symbol_parse_meta
SET repo_root = replace(replace(repo_root, '\\?\', ''), '\', '/')
WHERE repo_root LIKE '%\%' AND repo_root NOT LIKE '\\?\UNC\%'
  AND ((substr(repo_root, 1, 1) GLOB '[A-Za-z]'
        AND substr(repo_root, 2, 1) = ':'
        AND (substr(repo_root, 3, 1) = '\' OR substr(repo_root, 3, 1) = '/'))
       OR repo_root LIKE '\\?\%');

UPDATE OR IGNORE memory_anchors
SET repo_root = replace(replace(repo_root, '\\?\UNC\', '//'), '\', '/')
WHERE repo_root LIKE '\\?\UNC\%';

UPDATE OR IGNORE memory_anchors
SET repo_root = replace(replace(repo_root, '\\?\', ''), '\', '/')
WHERE repo_root LIKE '%\%' AND repo_root NOT LIKE '\\?\UNC\%'
  AND ((substr(repo_root, 1, 1) GLOB '[A-Za-z]'
        AND substr(repo_root, 2, 1) = ':'
        AND (substr(repo_root, 3, 1) = '\' OR substr(repo_root, 3, 1) = '/'))
       OR repo_root LIKE '\\?\%');
