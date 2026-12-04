#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=tools/release/lib.sh
. "$(dirname "$0")/lib.sh"

[ $# -eq 3 ] || { echo "usage: tools/release/publish.sh <version> <dir> <commit>" >&2; exit 2; }
version=$1 dir=$2 commit=$3
tag="v$version"

"$release_dir/manifest.sh" check "$dir" "$version"
files=("$dir/SHA256SUMS")
while IFS= read -r name; do files+=("$dir/$name"); done < <(archive_names "$version")

tagged="$(gh api "repos/{owner}/{repo}/commits/$tag" --jq .sha)"
[ "$tagged" = "$commit" ] || fail "tag $tag points at $tagged, not $commit; nothing changed"

err="$(mktemp)" notes="$(mktemp)"
trap 'rm -f "$err" "$notes"' EXIT
"$release_dir/notes.sh" "$version" > "$notes"
if view="$(gh release view "$tag" --json isDraft,assets 2> "$err")"; then
  [ "$(jq -r .isDraft <<< "$view")" = true ] || fail "release $tag is published; nothing changed"
  while IFS= read -r asset; do
    [ -z "$asset" ] || gh release delete-asset "$tag" "$asset" --yes
  done < <(jq -r '.assets[].name' <<< "$view")
elif grep -q 'release not found' "$err"; then
  gh release create "$tag" --draft --verify-tag --title "$tag" --notes-file "$notes"
else
  cat "$err" >&2
  fail "gh release view $tag failed"
fi

gh release upload "$tag" "${files[@]}"
gh release edit "$tag" --draft=false --latest --notes-file "$notes"
echo "published $tag at $commit"
