#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=tools/release/lib.sh
. "$(dirname "$0")/lib.sh"

[ $# -eq 2 ] || { echo "usage: tools/release/selftest.sh <linux-x64 archive> <version>" >&2; exit 2; }
genuine="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
version=$2
target=linux-x64
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

pass() {
  local label=$1; shift
  if "$@" > "$work/out.log" 2>&1; then echo "ok   $label"; else echo "FAIL $label: expected success"; cat "$work/out.log"; failures=$((failures + 1)); fi
}
refuse() {
  local label=$1; shift
  if "$@" > "$work/out.log" 2>&1; then echo "FAIL $label: expected a non-zero status"; cat "$work/out.log"; failures=$((failures + 1)); else echo "ok   $label: $(tail -1 "$work/out.log")"; fi
}

verify="$release_dir/verify.sh"
pass "genuine archive" "$verify" "$genuine" "$version" "$target"
refuse "wrong version" "$verify" "$genuine" "9.9.9" "$target"
refuse "wrong target" "$verify" "$genuine" "$version" darwin-arm64

tree="$work/tree"
mkdir -p "$tree/tools"
cp -R "$repo_root/tools/release" "$tree/tools/release"
cp "$repo_root/tools/check-examples.sh" "$tree/tools/"
cp -R "$repo_root/examples" "$tree/examples"
first="$(jq -r 'keys[0]' "$tree/examples/expected.json")"
jq --arg k "$first" '.[$k] = ("0" * 64)' "$repo_root/examples/expected.json" > "$tree/examples/expected.json"
refuse "changed expected.json hash" "$tree/tools/release/verify.sh" "$genuine" "$version" "$target"

mkdir "$work/unpack"
tar -xzf "$genuine" -C "$work/unpack"
top="$(ls "$work/unpack")"
rm "$work/unpack/$top/NOTICE"
tar -czf "$work/no-notice.tar.gz" -C "$work/unpack" "$top"
refuse "archive without NOTICE" "$verify" "$work/no-notice.tar.gz" "$version" "$target"

set_dir() {
  rm -rf "$work/set"
  mkdir "$work/set"
  while IFS= read -r name; do cp "$genuine" "$work/set/$name"; done < <(archive_names "$version")
  "$release_dir/manifest.sh" write "$work/set" "$version"
}
manifest() { "$release_dir/manifest.sh" check "$work/set" "$version"; }
set_dir
pass "genuine SHA256SUMS" manifest
awk 'NR == 1 { $1 = sprintf("%064d", 0) } { print $1 "  " $2 }' "$work/set/SHA256SUMS" > "$work/sums" && mv "$work/sums" "$work/set/SHA256SUMS"
refuse "SHA256SUMS with one changed digest" manifest
set_dir
sed -i.bak '$d' "$work/set/SHA256SUMS" && rm "$work/set/SHA256SUMS.bak"
refuse "SHA256SUMS without one archive" manifest
set_dir
first_line="$(head -1 "$work/set/SHA256SUMS")"
echo "$first_line" >> "$work/set/SHA256SUMS"
refuse "SHA256SUMS with one archive twice" manifest
set_dir
cp "$genuine" "$work/set/sosie-$version-win32-arm64.zip"
echo "$(sha256_file "$genuine")  sosie-$version-win32-arm64.zip" >> "$work/set/SHA256SUMS"
refuse "SHA256SUMS with one extra archive" manifest

set_dir
commit=0123456789abcdef0123456789abcdef01234567
mkdir "$work/stub"
cat > "$work/stub/gh" <<'STUB'
#!/usr/bin/env bash
echo "gh $*" >> "$STUB_LOG"
case "$1 $2" in
  "release view")
    case "$STUB_STATE" in
      none) echo "release not found" >&2; exit 1 ;;
      draft-same) echo '{"isDraft":true,"targetCommitish":"'"$STUB_COMMIT"'","assets":[{"name":"SHA256SUMS"}]}' ;;
      draft-other) echo '{"isDraft":true,"targetCommitish":"fedcba9876543210fedcba9876543210fedcba98","assets":[]}' ;;
      published) echo '{"isDraft":false,"targetCommitish":"'"$STUB_COMMIT"'","assets":[]}' ;;
      error) echo "HTTP 502" >&2; exit 1 ;;
    esac ;;
  "release upload") [ -z "${STUB_FAIL_UPLOAD:-}" ] || { echo "upload failed" >&2; exit 1; } ;;
esac
STUB
chmod +x "$work/stub/gh"

publish_case() {
  local label=$1 state=$2 want_status=$3 want_calls=$4 fail_upload=${5:-}
  : > "$work/calls.log"
  local status=0
  PATH="$work/stub:$PATH" STUB_LOG="$work/calls.log" STUB_STATE="$state" STUB_COMMIT="$commit" STUB_FAIL_UPLOAD="$fail_upload" \
    "$release_dir/publish.sh" "$version" "$work/set" "$commit" > "$work/out.log" 2>&1 || status=$?
  local calls
  calls="$(cut -d' ' -f2-4 "$work/calls.log" | tr '\n' ';')"
  if { [ "$want_status" = 0 ] && [ "$status" = 0 ]; } || { [ "$want_status" = fail ] && [ "$status" != 0 ]; }; then
    if [ "$calls" = "$want_calls" ]; then echo "ok   publish: $label"; return; fi
  fi
  echo "FAIL publish: $label: status $status, calls $calls; want $want_status, $want_calls"
  cat "$work/out.log"
  failures=$((failures + 1))
}
tag="v$version"
publish_case "no release" none 0 "release view $tag;release create $tag;release upload $tag;release edit $tag;"
publish_case "draft at the same commit" draft-same 0 "release view $tag;release delete-asset $tag;release upload $tag;release edit $tag;"
publish_case "draft at another commit" draft-other fail "release view $tag;"
publish_case "published release" published fail "release view $tag;"
publish_case "unknown gh error" error fail "release view $tag;"
publish_case "failing upload" none fail "release view $tag;release create $tag;release upload $tag;" 1

[ "$failures" -eq 0 ] || fail "$failures selftest cases failed"
echo "selftest ok"
