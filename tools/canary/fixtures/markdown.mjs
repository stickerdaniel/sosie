const f = "```";
const MEDIA = "https://stickerdaniel.github.io/sosie-canary/media";

export const ISSUES = [
  { key: "md-issue-a", title: "Markdown fixtures A", body: "Comments on this issue are Markdown fixtures for sosie. Each one is test data." },
  { key: "md-issue-b", title: "Markdown fixtures B", body: "Comments on this issue are Markdown fixtures for sosie. Each one is test data." },
  { key: "md-issue-c", title: "Markdown fixtures C", body: "Comments on this issue are Markdown fixtures for sosie. Each one is test data." },
  { key: "md-issue-d", title: "Markdown fixtures D", body: "Comments on this issue are Markdown fixtures for sosie. Each one is test data." },
  { key: "md-issue-e", title: "Markdown fixtures E", body: "Comments on this issue are Markdown fixtures for sosie. Each one is test data." },
  { key: "md-issue-f", title: "Unsupported Markdown fixtures A", body: "Comments on this issue hold one element each that sosie draws as a fallback." },
  { key: "md-issue-g", title: "Unsupported Markdown fixtures B", body: "Comments on this issue hold one element each that sosie draws as a fallback." },
];

export const TABLE_ISSUE = { key: "md-issue-h", title: "Markdown table fixtures", body: "Comments on this issue are Markdown table fixtures for sosie. Each one is test data." };

export const PULL = {
  key: "md-pull",
  title: "Markdown fixtures on a pull request timeline",
  branch: "fixture-markdown",
  path: "fixtures/markdown.md",
  content: "This file exists so that the fixture pull request has a change.\n",
  message: "Add the Markdown fixture file",
  body: "Timeline comments on this pull request are Markdown fixtures for sosie. It stays open and is never merged.",
};

export const ON_PULL = ["m05-strong-em", "m10-issue-ref", "m18-ul", "m22-nested-ol-ul", "m27-blockquote", "m31-hr", "m34-rust", "m45-mixed-inline", "m55-release-notes", "m57-bug-report"];

