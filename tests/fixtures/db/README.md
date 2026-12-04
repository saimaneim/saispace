# Database fixtures

`v0_1_0.sqlite` and `v0_2_0.sqlite` are real databases created by their tags,
not by the current binary. The first contains the fifteen migrations that
release shipped; the second contains the twenty migrations of `v0.2.0`. Both
have five global memories with deterministic text, one goal and its two tasks.

`crates/core/tests/upgrade_from_v0_1_0.rs` copies it to a temporary directory,
runs the current migrations, checks that every table keeps its row count, and
asserts that known searches still return the same memories. The CLI test with
the same fixture runs `sai memory search` through the real command path.

`crates/core/tests/upgrade_from_v0_2_0.rs` does the same for `v0_2_0.sqlite`:
it migrates the fixture to the current schema, compares row counts for the
selected tables and checks the first result of five searches.

Regenerate `v0_1_0.sqlite` with `scripts/make-v0-1-0-fixture.sh` and
`v0_2_0.sqlite` with `scripts/make-v0-2-0-fixture.sh`; the seed values live in
each script and its test, so changing one means changing both.
