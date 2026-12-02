#!/usr/bin/env bash
# Fails when an ELF binary needs a glibc newer than GLIBC_MAX (default 2.31),
# the version in Debian 11 and Ubuntu 20.04.
#   scripts/check-glibc.sh target/linux-glibc/sai target/linux-glibc/saispace-mcp
# Linux only: it reads the ELF symbol versions with readelf (binutils).
set -euo pipefail

max="${GLIBC_MAX:-2.31}"

if [ "$#" -eq 0 ]; then
  echo "usage: $0 <binary>..." >&2
  exit 2
fi
if ! command -v readelf >/dev/null 2>&1; then
  echo "check-glibc: readelf is required (install binutils)" >&2
  exit 2
fi

# Every GLIBC_* the loader must satisfy: undefined dynamic symbols (what the
# loader resolves) plus the version-info needs, which can list a requirement
# without a matching undefined symbol.
required_versions() {
  {
    readelf --dyn-syms --wide "$1" 2>/dev/null |
      awk '$7 == "UND" { for (i = 8; i <= NF; i++) if ($i ~ /^GLIBC/) print $i }' |
      sed -E 's/.*@(GLIBC_[A-Za-z0-9_.]+).*/\1/' || true
    readelf --version-info --wide "$1" 2>/dev/null |
      sed -n 's/.*Name: \(GLIBC_[A-Za-z0-9_.]*\).*/\1/p' || true
  } | sort -u
}

# The version list is sorted with `sort -V`, so it is sorted only when the
# highest requirement is at most the ceiling.
within_ceiling() {
  printf '%s\n%s\n' "$1" "$max" | sort -VC >/dev/null 2>&1
}

status=0
for bin in "$@"; do
  if [ ! -f "$bin" ]; then
    echo "check-glibc: no such binary: $bin" >&2
    status=1
    continue
  fi
  versions=$(required_versions "$bin")
  numeric=$(printf '%s\n' "$versions" | sed -n 's/^GLIBC_\([0-9][0-9.]*\)$/\1/p')
  other=$(printf '%s\n' "$versions" | grep -Ev '^GLIBC_[0-9][0-9.]*$|^$' || true)
  highest=$(printf '%s\n' "$numeric" | sort -uV | tail -n 1)

  if [ -n "$other" ]; then
    echo "check-glibc: $bin requires $other, a non-numeric glibc version (not portable to GLIBC_$max)" >&2
    status=1
    continue
  fi
  if [ -n "$highest" ] && ! within_ceiling "$highest"; then
    echo "check-glibc: $bin requires GLIBC_$highest, newer than GLIBC_$max" >&2
    status=1
    continue
  fi
  echo "ok: $bin (highest requirement GLIBC_${highest:-none}, ceiling GLIBC_$max)"
done

exit "$status"
