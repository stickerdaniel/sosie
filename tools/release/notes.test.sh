#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=tools/release/lib.sh
. "$(dirname "$0")/lib.sh"

notes="$release_dir/notes.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

expect() {
  local label=$1 want=$2; shift 2
  local got
  if got="$("$@" 2> "$work/err")"; then
    [ "$got" = "$want" ] && { echo "ok   $label"; return; }
    echo "FAIL $label: output differs"; diff <(echo "$want") <(echo "$got") || true
  else
    echo "FAIL $label: expected success"; cat "$work/err"
  fi
  failures=$((failures + 1))
}
refuse() {
  local label=$1; shift
  if "$@" > "$work/out" 2> "$work/err"; then
    echo "FAIL $label: expected a non-zero status"; cat "$work/out"; failures=$((failures + 1))
  else
    echo "ok   $label: $(tail -1 "$work/err")"
  fi
}
changelog() { cat > "$work/$1"; echo "$work/$1"; }

released="$(changelog released.md <<'EOF'
# Changelog

## [Unreleased]

- `sosie draw` draws.

## [0.2.0] - 2026-12-04

### Added

- `sosie resolve` takes a link.


### Fixed

- `sosie render` lays out a form feed.

## [0.1.0] - 2026-12-02

### Added

- `sosie render` draws a comment.

[Unreleased]: https://github.com/stickerdaniel/sosie/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/stickerdaniel/sosie/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/stickerdaniel/sosie/releases/tag/v0.1.0
EOF
)"
expect "a middle section" "### Added

- \`sosie resolve\` takes a link.


<details>
<summary><b>Fixed (1)</b></summary>

- \`sosie render\` lays out a form feed.

</details>" "$notes" 0.2.0 "$released"
expect "the last section stops at the link definitions" "### Added

- \`sosie render\` draws a comment." "$notes" 0.1.0 "$released"
refuse "a version only in Unreleased" "$notes" 0.3.0 "$released"
refuse "a prefix of a version" "$notes" 0.2 "$released"
refuse "a missing file" "$notes" 0.2.0 "$work/none.md"

refuse "an empty section" "$notes" 0.2.0 "$(changelog empty.md <<'EOF'
## [Unreleased]

## [0.2.0] - 2026-12-04

## [0.1.0] - 2026-12-02

- `sosie render` draws a comment.
EOF
)"
refuse "a section with headings and no entry" "$notes" 0.2.0 "$(changelog headings.md <<'EOF'
## [0.2.0] - 2026-12-04

### Added

### Fixed

[0.2.0]: https://github.com/stickerdaniel/sosie/compare/v0.1.0...v0.2.0
EOF
)"
refuse "a section with a blank entry" "$notes" 0.2.0 "$(printf '## [0.2.0] - 2026-12-04\n\n### Added\n\n- \t\n' | changelog blank.md)"
refuse "a heading without a date" "$notes" 0.2.0 "$(changelog undated.md <<'EOF'
## [0.2.0]

- `sosie resolve` takes a link.
EOF
)"
refuse "two sections of one version" "$notes" 0.2.0 "$(changelog twice.md <<'EOF'
## [0.2.0] - 2026-12-04

- `sosie resolve` takes a link.

## [0.2.0] - 2026-12-05

- `sosie render` lays out a form feed.
EOF
)"

expect "a lone Fixed group stays a heading" "### Fixed

- \`sosie render\` lays out a form feed." "$notes" 0.2.0 "$(changelog fixed-only.md <<'EOF'
## [0.2.0] - 2026-12-04

### Fixed

- `sosie render` lays out a form feed.
EOF
)"
expect "a Fixed group beside others folds with its count" "### Added

- \`sosie resolve\` takes a link.

<details>
<summary><b>Fixed (2)</b></summary>

- \`sosie render\` lays out a form feed.
- \`sosie render\` keeps a quote
  across a line break.

</details>

### Performance

- \`sosie render\` packs PNG rows on all cores." "$notes" 0.2.0 "$(changelog folded.md <<'EOF'
## [0.2.0] - 2026-12-04

### Added

- `sosie resolve` takes a link.

### Fixed

- `sosie render` lays out a form feed.
- `sosie render` keeps a quote
  across a line break.

### Performance

- `sosie render` packs PNG rows on all cores.
EOF
)"

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$repo_root/Cargo.toml")"
if "$notes" "$version" > "$work/out" 2> "$work/err"; then
  echo "ok   CHANGELOG.md holds $version"
else
  echo "FAIL CHANGELOG.md holds $version: $(cat "$work/err")"; failures=$((failures + 1))
fi

[ "$failures" -eq 0 ] || fail "$failures notes cases failed"
echo "notes ok"
