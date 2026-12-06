-- The source blob an anchor was captured against. A parser upgrade may only
-- re-baseline an anchor when its file is still that same blob; otherwise the
-- hash change could be an edit, not a parser change.
ALTER TABLE symbol_anchors ADD COLUMN file_blob TEXT NOT NULL DEFAULT '';
