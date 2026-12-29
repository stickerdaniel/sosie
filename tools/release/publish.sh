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

tagged="$(tag_commit "$tag")"
[ "${tagged:-$commit}" = "$commit" ] || fail "tag $tag points at $tagged, not $commit; nothing changed"
view="$(release_view "$tag")"
[ "$(jq -r .isDraft <<< "$view")" != false ] || fail "release $tag is published; nothing changed"

notes="$(mktemp)"
trap 'rm -f "$notes"' EXIT
"$release_dir/notes.sh" "$version" > "$notes"
[ -n "$tagged" ] || gh api "repos/{owner}/{repo}/git/refs" -f "ref=refs/tags/$tag" -f "sha=$commit" --silent ||
  fail "GitHub refused tag $tag. If main has a newer workflow file, a maintainer runs git push origin $commit:refs/tags/$tag and reruns this job"
if [ -n "$view" ]; then
  while IFS= read -r asset; do
    [ -z "$asset" ] || gh release delete-asset "$tag" "$asset" --yes
  done < <(jq -r '.assets[].name' <<< "$view")
else
  gh release create "$tag" --draft --verify-tag --title "$tag" --notes-file "$notes"
fi

gh release upload "$tag" "${files[@]}"
gh release edit "$tag" --draft=false --latest --notes-file "$notes"
echo "published $tag at $commit"
