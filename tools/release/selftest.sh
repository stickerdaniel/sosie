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
refuse "wrong target format" "$verify" "$genuine" "$version" darwin-arm64
refuse "wrong target machine" "$verify" "$genuine" "$version" linux-arm64

tree="$work/tree"
mkdir -p "$tree/tools"
cp -R "$repo_root/tools/release" "$tree/tools/release"
cp "$repo_root/tools/check-examples.sh" "$tree/tools/"
cp -R "$repo_root/examples" "$tree/examples"
mkdir -p "$tree/site/static"
sed 's/^glibc_floor=.*/glibc_floor=2.17/' "$repo_root/site/static/install" > "$tree/site/static/install"
refuse "glibc above the installer floor" "$tree/tools/release/verify.sh" "$genuine" "$version" "$target"
cp "$repo_root/site/static/install" "$tree/site/static/install"
first="$(jq -r 'keys[0]' "$tree/examples/expected.json")"
jq --arg k "$first" '.[$k] = ("0" * 64)' "$repo_root/examples/expected.json" > "$tree/examples/expected.json"
refuse "changed expected.json hash" "$tree/tools/release/verify.sh" "$genuine" "$version" "$target"

mkdir "$work/unpack"
tar -xzf "$genuine" -C "$work/unpack"
top="$(ls "$work/unpack")"
rm "$work/unpack/$top/NOTICE"
tar -czf "$work/no-notice.tar.gz" -C "$work/unpack" "$top"
refuse "archive without NOTICE" "$verify" "$work/no-notice.tar.gz" "$version" "$target"
mkdir "$work/no-icu"
tar -xzf "$genuine" -C "$work/no-icu"
rm "$work/no-icu/$top/assets/chromium/icu/LICENSE"
tar -czf "$work/no-icu.tar.gz" -C "$work/no-icu" "$top"
refuse "archive without the ICU licence" "$verify" "$work/no-icu.tar.gz" "$version" "$target"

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
printf '%s' "$(cat "$work/set/SHA256SUMS")" > "$work/sums" && mv "$work/sums" "$work/set/SHA256SUMS"
last="$(archive_names "$version" | tail -1)"
echo x >> "$work/set/$last"
refuse "SHA256SUMS without a final newline and a changed last archive" manifest

set_dir
commit=0123456789abcdef0123456789abcdef01234567
mkdir "$work/stub"
cat > "$work/stub/gh" <<'STUB'
#!/usr/bin/env bash
line="gh"
previous=
for arg in "$@"; do
  case "$arg" in "$STUB_DIR"/*) arg="${arg##*/}" ;; esac
  if [ "$previous" = --notes-file ]; then cp "$arg" "$STUB_NOTES"; arg=NOTES; fi
  line+=" $arg"
  previous=$arg
done
echo "$line" >> "$STUB_LOG"
case "$1 $2" in
  "api repos/{owner}/{repo}/commits/"*)
    [ "$STUB_TAGGED" != none ] || { echo "gh: No commit found for SHA: ${2##*/} (HTTP 422)" >&2; exit 1; }
    echo "$STUB_TAGGED" ;;
  "release view")
    case "$STUB_STATE" in
      none) echo "release not found" >&2; exit 1 ;;
      draft) echo '{"isDraft":true,"assets":[{"name":"SHA256SUMS"},{"name":"sosie-x.tar.gz"}]}' ;;
      published) echo '{"isDraft":false,"assets":[]}' ;;
      error) echo "HTTP 502" >&2; exit 1 ;;
    esac ;;
  "api repos/{owner}/{repo}/git/refs") [ "${STUB_FAIL:-}" != tag ] || { echo "gh: Resource not accessible by integration (HTTP 403)" >&2; exit 1; } ;;
  "release upload") [ "${STUB_FAIL:-}" != upload ] || { echo "upload failed" >&2; exit 1; } ;;
esac
STUB
chmod +x "$work/stub/gh"

tag="v$version"
lookup="gh api repos/{owner}/{repo}/commits/$tag --jq .sha"
view="gh release view $tag --json isDraft,assets"
tag_create="gh api repos/{owner}/{repo}/git/refs -f ref=refs/tags/$tag -f sha=$commit --silent"
create="gh release create $tag --draft --verify-tag --title $tag --notes-file NOTES"
upload="gh release upload $tag SHA256SUMS $(archive_names "$version" | tr '\n' ' ' | sed 's/ $//')"
edit="gh release edit $tag --draft=false --latest --notes-file NOTES"
deletes="gh release delete-asset $tag SHA256SUMS --yes
gh release delete-asset $tag sosie-x.tar.gz --yes"

notes_match() {
  case "$1" in
    *"--notes-file NOTES"*) [ -f "$work/notes.md" ] && [ "$(cat "$work/notes.md")" = "$("$release_dir/notes.sh" "$version")" ] ;;
    *) [ ! -e "$work/notes.md" ] ;;
  esac
}
publish_case() {
  local label=$1 state=$2 tagged=$3 want_status=$4 want_calls=$5 failing=${6:-}
  : > "$work/calls.log"
  rm -f "$work/notes.md"
  local status=0
  PATH="$work/stub:$PATH" STUB_LOG="$work/calls.log" STUB_NOTES="$work/notes.md" STUB_DIR="$work/set" STUB_STATE="$state" STUB_TAGGED="$tagged" STUB_FAIL="$failing" \
    "$release_dir/publish.sh" "$version" "$work/set" "$commit" > "$work/out.log" 2>&1 || status=$?
  local calls
  calls="$(cat "$work/calls.log")"
  if { [ "$want_status" = 0 ] && [ "$status" = 0 ]; } || { [ "$want_status" = fail ] && [ "$status" != 0 ]; }; then
    if [ "$calls" = "$want_calls" ] && notes_match "$want_calls"; then echo "ok   publish: $label"; return; fi
  fi
  echo "FAIL publish: $label: status $status; calls:"
  echo "$calls"
  echo "want $want_status, calls:"
  echo "$want_calls"
  cat "$work/out.log"
  failures=$((failures + 1))
}
other=fedcba9876543210fedcba9876543210fedcba98
publish_case "no tag and no release" none none 0 "$lookup
$view
$tag_create
$create
$upload
$edit"
publish_case "tag at the same commit without a release" none "$commit" 0 "$lookup
$view
$create
$upload
$edit"
publish_case "draft at the same commit" draft "$commit" 0 "$lookup
$view
$deletes
$upload
$edit"
publish_case "tag at another commit" draft "$other" fail "$lookup"
publish_case "published release" published "$commit" fail "$lookup
$view"
publish_case "unknown gh error" error "$commit" fail "$lookup
$view"
publish_case "failing upload" none "$commit" fail "$lookup
$view
$create
$upload" upload
publish_case "refused tag" none none fail "$lookup
$view
$tag_create" tag
grep -q "git push origin $commit:refs/tags/$tag" "$work/out.log" || { echo "FAIL publish: the refused tag names no repair"; failures=$((failures + 1)); }

[ "$failures" -eq 0 ] || fail "$failures selftest cases failed"
echo "selftest ok"
