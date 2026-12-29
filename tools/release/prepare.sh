#!/usr/bin/env bash
set -euo pipefail

[ $# -eq 1 ] || { echo "usage: [RELEASE_DATE=YYYY-MM-DD] tools/release/prepare.sh <version>" >&2; exit 2; }
export VERSION=$1

perl -pi -e 's/^version = ".*"$/version = "$ENV{VERSION}"/' Cargo.toml
perl -0pi -e 's/^(name = "sosie-[^"]*"\nversion = )".*"$/$1"$ENV{VERSION}"/mg' Cargo.lock
node "$(dirname "$0")/changelog.mjs" fold "$VERSION" ${RELEASE_DATE:+"--date=$RELEASE_DATE"}