export const SUPPORTED = [
  { key: "m01-prose-short", body: "A single short paragraph." },
  { key: "m02-prose-wrap", body: "A paragraph long enough to wrap at both widths. It describes how a renderer lays out words, how a line ends at the last opportunity that fits, and how the next line starts with the following word." },
  { key: "m03-paragraphs", body: "First paragraph with one sentence.\n\nSecond paragraph, separated by a blank line.\n\nThird paragraph closes the comment." },
  { key: "m04-hard-break", body: "Line one ends with two spaces  \nline two follows after a hard break\\\nand line three after a backslash break." },
  { key: "m05-strong-em", body: "Some **strong words**, some *emphasized words*, and ***both at once*** inside one sentence that wraps onto a second line at the narrow width." },
  { key: "m06-del", body: "The old plan ~~used three passes~~ uses one pass, and ~~this whole clause is struck through to show a longer deletion that wraps~~ the rest stays." },
  { key: "m07-inline-code", body: "Call `render()` with a `Spec`, then pass the result to `encode(Format::Png)`. A `very_long_identifier_inside_inline_code` tests the background across a wrap." },
  { key: "m08-links", body: "Read the [canary README](https://github.com/stickerdaniel/sosie-canary/blob/main/README.md) or the [first fixture issue](https://github.com/stickerdaniel/sosie-canary/issues/1). A bare URL also links: https://github.com/stickerdaniel/sosie-canary." },
  { key: "m09-mention", body: "@stickerdaniel wrote this comment, and @stickerdaniel reviews it." },
  { key: "m10-issue-ref", body: "This refers to #1, the first fixture issue, and to the review pull request #2." },
  { key: "m11-emoji-codes", body: "Shortcodes :tada: :rocket: :white_check_mark: :warning: and :+1: turn into emoji." },
  { key: "m12-emoji-typed", body: "Typed emoji 😀 🚀 ✅ ⚠️ 👩‍💻 🇩🇪 sit between words and at the end 🎉" },
  { key: "m13-h1", body: "# A first-level heading\n\nThe paragraph under it." },
  { key: "m14-h2", body: "## A second-level heading\n\nThe paragraph under it." },
  { key: "m15-h3-h6", body: "### Third level\n\n#### Fourth level\n\n##### Fifth level\n\n###### Sixth level" },
  { key: "m16-heading-wrap", body: "# A first-level heading that is long enough to wrap onto a second line\n\nText below." },
  { key: "m17-heading-inline", body: "## Heading with `code` and *emphasis*\n\nA paragraph with **bold** text." },
  { key: "m18-ul", body: "- apples\n- pears\n- plums" },
  { key: "m19-ol", body: "1. first step\n2. second step\n3. third step" },
  { key: "m20-ol-start", body: "7. item seven\n8. item eight\n9. item nine\n10. item ten\n11. item eleven" },
  { key: "m21-nested-ul", body: "- outer one\n  - inner one\n    - innermost one\n    - innermost two\n  - inner two\n- outer two" },
  { key: "m22-nested-ol-ul", body: "1. prepare\n   - fetch the bundle\n   - verify its hash\n2. render\n   1. light theme\n   2. dark theme\n3. compare" },
  { key: "m23-list-wrap", body: "- An item long enough to wrap at the narrow width, so its second line aligns with the first word and not with the bullet.\n- A short item." },
  { key: "m24-loose-list", body: "- A loose list item.\n\n- Another loose item, separated by a blank line.\n\n- The third loose item." },
  { key: "m25-list-paragraphs", body: "1. A step with a paragraph.\n\n   A second paragraph inside the same step.\n\n2. The next step." },
  { key: "m26-list-code", body: "- install the tool:\n\n  ```sh\n  cargo install --locked sosie-cli\n  ```\n\n- run it" },
  { key: "m27-blockquote", body: "> A quoted sentence from an earlier comment." },
  { key: "m28-blockquote-wrap", body: "> A quoted paragraph long enough to wrap at both widths, so the quote bar runs along every line of it and the indent holds for the continuation lines.\n\nThe reply follows." },
  { key: "m29-blockquote-nested", body: "> Outer quote.\n>\n> > Inner quote inside the outer one.\n>\n> Back in the outer quote." },
  { key: "m30-blockquote-list", body: "> Steps from the issue:\n>\n> 1. open the page\n> 2. read the label\n>\n> Both steps passed." },
  { key: "m31-hr", body: "Text above the rule.\n\n---\n\nText below the rule." },
  { key: "m32-pre-plain", body: `${f}\nplain text in a fenced block\n  with indentation kept\n\ttab-indented line\n${f}` },
  { key: "m33-pre-indented", body: "An indented code block follows:\n\n    let x = 1;\n    let y = x + 1;" },
  { key: "m34-rust", body: `${f}rust\nuse std::fmt;\n\npub struct Point { x: i32, y: i32 }\n\nimpl fmt::Display for Point {\n    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {\n        write!(f, "({}, {})", self.x, self.y)\n    }\n}\n${f}` },
  { key: "m35-typescript", body: `${f}ts\ntype Theme = "light" | "dark";\n\nexport async function render(spec: Spec, theme: Theme = "light"): Promise<Uint8Array> {\n  const res = await fetch(\`/render?theme=\${theme}\`, { method: "POST", body: JSON.stringify(spec) });\n  return new Uint8Array(await res.arrayBuffer());\n}\n${f}` },
  { key: "m36-python", body: `${f}python\nimport json\n\n\ndef load(path: str) -> dict:\n    """Read one fixture."""\n    with open(path) as f:\n        return json.load(f)  # parsed\n${f}` },
  { key: "m37-go", body: `${f}go\npackage main\n\nimport "fmt"\n\nfunc main() {\n\tfor i := 0; i < 3; i++ {\n\t\tfmt.Println("tick", i)\n\t}\n}\n${f}` },
  { key: "m38-json", body: `${f}json\n{\n  "kind": "markdown",\n  "width": 800,\n  "dpr": 2,\n  "themes": ["light", "dark"],\n  "strict": true,\n  "limit": null\n}\n${f}` },
  { key: "m39-shell", body: `${f}sh\n#!/usr/bin/env bash\nset -euo pipefail\nfor f in target/*.png; do\n  echo "checking $f"\ndone\n${f}` },
  { key: "m40-yaml", body: `${f}yaml\nname: ci\non:\n  pull_request:\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: cargo test --locked\n${f}` },
  { key: "m41-diff", body: `${f}diff\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,3 +1,3 @@\n-pub fn old() {}\n+pub fn new() {}\n fn unchanged() {}\n${f}` },
  { key: "m42-css", body: `${f}css\n.markdown-body code {\n  padding: 0.2em 0.4em;\n  border-radius: 6px;\n  background-color: #818b981f;\n}\n${f}` },
  { key: "m43-pre-long-line", body: `${f}js\nconst width = 390;\nconst message = "This line of code is far wider than the comment box, so the block scrolls instead of wrapping at either width";\nconsole.log(message);\n${f}` },
  { key: "m44-code-then-text", body: `Run this first:\n\n${f}sh\nnpm ci\n${f}\n\nThen run the tests and read the report.` },
  { key: "m45-mixed-inline", body: "A sentence with **bold**, *italic*, `code`, ~~struck~~, a [link](https://github.com/stickerdaniel/sosie-canary), @stickerdaniel, #1 and :tada: in one paragraph that wraps." },
  { key: "m46-strong-code", body: "**Bold with `code` inside** and *italic with `code` inside* both keep the code font." },
  { key: "m47-link-code", body: "The function [`sosie_core::render`](https://github.com/stickerdaniel/sosie) links its code span." },
  { key: "m48-long-url", body: "A long URL that cannot break at a space: https://github.com/stickerdaniel/sosie-canary/blob/main/src/greet.rs#L1-L3 and text after it." },
  { key: "m49-long-token", body: "A long token: abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz ends the line." },
  { key: "m50-punctuation", body: "Quotes \"straight\" and “curly”, an ellipsis… dashes - and – en, (parentheses), [brackets], {braces}, 50 % and 3/4." },
  { key: "m51-numbers", body: "Version 0.1.0 renders 1,234 pixels in 9.87 ms at dpr 2 on 2026-12-02." },
  { key: "m52-cyrillic-greek", body: "Mixed scripts: Привет, мир. Καλημέρα κόσμε. Back to Latin." },
  { key: "m53-headings-lists", body: "## Steps\n\n1. one\n2. two\n\n## Notes\n\n- a note\n- another note" },
  { key: "m54-quote-code", body: "> Run `cargo test` before the push.\n\n```rust\nassert_eq!(1 + 1, 2);\n```" },
  { key: "m55-release-notes", body: "### Changes\n\n- **render:** draws headings and lists\n- **limits:** rejects input above 8 MiB\n\n### Fixes\n\n- the `pre` background keeps its radius\n\nThanks @stickerdaniel :rocket:" },
  { key: "m56-review-reply", body: "Thanks for the review. I changed three things:\n\n1. `layout` now returns the height\n2. the test asserts the warning code\n3. the README names the limit\n\n> Should `explain` print JSON?\n\nYes, it prints the report as JSON." },
  { key: "m57-bug-report", body: "## Steps to reproduce\n\n1. Run `sosie render spec.json out`\n2. Open `out-light.png`\n\n## Expected\n\nThe heading has a bottom border.\n\n## Actual\n\nThe border is missing." },
  { key: "m58-long-comment", body: "This comment is longer than the others. It holds several paragraphs, so the surface height grows with the content.\n\nThe second paragraph adds a list:\n\n- one point about layout\n- one point about paint\n- one point about the gates\n\nThe third paragraph adds a code block:\n\n```ts\nconst ratio = differing / total;\n```\n\nThe last paragraph closes it with a link to [the canary](https://github.com/stickerdaniel/sosie-canary)." },
  { key: "m59-h-and-hr", body: "# Title\n\nIntro text.\n\n---\n\n## Section\n\nSection text." },
  { key: "m60-everything-short", body: "#### Summary\n\n> **Note:** `main` is green.\n\n- [x-ray](https://github.com/stickerdaniel/sosie-canary) :mag:\n\n---\n\n~~done~~ *next*" },
];

