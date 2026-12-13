#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "usage: tools/check-examples.sh [--check | --write] <sosie binary>" >&2
  echo "       tools/check-examples.sh --library" >&2
  exit 2
}

mode=--check
case "${1:-}" in
  --check | --write | --library) mode=$1; shift ;;
esac

root="$(cd "$(dirname "$0")/.." && pwd)"
expected="$root/examples/expected.json"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin"

if [ "$mode" = --library ]; then
  [ $# -eq 0 ] || usage
  cargo build --release --locked --manifest-path "$root/Cargo.toml" -p sosie-core --example chart --example comment --example review
  examples="$root/target/release/examples"
  mkdir "$work/keycap"
  for mark in 20E3 0378; do
    jq --arg mark "$mark" '.threads = [] | .body.html = "<p>0<em>&#x\($mark);</em></p>"' \
      "$root/examples/review/resolved.json" > "$work/keycap/$mark.json"
    "$examples/review" "$work/keycap/$mark.json" "$work/keycap/$mark" --format png >/dev/null
  done
  for theme in light dark; do
    status=0
    cmp -s "$work/keycap/20E3-$theme.png" "$work/keycap/0378-$theme.png" || status=$?
    if [ "$status" -ne 1 ]; then
      echo "review: expected distinct $theme PNGs for the keycap mark and the missing glyph" >&2
      exit 1
    fi
  done
  cat > "$work/bin/sosie" <<EOF
#!/usr/bin/env bash
set -euo pipefail
command=\$1
shift
case "\$command" in
  chart) exec "$examples/chart" "\$@" ;;
  render)
    case "\$(jq -r .kind "\$1")" in
      review) exec "$examples/review" "\$@" ;;
      *) exec "$examples/comment" "\$@" ;;
    esac ;;
  *) echo "sosie \$command: no library example" >&2; exit 2 ;;
esac
EOF
  chmod +x "$work/bin/sosie"
else
  [ $# -eq 1 ] || usage
  [ -f "$1" ] || { echo "$1: no such binary" >&2; exit 1; }
  bin="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
  case "$bin" in
    *.exe) cp "$bin" "$work/bin/sosie.exe" ;;
    *) cp "$bin" "$work/bin/sosie" ;;
  esac
fi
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
  for shown in "$root"/docs/readme/*; do
    [ -e "$shown" ] || continue
    cp "$(basename "$shown")" "$shown"
  done
  printf '%s\n' "$actual" > "$expected"
  echo "wrote $expected and $root/docs/readme"
  exit 0
fi

if ! diff <(jq -S . "$expected") <(printf '%s\n' "$actual" | jq -S .) >&2; then
  echo "examples: outputs differ from examples/expected.json" >&2
  exit 1
fi
echo "examples ok: $(printf '%s' "$actual" | jq 'length') files match examples/expected.json"
