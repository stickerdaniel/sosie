#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=tools/release/lib.sh
. "$(dirname "$0")/lib.sh"

[ $# -eq 3 ] || { echo "usage: tools/release/verify.sh <archive> <version> <target>" >&2; exit 2; }
archive=$1 version=$2 target=$3
want_format="$(target_field "$target" format)"
want_machine="$(target_field "$target" machine)"
exe="$(target_field "$target" exe)"
[ -f "$archive" ] || fail "$archive: no such archive"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
case "$archive" in
  *.zip) 7z x -bd -o"$work" "$archive" >/dev/null ;;
  *.tar.gz) tar -xzf "$archive" -C "$work" ;;
  *) fail "$archive: neither .tar.gz nor .zip" ;;
esac
entries=("$work"/*)
if [ ${#entries[@]} -ne 1 ] || [ ! -d "${entries[0]}" ]; then
  fail "$archive: holds no single top-level directory"
fi
top="${entries[0]}"
bin="$top/sosie$exe"
for f in "$bin" "$top/LICENSE" "$top/NOTICE" "$top/assets/chromium/icu/LICENSE"; do
  [ -f "$f" ] || fail "$archive: lacks ${f#"$top"/}"
done
[ -n "$(ls -A "$top/assets/fonts/licenses" 2>/dev/null)" ] || fail "$archive: lacks assets/fonts/licenses/"

hex() { od -An -tx1 -j "$2" -N "$3" "$1" | tr -d ' \n'; }
le() {
  local bytes out="" i
  bytes="$(hex "$1" "$2" "$3")"
  for ((i = ${#bytes} - 2; i >= 0; i -= 2)); do out+="${bytes:i:2}"; done
  echo "$out"
}
magic="$(hex "$bin" 0 4)"
case "$magic" in
  7f454c46) format=ELF; code="$(le "$bin" 18 2)" ;;
  cffaedfe) format=Mach-O; code="$(le "$bin" 4 4)" ;;
  4d5a*)
    pe=$((16#$(le "$bin" 60 4)))
    [ "$(hex "$bin" "$pe" 4)" = 50450000 ] || fail "$archive: MZ header without a PE signature"
    format=PE
    code="$(le "$bin" $((pe + 4)) 2)"
    ;;
  *) fail "$archive: binary starts with $magic, no ELF, Mach-O or PE header" ;;
esac
case "$format:$code" in
  ELF:003e | Mach-O:01000007 | PE:8664) machine=x86-64 ;;
  ELF:00b7 | Mach-O:0100000c | PE:aa64) machine=arm64 ;;
  *) fail "$archive: $format machine $code is neither x86-64 nor arm64" ;;
esac
[ "$format $machine" = "$want_format $want_machine" ] \
  || fail "$archive: binary is $format $machine, $target needs $want_format $want_machine"

if [ "$format" = ELF ]; then
  floor="$(sed -n 's/^glibc_floor=//p' "$repo_root/site/static/install")"
  [ -n "$floor" ] || fail "site/static/install sets no glibc_floor"
  needed="$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/^GLIBC_//' | sort -V | tail -1)"
  [ "$(printf '%s\n%s\n' "$needed" "$floor" | sort -V | tail -1)" = "$floor" ] \
    || fail "$archive: binary needs glibc $needed, the installer allows glibc $floor"
fi

printed="$("$bin" --version)"
[ "$printed" = "sosie $version" ] || fail "$archive: --version prints '$printed', want 'sosie $version'"

"$repo_root/tools/check-examples.sh" --check "$bin"
echo "verified $(basename "$archive"): $format $machine, sosie $version"
