# sosie

[![ci](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml?query=branch%3Amain)
[![release](https://img.shields.io/github/v/release/stickerdaniel/sosie?sort=semver)](https://github.com/stickerdaniel/sosie/releases/latest)
[![license Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

sosie draws GitHub issue and pull request comments, review threads with suggested changes and whole reviews as images, without a browser. Each image shows the comment as github.com draws it, in light and dark, as lossless WebP or PNG. An agent can check its comment as an image before it posts it.

`sosie resolve` turns Markdown into GitHub's HTML through GitHub's API, or reads the posted HTML of a GitHub comment link. `sosie render` draws that HTML offline, with the fonts built into the binary.

<table>
<tr><th width="50%">github.com</th><th width="50%">sosie</th></tr>
<tr>
<td><a href="docs/gallery/m36-python-390-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/gallery/m36-python-390-dark-chromium.png"><img src="docs/gallery/m36-python-390-light-chromium.png" width="358" alt="An issue comment with a Python block, captured from github.com in Chromium"></picture></a></td>
<td><a href="docs/gallery/m36-python-390-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/gallery/m36-python-390-dark-sosie.png"><img src="docs/gallery/m36-python-390-light-sosie.png" width="358" alt="An issue comment with a Python block, drawn by sosie"></picture></a></td>
</tr>
</table>

The same issue comment at 390 px, the phone width: captured from github.com in Chromium 141 on the left, drawn by sosie from the comment's HTML on the right. Chromium also draws the menu and the copy button; the tests mask both, and sosie leaves them out. The [gallery](docs/GALLERY.md) shows more comments and charts.

## Install

The [v0.1.0 release](https://github.com/stickerdaniel/sosie/releases/tag/v0.1.0) holds one archive per platform with the `sosie` binary and its licence files. On an Apple silicon Mac:

```sh
curl -fsSLO https://github.com/stickerdaniel/sosie/releases/download/v0.1.0/sosie-0.1.0-darwin-arm64.tar.gz
tar -xzf sosie-0.1.0-darwin-arm64.tar.gz
sudo mkdir -p /usr/local/bin
sudo mv sosie-0.1.0-darwin-arm64/sosie /usr/local/bin/
sosie --version
```

| Platform | Archive |
| --- | --- |
| macOS, Apple silicon | `sosie-0.1.0-darwin-arm64.tar.gz` |
| macOS, Intel | `sosie-0.1.0-darwin-x64.tar.gz` |
| Linux x86-64, glibc 2.35 or newer | `sosie-0.1.0-linux-x64.tar.gz` |
| Linux arm64, glibc 2.35 or newer | `sosie-0.1.0-linux-arm64.tar.gz` |
| Windows x86-64 | `sosie-0.1.0-win32-x64.zip` |

`SHA256SUMS` in the release lists each archive's digest. GitHub attests each archive's build. This command checks that `release.yml` built the archive from the `v0.1.0` tag:

```sh
gh attestation verify sosie-0.1.0-darwin-arm64.tar.gz --repo stickerdaniel/sosie \
  --signer-workflow stickerdaniel/sosie/.github/workflows/release.yml --source-ref refs/tags/v0.1.0
```

To build from source with Rust and Cargo:

```sh
cargo install --git https://github.com/stickerdaniel/sosie --tag v0.1.0 --locked sosie-cli
```

## Usage

The commands below read the example files of this repository, so run them in a clone. The example comment holds typed emoji and a Chinese, an Arabic and a Hebrew word. Draw it in light and dark:

```sh
sosie render examples/comment/resolved.json comment
sosie render examples/comment/resolved.json comment --format png
```

The first command writes `comment-light.webp` and `comment-dark.webp` and prints both paths. The second command writes both images as PNG.

The example review holds three suggested changes to one file: on one line, on two lines, and on three lines across a deleted line. Draw it:

```sh
sosie render examples/review/resolved.json review
sosie render examples/review/resolved.json review --format png
```

[`examples/comment/resolved.json`](examples/comment/resolved.json) came from [`examples/comment/spec.json`](examples/comment/spec.json): `sosie resolve <spec.json> <resolved.json>` sends the spec's Markdown to GitHub's Markdown API and writes the HTML, the author with avatar and badges, and the times into the resolved file. It creates nothing on GitHub.

`sosie resolve <link> <resolved.json>` reads a posted comment or description from its GitHub link and writes the HTML GitHub stored for it, with the origin `posted`:

```sh
sosie resolve "https://github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-7323763965" comment.json
```

| Link | Resolves to | Calls, at most |
| --- | --- | --- |
| `https://github.com/<owner>/<repo>/issues/<n>#issuecomment-<id>`, also under `/pull/<n>` | `comment` with the author, avatar, badges and time | 3 |
| `https://github.com/<owner>/<repo>/issues/<n>` or `/pull/<n>` | `markdown`, the description's body | 2 |
| `https://github.com/<owner>/<repo>/pull/<n>#discussion_r<id>` or `/pull/<n>/files#r<id>` | `review-comment` at the pull request's head, with its diff rows, range and suggestions | 10 |
| `https://github.com/<owner>/<repo>/pull/<n>#pullrequestreview-<id>` | `review` at the pull request's head, with its body and a thread per comment | 30 |

A call counts once with its redirects. Each call starts at `api.github.com` or `avatars.githubusercontent.com`. A redirect can lead to another public HTTPS host, and the token still goes to `api.github.com` only. The comment must belong to the issue or pull request the link names, otherwise `resolve` refuses with `link-mismatch`. A renamed repository resolves under its new name with the warning `repository-renamed`. Replies refuse with `reply-unsupported`, and other URLs with `url-unsupported`. A review comment resolves like a review comment spec from the comment's Markdown, so its body has the origin `markdown-endpoint`. It resolves only when it sits on the pull request's head commit and in the current diff, otherwise `resolve` refuses with `review-outdated`. A review comment link that would need an 11th call fails with `request-budget-exceeded`, and syntax highlighting that does not fit the 10 calls is left out with `highlight-unavailable`. A review resolves its body and each of its comments the same way, with the author, badges and date of the review. It resolves only when the review and every comment sit on the head commit and in the current diff; otherwise `review-outdated` names the review or the first comment that is not current. A review that holds a reply refuses with `reply-unsupported`, and a dismissed or pending review with `url-unsupported`. Each comment costs at least one call. A review whose comments, body and avatar need more than 30 calls fails with `request-budget-exceeded` before it reads the pull request, so a review with an avatar and without a body holds at most 25 comments. No review resolves halfway. A 404 fails with `not-found-or-private`, a refused request with `forbidden`, and GitHub's rate limits with `rate-limited` or `rate-limited-secondary` and the seconds to wait.

[`examples/review/resolved.json`](examples/review/resolved.json) came from [`examples/review/spec.json`](examples/review/spec.json), a review of a pull request in [stickerdaniel/sosie-canary](https://github.com/stickerdaniel/sosie-canary). For a review, `sosie resolve` also reads the pull request, its diff and the changed files at the spec's commit, and checks each comment's lines against the diff. It creates no review, and every resolved review carries the warning `write-unverified`.

## Charts

```sh
sosie chart examples/chart/metrics.json chart
sosie chart examples/chart/metrics.json chart --format png
```

`sosie chart` draws before and after numbers as bars in GitHub's light and dark colors, from a file like [`examples/chart/metrics.json`](examples/chart/metrics.json). Each row shows both values and the change in percent.

<a href="docs/gallery/chart-978-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/gallery/chart-978-dark-sosie.png"><img src="docs/gallery/chart-978-light-sosie.png" width="978" alt="Metric bars for First Contentful Paint, JavaScript bundle and Lighthouse score, drawn by sosie"></picture></a>

A chart imitates no GitHub page, so no Chromium capture stands beside it. Tests check its geometry against numbers derived from GitHub's CSS ([SPEC.md](SPEC.md#chart)).

## API

### Command line

| Command | Arguments | Options and defaults | Prints |
| --- | --- | --- | --- |
| `sosie render` | `<resolved.json> <out-prefix>` | `--width 800`, `--dpr 2`, `--font-scale 1`, `--format webp`, `--fast` off | the two image paths |
| `sosie explain` | `<resolved.json>` | `--width 800`, `--dpr 2`, `--font-scale 1` | the layout report as JSON |
| `sosie resolve` | `<spec.json> <resolved.json>`, or a GitHub link in place of `<spec.json>` | none | the path of the resolved file |
| `sosie chart` | `<metrics.json> <out-prefix>` | `--width 978`, `--format webp` | the two image paths |

- `render` and `explain` take a resolved comment, Markdown body, review or review comment.
- `render` and `chart` write `<out-prefix>-light.<ext>` and `<out-prefix>-dark.<ext>`. `--format png` writes PNG instead of lossless WebP. `render --fast` needs `--format png` and writes larger PNG files.
- An input path of `-` reads stdin. With `-` as its output, `resolve` prints the JSON instead of a path, so `resolve` can pipe into `render`.
- Exit status 0 means success, also with warnings. 2 means the input is wrong: usage, JSON, an unknown field, a limit or a refusal. 1 means a file, encoder, network or GitHub error.
- `sosie <command> --help` lists the arguments, the options and their ranges.
- `resolve` reads a token from `GH_TOKEN`, then `GITHUB_TOKEN`, and sends it to `api.github.com` only. A spec for a public repository that names `preview.login` resolves without a token.

### Rust

| Function | Returns |
| --- | --- |
| `sosie_core::github::render_comment` | the display list and report of a whole comment, from its HTML, avatar, author, badges and times |
| `sosie_core::github::render_markdown` | the display list and report of a comment body |
| `sosie_core::github::render_thread` | the display list and report of one review thread, from its path, diff rows, body, suggested changes, author and times |
| `sosie_core::github::render_review` | the display list and report of a whole review, from its event, author, times, optional body and threads |
| `sosie_core::chart::render` | the display list of metric bars |
| `sosie_core::rasterize` | an RGBA pixmap of a display list |
| `sosie_core::encode` | a pixmap as lossless WebP or PNG |

[`crates/sosie-core/examples/comment.rs`](crates/sosie-core/examples/comment.rs), [`review.rs`](crates/sosie-core/examples/review.rs) and [`chart.rs`](crates/sosie-core/examples/chart.rs) call `render_comment`, `render_review` and `chart::render` with `rasterize` and `encode`, and write the same bytes as `sosie render` and `sosie chart`. `sosie-core` opens no file, makes no network call and reads no clock: the caller passes the HTML, the font bytes and the current time.

### Input files

| File | Fields |
| --- | --- |
| [resolved JSON](examples/comment/resolved.json) | `kind` (`comment` or `markdown`), `page` (`issue` or `pull`), `author` with `login`, a base64 `avatar` and `badges`, `createdAt` and `now` for the time label, `body` with its `html` and `origin` |
| [spec JSON](examples/comment/spec.json) | `repo`, optional `issue`, `body` as Markdown, optional `preview` with `login`, `author_association`, `created_at` and `now` |
| [resolved review JSON](examples/review/resolved.json) | `kind` `review`, `event` (`COMMENT`, `APPROVE` or `REQUEST_CHANGES`), `author`, `reviewerIsAuthor`, `createdAt`, `now`, optional `body`, and `threads`, each with `path`, diff `rows`, optional `range`, `body` and `suggestions`. A `review-comment` file holds one `thread` and no `event` |
| [review spec JSON](examples/review/spec.json) | `repo`, `pr`, `commit_id`, `event`, optional `body`, `comments` with `path`, `body`, `line`, optional `side`, `start_line` and `start_side`, optional `preview`. A spec with `path` in place of `comments` resolves one review comment; `subject_type` `file` places it on the whole file |
| [metrics JSON](examples/chart/metrics.json) | optional `title`, `metrics` with `name`, `unit`, `before`, `after` and `lowerIsBetter` |

## How it imitates GitHub

- sosie draws the HTML that GitHub produces. `sosie resolve` renders the Markdown through GitHub's API in the context of its repository, so mentions, issue links, emoji and the syntax classes of code blocks come from GitHub.
- A review thread takes its rows from the pull request's diff. `sosie resolve` asks GitHub's Markdown API for the syntax classes of each changed file and of each suggested line on its own, as the pull request page highlights them.
- The styles come from github.com: the fonts, sizes, margins and colors of each element were read from live pages in Chromium and stored in [`crates/sosie-core/rules/github-web.json`](crates/sosie-core/rules/github-web.json).
- Glyph positions and pixel rounding follow Chromium's source. [SPEC.md](SPEC.md#github-markdown) lists each rule with the source line or the probe behind it.
- The reference is Chromium on Linux, where GitHub's font stack resolves to Noto Sans and Liberation Mono. sosie embeds these fonts. On a Mac, github.com uses the system fonts, so sosie's images match the Linux rendering.

<table>
<tr><th width="50%">github.com</th><th width="50%">sosie</th></tr>
<tr>
<td><a href="docs/gallery/m55-release-notes-390-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/gallery/m55-release-notes-390-dark-chromium.png"><img src="docs/gallery/m55-release-notes-390-light-chromium.png" width="358" alt="A pull request comment with release notes, captured from github.com in Chromium"></picture></a></td>
<td><a href="docs/gallery/m55-release-notes-390-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/gallery/m55-release-notes-390-dark-sosie.png"><img src="docs/gallery/m55-release-notes-390-light-sosie.png" width="358" alt="A pull request comment with release notes, drawn by sosie"></picture></a></td>
</tr>
</table>

A pull request comment at 390 px. From 390 to 1,011 px the pull request page draws no avatar beside the comment.

## What it handles

sosie draws the comment box with its header, avatar, author, relative time and badges on issue and pull request pages. On a pull request page it draws review threads with their path, diff rows and line numbers, and whole reviews from the summary line to the last thread.

### Drawn within the gates

- `p` and `br`: paragraphs and hard line breaks
- `h1`, `h2`, `h3`, `h4`, `h5` and `h6`: headings
- `strong`, `em` and `del`: bold, italic and struck-through text
- `code`: inline code
- `a`, `a.user-mention` and `a.issue-link`: links, mentions and issue references
- `g-emoji`: emoji
- `ul`, `ol` and `li`: bulleted and numbered lists, also nested
- `blockquote`: quotes, also nested
- `hr`: horizontal rules
- `pre` and `div.highlight`: code blocks with GitHub's syntax colors
- `one-line`, `multi-line` and `across-deleted`: suggested changes on one line, on several lines and across a deleted line
- `file-one` and `file-three`: suggested changes in a comment on a whole file
- `insertion`, `deletion`, `identical`, `whitespace`, `tabs`, `crlf` and `two-blocks`: suggested changes that add, remove, keep or reindent lines
- `plain-context`, `plain-range`, `plain-left`, `plain-hunk-start` and `plain-prose`: review threads without a suggested change
- `COMMENT`: whole reviews with the comment event

### Drawn as a fallback

A fallback element draws its text in the style around it, and the render reports a warning. A review with the `APPROVE` or `REQUEST_CHANGES` event draws its summary line from read-only captures of other pull requests and reports a warning too.

| Element | Content | Warning |
| --- | --- | --- |
| `table` | tables | `unsupported-element` |
| `div.markdown-alert` | alerts | `unsupported-element` |
| `input` | task list checkboxes | `unsupported-element` |
| `img` | images in the body | `unsupported-element` |
| `details` | collapsed sections | `unsupported-element` |
| `kbd` | keyboard keys | `unsupported-element` |
| `math-renderer` | inline and block math | `unsupported-element` |
| `section.footnotes` | footnotes | `unsupported-element` |
| `sup` | superscript | `unsupported-element` |
| `sub` | subscript | `unsupported-element` |
| `dl` | definition lists | `unsupported-element` |
| `ins` | inserted text | `unsupported-element` |
| `samp` | sample output | `unsupported-element` |
| `var` | variables | `unsupported-element` |
| `APPROVE` | the summary line of an approving review | `review-summary-derived` |
| `REQUEST_CHANGES` | the summary line of a review that requests changes | `review-summary-derived` |

### Not drawn

- Pending reviews and replies in a thread: `sosie resolve` refuses them with `pending-review-unsupported` and `reply-unsupported`
- The frame of issue and pull request descriptions: a description link resolves to its body alone
- README files
- Right-to-left block layout: list markers, indents and quote borders stay on the left
- The avatar column beside a pull request comment on pages 1,012 px and wider, with the warning `avatar-column-unsupported`

## How the tests work

Every gate compares sosie with Chromium 141.0.7390.37 in a Linux container built from [`tools/oracle/ref/Dockerfile`](tools/oracle/ref/Dockerfile), with pinned fonts, at dpr 2, in light and dark. The page captures come from comments and reviews posted to [stickerdaniel/sosie-canary](https://github.com/stickerdaniel/sosie-canary), at 390 and 800 px. The GitHub styles in [`assets/upstream.lock.json`](assets/upstream.lock.json) were captured on 2026-12-01.

### Suites

| Suite | Chromium captures |
| --- | --- |
| Comments on issue and pull request pages | 160 |
| Markdown bodies | 240 |
| Synthetic text and fills | 480 |
| Review threads and whole reviews on a pull request page | 216 |

### Limits

| Check | Limit |
| --- | --- |
| Line breaks | 0 mismatches |
| Line width | within 4/64 px |
| Block edges | within 0.5 px |
| Surface height | within 1 px |
| Differing pixel | no Chromium pixel within 1 device px matches within 8 levels on every channel |
| Differing pixels per pool | at most 0.815 % |
| Differing pixels per capture | at most 1.5 % |
| Masked area per capture | at most 5 % |

A Markdown pool is one theme over both widths. A comment pool is one theme over both pages and widths, with the posted HTML and the HTML from GitHub's Markdown API in separate pools. A synthetic pool is one stratum in one theme. A review pool is one origin in one theme over both widths, with threads and whole reviews in separate pools. The masks cover the controls that sosie leaves out, such as the menu and the copy button. [SPEC.md](SPEC.md#gates) defines each gate and lists the measured pools.

The canary holds reviews with the `COMMENT` event alone, so the `APPROVE` and `REQUEST_CHANGES` summary lines stand outside the gates. A review of more than 10 threads draws every thread with the warning `review-size-unverified`, because the canary measured GitHub's page up to 10 threads. Review threads where sosie's word marks or syntax colors differ from GitHub's stay outside the review pools, and so do whole reviews that hold such a thread. `sosie resolve` reports the same reason as a warning: `suggestion-word-marks-approximate` and `suggestion-highlight-approximate`. A review by the Copilot reviewer draws the ordinary header without labels and warns `header-special-unsupported`, because GitHub draws a header of its own for that account.

The determinism cases cover four text cases (ASCII, emoji, CJK and right-to-left), the chart in both themes and three synthetic images. Each case has one PNG, one fast PNG and one WebP SHA-256 on linux-x64, linux-arm64, darwin-arm64, darwin-x64 and win32-x64. CI checks these hashes on every pull request.

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) lists the toolchain, the checks and how to change a golden. Report a rendering mismatch or a bug with an [issue form](https://github.com/stickerdaniel/sosie/issues/new/choose), and a vulnerability as [SECURITY.md](SECURITY.md) describes.

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE). The fonts in [`assets/fonts`](assets/fonts) are under the SIL Open Font License 1.1.
