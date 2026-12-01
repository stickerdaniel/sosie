#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "usage: tools/check-examples.sh [--check | --write] <sosie binary>" >&2
  exit 2
}

mode=--check
case "${1:-}" in
  --check | --write) mode=$1; shift ;;
esac
[ $# -eq 1 ] || usage

root="$(cd "$(dirname "$0")/.." && pwd)"
expected="$root/examples/expected.json"
[ -f "$1" ] || { echo "$1: no such binary" >&2; exit 1; }
bin="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin"
case "$bin" in
  *.exe) cp "$bin" "$work/bin/sosie.exe" ;;
  *) cp "$bin" "$work/bin/sosie" ;;
esac
cp -R "$root/examples" "$work/examples"

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

cd "$work"
PATH="$work/bin:$PATH" bash -euo pipefail examples/commands.sh >/dev/null
actual="$(
  find . -maxdepth 1 -type f | sed 's|^\./||' | LC_ALL=C sort | while IFS= read -r f; do
    jq -n --arg k "$f" --arg v "$(sha256 "$f")" '{($k): $v}'
  done | jq -s 'add // {}'
)"

if [ "$mode" = --write ]; then
  printf '%s\n' "$actual" > "$expected"
  echo "wrote $expected"
  exit 0
fi

if ! diff <(jq -S . "$expected") <(printf '%s\n' "$actual" | jq -S .) >&2; then
  echo "examples: outputs differ from examples/expected.json" >&2
  exit 1
fi
echo "examples ok: $(printf '%s' "$actual" | jq 'length') files match examples/expected.json"
