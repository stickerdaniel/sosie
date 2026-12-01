# shellcheck shell=bash
# shellcheck disable=SC2034
release_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$release_dir/../.." && pwd)"

fail() {
  echo "$(basename "$0"): $*" >&2
  exit 1
}

target_field() {
  jq -er --arg t "$1" --arg f "$2" '.[] | select(.target == $t) | .[$f]' "$release_dir/targets.json" \
    || fail "unknown target $1"
}

archive_name() {
  echo "sosie-$1-$2.$(target_field "$2" archive)"
}

archive_names() {
  jq -r '.[].target' "$release_dir/targets.json" | while IFS= read -r t; do archive_name "$1" "$t"; done
}

sha256_file() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}
