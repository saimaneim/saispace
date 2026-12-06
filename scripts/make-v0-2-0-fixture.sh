#!/usr/bin/env bash
# Regenerates tests/fixtures/db/v0_2_0.sqlite from the v0.2.0 tag.
#
# The fixture is committed so CI does not need an old toolchain. Run this only
# when the fixture itself must change; upgrade_from_v0_2_0 asserts the row
# counts and the search results seeded here.
set -euo pipefail
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE GIT_PREFIX

root=$(CDPATH= cd -- "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
work=$(mktemp -d)
work=$(CDPATH= cd -- "$work" && pwd)
trap 'rm -f "${tmp:-}"; git -C "$root" worktree remove --force "$work/repo" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT

mkdir -p "$work/no-hooks"
git -C "$root" -c core.hooksPath="$work/no-hooks" \
  worktree add --detach "$work/repo" refs/tags/v0.2.0 >/dev/null
sai=$(cd "$work/repo" && CARGO_TARGET_DIR="$work/target" \
  cargo build --message-format=json -q -p saispace-cli --bin sai |
  python3 -c 'import json, sys
found = None
for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    target = message.get("target") or {}
    if message.get("executable") and target.get("name") == "sai":
        found = message["executable"]
if found:
    print(found)')

repo="$work/project"
mkdir -p "$repo"
git -C "$repo" init -q
export SAISPACE_DB_PATH="$work/saispace.db"
unset SAISPACE_PROJECT
if [ -z "$sai" ]; then
  echo "could not find the built sai binary" >&2
  exit 1
fi

(
  cd "$repo"
  "$sai" init fixture >/dev/null
  "$sai" memory save --global --kind decision --topic architecture/storage \
    --title "SQLite as single store" \
    --content "CLI, MCP and desktop share one SQLite database with FTS5 search." >/dev/null
  "$sai" memory save --global --kind bugfix --topic errors/wal \
    --title "Truncate the WAL on exit" \
    --content "A large WAL makes every short-lived command slow, so checkpoint it before exiting." >/dev/null
  "$sai" memory save --global --kind preference --topic style/output \
    --title "Plain text output" \
    --content "Use plain text when piped and color only in an interactive terminal." >/dev/null
  "$sai" memory save --global --kind discovery --topic agents/recall \
    --title "Recall lessons on repeated errors" \
    --content "An exact error line brings a remembered lesson back before retrying." >/dev/null
  "$sai" memory save --global --kind note --topic release/versions \
    --title "Schema versions are timestamps" \
    --content "Migration files use a timestamp prefix, not sequential numbers." >/dev/null
  "$sai" plan goal "Ship 0.2.0" --criteria "fixture ready" \
    --task "Write migrations" "Seed memories" >/dev/null
)

# The fixture is committed: do not leak the temporary checkout path.
sqlite3 "$SAISPACE_DB_PATH" \
  "UPDATE projects SET path='/fixture/repo' WHERE name='fixture';
   PRAGMA wal_checkpoint(TRUNCATE);" >/dev/null
mkdir -p "$root/tests/fixtures/db"
tmp=$(mktemp "$root/tests/fixtures/db/.v0_2_0.XXXXXX")
cp "$SAISPACE_DB_PATH" "$tmp"
mv "$tmp" "$root/tests/fixtures/db/v0_2_0.sqlite"

echo "wrote tests/fixtures/db/v0_2_0.sqlite"
