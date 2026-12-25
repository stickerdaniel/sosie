# Changelog

This file lists the changes in each release of the `sosie` CLI. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Each pull request adds its entry to [`changelog.d/`](../changelog.d/README.md), and the version bump folds the entries into a new section.

## [0.6.0] - 2026-12-25

### Highlights

- **Faster previews.** `sosie preview` of a comment takes 0.5 s instead of 1.3 s. ([#379](https://github.com/stickerdaniel/sosie/pull/379) by @stickerdaniel)
- **Closer to GitHub.** Footnotes, titles in lists and image alignment match github.com. ([#412](https://github.com/stickerdaniel/sosie/pull/412) by @stickerdaniel)
- **Steadier on Windows.** `sosie update` waits for a file that another program has open. ([#414](https://github.com/stickerdaniel/sosie/pull/414) by @stickerdaniel)

### Breaking changes

- Without a token, an issue link in a list ends with exit 3, or 0 with `--allow-fallback`. ([#406](https://github.com/stickerdaniel/sosie/pull/406) by @stickerdaniel)

### Added

- Closing keywords such as "Fixes" in a pull request description have GitHub's dotted line. ([#383](https://github.com/stickerdaniel/sosie/pull/383) by @stickerdaniel)
- Footnotes, superscript and subscript text look the same as on github.com. ([#388](https://github.com/stickerdaniel/sosie/pull/388) by @stickerdaniel)
- Issues and pull requests in lists have their state icon and title, as on github.com. ([#406](https://github.com/stickerdaniel/sosie/pull/406) by @stickerdaniel)
- Images have the same place beside text as on github.com. ([#412](https://github.com/stickerdaniel/sosie/pull/412) by @stickerdaniel)

### Fixed

- Code blocks show GitHub's copy button, with a warning when it covers code. ([#378](https://github.com/stickerdaniel/sosie/pull/378) by @stickerdaniel)
- Large pictures side by side in a table all draw, each at the size of its column. ([#380](https://github.com/stickerdaniel/sosie/pull/380) by @stickerdaniel)
- Review word marks have GitHub's corners and cover the space at a line break. ([#387](https://github.com/stickerdaniel/sosie/pull/387) by @stickerdaniel)
- The minus sign in text has GitHub's shape and width, without an extra font pack. ([#396](https://github.com/stickerdaniel/sosie/pull/396) by @stickerdaniel)
- Suggested changes have GitHub's square bottom corners. ([#399](https://github.com/stickerdaniel/sosie/pull/399) by @stickerdaniel)
- `sosie preview` accepts code that has no colours on GitHub, without a warning. ([#404](https://github.com/stickerdaniel/sosie/pull/404) by @stickerdaniel)
- On Windows, the installer waits up to 30 s for a program file that is still in use. ([#405](https://github.com/stickerdaniel/sosie/pull/405) by @stickerdaniel)
- Word marks in diff rows sit on GitHub's pixels. ([#413](https://github.com/stickerdaniel/sosie/pull/413) by @stickerdaniel)
- On Windows, `sosie update` waits up to 30 s for a file that another program has open. ([#414](https://github.com/stickerdaniel/sosie/pull/414) by @stickerdaniel)
- Dashes, bars and minus signs have GitHub's weight, bold ones too. ([#417](https://github.com/stickerdaniel/sosie/pull/417) by @stickerdaniel)
- SVG images show colors such as `oklch()` and `color(display-p3 …)` instead of black. ([#418](https://github.com/stickerdaniel/sosie/pull/418) by @stickerdaniel)
- Review marks, arrows and the changes link sit on GitHub's pixels, the link in its color. ([#424](https://github.com/stickerdaniel/sosie/pull/424) by @stickerdaniel)
- The badges of a review body have GitHub's muted text color. ([#425](https://github.com/stickerdaniel/sosie/pull/425) by @stickerdaniel)
- A number and the minus after its slash or bracket stay on one line, such as +620/−7. ([#430](https://github.com/stickerdaniel/sosie/pull/430) by @stickerdaniel)

### Performance

- `sosie preview` of a draft takes about half the time: GitHub requests go out together. ([#379](https://github.com/stickerdaniel/sosie/pull/379) by @stickerdaniel)
- `sosie render`, `preview` and `chart` draw the light and dark image at the same time. ([#381](https://github.com/stickerdaniel/sosie/pull/381) by @stickerdaniel)
- WebP files take about a third less time to encode, with the same bytes. ([#389](https://github.com/stickerdaniel/sosie/pull/389) by @stickerdaniel)
- On Windows, large PowerShell modules no longer slow down `sosie update`. ([#408](https://github.com/stickerdaniel/sosie/pull/408) by @stickerdaniel)
- `sosie preview` on an issue opens the avatar connection early and saves about 40 ms. ([#409](https://github.com/stickerdaniel/sosie/pull/409) by @stickerdaniel)
- `sosie preview` and `sosie resolve` of a review send requests together, up to 6 at once. ([#415](https://github.com/stickerdaniel/sosie/pull/415) by @stickerdaniel)
- `sosie preview` of a draft with issue references in a list saves about 300 ms. ([#432](https://github.com/stickerdaniel/sosie/pull/432) by @stickerdaniel)

## [0.5.1] - 2026-12-17

### Fixed

- Linux archives run on glibc 2.35 again, as the installer promises. ([#362](https://github.com/stickerdaniel/sosie/pull/362) by @stickerdaniel)

## [0.5.0] - 2026-12-17

### Added

- `sosie render` draws task lists with checkboxes on issue and pull request pages. ([#88](https://github.com/stickerdaniel/sosie/pull/88) by @stickerdaniel)
- Images in comments and reviews draw from their PNG, JPEG, WebP or GIF bytes. ([#93](https://github.com/stickerdaniel/sosie/pull/93) by @stickerdaniel)
- A secondary-limit answer with no calls left fails with `rate-limited-secondary`. ([#231](https://github.com/stickerdaniel/sosie/pull/231) by @stickerdaniel)
- Badges and other SVG images draw as on github.com instead of their alt text. ([#275](https://github.com/stickerdaniel/sosie/pull/275) by @stickerdaniel)
- `sosie update` verifies or installs the latest stable standalone CLI. ([#346](https://github.com/stickerdaniel/sosie/pull/346) by @stickerdaniel)
- `sosie preview` draws a Markdown draft, spec.json or link in one step. ([#360](https://github.com/stickerdaniel/sosie/pull/360) by @stickerdaniel)

### Fixed

- `b`, `i`, `s`, `strike`, text-only `tt` and nofollow links raise no `unknown-element`. ([#98](https://github.com/stickerdaniel/sosie/pull/98) by @stickerdaniel)
- Code and `tt` inside `em` or `i` draw in italic monospace, as on github.com. ([#107](https://github.com/stickerdaniel/sosie/pull/107) by @stickerdaniel)
- Strike lines keep the text color over links and sit as on github.com over inline code. ([#111](https://github.com/stickerdaniel/sosie/pull/111) by @stickerdaniel)
- Lines with inline code are as tall as on github.com, also at fractional font scales. ([#118](https://github.com/stickerdaniel/sosie/pull/118) by @stickerdaniel)
- Strike lines and link underlines stop at shortcode emoji, as on github.com. ([#121](https://github.com/stickerdaniel/sosie/pull/121) by @stickerdaniel)
- Blocks after an h1 or h2 start at the same height as on github.com. ([#124](https://github.com/stickerdaniel/sosie/pull/124) by @stickerdaniel)
- Text at font sizes such as 8.5386 px has Chromium's rows and widths within 1/64 px. ([#127](https://github.com/stickerdaniel/sosie/pull/127) by @stickerdaniel)
- Headings get the same bottom padding as on github.com at every font scale. ([#128](https://github.com/stickerdaniel/sosie/pull/128) by @stickerdaniel)
- Flat glyph tops paint no faint row above them, as on github.com. ([#139](https://github.com/stickerdaniel/sosie/pull/139) by @stickerdaniel)
- Strike lines over inline code sit as on github.com at small font scales. ([#142](https://github.com/stickerdaniel/sosie/pull/142) by @stickerdaniel)
- Review links with a body and no review comments draw after the pull request moved on. ([#153](https://github.com/stickerdaniel/sosie/pull/153) by @stickerdaniel)
- A list marker above a table with an empty header row stays inside the image. ([#156](https://github.com/stickerdaniel/sosie/pull/156) by @stickerdaniel)
- Footnote back links `↩` and other emoji-only characters are emoji, as on github.com. ([#158](https://github.com/stickerdaniel/sosie/pull/158) by @stickerdaniel)
- A full-width bracket before U+200C is a CJK glyph, as on github.com, not a missing glyph. ([#159](https://github.com/stickerdaniel/sosie/pull/159) by @stickerdaniel)
- Alert icons on macOS render the same bytes as on Linux and in WASM. ([#161](https://github.com/stickerdaniel/sosie/pull/161) by @stickerdaniel)
- Review headers wrap the date to a second row at the same widths as github.com. ([#162](https://github.com/stickerdaniel/sosie/pull/162) by @stickerdaniel)
- Review links with outdated or resolved threads render as on github.com. ([#173](https://github.com/stickerdaniel/sosie/pull/173) by @stickerdaniel)
- Diff rows of .mdx, .rst, LICENSE and other prose files wrap at the widths of github.com. ([#177](https://github.com/stickerdaniel/sosie/pull/177) by @stickerdaniel)
- Review thread headers wrap long file paths like GitHub, inside the border. ([#179](https://github.com/stickerdaniel/sosie/pull/179) by @stickerdaniel)
- Reaction rows draw under comments, review bodies and thread comments, as on GitHub. ([#181](https://github.com/stickerdaniel/sosie/pull/181) by @stickerdaniel)
- Images of comment, review comment and review links outline the target like GitHub. ([#182](https://github.com/stickerdaniel/sosie/pull/182) by @stickerdaniel)
- Review threads at the pull request head show their replies and collapse when resolved. ([#188](https://github.com/stickerdaniel/sosie/pull/188) by @stickerdaniel)
- Commit links draw at weight 400 inside bold text and headings, as on github.com. ([#191](https://github.com/stickerdaniel/sosie/pull/191) by @stickerdaniel)
- Code in Markdown headings of .md and .mdx diffs is bold in its own color, as on GitHub. ([#194](https://github.com/stickerdaniel/sosie/pull/194) by @stickerdaniel)
- Links in highlighted Markdown code are underlined in their token color, as on github.com. ([#198](https://github.com/stickerdaniel/sosie/pull/198) by @stickerdaniel)
- A word-initial hyphen stays with a following non-ASCII letter, as in `-Ödem` in Chromium. ([#201](https://github.com/stickerdaniel/sosie/pull/201) by @stickerdaniel)
- Under break-all, a line that starts at `-` has no break after it before `§`, `ก` or `Ö`. ([#208](https://github.com/stickerdaniel/sosie/pull/208) by @stickerdaniel)
- A head review comment written on an older commit has its diff_hunk rows, as on GitHub. ([#212](https://github.com/stickerdaniel/sosie/pull/212) by @stickerdaniel)
- Bot logins on pull request pages have the Bot label after them in place of `[bot]`. ([#214](https://github.com/stickerdaniel/sosie/pull/214) by @stickerdaniel)
- An edited pull request comment, reply or review body has GitHub's "• edited" marker. ([#218](https://github.com/stickerdaniel/sosie/pull/218) by @stickerdaniel)
- A comment 21 to 35 hours old reads "yesterday" whatever the UTC date, as on GitHub. ([#223](https://github.com/stickerdaniel/sosie/pull/223) by @stickerdaniel)
- A long login in a review body header takes its own row, as on github.com. ([#225](https://github.com/stickerdaniel/sosie/pull/225) by @stickerdaniel)
- Break-all opportunities around `֊`, `־`, `᐀`, `⸗`, `⹀` and `⹝` match Chromium. ([#228](https://github.com/stickerdaniel/sosie/pull/228) by @stickerdaniel)
- Issue comment headers have a bot login, its Bot label and its app where GitHub has them. ([#230](https://github.com/stickerdaniel/sosie/pull/230) by @stickerdaniel)
- Boxes at 544 to 767 px are the page width minus 32, as on GitHub. ([#232](https://github.com/stickerdaniel/sosie/pull/232) by @stickerdaniel)
- An edited issue comment draws "Last edited by" and the editor's login left of the badges. ([#233](https://github.com/stickerdaniel/sosie/pull/233) by @stickerdaniel)
- Copilot review comments warn `copilot-suggestion-unsupported` for parts the API lacks. ([#236](https://github.com/stickerdaniel/sosie/pull/236) by @stickerdaniel)
- The date label of an issue comment stays on one line past a narrow author column. ([#237](https://github.com/stickerdaniel/sosie/pull/237) by @stickerdaniel)
- Permalink code snippets in comment bodies draw as GitHub draws them. ([#239](https://github.com/stickerdaniel/sosie/pull/239) by @stickerdaniel)
- Issue header badges and menu run past a narrow header, and logins wrap like Chromium. ([#240](https://github.com/stickerdaniel/sosie/pull/240) by @stickerdaniel)
- ⚠, ☀ and ☝ without VS16 draw in the font Chromium uses, not as missing glyphs. ([#241](https://github.com/stickerdaniel/sosie/pull/241) by @stickerdaniel)
- Permalink snippets in task list items draw as GitHub draws them. ([#243](https://github.com/stickerdaniel/sosie/pull/243) by @stickerdaniel)
- A shrunken issue avatar clips to an ellipse, as on GitHub, not to a capsule. ([#247](https://github.com/stickerdaniel/sosie/pull/247) by @stickerdaniel)
- Thai and Lao lines break where Chromium breaks them. ([#248](https://github.com/stickerdaniel/sosie/pull/248) by @stickerdaniel)
- A line breaks after a dash that starts it, such as a maqaf or an en dash, as in Chromium. ([#249](https://github.com/stickerdaniel/sosie/pull/249) by @stickerdaniel)
- Underlines leave gaps around descenders, as on GitHub. ([#251](https://github.com/stickerdaniel/sosie/pull/251) by @stickerdaniel)
- Link `rel`, `pre` `lang` and code classes that GitHub draws no differently report no loss. ([#269](https://github.com/stickerdaniel/sosie/pull/269) by @stickerdaniel)
- `details` panels and their summaries draw like GitHub, closed or open, without warnings. ([#271](https://github.com/stickerdaniel/sosie/pull/271) by @stickerdaniel)
- Devanagari, Bengali, Tamil, Thai, Lao, Khmer, Georgian and Armenian get glyphs, not boxes. ([#272](https://github.com/stickerdaniel/sosie/pull/272) by @stickerdaniel)
- `br` and linked images at the comment root lay out like GitHub, without a loss. ([#273](https://github.com/stickerdaniel/sosie/pull/273) by @stickerdaniel)
- `sosie resolve` requests up to 256 images per resolve, up from 20. ([#276](https://github.com/stickerdaniel/sosie/pull/276) by @stickerdaniel)
- Visible characters without a glyph report a `glyph-missing` loss with script and count. ([#279](https://github.com/stickerdaniel/sosie/pull/279) by @stickerdaniel)
- Khmer and Burmese lines break where Chromium breaks them. ([#281](https://github.com/stickerdaniel/sosie/pull/281) by @stickerdaniel)
- Private upload images have round corners and a muted background, as on GitHub. ([#283](https://github.com/stickerdaniel/sosie/pull/283) by @stickerdaniel)
- Plain code blocks have GitHub's height and margin, posted or from `POST /markdown`. ([#284](https://github.com/stickerdaniel/sosie/pull/284) by @stickerdaniel)
- Paragraphs, lists and code blocks in table cells keep their boxes, as on GitHub. ([#285](https://github.com/stickerdaniel/sosie/pull/285) by @stickerdaniel)
- Plain code blocks keep their trailing blank lines. ([#293](https://github.com/stickerdaniel/sosie/pull/293) by @stickerdaniel)
- Themed pictures fit narrow comment bodies. ([#294](https://github.com/stickerdaniel/sosie/pull/294) by @stickerdaniel)
- Themed pictures directly inside blockquotes raise no `unknown-element`. ([#299](https://github.com/stickerdaniel/sosie/pull/299) by @stickerdaniel)
- Missing emoji draw as replacement boxes, not as blank spaces. ([#307](https://github.com/stickerdaniel/sosie/pull/307) by @stickerdaniel)
- Raw `<pre>` blocks without `<code>` in Markdown previews have no extra 16 px below. ([#309](https://github.com/stickerdaniel/sosie/pull/309) by @stickerdaniel)
- Inline code keeps its style across emoji joined by a zero-width joiner. ([#310](https://github.com/stickerdaniel/sosie/pull/310) by @stickerdaniel)
- Tables with task drag handles in pull request descriptions have GitHub's height. ([#316](https://github.com/stickerdaniel/sosie/pull/316) by @stickerdaniel)
- Empty inline code shows its background, adjacent spans included. ([#319](https://github.com/stickerdaniel/sosie/pull/319) by @stickerdaniel)
- Closed details panels below task labels in issues stay collapsed. ([#321](https://github.com/stickerdaniel/sosie/pull/321) by @stickerdaniel)
- Links directly inside details panels raise no false content loss warning. ([#322](https://github.com/stickerdaniel/sosie/pull/322) by @stickerdaniel)
- Empty inline code wraps with the preceding letter in mixed text. ([#323](https://github.com/stickerdaniel/sosie/pull/323) by @stickerdaniel)
- Empty inline code wraps with the preceding letter across opening tags. ([#325](https://github.com/stickerdaniel/sosie/pull/325) by @stickerdaniel)
- Closed panels inside task quotes stay collapsed. ([#326](https://github.com/stickerdaniel/sosie/pull/326) by @stickerdaniel)
- Table cells size to the visible content of open and closed panels. ([#327](https://github.com/stickerdaniel/sosie/pull/327) by @stickerdaniel)
- Inline code that wraps across lines has round outer ends only. ([#328](https://github.com/stickerdaniel/sosie/pull/328) by @stickerdaniel)
- Themed pictures fit the available width of each table cell. ([#330](https://github.com/stickerdaniel/sosie/pull/330) by @stickerdaniel)
- Non-emoji letters such as ក keep their text font before the emoji selector VS16. ([#332](https://github.com/stickerdaniel/sosie/pull/332) by @stickerdaniel)
- Font fallback keeps combining accents in the font of their base character. ([#334](https://github.com/stickerdaniel/sosie/pull/334) by @stickerdaniel)
- Keycaps draw as text unless the digit, # or * has the emoji selector VS16. ([#341](https://github.com/stickerdaniel/sosie/pull/341) by @stickerdaniel)
- A minus with an acute accent keeps its font when another paragraph needs CJK. ([#345](https://github.com/stickerdaniel/sosie/pull/345) by @stickerdaniel)
- An Armenian full stop with an acute keeps the Armenian font next to Georgian text. ([#348](https://github.com/stickerdaniel/sosie/pull/348) by @stickerdaniel)
- A combining acute after an emoji draws in the text face, as in Chromium. ([#349](https://github.com/stickerdaniel/sosie/pull/349) by @stickerdaniel)
- The hexagons U+2B21 and U+2B22 draw as glyphs, not as missing-glyph boxes. ([#354](https://github.com/stickerdaniel/sosie/pull/354) by @stickerdaniel)

### Performance

- The WebAssembly module is 2.2 % smaller over brotli. ([#174](https://github.com/stickerdaniel/sosie/pull/174) by @stickerdaniel)
- The WebAssembly module is 3.8 % smaller over brotli. ([#206](https://github.com/stickerdaniel/sosie/pull/206) by @stickerdaniel)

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

[0.6.0]: https://github.com/stickerdaniel/sosie/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/stickerdaniel/sosie/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/stickerdaniel/sosie/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/stickerdaniel/sosie/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/stickerdaniel/sosie/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/stickerdaniel/sosie/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/stickerdaniel/sosie/releases/tag/v0.1.0