export const FALLBACK = [
  { key: "f01-table", suite: "parity", body: "| Gate | Limit |\n| --- | --- |\n| pixel | 0.815 % |\n| height | 1 px |" },
  { key: "f02-alert", suite: "parity", body: "> [!NOTE]\n> An alert draws an octicon and a colored bar." },
  { key: "f03-task-list", suite: "parity", body: "- [x] seed the fixtures\n- [ ] capture them" },
  { key: "f04-image", suite: "parity", body: "An image: ![octocat](https://github.githubassets.com/images/icons/emoji/octocat.png)" },
  { key: "f05-details", suite: "parity", body: "<details>\n<summary>Closed details</summary>\n\nHidden text.\n\n</details>" },
  { key: "f06-kbd", element: "kbd", body: "Press <kbd>Ctrl</kbd> to continue." },
  { key: "f07-math-inline", element: "math-renderer", body: "Inline math $a^2 + b^2 = c^2$ in a sentence." },
  { key: "f08-math-block", element: "math-renderer", body: "$$\n\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}\n$$" },
  { key: "f09-footnote", element: "section.footnotes", body: "A claim with a footnote.[^1]\n\n[^1]: The footnote text." },
  { key: "f10-sup", element: "sup", body: "E = mc<sup>2</sup> uses a superscript." },
  { key: "f11-sub", element: "sub", body: "Water is H<sub>2</sub>O." },
  { key: "f12-dl", element: "dl", body: "<dl>\n<dt>Term</dt>\n<dd>Its definition.</dd>\n</dl>" },
  { key: "f13-ins", element: "ins", body: "Text with <ins>inserted words</ins> in it." },
  { key: "f14-samp", element: "samp", body: "The tool printed <samp>ok: 3 checks</samp> and exited." },
  { key: "f15-var", element: "var", body: "Set <var>width</var> to a number of pixels." },
  { key: "f16-image-broken", element: "img", body: `A broken image: ![missing card](${MEDIA}/missing.png)` },
];

