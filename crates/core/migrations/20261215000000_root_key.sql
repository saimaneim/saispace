-- One checkout must have one key. Earlier rows stored Git's `C:/...` form on
-- Windows while the canonical path is `\\?\C:\...`; normalize both sides to
-- forward slashes without the extended-length prefix.
UPDATE symbols
SET repo_root = replace(replace(repo_root, '\\?\UNC\', '//'), '\', '/')
WHERE repo_root LIKE '\\?\UNC\%';

UPDATE symbols
SET repo_root = replace(replace(repo_root, '\\?\', ''), '\', '/')
WHERE repo_root LIKE '%\%' AND repo_root NOT LIKE '\\?\UNC\%'
  AND (repo_root LIKE '_:%' OR repo_root LIKE '\\?\%');

UPDATE symbol_parse_meta
SET repo_root = replace(replace(repo_root, '\\?\UNC\', '//'), '\', '/')
WHERE repo_root LIKE '\\?\UNC\%';

UPDATE symbol_parse_meta
SET repo_root = replace(replace(repo_root, '\\?\', ''), '\', '/')
WHERE repo_root LIKE '%\%' AND repo_root NOT LIKE '\\?\UNC\%'
  AND (repo_root LIKE '_:%' OR repo_root LIKE '\\?\%');

UPDATE memory_anchors
SET repo_root = replace(replace(repo_root, '\\?\UNC\', '//'), '\', '/')
WHERE repo_root LIKE '\\?\UNC\%';

UPDATE memory_anchors
SET repo_root = replace(replace(repo_root, '\\?\', ''), '\', '/')
WHERE repo_root LIKE '%\%' AND repo_root NOT LIKE '\\?\UNC\%'
  AND (repo_root LIKE '_:%' OR repo_root LIKE '\\?\%');
