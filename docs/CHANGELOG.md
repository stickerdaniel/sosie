# Changelog

This file lists the changes in each release of the `sosie` CLI. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Each pull request adds its entry to [`changelog.d/`](../changelog.d/README.md), and the version bump folds the entries into a new section.

## [0.4.0] - 2026-12-05

### Changed

- `sosie render` exits 3 when its images lose content, and `--allow-fallback` keeps exit 0. ([#75](https://github.com/stickerdaniel/sosie/pull/75) by @stickerdaniel)
- Stderr names each warning's impact (`loss`, `info`) and origin (`resolve`, `render`). ([#75](https://github.com/stickerdaniel/sosie/pull/75) by @stickerdaniel)
- `sosie explain` lists the same warnings as stderr. ([#75](https://github.com/stickerdaniel/sosie/pull/75) by @stickerdaniel)
- `sosie render` draws an image as its alt text and warns `missing-media`. ([#75](https://github.com/stickerdaniel/sosie/pull/75) by @stickerdaniel)

## [0.3.0] - 2026-12-05

### Added

- `sosie render` draws GitHub tables as github.com does, at its column widths. ([#68](https://github.com/stickerdaniel/sosie/pull/68) by @stickerdaniel)

### Changed

- `sosie render --help` and `sosie chart --help` name the apps that need `--format png`. ([#59](https://github.com/stickerdaniel/sosie/pull/59) by @stickerdaniel)
- A table wider than its box shows the part that github.com shows before a reader scrolls. ([#68](https://github.com/stickerdaniel/sosie/pull/68) by @stickerdaniel)
- `sosie render` warns `overflow-clipped` for a clipped code block, table or diff row. ([#68](https://github.com/stickerdaniel/sosie/pull/68) by @stickerdaniel)

### Fixed

- `sosie render` draws a GitHub alert with its border, octicon title and line breaks. ([#63](https://github.com/stickerdaniel/sosie/pull/63) by @stickerdaniel)
- `sosie render --help` names all four kinds that `resolved.json` takes. ([#70](https://github.com/stickerdaniel/sosie/pull/70) by @stickerdaniel)

## [0.2.0] - 2026-12-04

### Added

- `sosie resolve` takes a link to an issue, pull request or comment in place of `spec.json`. ([#27](https://github.com/stickerdaniel/sosie/pull/27) by @stickerdaniel)
- A review comment (`#discussion_r<id>`) resolves at the PR head in at most 10 API calls. ([#40](https://github.com/stickerdaniel/sosie/pull/40) by @stickerdaniel)
- A review (`#pullrequestreview-<id>`) resolves at the PR head in at most 30 API calls. ([#44](https://github.com/stickerdaniel/sosie/pull/44) by @stickerdaniel)
- A refused link fails with a code, such as `url-unsupported` or `review-outdated`. ([#27](https://github.com/stickerdaniel/sosie/pull/27), [#40](https://github.com/stickerdaniel/sosie/pull/40), [#44](https://github.com/stickerdaniel/sosie/pull/44) by @stickerdaniel)
- Rate limits fail with `rate-limited` or `rate-limited-secondary` and the seconds to wait. ([#27](https://github.com/stickerdaniel/sosie/pull/27) by @stickerdaniel)

### Fixed

- `sosie render` lays out form feeds, U+2028, U+2029 and closing brackets like Chromium 141. ([#18](https://github.com/stickerdaniel/sosie/pull/18) by @stickerdaniel)

## [0.1.0] - 2026-12-02

### Added

- `sosie render` draws a Markdown body or a whole comment in light and dark, offline. ([#12](https://github.com/stickerdaniel/sosie/pull/12), [#13](https://github.com/stickerdaniel/sosie/pull/13) by @stickerdaniel)
- `sosie render` draws review threads and whole reviews with suggested changes. ([#16](https://github.com/stickerdaniel/sosie/pull/16) by @stickerdaniel)
- `sosie resolve` turns a draft into the input for `render` through GitHub's Markdown API. ([#13](https://github.com/stickerdaniel/sosie/pull/13) by @stickerdaniel)
- `sosie resolve` adds the diff rows and syntax classes of each review comment. ([#16](https://github.com/stickerdaniel/sosie/pull/16) by @stickerdaniel)
- `sosie resolve` sends `GH_TOKEN`, else `GITHUB_TOKEN`, to `api.github.com` only. ([#13](https://github.com/stickerdaniel/sosie/pull/13) by @stickerdaniel)
- `sosie explain` prints size, warnings, clipped line count and resolve cost as JSON. ([#13](https://github.com/stickerdaniel/sosie/pull/13) by @stickerdaniel)
- `sosie chart` draws one bar per metric with `before → after` and the change in percent. ([#7](https://github.com/stickerdaniel/sosie/pull/7), [#8](https://github.com/stickerdaniel/sosie/pull/8), [#9](https://github.com/stickerdaniel/sosie/pull/9) by @stickerdaniel)
- `render` and `chart` write lossless WebP by default, and `--format png` writes PNG. ([#8](https://github.com/stickerdaniel/sosie/pull/8) by @stickerdaniel)
- `sosie render --format png --fast` trades PNG size for render speed. ([#15](https://github.com/stickerdaniel/sosie/pull/15) by @stickerdaniel)
- `--fast` renders the benchmark comment in 7.58 against 11.39 ms, at 210 against 113 KB. ([#15](https://github.com/stickerdaniel/sosie/pull/15) by @stickerdaniel)
- Each release holds five archives, `SHA256SUMS` and a provenance attestation per archive. ([#11](https://github.com/stickerdaniel/sosie/pull/11) by @stickerdaniel)

### Performance

- PNG rows compress on all cores: a render p50 of 6 to 11 ms, against 15 to 23 ms before. ([#15](https://github.com/stickerdaniel/sosie/pull/15) by @stickerdaniel)

[0.4.0]: https://github.com/stickerdaniel/sosie/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/stickerdaniel/sosie/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/stickerdaniel/sosie/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/stickerdaniel/sosie/releases/tag/v0.1.0