export const IMAGE_ISSUE = { key: "md-issue-k", title: "Image fixtures", body: "Comments on this issue are image fixtures for sosie. Each one is test data." };

export const IMAGES = [
  { key: "i01-image-in-text", body: `Text before the image ![card in text](${MEDIA}/card.png) and text after it, long enough to wrap onto more lines at the narrow width.` },
  { key: "i02-image-alone", body: `![card alone](${MEDIA}/card.jpg)` },
  { key: "i03-gif", body: `A single-frame GIF: ![card gif](${MEDIA}/card.gif)` },
  { key: "i04-webp", body: `A WebP image: ![card webp](${MEDIA}/card.webp)` },
  { key: "i05-wide", body: `A wide image is capped at the container:\n\n![wide banner](${MEDIA}/wide.png)` },
  { key: "i06-raw-width", body: `<img width="200" src="${MEDIA}/card.png" alt="card at width 200">` },
  { key: "i07-raw-height", body: `<img height="50" src="${MEDIA}/card.png" alt="card at height 50">` },
  { key: "i08-themed-picture", body: `<picture>\n  <source media="(prefers-color-scheme: dark)" srcset="${MEDIA}/theme-dark.png">\n  <source media="(prefers-color-scheme: light)" srcset="${MEDIA}/theme-light.png">\n  <img alt="themed card" src="${MEDIA}/theme-light.png">\n</picture>` },
  { key: "i09-linked-image", body: `[![linked card](${MEDIA}/card.png)](https://github.com/stickerdaniel/sosie-canary)` },
  { key: "i10-emoji-image", body: "Custom emoji :octocat: and :shipit: sit inline with text." },
];

export const LEGACY_ISSUE = { key: "md-issue-l", title: "Legacy inline tag fixtures", body: "Comments on this issue are legacy inline tag fixtures for sosie. Each one is test data." };

export const LEGACY = [
  { key: "l01-b", body: "Text with <b>bold words from the b tag</b> in the middle, long enough to wrap onto more lines at the narrow width of the page." },
  { key: "l02-i", body: "Text with <i>italic words from the i tag</i> in the middle, long enough to wrap onto more lines at the narrow width of the page." },
  { key: "l03-s", body: "Text with <s>struck words from the s tag</s> in the middle, long enough to wrap onto more lines at the narrow width of the page." },
  { key: "l04-strike", body: "Text with <strike>struck words from the strike tag</strike> in the middle, long enough to wrap onto more lines at the narrow width." },
  { key: "l05-tt", body: "Run <tt>cargo test --workspace</tt> before you push, and <tt>sosie render in.json out</tt> to see one comment." },
  { key: "l06-tt-heading", body: "### A heading with <tt>tt</tt> and <code>code</code>\n\nA paragraph with <tt>tt</tt> and <code>code</code> side by side." },
  { key: "l07-mixed", body: "<b>bold <i>bold italic <s>bold italic struck</s></i></b>, <strong><b>strong around b</b></strong>, <em><i>em around i</i></em>, <b><tt>tt in b</tt></b>, <i><code>code in i</code></i> and <del><strike>strike in del</strike></del>." },
  { key: "l08-link-in-b", body: "<b><a href=\"https://example.com/docs\">an external link in b</a></b>, <b>[a Markdown link in b](https://example.com/guide)</b> and <i>https://example.com/plain</i> in i." },
  { key: "l11-italic-code", body: `*Emphasis with \`code\` inside*, _\`code\` as the whole emphasis_, <em><tt>tt in em</tt></em>, <i><tt>tt in i</tt></i>, <em>em around <i><code>code in i</code></i></em> and *a [link with \`code\`](https://example.com/docs) in emphasis*.\n\n${f}rst\nA line with *italic* and **bold** text.\n${f}` },
  { key: "l12-bold-italic-code", body: "### *A heading with `code` in emphasis*\n\n***`code` in strong emphasis***, <b><i><code>code in b and i</code></i></b>, <strong><em><tt>tt in strong and em</tt></em></strong> and <i><b><tt>tt in i and b</tt></b></i>." },
];

