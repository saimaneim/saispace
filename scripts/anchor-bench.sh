#!/usr/bin/env bash
# Builds a 30-file repository with 20 commits (10 comments, 10 body changes)
# and times an incremental `sai anchor refresh` from a clean index each run.
#   SAI=/path/to/sai scripts/anchor-bench.sh [runs]
set -euo pipefail
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE GIT_PREFIX GIT_CONFIG \
  SAISPACE_PROJECT
for name in GIT_CONFIG_COUNT ${!GIT_CONFIG_KEY_@} ${!GIT_CONFIG_VALUE_@}; do
  unset "$name"
done

sai="${SAI:-sai}"
case "$sai" in
  */*) sai=$(CDPATH= cd -- "$(dirname "$sai")" && pwd)/$(basename "$sai") ;;
esac
runs="${1:-3}"
work=$(mktemp -d)
work=$(CDPATH= cd -- "$work" && pwd)
trap 'rm -rf "$work"' EXIT
repo="$work/repo"
db="$work/index.db"
mkdir -p "$repo/src"
git -C "$repo" init -q
mkdir -p "$work/no-hooks"
git -C "$repo" config core.hooksPath "$work/no-hooks"
: > "$work/no-excludes"
git -C "$repo" config core.excludesFile "$work/no-excludes"
git -C "$repo" config commit.gpgSign false
for i in $(seq 0 29); do
  printf 'fn target_%s() -> i32 { %s }\n' "$i" "$i" > "$repo/src/f$i.rs"
done
git -C "$repo" add -A
GIT_AUTHOR_NAME=bench GIT_AUTHOR_EMAIL=bench@example.com \
GIT_COMMITTER_NAME=bench GIT_COMMITTER_EMAIL=bench@example.com \
  git -C "$repo" commit -qm initial

(
  cd "$repo"
  SAISPACE_DB_PATH="$db" "$sai" init bench >/dev/null
  SAISPACE_DB_PATH="$db" "$sai" anchor index --full >/dev/null
  mid=$(SAISPACE_DB_PATH="$db" "$sai" memory save --title "bench target" --content "target_0" | head -1 | awk '{print $1}')
  SAISPACE_DB_PATH="$db" "$sai" anchor add "$mid" --symbol target_0 --file src/f0.rs >/dev/null
  mid10=$(SAISPACE_DB_PATH="$db" "$sai" memory save --title "bench body" --content "target_10" | head -1 | awk '{print $1}')
  SAISPACE_DB_PATH="$db" "$sai" anchor add "$mid10" --symbol target_10 --file src/f10.rs >/dev/null
)
sqlite3 "$db" "PRAGMA wal_checkpoint(TRUNCATE);" >/dev/null
cp "$db" "$work/base.db"
cd "$repo"

for i in $(seq 0 19); do
  if [ "$i" -lt 10 ]; then
    printf 'fn target_%s() -> i32 {\n    // non-semantic\n    %s\n}\n' "$i" "$i" \
      > "$repo/src/f$i.rs"
    msg="comment $i"
  else
    printf 'fn target_%s() -> i32 { %s }\n' "$i" "$((100 + i))" > "$repo/src/f$i.rs"
    msg="body $i"
  fi
  git -C "$repo" add -A
  GIT_AUTHOR_NAME=bench GIT_AUTHOR_EMAIL=bench@example.com \
  GIT_COMMITTER_NAME=bench GIT_COMMITTER_EMAIL=bench@example.com \
    git -C "$repo" commit -qm "$msg"
done

cp "$work/base.db" "$work/check.db"
rm -f "$work/check.db-wal" "$work/check.db-shm"
SAISPACE_DB_PATH="$work/check.db" "$sai" anchor refresh > "$work/check.txt"
grep -q "fresh" "$work/check.txt"
grep -q "stale" "$work/check.txt"

for run in $(seq 1 "$runs"); do
  cp "$work/base.db" "$work/run.db"
  rm -f "$work/run.db-wal" "$work/run.db-shm"
  TIMEFORMAT="run $run: %R s"
  time env SAISPACE_DB_PATH="$work/run.db" "$sai" anchor refresh >/dev/null
done
