# Changelog

This file lists the changes in each release of the `sosie` CLI. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Each pull request adds its entry to [`changelog.d/`](changelog.d/README.md), and the version bump folds the entries into a new section.

## [0.4.0] - 2026-12-05

### Changed

- `sosie render` exits 3 when it wrote both images but simplified content: a fallback element, markup sosie has not reviewed, a block that github.com lays out right to left, an image or a resolver note that loses content. Stderr names each warning with its impact (`loss` or `info`) and its origin (`resolve` or `render`), and `--allow-fallback` keeps exit 0. `sosie explain` lists the same records ([#75](https://github.com/stickerdaniel/sosie/pull/75)).
- An image draws its alt text and warns `missing-media`, and the alt text selects the font pack ([#75](https://github.com/stickerdaniel/sosie/pull/75)).

## [0.3.0] - 2026-12-05

### Added

- `sosie render` draws GitHub tables as github.com does: a bold header row, cell borders, striped rows, the column alignment and inline code, links, emphasis and emoji in cells, at github.com's column widths ([#68](https://github.com/stickerdaniel/sosie/pull/68)).

### Changed

- `sosie render --help` and `sosie chart --help` name the receivers that need `--format png`: Slack image blocks, Outlook for Windows, LinkedIn and Facebook `og:image`, and Gmail ([#59](https://github.com/stickerdaniel/sosie/pull/59)).
- A code block, table or diff row wider than its box shows the part that github.com shows before a reader scrolls, and `sosie render` warns `overflow-clipped` for it. Code blocks and diff rows were already cut there without the warning ([#68](https://github.com/stickerdaniel/sosie/pull/68)).

### Fixed

- `sosie render` draws a GitHub alert (`[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` and `[!CAUTION]`) as github.com does: a 3 px left border in the alert color, a title row with the octicon of its kind, and the line breaks of its paragraphs. An alert was one flat paragraph before ([#63](https://github.com/stickerdaniel/sosie/pull/63)).
- `sosie render --help` names all four kinds that `resolved.json` takes: `markdown`, `comment`, `review-comment` and `review` ([#70](https://github.com/stickerdaniel/sosie/pull/70)).

## [0.2.0] - 2026-12-04

### Added

- `sosie resolve` takes a GitHub link in place of `spec.json`: a link to an issue or pull request comment resolves the posted HTML as a comment, and a link to an issue or pull request resolves its description as a Markdown body ([#27](https://github.com/stickerdaniel/sosie/pull/27)).
- A review comment link (`/pull/<n>#discussion_r<id>`) resolves at the pull request's head in at most 10 API calls ([#40](https://github.com/stickerdaniel/sosie/pull/40)).
- A whole review link (`/pull/<n>#pullrequestreview-<id>`) resolves at the pull request's head, with one thread per comment, in at most 30 API calls ([#44](https://github.com/stickerdaniel/sosie/pull/44)).
- A refused link fails with a code: `url-unsupported` for an unknown URL, `reply-unsupported` for a reply, `link-mismatch` for a comment outside the linked issue or pull request, and `review-outdated` for a comment that is no longer on the pull request's head ([#27](https://github.com/stickerdaniel/sosie/pull/27), [#40](https://github.com/stickerdaniel/sosie/pull/40), [#44](https://github.com/stickerdaniel/sosie/pull/44)).
- A link that hits GitHub's rate limit fails with `rate-limited` or `rate-limited-secondary` and names the seconds to wait ([#27](https://github.com/stickerdaniel/sosie/pull/27)).

### Fixed

- `sosie render` lays out text as Chromium 141 does at a form feed, at U+2028 and U+2029, next to control characters, and at a closing bracket before a line break ([#18](https://github.com/stickerdaniel/sosie/pull/18)).

## [0.1.0] - 2026-12-02

### Added

- `sosie render <resolved.json> <out-prefix>` draws a GitHub Markdown body or a whole comment, with author, relative time and badges, in light and dark and without a network connection ([#12](https://github.com/stickerdaniel/sosie/pull/12), [#13](https://github.com/stickerdaniel/sosie/pull/13)).
- `sosie render` draws review threads and whole reviews with suggested changes as the pull request page shows them ([#16](https://github.com/stickerdaniel/sosie/pull/16)).
- `sosie resolve <spec.json> <resolved.json>` renders a draft through GitHub's Markdown API into the input for `render`, and adds the diff rows and syntax classes of each review comment ([#13](https://github.com/stickerdaniel/sosie/pull/13), [#16](https://github.com/stickerdaniel/sosie/pull/16)).
- `sosie resolve` reads a token from `GH_TOKEN`, then `GITHUB_TOKEN`, and sends it to `api.github.com` only ([#13](https://github.com/stickerdaniel/sosie/pull/13)).
- `sosie explain <resolved.json>` prints the size per theme, the warnings, the count of clipped lines and the resolve cost as JSON, and draws nothing ([#13](https://github.com/stickerdaniel/sosie/pull/13)).
- `sosie chart <metrics.json> <out-prefix>` draws one bar per metric with `before → after` and the change in percent, in light and dark ([#7](https://github.com/stickerdaniel/sosie/pull/7), [#8](https://github.com/stickerdaniel/sosie/pull/8), [#9](https://github.com/stickerdaniel/sosie/pull/9)).
- `render` and `chart` write lossless WebP by default, and `--format png` writes PNG ([#8](https://github.com/stickerdaniel/sosie/pull/8)).
- `sosie render --format png --fast` trades size for speed: on one `ubuntu-latest` runner, a comment render took 7.58 ms against 11.39 ms by default, and its PNG held 210,027 against 112,744 bytes ([#15](https://github.com/stickerdaniel/sosie/pull/15)).
- Each release holds archives for linux-x64, linux-arm64, darwin-arm64, darwin-x64 and win32-x64, their hashes in `SHA256SUMS` and a build provenance attestation per archive ([#11](https://github.com/stickerdaniel/sosie/pull/11)).

### Performance

- `sosie render` compresses the pixel rows of a PNG in 256 KiB pieces on all cores: on three `ubuntu-latest` runners, the warm p50 of the benchmark comment with PNG is 6.01 to 11.39 ms, against 15.41 to 23.35 ms with the previous single-thread encoder ([#15](https://github.com/stickerdaniel/sosie/pull/15)).

[0.4.0]: https://github.com/stickerdaniel/sosie/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/stickerdaniel/sosie/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/stickerdaniel/sosie/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/stickerdaniel/sosie/releases/tag/v0.1.0
