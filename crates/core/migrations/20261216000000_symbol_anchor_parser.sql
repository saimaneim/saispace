-- Which parser produced an anchor's hash. A version bump can change hashes
-- without a source edit; refresh re-baselines anchors from an older parser
-- once the index has been rebuilt.
ALTER TABLE symbol_anchors ADD COLUMN parser_version TEXT NOT NULL DEFAULT '';