export const STRIKE_ISSUE = { key: "md-issue-s", title: "Strike line fixtures", body: "Comments on this issue are strike line fixtures for sosie. Each one is test data." };

export const STRIKE = [
  { key: "l09-strike-link", body: "<s>Struck text with <a href=\"https://example.com/docs\">an external link</a> inside</s>, <del>a [Markdown link](https://example.com/guide) in del</del> and ~~a GFM strike over [a link](https://example.com/plain)~~." },
  { key: "l10-strike-code", body: "<del>Struck text with <code>inline code</code> inside</del>, <s>an s tag with <tt>tt text</tt> inside</s>, <strike><code>code</code> at the start</strike> and ~~a GFM strike with `code` too~~." },
  { key: "l13-strike-emoji", body: "~~a :warning: shortcode~~, ~~typed 🎉 emoji~~ and [a link with :warning: inside](https://example.com/docs)." },
];

export const TABLES = [
  { key: "t01-table-align", body: "| Left | Center | Right | Default |\n| :--- | :---: | ---: | --- |\n| a | bb | ccc | dddd |\n| longer left text | mid | 12.5 | plain |\n| x | centered cell | 1,234.56 | y |" },
  { key: "t02-table-inline", body: "| Cell | Content |\n| --- | --- |\n| code | `render_markdown` and `Options` |\n| link | [the canary](https://github.com/stickerdaniel/sosie-canary) |\n| emphasis | **bold**, *italic* and ~~struck~~ |\n| emoji | :rocket: :white_check_mark: |\n| break | first line<br>second line |\n| empty |  |" },
  { key: "t03-table-results", body: "Results on the canary:\n\n| Suite | Captures | Worst capture | Pool ratio |\n| --- | ---: | --- | ---: |\n| Markdown bodies | 240 | dark-800/m09-mention | 0.3355 % |\n| Comment pages | 160 | dark-390/m02-prose-wrap | 0.2360 % |\n| Review threads | 216 | dark-390/r4-fenced-body | 0.3167 % |\n| Synthetic text | 480 | set-2/sans-prose-dark-4 | 0.8080 % |" },
  { key: "t04-table-wrap", body: "| Step | What happens |\n| --- | --- |\n| Parse | html5ever parses the body as a fragment and keeps the element names and attributes. |\n| Measure | Each column takes the widest word of its cells as its minimum and the longest line as its maximum, then the table shares the free width in proportion to the difference. |\n| Paint | Rows, borders and text. |" },
  { key: "t05-table-overflow", body: "| Path | Owner | Status | Lines | Changed |\n| --- | --- | --- | ---: | --- |\n| crates/sosie-core/src/github/markdown.rs | renderer | modified | 1797 | 2026-12-04 |\n| crates/sosie-core/tests/markdown.rs | gates | modified | 520 | 2026-12-04 |\n| tools/oracle/pages.mjs | capture | modified | 190 | 2026-12-04 |" },
  { key: "t06-table-list", body: "1. First item with a table:\n\n   | Key | Value |\n   | --- | --- |\n   | width | 800 |\n   | theme | dark |\n\n2. Second item after the table." },
  { key: "t07-table-quote", body: "> The gate limits:\n>\n> | Check | Limit |\n> | --- | --- |\n> | Line width | within 4/64 px |\n> | Block edges | within 0.5 px |\n\nA paragraph after the quote." },
];

const TIGHT = "- [x] seed the fixtures\n- [ ] capture them on every surface\n- [ ] compare each checkbox with its capture at both widths and in both themes";
const NESTED = "- [ ] release the build\n  - [x] bump the version\n  - [ ] tag the commit\n    - [ ] sign the tag\n- [x] write the notes";
const MIXED = "- [x] a finished task\n- a plain item between two tasks\n- [ ] an open task";
const ORDERED = "5. [ ] fifth step\n6. [x] sixth step\n7. [ ] seventh step";
const LOOSE = "- [x] A loose finished task.\n\n  A second paragraph inside the same task.\n\n- [ ] A loose open task.";
const FORMATTED = "- [ ] Run **tests** and `cargo fmt`\n- [x] **Deploy**\n- [ ] Read [the canary README](https://github.com/stickerdaniel/sosie-canary/blob/main/README.md), *then* drop the ~~old~~ step";
const UNDER_PLAIN = "- Parent without a checkbox\n  - [ ] Nested action\n- [x] Another action";

