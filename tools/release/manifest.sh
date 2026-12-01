#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=tools/release/lib.sh
. "$(dirname "$0")/lib.sh"

usage() { echo "usage: tools/release/manifest.sh write|check <dir> <version>" >&2; exit 2; }
[ $# -eq 3 ] || usage
mode=$1 dir=$2 version=$3
expected="$(archive_names "$version" | LC_ALL=C sort)"

case "$mode" in
  write)
    : > "$dir/SHA256SUMS"
    while IFS= read -r name; do
      [ -f "$dir/$name" ] || fail "$dir/$name: missing"
      echo "$(sha256_file "$dir/$name")  $name" >> "$dir/SHA256SUMS"
    done <<< "$expected"
    ;;
  check)
    [ -f "$dir/SHA256SUMS" ] || fail "$dir/SHA256SUMS: missing"
    listed="$(awk '{ sub(/^\*/, "", $2); print $2 }' "$dir/SHA256SUMS" | LC_ALL=C sort)"
    [ "$listed" = "$expected" ] || fail "SHA256SUMS names differ from the target list:
$(diff <(echo "$expected") <(echo "$listed") || true)"
    present="$(cd "$dir" && find . -maxdepth 1 -type f -name 'sosie-*' | sed 's|^\./||' | LC_ALL=C sort)"
    [ "$present" = "$expected" ] || fail "archives in $dir differ from the target list:
$(diff <(echo "$expected") <(echo "$present") || true)"
    while read -r digest name || [ -n "$digest" ]; do
      name="${name#\*}"
      got="$(sha256_file "$dir/$name")"
      [ "$got" = "$digest" ] || fail "$name has SHA-256 $got, SHA256SUMS lists $digest"
    done < "$dir/SHA256SUMS"
    echo "SHA256SUMS ok: $(echo "$expected" | wc -l | tr -d ' ') archives"
    ;;
  *) usage ;;
esac
