-- One checkout must have one key. Earlier rows stored Git's `C:/...` form on
-- Windows while the canonical path is `\\?\C:\...`; normalize both sides to
-- forward slashes without the extended-length prefix.
UPDATE symbols
SET repo_root = replace(replace(repo_root, '\\?\', ''), '\', '/')
WHERE repo_root <> '';

UPDATE symbol_parse_meta
SET repo_root = replace(replace(repo_root, '\\?\', ''), '\', '/')
WHERE repo_root <> '';

UPDATE memory_anchors
SET repo_root = replace(replace(repo_root, '\\?\', ''), '\', '/')
WHERE repo_root <> '';
