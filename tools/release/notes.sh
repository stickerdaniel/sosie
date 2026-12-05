#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=tools/release/lib.sh
. "$(dirname "$0")/lib.sh"

[ $# -ge 1 ] && [ $# -le 2 ] || { echo "usage: tools/release/notes.sh <version> [docs/CHANGELOG.md]" >&2; exit 2; }
version=$1
changelog=${2:-$repo_root/docs/CHANGELOG.md}
[ -f "$changelog" ] || fail "$changelog: missing"

status=0
body="$(awk -v heading="## [$version]" '
  /^## / {
    inside = index($0, heading) == 1
    if (inside && substr($0, length(heading) + 1) !~ /^ - [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) exit code = 3
    if (inside && found++) exit code = 4
    next
  }
  /^\[[^]]*\]: / { inside = 0 }
  inside { line[++n] = $0; if (NF) { if (!first) first = n; last = n } }
  END {
    if (code) exit code
    if (!found) exit 5
    for (i = first; first && i <= last; i++) print line[i]
  }
' "$changelog")" || status=$?

case "$status" in
  0) ;;
  3) fail "$changelog: the heading of $version lacks the form ## [$version] - YYYY-MM-DD" ;;
  4) fail "$changelog: more than one section ## [$version]" ;;
  5) fail "$changelog: no section ## [$version]; run node tools/release/changelog.mjs fold $version in the bump" ;;
  *) fail "awk failed with status $status" ;;
esac
grep -Eq '^[-*][[:space:]]+[^[:space:]]' <<< "$body" || fail "$changelog: the section ## [$version] lists no entry"
awk '
  /^### / { head[++groups] = $0; next }
  { if (groups) row[groups, ++rows[groups]] = $0; else print }
  END {
    for (g = 1; g <= groups; g++) if (head[g] == "### Fixed") fixed = g
    fold = groups > 1 ? fixed : 0
    for (g = 1; g <= groups; g++) {
      if (g != fold) {
        print head[g]
        for (i = 1; i <= rows[g]; i++) print row[g, i]
        continue
      }
      first = 1; last = rows[g]; count = 0
      while (first <= last && row[g, first] == "") first++
      while (last >= first && row[g, last] == "") last--
      for (i = first; i <= last; i++) if (row[g, i] ~ /^[-*][ \t]+[^ \t]/) count++
      print "<details>"
      print "<summary><b>Fixed (" count ")</b></summary>"
      print ""
      for (i = first; i <= last; i++) print row[g, i]
      print ""
      print "</details>"
      if (g < groups) print ""
    }
  }
' <<< "$body"
