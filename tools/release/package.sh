#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=tools/release/lib.sh
. "$(dirname "$0")/lib.sh"

[ $# -eq 2 ] || { echo "usage: tools/release/package.sh <version> <target>" >&2; exit 2; }
version=$1 target=$2
exe="$(target_field "$target" exe)"
name="sosie-$version-$target"
archive="$(archive_name "$version" "$target")"
bin="$repo_root/target/release/sosie$exe"
[ -f "$bin" ] || fail "$bin: no such binary"

dist="$repo_root/dist"
stage="$dist/stage/$name"
rm -rf "${stage:?}" "${dist:?}/$archive"
mkdir -p "$stage/assets/fonts" "$stage/assets/chromium/icu"
cp "$bin" "$stage/"
cp "$repo_root/LICENSE" "$repo_root/NOTICE" "$stage/"
cp -R "$repo_root/assets/fonts/licenses" "$stage/assets/fonts/licenses"
cp "$repo_root/assets/chromium/icu/LICENSE" "$stage/assets/chromium/icu/LICENSE"

case "$archive" in
  *.zip) (cd "$dist/stage" && 7z a -tzip -bd "../$archive" "$name" >/dev/null) ;;
  *.tar.gz) tar -czf "$dist/$archive" -C "$dist/stage" "$name" ;;
esac
rm -rf "$dist/stage"

if [ "$(target_field "$target" format)" = ELF ]; then
  floor="$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)"
  echo "glibc floor of $archive: $floor"
  [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "glibc floor of \`$archive\`: \`$floor\`" >> "$GITHUB_STEP_SUMMARY"
fi
bytes="$(wc -c < "$dist/$archive" | tr -d ' ')"
echo "packed $archive: $bytes bytes"
[ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "\`$archive\`: $bytes bytes" >> "$GITHUB_STEP_SUMMARY"
