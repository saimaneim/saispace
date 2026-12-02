# Database fixtures

`v0_1_0.sqlite` is a real database created by the `v0.1.0` tag, not by the
current binary. It contains the fifteen migrations that release shipped, five
global memories with deterministic text, one goal and its two tasks.

`crates/core/tests/upgrade_from_v0_1_0.rs` copies it to a temporary directory,
runs the current migrations, checks that every table keeps its row count, and
asserts that known searches still return the same memories. The CLI test with
the same fixture runs `sai memory search` through the real command path.

Regenerate it with `scripts/make-v0-1-0-fixture.sh`; the seed values live in
that script and in the test, so changing one means changing both.
