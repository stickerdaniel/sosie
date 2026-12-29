#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=tools/release/lib.sh
. "$(dirname "$0")/lib.sh"

[ $# -eq 2 ] || { echo "usage: tools/release/wait-ci.sh <commit> <minutes>" >&2; exit 2; }
commit=$1 minutes=$2

for ((minute = 0; ; minute++)); do
  run="$(gh api "repos/{owner}/{repo}/actions/workflows/ci.yml/runs?head_sha=$commit&event=push&per_page=1" \
    --jq '.workflow_runs[0] // empty | "\(.status) \(.conclusion) \(.html_url)"')" || run="unknown, the request failed"
  echo "ci on $commit: ${run:-no run}"
  case "$run" in
    "completed success "*) exit ;;
    "completed "*) fail "ci on $commit is not green: $run" ;;
  esac
  [ "$minute" -lt "$minutes" ] || fail "ci on $commit is not green after $minutes minutes: ${run:-no run}"
  sleep 60
done