export const TASK_ISSUE = { key: "md-issue-i", title: "Task list fixtures", body: `The comments on this issue are task list fixtures for sosie. Each one is test data.\n\n${TIGHT}` };

export const TASK_PULL = {
  key: "md-pull-tasks",
  title: "Task list fixtures on a pull request timeline",
  branch: "fixture-task-lists",
  path: "fixtures/task-lists.md",
  content: "This file exists so that the task list pull request has a change.\n",
  message: "Add the task list fixture file",
  body: `The timeline comments on this pull request are task list fixtures for sosie. It stays open and is never merged.\n\n${TIGHT}`,
};

export const TASK_ISSUE_B = { key: "md-issue-j", title: "Task list fixtures B", body: "The comments on this issue are task list fixtures for sosie. Each one is test data." };

export const TASK_PULL_B = {
  key: "md-pull-tasks-b",
  title: "Task list fixtures B on a pull request timeline",
  branch: "fixture-task-lists-b",
  path: "fixtures/task-lists-b.md",
  content: "This file exists so that the second task list pull request has a change.\n",
  message: "Add the second task list fixture file",
  body: `The timeline comments on this pull request are task list fixtures for sosie. It stays open and is never merged.\n\n${MIXED}\n\nA plain list follows the task list:\n\n- first plain item\n- second plain item`,
};

export const KEYWORD_ISSUE = { key: "md-issue-t", title: "Closing keyword target", body: "Pull request descriptions name this issue after a closing keyword. It is test data for sosie and stays open." };

export const KEYWORD_PULL = {
  key: "md-pull-keywords",
  title: "Closing keyword fixture in a pull request description",
  branch: "fixture-closing-keywords",
  path: "fixtures/closing-keywords.md",
  content: "This file exists so that the closing keyword pull request has a change.\n",
  message: "Add the closing keyword fixture file",
  body: "The description of this pull request is a closing keyword fixture for sosie. It stays open and is never merged.\n\nFixes #24 at the start of a paragraph.\n\nA keyword wraps on the narrow page where it closes #24 on the second line.\n\nA longer sentence wraps on the wide page, and so it resolves #24 on the second line.\n\n### Fixes #24 in a heading\n\n- Resolves [#24](https://github.com/stickerdaniel/sosie-canary/issues/24) in a list item\n- A plain item\n  - fix [#24](https://github.com/stickerdaniel/sosie-canary/issues/24) in a nested item\n\n> Closed: #24 in a quote\n\n**Fixed #24** in bold, *close #24* in italics and ~~resolve #24~~ struck through.\n\n| Keyword | Issue |\n| --- | --- |\n| fixes #24 | the target |",
};

export const DESCRIPTIONS = [
  { key: "k00-task-issue-body", page: TASK_ISSUE.key },
  { key: "k10-task-pull-body", page: TASK_PULL.key },
  { key: "k20-task-mixed-pull-body", page: TASK_PULL_B.key },
  { key: "p01-closing-keywords", page: KEYWORD_PULL.key },
];

export const TASKS_ISSUE = [
  { key: "k01-task-tight", body: TIGHT },
  { key: "k02-task-nested", body: NESTED },
  { key: "k03-task-mixed", body: MIXED },
  { key: "k04-task-ordered", body: ORDERED },
  { key: "k05-task-loose", body: LOOSE },
];

export const TASKS_ISSUE_B = [
  { key: "k06-task-formatted", body: FORMATTED },
  { key: "k07-task-under-plain", body: UNDER_PLAIN },
];

export const TASKS_PULL_B = [
  { key: "k16-task-formatted-pull", body: FORMATTED },
  { key: "k17-task-under-plain-pull", body: UNDER_PLAIN },
];

export const TASKS_PULL = [
  { key: "k11-task-tight-pull", body: TIGHT },
  { key: "k12-task-nested-pull", body: NESTED },
  { key: "k13-task-mixed-pull", body: MIXED },
  { key: "k14-task-ordered-pull", body: ORDERED },
  { key: "k15-task-loose-pull", body: LOOSE },
];
