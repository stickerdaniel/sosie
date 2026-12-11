# sosie spec

This file states what the core guarantees, how each guarantee is checked, and the numbers the checks measured. The core is `crates/sosie-core`.

## Scope of the text and paint core

- Input: a paragraph of styled inline spans and inline boxes, laid out at a CSS width.
- Output: line geometry, a display list, and an RGBA pixmap, WebP or PNG at a device pixel ratio from 1 to 4.
- The core opens no file, makes no network call, and reads no clock. Every crate root carries `#![forbid(unsafe_code)]`, checked by `tools/check-forbid-unsafe.sh`.

## Output

`encode(&pixmap, Format)` writes WebP or PNG. Both are lossless and decode to the pixmap byte for byte, checked by `encoded_images_decode_to_the_pixmap`.

- WebP: VP8L lossless from image-webp 0.2.4, a Rust port of libwebp 1.6.0's lossless encoder (`github.com/marcbachmann/image-webp`, commit `f99a7c20abce962bfcc7950792fe27e1d1a9b6bc`, fetched from the fork `github.com/stickerdaniel/image-webp`). Settings: method 4, quality 75, `exact` on, so fully transparent pixels keep their RGB, near-lossless 100, fast mode off. Each side is at most 16,383 px, else `EncodeError::TooLarge`.
- PNG: 8-bit RGBA. Each row takes the filter whose bytes, read as signed, have the smallest sum of absolute values, tried in the order Up, Sub, Average, Paeth. The first filter with a sum of 0 wins at once; otherwise the later filter wins a tie. zlib-rs 0.6.9, pure Rust, compresses the filtered rows. Filtered rows of at most 256 KiB form one zlib stream at level 9. Larger ones split into 256 KiB pieces: each piece is a raw deflate stream at level 6, primed with the 32 KiB before it and ended by a sync flush, the last piece by a finish, and the pieces join into one zlib stream with the combined Adler-32. The pieces depend only on the image, so the bytes are the same for every thread count; `encode_png` uses one thread per available core. On the 432 comment page renders and the Determinism set, no PNG is more than 1 % larger than png 0.18's `Balanced` level with `Adaptive` filters, and each set is smaller in total, checked by `png_is_no_larger_than_png_balanced_on_the_page_renders` and `png_is_no_larger_than_png_balanced_on_the_determinism_set`: 15,897,944 against 16,170,164 bytes and 201,800 against 204,561 bytes. `encode_png` returns the same bytes as `Format::Png`.
- PNG fast (`Format::PngFast`, `sosie render --format png --fast`): png 0.18's `Fast` level (fdeflate) with the `Paeth` filter on every row. The 10-line bench comment is 209,886 bytes, against 112,824 bytes from `Format::Png`.
- `encode` checks the pixmap before it calls an encoder: a zero side is `EncodeError::Empty`, an RGBA length other than width × height × 4 is `EncodeError::Buffer`. An encoder failure or empty output is `EncodeError::Encoder`.
- The port computes some entropy estimates with `f64::ln`, a system libm call, for histogram counts of 65,536 and more. The raster rule that no float library call reaches the output therefore does not cover WebP bytes. The cross-platform hash gate in Determinism covers them.
- The port's SIMD kernels use `unsafe`. On x86_64 it picks AVX2 at runtime unless `IMAGE_WEBP_NO_AVX2` is set.

## Fonts

| Pack | Faces | Loading |
| --- | --- | --- |
| core | Noto Sans regular, bold, italic, bold italic; Liberation Mono regular, bold | embedded in the binary |
| emoji | Noto Color Emoji (CBDT) | host registers the bytes |
| cjk | Noto Sans CJK regular | host registers the bytes |
| arabic | Noto Sans Arabic regular | host registers the bytes |
| hebrew | Noto Sans Hebrew regular | host registers the bytes |
| monoitalic | Liberation Mono italic | host registers the bytes |
| monobolditalic | Liberation Mono bold italic | host registers the bytes |

- `assets/fonts.lock.json` pins each file by SHA-256, size and Ubuntu package version. `Fonts::register` accepts only bytes with a pinned hash and returns the pack they complete.
- A surface needs the emoji, cjk, arabic and hebrew packs by the scripts of its text, the emoji pack also for a character that among the pinned faces only Noto Color Emoji covers, such as `↩` (U+21A9), and both mono italic packs when text sits inside `code`, `tt` or `pre` and inside `em` or `i`, or inside a syntax class that GitHub draws italic. `draw::packs` returns them.
- A CSS family list keeps the names it knows and drops the rest. `sans-serif` expands to Noto Sans, Noto Sans CJK and Noto Color Emoji. `serif` maps to Noto Sans, `monospace` to Liberation Mono. In GitHub's stacks only `Noto Sans`, `Liberation Mono`, `sans-serif` and `monospace` match.
- Face choice follows CSS weight matching and the italic flag.
- Fallback runs per grapheme cluster. Clusters with emoji presentation, VS16, a keycap or a regional indicator go to Noto Color Emoji. Other clusters try the primary face, then the family list, then Noto Sans, Noto Sans CJK, Noto Sans Arabic, Noto Sans Hebrew, Liberation Mono and Noto Color Emoji. An unloaded pack is skipped. Coverage ignores U+0300 to U+036F. If no characters remain, the primary face is used without a coverage check. Otherwise, a face covers the cluster if it maps every remaining character that is not default ignorable, such as U+200C, U+200D and the variation selectors. If all remaining characters are default ignorable, as with a lone U+061C, coverage requires a mapping for each of them. If no face covers the cluster, the primary face is used.
- Synthetic bold and synthetic oblique are out of scope. Bold CJK, Arabic and Hebrew render in the regular face, and the layout carries the warning `synthetic-bold-unsupported`. Faces not in the lock are refused.

## Text layout

- Line breaking: ICU4X UAX #14 at `line-break: auto` (Normal strictness), with Blink's ASCII fast path.
- `Paragraph::word_break`: `WordBreak::Normal`, or `WordBreak::BreakAll` for CSS `word-break: break-all`. `BreakAll` adds the opportunities of Chromium 141.0.7390.37's break-all class table to the normal ones. For example: between two letters or digits, before `-`, `(` or `$` after a letter or digit, after `/`, `.`, `)`, `}`, `!` or `%` before a letter or digit, after `-` only before a digit, and never before `/` or `.`. `+` counts as a letter, U+058A, U+05BE, U+1400, U+2010, U+2E17, U+2E40 and U+2E5D as class BA as in Chromium's ICU, a combining mark keeps the class before it, and spaces, tabs and newlines take no part. A line that starts inside a word takes its first opportunity from the text from the line start on, as Chromium restarts its break iterator there: `-§`, `-ก` and `-Ö` have no break opportunity after the `-` at the start of such a line, and have one elsewhere unless a Hebrew letter comes before the `-`. `overflow-wrap: anywhere` can still split them.
- Shaping: harfrust per run of face, size, script and direction. A span boundary splits a run only when padding sits at it, so equal adjacent spans keep kerning and Arabic joining. Paint splits each shaped run back into its spans. A span piece starts at the leftmost layout position of all graphemes its glyph clusters cover, so an RTL ligature paints from its visual left edge. The CJK face gets the `chws` feature. A CJK open bracket after punctuation, and a CJK closing bracket or full stop before punctuation, lose half of their own font size in advance, at most their whole advance. Paint removes the trim on the glyph's blank side: the left of an open bracket and the right of a closing bracket or full stop. A right-to-left run mirrors brackets, so their sides swap there; full stops and commas keep theirs. A closing bracket at the end of an overflowing line loses half its size too, on any line under a wrapping strut and on a soft-wrapped line under a `pre` strut. An RTL paragraph aligns the line by its trimmed width.
- Effective size: shaping, CJK trims, vertical metrics and glyphs use the font size truncated to 1/100 px in f32, `floor(size × 100) / 100`, as Blink 141's `FontDescription::EffectiveFontSize` does. 8.5386 px becomes 8.53 px, and 10.11 px becomes 10.1 px, because 10.11 × 100 is 1010.99994 in f32. Line height uses the unrounded size. Blink caches fonts by `floor(effective size × 100)` once more, so 16.38 px shares an entry with 16.37 px, and the size the renderer saw first, also on an earlier page, wins for both; sosie uses the effective size of each run. `tests/golden/synthetic/rows` holds the Chromium rows and widths that `text_sits_on_chromiums_baseline_row_and_width_at_every_font_scale_and_dpr` checks.
- Sizes are truncated to 26.6 fixed point (`floor64(size * dpr)`). Advances come from that size, or from the strike ppem for a bitmap face. `Paragraph::advances` picks the outline advance: `Advances::Exact` scales the font units by the 26.6 size, `Advances::FreeType` takes FreeType's fixed-point `linearHoriAdvance` as Chromium does, `FT_MulDiv(units, FT_DivFix(floor(size × 64), upem), 64)`, rounded at both steps. The Markdown engine uses `FreeType`. The chart and the synthetic gates use `Exact`.
- Line fitting follows Blink: item widths rounded up to 1/64 px, a fit check with 1/64 px tolerance on every line, a reshape at each candidate break, and an `overflow-wrap: anywhere` fallback. Each line starts without that fallback and turns it on when a wrapping span or the strut applies its style on that line. An overflow in a `pre` span that starts the line therefore gets no retry. A candidate whose cut HarfBuzz marks safe to break reuses the last reshape's advances. Measuring one line's candidates reshapes at most 6 times over the normal pass and the `overflow-wrap: anywhere` pass together, and later candidates reuse the last reshape's advances. The fallback measures each prefix with the same 1/64 px tolerance. It breaks only where the white-space rules allow a break, and at the first such position when no break fits.
- `white-space`: `normal`, `pre`, `pre-wrap` and `break-spaces`, with `tab-size`. Line breaking ports Blink's `LineBreaker` from Chromium 141.0.7390.37 (`line_breaker.cc`, `shaping_line_breaker.cc`); NOTICE carries Chromium's license.
  - Items: every span gives an open and a close item that carry its inline padding, text items split at span, bidi level, tab and newline boundaries, tab runs, CR and LF items, and one item per inline box. Spaces that start the paragraph or follow a preserved newline in a `pre-wrap` or `break-spaces` span get a generated break opportunity after them and form their own item, so their width rounds up to 1/64 px on its own.
  - Lines: each line walks the items through Blink's states (continue, trailing, overflow, done) and handlers for text, trailing spaces, forced breaks, controls, inline boxes, open and close tags, overflow and rewind. After an overflow, the breaker walks back to the last break opportunity and breaks text inside an item where it may. `normal` trailing spaces collapse, `pre-wrap` trailing spaces hang, and `break-spaces` trailing spaces take space and may break after each one.
  - Opportunities: after a run of spaces, tabs and newlines (UAX #14 LB7 and LB18), after each of them under `break-spaces` (CSS Text 3), never at another control character, and else UAX #14. A space run also allows a break before a CRLF that follows it, as before a lone CR. Between `-` and a digit only when an ASCII letter or digit precedes the `-`, as Chromium 141 breaks. Never after a `-` or U+2010 that starts the text or follows a break opportunity, with any combining marks after it, before a character of class AL, AI, SA or XX; after `-` only before a non-ASCII one, because the ASCII table decides ASCII pairs. Chromium 141 keeps `a -Ödem` together this way, and `crates/sosie-core/tests/hyphen-breaks.json` holds 1,901 texts with their line starts in Chromium 141.0.7390.37. A close tag moves the opportunity of the item before it behind itself. A close tag of a wrapping span allows a break before a following space or tab; under a `pre-wrap` or `break-spaces` strut only when a space or tab also precedes it.
  - Line boxes: a line takes height when its last item carries Blink's `should_create_line_box`. Text, preserved trailing spaces, a forced break, an inline box and a span edge with padding set it, and every later item on the line keeps it.
  - A run of tabs in one span at one bidi level forms one item and rounds up to 1/64 px as a whole. In LTR its first tab, in RTL its last tab, advances to the next tab stop of the strut's font from the run's position on the line; every other tab advances by the full tab width. That position counts the padding of a span with no text only when the span's open item is on the same line. LF and CRLF end a preserved line, and one at the end of the text adds no line. A CR and an LF in different spans stay two characters with no break opportunity between them. The `overflow-wrap: anywhere` retry breaks at every grapheme boundary, so it may break between a lone CR and a CRLF that follows it. A lone preserved CR paints nothing, takes no width and adds no break opportunity. A `normal` space after a preserved newline collapses. A `normal` space at a line start, alone or after preserved CRs, paints nothing and takes no width, also when the breaker measures the line. A tab size of 0 gives a tab no advance.
  - Collapse follows Blink's `InlineItemsBuilder`: a collapsible run that holds a newline disappears when U+200B precedes or follows it, also across spans. The generated break opportunity after spaces that start the paragraph or follow a preserved newline in a `pre-wrap` or `break-spaces` span counts as a U+200B before such a run. A space that an earlier span lost this way comes back when later text or an inline box follows. An empty text span is transparent to collapsing. A collapsible space at the end of the paragraph is removed, also behind close items.
  - Padding: a span whose text collapses to nothing keeps both paddings before the next content, on the line that also holds its open or close item. The padding of a `normal` trailing space removed at a line end stays on the line.
- Font size: 0 to 256 CSS px, else `layout` returns `LayoutError::FontSize`. 256 px times the maximum dpr of 4 is 1,024 device px, the largest size the glyph raster draws. GitHub's largest text, 32 px, times D6's largest font scale, 2, is 64 px.
- Vertical metrics: ascent and descent round to whole px, as Blink's `FontMetrics::AscentDescentWithHacks` does. Above a `Paragraph::dpr` of 1, Chromium on Linux turns on subpixel positioning, and a descent that rounded down then takes 1 px from the ascent. `above = ascent + floor((line-height - ascent - descent) / 2)`. A line takes the maximum over the strut, every span with a grapheme or an open or close item on it, and the span of the preserved newline that ends it. An inline box counts as its height above the baseline.
- Line height: a unitless `line-height` multiplies the font size rounded to 1/64 px, and the product truncates to 1/64 px, as Blink 141 does in LayoutUnits (`ComputedStyle::ComputedLineHeightAsFixed` with `ComputedFontSizeAsFixed`, `MinimumValueForLength`). Inline code at 11.9 px gets 11.90625 × 1.5 = 17.859375 px.
- Bidi: unicode-bidi per paragraph, with rule L1, so tabs and the whitespace before them take the paragraph level. U+200B and other BN characters take the level of the next character before a paragraph or segment separator. A preserved CR takes the level of the next character in its span other than CR or LF, else of the previous character in its span, else of the next character, else of the previous one unless that is an LF. CRs at the end of a line with nothing after them take the paragraph level. A `normal` space removed at a line start, and the CRs before it, take the level of what follows. Runs on a line are placed in visual order. Each visual run of one span carries the span's inline-start and inline-end padding; in an RTL paragraph inline-start is on the right. A `normal` space that stays in the line results at a line end and is followed by preserved hanging whitespace forms its own run at the paragraph level, and that run carries the end padding of its span. The same holds when a CR follows that space on the line: the space takes the paragraph level and its run carries the end padding. Before an LF alone the end padding stays with the span's text. A `normal` space that the breaker skips at the end of an overflowing line, after an `overflow-wrap: anywhere` break, belongs to no line result: it takes no width, takes the level of the text before it in its span, and leaves the end padding with that text. An RTL base paragraph aligns to the right edge.

## Raster

- Glyph outlines: line and quadratic vertex y snapped to 1/4 device px, with halves rounded down the page as Skia's `SkAnalyticEdge::SnapY` does. Quadratics are chopped at y extrema and flattened with Skia's `diff_to_shift` (accuracy shift 2, 1 to 6 subdivisions).
- Coverage: analytic area coverage with 16 y-subsamples per pixel.
- Glyphs: x quantized to 1/4 device px, baseline y rounded to the device pixel.
- Mask gamma: Skia's preblend with contrast 0.2 and gamma 1.2. The table is chosen by the top 3 bits of the luminance `(r*54 + g*183 + b*19) >> 8`. The 8 tables are embedded as bytes, so no float library call reaches the output.
- Emoji: the 109 ppem CBDT strike, one 2 by 2 box mip level per halving, then bilinear sampling.
- Blending: `(s*a + d*(255 - a) + 127) / 255` per channel. The page background must be opaque.
- Clipped fills: the fill's mask and the clip's mask cover the fill's device bounds, and each pixel takes `(a*b + 127) / 255` of both.
- Open-left borders: one contour along the top, right and bottom of the rect, `width` thick, with the outer right radii fitted as for fills and the inner right radii reduced by `width`. Its mask, non-zero, times the clip's mask, as for clipped fills.
- Polygons: the polygons of one item fill as one path with the non-zero rule, so overlapping polygons blend once.
- Hatches: a clipped fill that paints only the 135° stripes of a CSS `repeating-linear-gradient(135deg, color 0 stripe, transparent stripe period)`. A device pixel paints when `((x + 0.5 - x0) + (y + 0.5 - y0)) / dpr * √2/2` modulo `period` is below `stripe`, with (x0, y0) the shape's device top-left corner. Stripe edges get no antialiasing, as in Chromium.
- Inline code backgrounds: device rows from `ceil(base - ascent - padding)` to `floor(base + descent + padding)`, horizontal edges rounded. The Markdown engine draws them as fills snapped on the page grid instead (GitHub Markdown).

## Limits

`Limits::default()` accepts a dpr from 1 to 4, a device width up to 8,192 px, a device height up to 32,768 px and up to 64M pixels. `rasterize` checks the device size with saturating arithmetic before it allocates. A size whose RGBA byte count exceeds `isize::MAX` fails with `LimitError::Bytes`. A fill mask covers only the part of a shape inside the pixmap. Glyph and emoji blits clip with saturating 64-bit spans, so a glyph at any finite position outside the pixmap is skipped. The glyph cache holds at most 12 MiB and the emoji strike cache at most 64 MiB; a cache that would exceed its budget is emptied. A failed emoji lookup is not cached. Text length has no cap yet.

Images: an encoded avatar may hold at most 5 MiB, at most 8,192 px per side and 16M pixels, and decode to at most 256 MiB (`image-too-large`). For a PNG, sosie walks the chunks without allocating and reserves the frame, its RGBA copy, a bound on png's uncounted unfiltering buffer, one output row, twice the bytes of every chunk other than IDAT for the metadata copies png keeps, and 64 KiB for the decoder setup. The decoder gets the rest as its own limit, and a budget below the reservation fails before png runs. `tests/decode_budget.rs` measures the peak allocation of each decode with a counting allocator, accepted or refused, and keeps it under the budget. PNG and JPEG decode; any other format fails with `image-unsupported`, a truncated or corrupt file with `image-corrupt`. A body image may hold at most 10 MiB, 4,096 px per side and 16M pixels. PNG, JPEG, WebP and the first frame of a GIF decode, picked by their first bytes. The renderer decodes one image at a time and each URL once per drawn size within one body. Before it decodes, it charges the decoded size its header names, a GIF's first frame included, against 256 MiB per render, and the charge stays when the decode fails. It keeps the half-size level that still covers the drawn device size, at most 64 MiB per render. A review's body and threads share both budgets. An image past a limit, or drawn wider or taller than 32,768 device px, draws as absent. The 32,768 device px bound is the same in the CLI and in the browser, which caps its output height at 16,384 device px.

## Chart

`chart::render` draws one bar per metric from a `Chart` at a whole CSS width W and returns the display list with the indices and line counts of wrapped names. The reference uses W = 814 px. Colors are 12 of the `@primer/primitives` 11.10.0 tokens in `assets/primer-tokens.json`; `node tools/extract-tokens.mjs` refreshes the file from npm, and a test compares it with `Palette::LIGHT` and `Palette::DARK`. Text uses the primer system font stack, which resolves to Noto Sans.

- Box: a 1 px `borderColor-default` border with radius 6, on `bgColor-default`. Content starts 17 px inside each side.
- Header, only for a non-empty title: 12 px padding above and below, 14/21 px text at weight 600 wrapped at W - 34, a `bgColor-muted` background with top radii 5, and a 1 px `borderColor-default` bottom border.
- Row: one per metric, 10 px padding above and below, and a 1 px `borderColor-muted` top border on every row after the first. Four columns with 16 px gaps: name 250 px, track, value 150 px and change. Each cell is centered vertically in the row's content height, the tallest of its cells.
- Name: 14/21 px at weight 600 in `fgColor-default`, wrapped at 250 px. A wrapped name makes its row taller, and `render` reports it.
- Track: 10 px high, radius 6, which CSS fits to 5, in `bgColor-neutral-muted`, W - 482 px minus the change column wide. Metrics whose units match after white space collapses share one scale: the largest |before| or |after| among them. A chart that mixes ms, kB and a score draws each unit at full length. Segments are rectangles clipped by the track's rounded rect.
- Decrease, |after| < |before|: a solid tone fill from 0 to max(|after|, 0.5 % of the track), then the removed part from |after| to |before|: a 1 px open-left outline of the tone fill at 55 % alpha with right radii 6, and inside it a hatch of 3 px tone fill at 45 % alpha and 3 px clear with right radii 5. The stripes start at the outline's inner top-left corner, so they never cross the outline, and the removed part has no edge toward the solid fill. Increase: a solid `borderColor-emphasis` segment from 0 to |before|, then a solid tone fill from |before| to |after|. Equal magnitudes: one tone fill from 0 to max(|before|, 0.5 % of the track). The tone fill is `bgColor-success-emphasis`, `bgColor-danger-emphasis` or, at 0 %, `borderColor-emphasis`.
- Value: 12/18 px, right-aligned in 150 px: `format_value(before, "")` in `fgColor-muted` at weight 400, a drawn arrow, then `format_value(after, unit)` in `fgColor-default` at weight 600. The arrow's 18.75 px advance counts toward the 150 px.
- Arrow: an inline box 18.75 px wide with 5 px on each side of the ink. The ink is 8.75 px long in `fgColor-muted`, filled as three quads: a shaft 0.95 px thick and two arms at 45° whose outer edges run 3.35 px back and 3.35 px up or down from the tip. Each arm is 0.95 px thick, so its horizontal width is 0.95 × √2 px. The shaft's center lies 4.25 px above the baseline. The numbers come from U+2192 in the 12 px system font of the design mock at dpr 2: ink 8.42 px to the blunt tip and 8.68 px to the miter point, stroke 0.96 px, arms reaching 3.37 px above and 3.35 px below the center, center 4.23 px above the baseline, and 5 px of ink gap on each side.
- Change: 14/21 px at weight 600 in the tone's text color, right-aligned and ending at W - 17. The column is as wide as the widest change of the chart and at least 64 px.
- Width: W from 646 to 4096 CSS px. 646 = 34 + 250 + 150 + 64 + 3 × 16 + 100 leaves a 100 px track beside a 64 px change column.
- Height: 1 + header + rows + separators + 1, with each row 20 + its content height. A one-line row is 41 px. The reference input of four metrics with a title is 814 by 215 CSS px.
- Formatting: `format_value` matches `Intl.NumberFormat('en-US', { maximumFractionDigits: 2 })` with U+2212 as minus. It rounds the decimal that JS `Number.prototype.toString` picks: the shortest round-trip digit count, and of those the decimal nearest the binary value, ties to even. The value text collapses whitespace runs to one space and trims both ends, as `white-space: nowrap`, and stays on one line. `percent_change` rounds the exact binary value to 0 digits at 10 % or more and to 1 digit below, ties away from zero, as `toFixed`. `tests/chart-format.json`, generated by Bun from the JS functions, pins both.
- Tone: neutral at 0 %, success when the sign of the change matches `lower_is_better`, danger otherwise.
- Errors: no metrics, an empty name, a non-finite value, before 0, a change that is not finite or reaches 1e21 (JS would switch to exponent notation), W outside 646 to 4096 CSS px, a dpr 2 surface beyond `Limits::default()`, a title or name line wider than its width plus the line breaker's 1/64 px tolerance, a value wider than 150 px, and a change column that leaves the track below 100 px. A metric error carries the metric index.
- Warning: `sosie chart` prints one stderr line per wrapped name, still writes both files and exits 0.
- The Chromium gates do not cover charts. Tests check the geometry against numbers derived from the CSS.

## GitHub Markdown

`github::render_markdown(fonts, body_html, options)` draws the HTML that GitHub serves for a comment body (`body_html`). html5ever parses it as a fragment. The result holds the display list, a report (width, height, warnings, clipped lines) and the block and line geometry the gates compare.

- Options: width 200 to 2,000 CSS px, dpr 1 to 4, font scale 0.5 to 2, theme light or dark, `page_y` from 0 to below 1. Each value outside its range fails with its code: `width-out-of-range`, `dpr-out-of-range`, `font-scale-out-of-range`, `page-y-out-of-range`.
- Input limits: at most 1 MiB of HTML (`html-too-large`, checked before parsing) and an element depth of at most 128 (`nesting-too-deep`, checked after every 512 bytes of parsing, so a deeper body stops the parse early). The output limits of Limits apply to the drawn surface (`output-too-large`).
- Blocks drawn: `p`, `h1` to `h6`, `ul`, `ol`, `li`, `blockquote`, `hr`, `pre`, `div.markdown-alert`, `table` with `thead`, `tbody`, `tfoot`, `tr`, `th` and `td`, and the `div.Box` of a permalink snippet. An empty block without padding or border lets its margins collapse with the margins around it, as the empty `p` that GitHub puts after a permalink snippet does. Inline: `strong`, `b`, `em`, `i`, `del`, `s`, `strike`, `code`, `tt`, `a`, `g-emoji`, `br`, `span`, and `img` with its bytes. Top-level lists draw disc and decimal markers, a list inside a list circle and lower roman, deeper lists square and lower alpha.
- Headings: the `.3em` bottom padding of `h1` and `h2` is 0.3 times the heading's scaled font size, truncated to 1/64 px, as Blink 141 converts a fixed length with `LayoutUnit(float)` in `MinimumValueForLength`. At font scale 1, an `h1` gets 8.390625 px, an `h2` 6.296875 px; at 1.875, an `h1` gets 15.75 px. `tests/fixtures/github/heading-padding.json` holds Chromium's heading heights at 159 font scales from 0.5 to 2.
- Code blocks: the `pl-*` classes of GitHub's highlighter map to the prettylights tokens of `assets/primer-tokens.json`, with the class map of github-markdown-css 5.9.0.
- Tables: GitHub lays a table out as a block of `width: max-content; max-width: 100%` with collapsed 1 px borders. Each column's minimum is its widest unbreakable run plus padding and border, its maximum its widest unwrapped line. A table whose maximum fits takes the maximum widths; otherwise each column gets its minimum plus a share of the free width in proportion to its maximum minus its minimum, in 1/64 px, with the rest on the last column, as in Blink's `DistributeInlineSizeToComputedInlineSizeAuto`. `th` is bold and centered, cells take `align` or `style="text-align: …"`, cell text is vertically centered in its row, and every even body row takes the muted background. Row groups draw in source order, and every row draws borders for as many cells as the widest row holds; Chromium moves a `tfoot` below the body and draws no borders for missing cells. GitHub's pipe tables give every row the same cells and no `tfoot`. A list marker beside a table that starts its item takes the first row's bottom content edge as its baseline, and a disc, circle or square sits as many px higher as the subpixel ascent of its font is below the whole-pixel ascent, 1 px for Noto Sans at 14 px and a dpr above 1; `tests/fixtures/github/table-markers.json` holds the Chromium rows that `a_list_marker_sits_on_the_first_table_row_baseline` checks.
- Overflow: GitHub scrolls a code block, a table or a diff row wider than its box, and the page shows the left part. sosie draws that view: the content is clipped at the box edge, each clipped line counts in `clipped_lines`, and the render adds the warning `overflow-clipped` with the element `pre`, `table` or `diff`.
- Any other element draws its text content in the style around it: a block as one paragraph, an inline element as one run. It adds the warning `unsupported-element` with the element name, and for a `div` or `section` its first class. Inside a code block every element except `span` and `code` adds the warning. Inline `code` draws all its text as one padded box; each element inside it except `span` adds the warning. An `img` or `picture` without decoded bytes for its selected source draws its alt text and adds `missing-media`. When its host answered with an error, or its bytes are corrupt or in no image format, and the `img` has no `width` or `height`, Chromium's 16 px broken-image icon comes first, its top on the top of the line's strut. An SVG image draws its alt text alone. The 12 fallback fixtures (broken image, details, kbd, inline and block math, footnote, sup, sub, dl, ins, samp, var) check this code.
- Every element of a drawn fragment ends in one recorded outcome: drawn, consumed by the parent that draws it, or a fallback with its warning. An element whose tag, class, attribute value, parent or child order is not in the [Markup](#markup) table adds `unknown-element`, also when sosie draws it. Diff and suggestion rows are checked before their spans are read, in `sosie resolve` and in `render`.
- Layout runs left to right. The adapter reads no `dir` attribute, so a right-to-left body keeps its list markers, indents and quote borders on the left. A block whose resolved direction is right to left adds `rtl-unsupported`. The direction follows HTML: `dir="rtl"` and `dir="ltr"` set it, `dir="auto"` takes the first character of bidi class L, R or AL outside descendants with their own `dir` and is left to right without one, and an element without `dir` takes its parent's direction.
- Images: an `img` with decoded bytes is an inline box at its natural size, sized by its `width` and `height` attributes and by GitHub's `max-width: 100%` and `max-height` style, capped at its container, with its bottom on the baseline. An emoji image (`img.emoji`) aligns its top with the top of the text. A `themed-picture` draws the `source` whose `prefers-color-scheme` matches the theme, else its `img`, also when another theme's source has bytes. The image keys are the URLs without their query.
- `page_y` is the fractional page y of the surface's top in CSS px. Chromium rounds paint positions on the page grid, so the page gate passes the y of the captured body. A standalone render uses 0.

| Rule | Status | Evidence |
| --- | --- | --- |
| Fonts, sizes, line heights, margins, paddings, borders, radii and colors of each element | captured | `crates/sosie-core/rules/github-web.json`, computed styles from 8 github.com pages in 4 variants by `tools/oracle/capture-rules.mjs`; `tools/oracle/gen-rules.mjs` writes `src/github/rules.rs`, CI checks it is current. Every captured `h6` is a last child, so h6 takes the bottom margin that h1 to h5 share |
| `pl-*` class to token | source | github-markdown-css 5.9.0, `github-markdown.css` |
| Alerts: padding 8 px by 16 px, the quote border width, a 16 px bottom margin, a title row of weight 500 and line height 1 with the 16 px octicon of the kind, drawn from a built-in path, 8 px before the text, both centered on the row; border and title colors are the `borderColor-*-emphasis` and `fgColor-*` tokens of `assets/primer-tokens.json` for accent (note), success (tip), done (important), attention (warning) and danger (caution) | source, captured | github-markdown-css 5.9.0, `.markdown-alert`; computed styles on github.com on 2026-12-04 in `tests/fixtures/github/alerts.json`; the `f02-alert` page captures |
| Tables: cell padding 6 by 13 px, 1 px collapsed borders in `borderColor-default`, `th` weight 600, even body rows in `bgColor-muted`, 16 px bottom margin; column widths from Blink's auto table layout; the content box of a cell starts 1 px plus its padding right of its column edge | source, captured | github-markdown-css 5.9.0, `.markdown-body table`; Blink `core/layout/table/table_layout_utils.cc`, `DistributeInlineSizeToComputedInlineSizeAuto`; computed styles in `crates/sosie-core/rules/github-web.json`; the `f01` and `t01` to `t07` page captures |
| Text y: the top of the text's parent box, the line box or a `code` box, rounds to whole CSS px on the page, then the integer ascent is added | source, probe | Blink `PhysicalBoxRect`, `core/paint/text_fragment_painter.cc:60` to 87, parent offset `core/paint/box_fragment_painter.cc:735` to 747 and 2096 to 2108; reference probe: 16 of 16 predicted glyph rows |
| Glyph row `floor(y × dpr + 0.5)`, glyph x in 1/4 device px | source | Skia `5eefbe51`, `src/core/SkGlyph.cpp:690` to 715, `src/core/SkGlyphRunPainter.cpp:125` to 150 |
| Glyph edge y snapped to 1/4 device px with halves rounded down the page | source, captured | Skia `5eefbe51`, `src/core/SkAnalyticEdge.h:52`; `tests/golden/synthetic/rows`: 1,248 of 1,248 first rows |
| Each inline item starts at the sum of the earlier items' widths, each rounded up to 1/64 px, with FreeType advances | source, probe | Blink `ShapeResult::SnappedWidth`, `platform/fonts/shaping/shape_result.h:173`, `core/layout/inline/line_breaker.cc:1437` to 1454; reference probe: `del` starts at 84.671875 and 203.296875 px |
| Underline at ascent + round(`text-underline-offset`), thickness `floor(size / 10)` at least 1 px, y snapped with `floor(y + 0.5)` on the page grid. Each line starts at the text top of the run it crosses. An underline takes its color from its link and its size and ascent from the run. A `g-emoji` is an inline block on github.com and takes no line-through or underline from its parents. A `pl-corl` span in a code block, diff row or suggested change has `text-underline-offset: auto`. Its underline sits at ascent + max(1, ceil(size / 20)) in its token color, on every line it wraps to. On github.com the underline has gaps around descenders; in sosie it has none | source, probe, captured | Blink `core/paint/text_decoration_info.cc:79`, `core/paint/decoration_line_painter.cc:19` to 27, `core/layout/text_decoration_offset.cc:16` to 34 and 105 to 108; computed styles and underline pixels on github.com on 2026-12-10 in `tests/fixtures/github/corl-underline.json`, which `corl_underlines_draw_like_github` checks |
| Line-through at 2 × ascent / 3 − max(1, size / 10) / 2 below the text top of the run it crosses, thickness `floor(size / 10)` at least 1 px. The text top is the parent box top rounded on the page plus the run's offset in it; the line's y is that value plus the offset, snapped with `floor(y + 0.5)` on the page, so a line at exactly half a pixel goes down. A line-through takes its color, size and ascent from its `del`, `s` or `strike`, also over a nested link or inline code. An inline `code` whose parent is `del`, `s` or `strike` inside a `del` draws a second line-through from its own font (`.markdown-body del code { text-decoration: inherit }`) | source, captured | Blink `core/paint/text_fragment_painter.cc:78` to 81, `core/paint/text_decoration_painter.cc:102` to 108, `core/paint/text_decoration_info.cc:207` to 272, 400 and 464 to 485, `core/paint/decoration_line_painter.cc:23` to 27; `tests/golden/synthetic/strike`: 1,908 of 1,908 cases |
| Disc, circle and square markers in CSS px: `offset = A * 2 / 3` with `A` the text's integer ascent, size `(offset + 1) / 2`, x `content - offset - 7`, y `text top + 3 * (A - offset) / 2`, the rect snapped to whole CSS px on the page. Every pending marker sits on the first line laid out inside its item, also when that line is in a nested list. When an item's children give no line, every pending marker sits on an empty line at the item's top, and the item is at least that line tall | source, probe | Blink `core/layout/list/list_marker.cc:400` to 463; reference probe at dpr 1, 2 and 4 and font scales 0.5, 1 and 2: same CSS position at every dpr |
| Inline code backgrounds, block fills and borders snap to whole CSS px on the page | probe | reference probe: code background rows 48 to 85 for layout 48.97 to 86.47 |
| Commit links: `a.commit-link` and its `tt` take weight 400 and the link color, also inside `strong` and headings; the `tt` keeps the inline code box, and the link's underline runs under it | source, captured | `.commit-link { font-weight: normal }` on github.com; computed styles on github.com on 2026-12-10 in `tests/fixtures/github/commit-links.json`, which `commit_links_draw_like_github` checks |
| Permalink snippets: GitHub's `body_html` holds a `div.Box` with the file, the line range, the short SHA and each highlighted line for a link to lines of a file, also in the `POST /markdown` answer, so a render needs no extra call. sosie draws it as GitHub does: 8 px vertical margin, a 1 px `borderColor-default` border with radius 6, a header in `bgColor-muted` with 8 by 16 px padding and a 1 px bottom border, the file link at 12 px weight 600 and the range at 12 px in `fgColor-muted` with the SHA link in mono at 90 % in `fgColor-default`, line height 1.25; one 20 px row per line with a line number column of at least 50 px and 16 px padding, numbers right-aligned in `fgColor-muted`, code at 12 px mono with an 8-space tab, unwrapped and clipped at the box edge with `overflow-clipped` for `table`; a 1 px border under the rows | captured | computed styles and boxes on github.com on 2026-12-12 at 390 and 800 px in light and dark in `tests/fixtures/github/permalink-snippet.json`, which `permalink_snippets_draw_like_github` checks |

## GitHub comment

`github::render_comment(fonts, comment, options)` draws a whole timeline comment: the border box, the header with avatar, author, relative time and badges, and the body through `render_markdown` at the box width minus 34 px. `options.width` is the page width, from which the box width follows GitHub's layout: below 768 px the page width minus 32 on both pages; from 768 px the page width minus 312 on an issue page and minus 384 on a pull request page. `tests/fixtures/github/box-widths.json` holds the widths of an issue comment, a pull request comment, a whole review and its review thread measured on github.com at 543, 544, 600, 700, 767 and 768 px, and `boxes_are_as_wide_as_github_draws_them_around_the_544_and_768_px_steps` compares them with `render_comment`, `render_review` and `render_thread` within 0.5 px.

- Issue page: a header on the subtle canvas with a 24 px circular avatar at x 9 and its 1 px ring, centered in the header's height, the author at x 41 in 14 px weight 500, then a footer: the time label in the `micro` format ("4h ago") and, for a comment an app posted (`performed_via_github_app`), " – with " and the app's name in `fgColor-accent` with an underline, all 12 px below a 768 px page, else 14 px. The badges are 12 px labels 8 px apart, right-aligned at W minus 37. The footer follows the author 3.6 px apart on the author's row when both fit the author column, else it takes the next row and wraps in the column's width. The time label stays on one line, as GitHub's `relative-time` sets `white-space: nowrap`, and runs past a narrower column. The author column is half the width right of the avatar below a 544 px page and the width left of the badges and the menu below 768 px. From 768 px it is as wide as the author and the footer, and when the row overflows, the avatar and the column shrink in proportion to their widths, as GitHub's flex items do. A one-row header is 37 px high and the body starts at (17, 54); each further row grows the header and moves the body down.
- Pull request page: the header row wraps; it holds the author in weight 600, "commented" and the underlined time label in the relative format ("4 hours ago"). Badges hide below a 544 px page. No avatar is drawn at 390 to 1,011 px; from 1,012 px the page shows the avatar in a column outside the box, which sosie leaves out with the warning `avatar-column-unsupported`.
- The time label follows `relative-time-element` 4.4.8 to 5.3.1, which github.com ships: 21 to 35 hours read as yesterday and 36 hours as 2 days, whatever the UTC date; a future time less than a month ahead reads as 1 minute ago in the micro format, 30 days or more read as a date.
- Badges come from the author association: `Owner`, `Member`, `Collaborator` or `Contributor`, `Bot` for an app, and `Author` for the issue author.
- Edited marker: `Comment::edited` draws GitHub's edit history button after the time label on a pull request page: a bullet, " edited " and the 16 px `triangle-down` octicon at `vertical-align: middle`, 14 px on 21 px lines in `fgColor-muted` (`#59636e` light, `#9198a1` dark), without underline. It is one flex item 4 px after the time label, and it starts the next row at the header's left edge when it does not fit. With Noto Sans it is 70.234 px wide. An issue page draws "Last edited by" and the editor's login instead, as the next item describes. `tests/fixtures/github/edited.json` holds the marker's rects, colors and caret read from github.com at 390 and 800 px in light and dark on 2026-12-11, also with a long login and with labels.
- Last edited marker: on an issue page, `Comment::editor` draws GitHub's edit history button left of the badges: "Last edited by " in 12 px weight 500 and the editor's login in weight 600 on a 19.5 px line in `fgColor-muted`, then 4 px apart the 16 px `triangle-down` octicon, in a 28 px button with 9 px before the text and 5 px after the caret. The button belongs to the right block, so it narrows the author column below 768 px, and from 768 px the avatar and the column shrink by its width. Below 544 px the author column keeps half the width, the button runs left, and GitHub's `EditsContainer` clips its text and the caret's triangle to the space from 8 px after the author column to the badges; sosie draws no button when that space is empty. An edited comment without an editor draws no marker and adds `header-special-unsupported` with the element `edit-history`. `tests/fixtures/github/last-edited.json` holds 45 headers measured logged out on github.com in the reference Chromium, with equal layout in light and dark: a 4- and a 34-character author with a 7- and a 34-character editor, each with no badge, `Member`, and `Member` and `Author`, at 330, 390, 600 and 800 px. `an_issue_comment_draws_last_edited_by_where_github_draws_it` compares the button, the header, the avatar, the author, the menu and the badges within 0.5 px, the visible part of the caret within 1 px and the text color. `a_narrow_issue_header_paints_nothing_of_the_marker_left_of_its_container` rasterizes each header below 544 px with and without the marker and compares the pixels left of the `EditsContainer`. From 544 px the fixture leaves out a 34-character editor beside Member and Author, which leaves the author column at most 14 px wide: at 800 px GitHub runs the badges and the menu past the header, and at 600 px GitHub breaks a 34-character author into 25 lines and sosie into 26.
- Bot authors: on a pull request page, in a review summary and in a review thread, a bot's login drops its `[bot]` suffix and the `Bot` label follows it inline after a space, 1 px below the top of the 21 px line; the other badges stay on the right. The login wraps anywhere, as the class `css-overflow-wrap-anywhere` sets, in the width left of the badges and the menu, and the time label then takes the next row. A review thread draws a bot's avatar as a square with a 6 px radius, as GitHub's `avatar` class without `circle` does. An issue page drops the suffix too and draws the `Bot` label 4 px after the login, centered on the login's lines; the login then wraps anywhere in the author column, and the avatar stays a circle. `tests/fixtures/github/author-header.json` holds 116 headers measured logged out on github.com in the reference Chromium at 390 and 800 px, and issue comments also at 600 px, equal in light and dark: thread comments, pull request comments and issue comments of a bot and of a 34-character login with each set of `Contributor`, `Member`, `Owner` and `Author`, and the review summary line of both. The bot's issue comments carry " – with GitHub Actions". `author_headers_sit_where_github_draws_them` compares the login lines, the `Bot` label, the time label, the app name, the badges and the avatar within 0.5 px, and `header_labels_never_cover_the_author_or_the_time_at_any_width` renders these headers at every third width from 200 to 1,000 px, an issue comment from 544 px, and allows a 1 px touch, as between a login line and the time below it on GitHub. Below 544 px GitHub's issue page lets wide badges run left over the author column, and sosie draws them the same way. `an_issue_time_label_is_12_px_below_a_768_px_page_and_14_px_from_it` checks the time label's font size from 390 to 800 px.
- A comment on an issue page without avatar bytes draws a placeholder circle and adds `avatar-missing`. The avatar decodes under the image limits, scales bilinearly and is clipped to the circle.
- Reactions: `Comment::reactions` holds the count of each of GitHub's eight reactions. A pull request page draws them as a row 16 px below the body, at the body's left edge, and the box grows by the 26 px row and 16 px below it. Each reaction with a count above 0 draws a 26 px pill in the order 👍 👎 😄 🎉 😕 ❤️ 🚀 👀, 4 px apart, with a 1 px `borderColor-default` border, the 12 px emoji image at (7, 6) and the full count, such as 1237, in 12 px `fgColor-muted` text at x 27; the pill is 36 px plus the count's width. The images are GitHub's own fallback PNGs for these emoji, kept as near-lossless WebP in `assets/github/reactions`. When the pills would take more than 40 px of height in the row's width, the box width minus 18, sosie follows the script on GitHub's page: it keeps the pills that fit, in order, into 70 % of that width minus the 80 px of an "All reactions" link in 14 px `fgColor-accent` weight 500, and draws the link 4 px after the last pill kept. An issue page draws a Primer bar 12 px below the body instead: 28 px pills filled #eff2f5 in light and #212830 in dark, with the emoji as 12 px text, a 4 px gap in both directions and wrapping, and the box grows by the bar's height. Neither page draws the add-reaction button, which GitHub shows only to signed-in viewers. `tests/fixtures/github/reactions.json` holds 34 rows of comments, review bodies, threads and issue comments measured on github.com at 390 and 800 px, and `reaction_rows_sit_where_github_draws_them` compares each pill and link within 0.5 px.
- Linked comment: `options.linked` draws the comment as GitHub draws the target of a link. The box gets a 1 px ring outside its border, `box-shadow: 0 0 0 1px` in `fgColor-accent` (`#0969da` light, `#4493f8` dark) with radius 7, and the surface grows by 1 px on each side to hold it. On a pull request page the border also takes `borderColor-accent-emphasis` (`#0969da` light, `#1f6feb` dark), as the rule `:target .timeline-comment` sets; an issue page keeps the default border. `tests/fixtures/github/outline.json` holds the ring and border colors and edge pixels read from github.com at 390 and 800 px in light and dark on 2026-12-10.
- `Origin::MarkdownEndpoint` marks HTML from `POST /markdown`. GitHub wraps a bare `pre` in a `snippet-clipboard-content` block when it posts a comment, so with this origin a bare `pre` keeps its bottom margin.

## GitHub review

`github::render_thread(fonts, author, created_at, now, thread, options)` draws one review thread as the Conversation tab of a pull request page shows it. `github::render_review(fonts, review, options)` draws a whole review: the summary line, the optional body, and each thread. Both take the pull request page's box width (GitHub comment).

- Thread box: 40 px inside the review's timeline item, 16 px between threads, a 6 px radius. The header holds a chevron and the path at x 45 on the subtle canvas. The path is 12 px mono on 18 px lines with `white-space: normal` and `word-break: break-all`, as GitHub's `wb-break-all` link: it fills a box 15 px narrower than the header's inner width right of x 45, 8 px less than the text column for the link's right margin, and takes as many lines as it needs. The chevron stays at the top of the header. A range adds the label row "Comment on lines +16 to +18", 35 px tall.
- Thread state: a thread may carry the label "Outdated" (`fgColor-attention` text, `borderColor-attention-emphasis` border) or "Resolved" (muted text, default border), a 20 px pill 8 px right of the path, or on its own line below the path when the two do not fit in one line or the path takes more than one, as GitHub's wrapping flex row places it. A collapsed thread draws its header alone, with the chevron pointing right, as GitHub loads a resolved thread on the pull request page.
- Replies: each reply of a thread follows the first comment in the same box with its own avatar, author, time label, badges and body. The first comment has 16 px above its header and 8 px below its body, a reply 8 px above and the last one 16 px below. A 3 px line in the header color runs 31 px below the top of each comment but the last, 23 px right of the box edge, under the avatars. These numbers come from read-only captures of github.com at 390 and 800 px in light and dark (`vercel/next.js` pull request 103084, `cli/cli` pull request 15223, `renovatebot/osv-offline` pull request 2084, 2026-12-10).
- Edited marker: the first comment and each reply of a thread draw the marker of GitHub comment when GitHub reports an edit, as a flex item after the time label. The review body box draws it after "left a comment".
- Review body header: a wrapping flex row with a 4 px gap, as GitHub's `d-flex flex-wrap gap-1`, holds the 24 px avatar with its 8 px margin below a 768 px page, the author, "left a comment" and the edited marker, each centered in its row. An item that does not fit starts the next row. An author wider than the row takes a row alone and wraps anywhere, and "left a comment" wider than the row takes a row alone and wraps between words. The badges and the menu stay in the first row, the badges 9 px below the header's top, as GitHub's `flex-items-start` header places them. `tests/fixtures/github/review-header/flex-wrap.json` holds these items and the badges for 44 headers read on github.com at 200, 390 and 800 px: five logins, with and without labels and marker.
- Reactions: the review body box draws its row as a pull request comment does, 16 px below the body. The first comment and each reply of a thread draw it 8 px below their body at the body's left edge, with the body's width for wrapping, and the comment grows by the row. A collapsed thread draws no reactions.
- Diff rows: two 50 px number columns, then the marker at x 8 and the code at 12 px mono with a 4-space tab, 22 px from the column edge. A row is 20 px tall, a hunk header 28 px. Line numbers on addition and deletion rows use the default foreground, on context rows the muted one. GitHub gives a file the `soft-wrap` table when a Linguist language with `wrap: true` claims its path, by path alone: a language that lists the exact file name decides, else the longest extension, case-insensitive, that any language lists, and that extension wraps when any of its languages wraps. `CMakeLists.txt` stays on one line, because the CMake language claims it, while `LICENSE`, `.mdx`, `.rst`, `.adoc`, `.tex`, `.org` and `.1` wrap, and so does an Apex `.cls` file, because TeX also claims `.cls`. `tests/fixtures/github/soft-wrap.json` holds 74 threads on 45 file kinds of public pull requests, read logged out by `tools/canary/record-soft-wrap.mjs`, and a test renders each path and compares the wrap. `tools/extract-soft-wrap.mjs` writes the 40 file names and 95 extensions that decide from `linguist-languages` 9.5.0 to `crates/sosie-core/src/github/soft_wrap.rs`; Linguist's `main` gives the same tables. Rows of such a file wrap with `white-space: pre-wrap` from the rule `.soft-wrap .blob-code-inner` and `overflow-wrap: anywhere` from the rule `.blob-code-inner`, both in the captured `global-0205e15f8e92a107.css` (SHA-256 `c7c140cc6157f4ec7d9c5146d5e9e9736abb3dcd8b8ac15eaef2ee7bf07cabe1` in all four capture variants), with 4-space tabs, and continuation lines carry no number. Every other row has `white-space: pre`, stays on one line and is clipped at the inner edge of the thread's border, as the captures show: in `r2-long-range` and `r4-short` at 390 px, Chromium draws text into the last CSS pixel inside the 1 px border. Each clipped row counts in `clippedLines`. GitHub's page draws no "No newline at end of file" row, so sosie draws none.
- Word marks: a marked word keeps the base foreground on a 3 px rounded fill. Marks that touch within 1/64 px merge into one box, as GitHub rounds only the ends of a run of `x` spans. `marks::word_marks` derives the marks of a changed row pair: it trims the common prefix and suffix on single-character tokens, then diffs the middle with runs of `-+*/=<>!&|%^~` as one token, by patience diff without spaces as anchors and without a longest-common-subsequence fallback. On the canary it reproduces 18 of 18 diff rows and 32 of 34 suggestion pairs; the two others are the fallback fixtures. `sosie-resolve` adds `suggestion-word-marks-approximate` when the marks of a suggested pair cover more than 40 % and less than all of its deleted row: the two misses mark 46 and 68 %, the parity pairs at most 37.5 %.
- Suggested change: a box with the header "Suggested change", the deleted rows, then the added rows, 18 px per line at 12 px mono with an 8-space tab. Each suggested line takes the syntax classes of its own highlighted block, as on GitHub's page. A suggestion on a whole file pairs its empty deleted row with the first added row only. GitHub's suggestion row of a single deleted comment line has no classes while `POST /markdown` gives `pl-c`, so `sosie-resolve` adds `suggestion-highlight-approximate` to a suggestion without added lines whose deleted line is wholly a comment.
- Summary line: a 32 px badge with the event's octicon (`eye` for `COMMENT`, `check` for `APPROVE`, `file-diff` for `REQUEST_CHANGES`), the author, the action ("reviewed", "commented" when the reviewer wrote the pull request, "approved these changes", "requested changes"), the time label and the "View reviewed changes" button. The canary holds `COMMENT` reviews alone, so `APPROVE` and `REQUEST_CHANGES` follow read-only captures of other public pull requests and add `review-summary-derived`.
- Linked thread: `options.linked` in `render_thread` draws the 1 px `fgColor-accent` ring with radius 7 around the first comment, as GitHub's rule `.review-comment:target` does. The comment spans the thread's inner width, from 16 px above its header to the top of the first reply, 8 px below its body or reaction row, or to the thread's inner bottom without replies, and the ring covers the thread border on both sides. The thread keeps its size.
- Linked review: `options.linked` in `render_review` draws the body box with a `borderColor-accent-emphasis` border and caret and the `fgColor-accent` ring outside it, and the surface grows by 1 px on the left and right. The ring encloses the body's reaction row. A review without a body draws no ring, as GitHub outlines nothing for it.
- Limits: each HTML field, the body and each diff or suggested row, holds at most 1 MiB (`html-too-large`) and nests at most 128 elements (`nesting-too-deep`). Before layout the diff rows are charged their minimum height, 20 px a row and 28 px a hunk header, against the output limits.
- A review of more than `VERIFIED_THREADS` (10) threads draws every thread and adds `review-size-unverified`: the canary measured GitHub's page up to 10 threads per review.

## Resolve

`sosie-resolve` turns a spec (`repo`, optional `issue`, `body`, optional `preview` with `login`, `author_association`, `created_at`, `now`) into resolved JSON through an injected `Fetch`, `Cache` and `Clock`. Without `issue` it checks that the context repository exists, then renders the body. With `issue` it reads the issue for the page kind and its author, reads the user (`preview.login`, a bot login such as `dependabot[bot]` included, else the token's user; without both it fails with `login-required`), takes the avatar at 48 px for an issue page, and renders the body with `POST /markdown` in `gfm` mode with the repository as context. The association badge follows `preview.author_association` alone; without it no association badge is drawn and the report warns `author-association-unknown`. A body with a CommonMark fenced block (read by pulldown-cmark, so a quote or a list ends its fence and an indented fence is code) whose info string is not `suggestion` or `txt`, and whose answer has no `<span class="pl-`, is rendered once more; a second loss adds `highlight-unavailable`. Every answer must fit the render limits: HTML up to 1 MiB, the avatar up to 5 MiB, the resolved JSON up to 32 MiB (`resolved-too-large`). Any answer outside 200 to 299 fails with `github-status` and the HTTP status. The result records calls, milliseconds, context, origin and warnings. A spec has no reactions.

A spec with `pr` resolves a review (`event` and `comments`) or, with `path`, `line`, `subject_type` or `in_reply_to`, one review comment. A review without `event` or with an empty one fails with `pending-review-unsupported`, and a spec with `in_reply_to` with `reply-unsupported`. `sosie-resolve` reads the pull request and fails with `stale-commit` when `commit_id` is not its head. It reads the changed files with their patches and places each comment in the diff: `path-outside-pull`, `file-without-patch`, `line-outside-diff`, `range-across-hunks` and `range-reversed` name the comments GitHub would refuse. A one-line comment shows its line and up to 3 rows above it in its hunk, with the hunk header when fewer rows exist; a range shows its rows. For syntax classes it reads each commented file side through the contents API, the head for RIGHT and the merge base for LEFT, and sends each side and each suggested line as its own fenced block to `POST /markdown`, followed by a Rust sentinel block, at most 50 blocks and 256 KiB per call. An answer whose sentinel has no `pl-` span is asked once more. A file side whose lines differ from the answer, a side above the limit and a second lost answer stay plain and add `highlight-unavailable`. The Copilot reviewer (`Copilot`, a Bot user) has a header of its own on GitHub's page; its review draws the ordinary header without labels and adds `header-special-unsupported`. A review comment link or a review link whose comment has `is_copilot_code_review: true` in GitHub's REST answer adds `copilot-suggestion-unsupported` with the comment's path. GitHub's page draws a title above such a comment, a notice that Copilot uses AI and, when Copilot wrote a fix, a suggested changeset with its commit state; neither the REST nor the GraphQL API returns these parts, and sosie draws the body alone. Every resolved review carries `write-unverified`, because sosie checks the comments without posting them, and a single review comment carries `review-comment-own-review`, because GitHub wraps it in a review of its own.

`resolve_url` resolves a GitHub link through the same injected `Fetch`, `Cache` and `Clock`. `Target::parse` accepts `github.com` links with or without the scheme and `www.`, ignores the query, decodes percent-encoded path parts and the fragment, and reads four shapes: `/<owner>/<repo>/issues/<n>` or `/pull/<n>` without a fragment (the description), the same with `#issuecomment-<id>` (a comment), `/pull/<n>#discussion_r<id>` or `/pull/<n>/files#r<id>` (a review comment), and `/pull/<n>#pullrequestreview-<id>` (a review). Every other URL fails with `url-unsupported` before any request. A comment link reads the comment and then the link's issue, both with `application/vnd.github.html+json`, and the avatar for an issue page. The comment's `issue_url` must name the link's number, and the issue's `url` must name the same repository, otherwise `link-mismatch`. The body is the comment's `body_html` with the origin `posted`; an answer without `body_html` fails with `github-answer`; author, `author_association`, bot type and `created_at` come from the comment, and the name of `performed_via_github_app` becomes the optional key `app`, left out when the comment has none, the page kind and the author badge from the issue. A deleted author resolves as `ghost` without avatar, and a deleted issue author leaves the comment without the author badge. A comment, review comment or review link sets `linked` in the resolved JSON, and `sosie render` then draws GitHub's outline of the link target; a description link and a spec leave it out. The comment's `reactions` rollup gives its reaction counts. GitHub draws the edited marker when GraphQL reports a `lastEditedAt`; on 353 issue comments of 100 pull requests the REST answer showed the same edits as an `updated_at` later than `created_at`, except on minimized comments, whose `updated_at` moves without an edit. A comment link therefore sets `edited` when `updated_at` differs from `created_at` and `minimized` is null. An edited comment on an issue page then asks GraphQL once for the comment's `editor` by its `node_id`, when one call still fits the cap, and the resolved JSON holds its login as `editor`; without an answer, as without a token, the field stays out. A timeout of that call leaves the field out too and keeps the comment; every other GraphQL call keeps its handling below. On 40 pull request pages read logged out, GitHub drew the marker on exactly the 82 of 287 descriptions, comments, reviews and review comments with a `lastEditedAt`. The resolved JSON of a comment, a review, a thread and a reply holds `"edited": true` for an edited comment and leaves the field out otherwise, so resolved JSON from an older version draws no marker. A description link reads the issue alone and resolves to a `markdown` body. An owner or repository name that differs from the link in more than case resolves under GitHub's name and adds `repository-renamed`. A review comment link reads the comment with `application/vnd.github+json`. Its `pull_request_url` must name the link's number, otherwise `link-mismatch`; it fails with `reply-unsupported` when it answers another comment. With fewer than 4 calls left in `X-RateLimit-Remaining`, or 5 when the link names another repository, it fails with `rate-limited`. When the `pull_request_url` names another repository than the link, `resolve_url` reads the link's repository, and its `full_name` must name the comment's repository, otherwise `link-mismatch`. The answer becomes a review comment spec in the comment's repository: a `file` comment keeps its path and body and drops the `line`, `side`, `start_line` and `start_side` GitHub reports for it; a `line` comment keeps them. The author comes from `user.login`, `ghost` when it is null, with `author_association` and `created_at`. An answer that fails both the spec checks and the outdated comment checks below fails with `github-answer`. The link then reads the pull request, then the pull request's review comments, 100 a page, for the replies (`in_reply_to_id` equal to the comment's id), and asks for the thread's state. A comment with a `position` whose `commit_id` and `original_commit_id` both equal the pull request's head draws on the current diff as a spec does, without `write-unverified` and `review-comment-own-review`; the placement refusals become `review-outdated`. Any other comment resolves from its original commit, as GitHub's Conversation tab draws it: a comment on the head written on an older commit shows the rows of its `diff_hunk` in the original line numbers, also when its `line` equals its `original_line`. The link draws the thread open, also when it is resolved, because GitHub opens the thread a link points to. The author, avatar, `author_association` and `created_at` come from the comment, so the link reads no `/users/` answer. A review link reads the review with `application/vnd.github+json`. Its `pull_request_url` follows the review comment rule for the link's number and repository. `COMMENTED`, `APPROVED` and `CHANGES_REQUESTED` become the events `COMMENT`, `APPROVE` and `REQUEST_CHANGES`; `DISMISSED` and `PENDING` fail with `url-unsupported`. With fewer than 3 calls left in `X-RateLimit-Remaining`, or 4 when the link names another repository, it fails with `rate-limited`. It then reads the pull request's review comments, 100 a page, and keeps those whose `pull_request_review_id` is the review's, in id order; GitHub's list of one review's comments lacks `line`, `side`, `start_line` and `subject_type`. A comment that answers another fails the review with `reply-unsupported` and names the comment's id. When the review sits on the pull request's head and each of its comments has a `position` and an `original_commit_id` equal to the head, each comment becomes a thread on the current diff through the review comment rule, a `file` comment without a line. Otherwise every comment of the review is outdated and becomes a thread from its original commit. Each thread takes the replies the comment list holds for it and its state, as below. The review's body is Markdown, sent to `POST /markdown` like the comment bodies, and the author, avatar, `author_association` and `submitted_at` come from the review, so the link reads no `/users/` answer; a deleted author resolves as `ghost` without avatar. The `reactions` rollup of each review comment and reply gives the reactions of its thread comment. GitHub's REST answer for a review lacks reactions, so after the threads a review with a nonblank body asks GraphQL once for the review's `lastEditedAt` and `reactionGroups` by its `node_id`, when one call still fits the cap. When no answer comes, as for the thread state below, the body draws no row and no edited marker, and the render warns `reactions-unknown` with the element `review`. A review with a nonblank body and no comments of its own on another commit than the pull request's head reads no changed files and resolves with no threads, as GitHub shows its summary on the pull request page. A review without comments and with a blank body on another commit fails with `review-outdated` naming the review, and a placement refusal fails with `review-outdated` naming the comment's id and the refusal's code. A link makes at most 4 calls through `Fetch` for a comment, 2 for a description, 20 for a review comment and 30 for a review, the avatar counted and redirects inside a call not counted; the call past the cap fails with `request-budget-exceeded` before it is sent. GitHub counts GraphQL calls against a limit of their own, so the site reserves 3 calls of the REST limit for a comment link and the cap for every other link. A review comment link needs 20 because it reads the comment list and the thread state and draws every reply with its body and avatar: the heaviest canary comment on the head takes 10 calls without replies. Before each page of changed files, a review comment link keeps the calls it still needs: one `POST /markdown` for the comment and each reply, the avatar of each reply author and the author's avatar. A page that would cut into them fails with `request-budget-exceeded` before it is sent. Before each page of review comments, a review link keeps the pull request, the first page of changed files, one `POST /markdown` per comment kept so far and for a non-empty body, and the avatar unless the author is deleted; before the pull request it checks the same sum for all comments. A review link that fails either check sends nothing more and returns no review. When the compare call, the file sides and one highlight call no longer fit beside those calls, the link reads no file side and adds `highlight-unavailable` for each side, and for `pre` when a suggestion has lines to highlight. A second highlight or body call that does not fit is not sent; the first answer stays and adds `highlight-unavailable`. A spec has no cap, so these limits never apply to it. The URL of each call of a link starts with `https://api.github.com/` or `https://avatars.githubusercontent.com/`; any other URL fails with `fetch-refused` before it is sent. A request that the transport refuses with `fetch-refused`, as the browser driver refuses every `POST` outside `/markdown` and `/graphql` and a `POST /graphql` without a token, counts as no call. The native transport follows a redirect inside a call to another public HTTPS host, without the token. Answers outside 200 to 299 take the first matching row: 403 or 429 with `Retry-After` fails with `rate-limited-secondary` and that wait; with `X-RateLimit-Remaining: 0` with `rate-limited` until `X-RateLimit-Reset`, 3,600 s without a valid reset; a 403 or 429 whose message names the secondary rate limit, and any other 429, with `rate-limited-secondary` and 60 s; another 403 with `forbidden`; a 404 with `not-found-or-private`. Other statuses keep `github-status`. A comment answer with `X-RateLimit-Remaining: 0` fails with `rate-limited` before the issue request. A spec keeps `github-status` for every status and has no request cap.

For the state of each thread of a review or review comment link, `sosie-resolve` asks GitHub's GraphQL API for the pull request's `reviewThreads`, 100 a page, with `isResolved`, `isCollapsed` and the `databaseId` and `lastEditedAt` of up to 100 comments, keyed by the first comment's `databaseId`; GraphQL answers only a request with a token and refuses one without it with 403 and `x-ratelimit-limit: 0`. When no answer comes, because the request had no token, failed with any status, ended with `fetch-refused` or `fetch-failed`, as in the browser, whose driver sends `POST /graphql` only with a signed-in visitor's token, or would not fit the link's cap, each thread draws open and the render warns `thread-state-unknown` with the thread's path. A thread's first comment and each reply take `edited` when the answer holds a `lastEditedAt` for them; without an answer they draw no edited marker. A collapsed thread draws its header alone and makes no further call. A thread takes the label "Resolved" when GitHub reports it resolved, else "Outdated" when it is outdated and its `line` is null, else none; GitHub shows no label for an outdated comment whose `line` still sits in the current diff, nor for an open thread on the head. Each reply becomes a reply of its thread with its own author, avatar, `author_association`, `created_at` and body, sent to `POST /markdown`. `tests/fixtures/github/head-threads.json` holds the label, the collapsed state and the shown comments of three threads on the head, measured on github.com logged out at 390 and 800 px in light and dark: a resolved thread, collapsed in its review and open under its link, a moved thread open under its link, and an open thread with a reply in its review. A test resolves the recorded links and compares each thread. `tests/fixtures/github/head-hunks.json` holds the diff rows and suggested change numbers of five such threads on the head, measured the same way: two moved down, one moved up, two on an unchanged line whose rows above changed. A test resolves the recorded links and compares the rows.

An outdated thread comes from the comment's `original_commit_id`, `original_line`, `original_start_line`, `side`, `start_side` and `diff_hunk`. For an open line comment it reads `compare/<base>...<original commit>` once per original commit, and takes the hunk of the comment's file whose header and rows start with the `diff_hunk`, so word marks see the whole change block. When the compare answer lacks that hunk, the rows come from the `diff_hunk` alone, and when its last row cuts a change block the render warns `outdated-hunk-partial`. A 404 of the compare call leaves the thread on its `diff_hunk`. The comment is then placed on its original line as above and draws up to 3 rows above it in the original line numbers. Syntax classes come from the file at the original commit for RIGHT and at the compare answer's merge base for LEFT, as for current threads. A suggested change numbers its rows from the comment's current `start_line` or `line`, and draws no numbers when the comment left the diff.

`sosie resolve` then fetches the images of every body, in body order, through the same `Fetch`: each `img` source and each `picture` source once, keyed by its URL without the query, at most 20 image fetches per resolve, each following at most 3 redirects, and only from `camo.githubusercontent.com`, `private-user-images.githubusercontent.com`, `user-images.githubusercontent.com` and `github.githubassets.com`. These requests count toward no link cap. A redirect of an image request stays on these hosts and carries no token. The resolved JSON records each key as `loaded` with its bytes, `broken` after an answer of 400 or more, or `unfetched` for another host, a request past the 20, an image over 10 MiB or a failed request. An image is admitted only while the whole resolved JSON stays within 32 MiB; otherwise it is `unfetched`. A missing image never fails the resolve. The query of an image URL, such as the `jwt` of a signed `private-user-images` URL, reaches no resolved file and no error text. The browser resolver fetches no images, so its renders report `missing-media`.

`sosie-resolve-net` fetches over HTTPS only, follows at most 3 redirects, allows 10 s per request and 30 s in total, connects only to the public address it validated (no loopback, private, link-local or unspecified address, also after a redirect) and sends the token only to `api.github.com`. Each request names its media type: `application/vnd.github+json`, `application/vnd.github.html+json`, or `*/*` for an avatar. Each answer carries `X-RateLimit-Remaining`, `X-RateLimit-Reset` and `Retry-After` as non-negative integers, or none when a header is missing or malformed. The token comes from `GH_TOKEN`, then `GITHUB_TOKEN`. It is the only crate that builds C, through `ring`; CI checks that `sosie-core` depends on no C build.

## Coverage

sosie draws the comment box with its header, avatar, author, relative time and badges on issue and pull request pages. On a pull request page it draws review threads with their path, diff rows and line numbers, and whole reviews from the summary line to the last thread. `crates/sosie-core/tests/spec_claims.rs` checks the lists and tables below against the fixtures, the markup registry and the warning codes.

### Drawn within the gates

- `p` and `br`: paragraphs and hard line breaks
- `h1`, `h2`, `h3`, `h4`, `h5` and `h6`: headings
- `strong`, `em` and `del`: bold, italic and struck-through text
- `code`: inline code
- `a`, `a.user-mention` and `a.issue-link`: links, mentions and issue references
- `g-emoji`: emoji
- `img`, `img.emoji`, `themed-picture`, `picture` and `source`: images with their bytes, PNG, JPEG, WebP and GIF, sized by their attributes and capped at the container, linked images, emoji images and theme-dependent pictures
- `ul`, `ol` and `li`: bulleted and numbered lists, also nested
- `ul.contains-task-list`, `ol.contains-task-list`, `li.task-list-item` and `input`: task lists, checked and unchecked, with inline formatting, nested under a task or a plain item, mixed with other items, numbered and loose; issue pages and standalone Markdown draw GitHub's Primer checkbox rows, pull request pages, review threads and whole reviews draw Chromium's native checkbox. A pull request description also takes GitHub's rules for reorderable task lists: a task item reaches 15 px past both sides of its list with padding 2 px 15 px 2 px 42 px and no gap to the next task item, a plain item starts 24 px right of its list, and its lists have no padding
- `blockquote`: quotes, also nested
- `div.markdown-alert`: alerts; the page captures cover the note kind, and a raster test checks the border color, octicon and title color of all five kinds against github.com
- `table`, `th` and `td`: tables with aligned columns, inline content in cells, wrapped and clipped columns, also inside lists and quotes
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
| `img` | images without decoded bytes, drawn as their alt text | `missing-media` |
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

- Pending reviews and links to a reply: `sosie resolve` refuses them with `pending-review-unsupported` and `reply-unsupported`
- The frame of issue and pull request descriptions: a description link resolves to its body alone
- README files
- SVG images and the frames after the first of an animated GIF: an SVG draws its alt text and reports `missing-media`
- Right-to-left block layout: list markers, indents and quote borders stay on the left, and the render warns `rtl-unsupported`
- The add-reaction button, which GitHub shows only to signed-in viewers, and the reactions of a review body resolved without a token, with the warning `reactions-unknown`
- The avatar column beside a pull request comment on pages 1,012 px and wider, with the warning `avatar-column-unsupported`

### Markup

`crates/sosie-core/src/github/markup.rs` holds the markup sosie has reviewed against the fixtures: per selector the classes, attribute values and parents it accepts, and the outcome it records. A consumed element is drawn by its parent, such as the octicon of an alert title. `spec_claims.rs` checks this table against the registry in both directions.

| Selector | Outcome |
| --- | --- |
| `p` | drawn |
| `p.markdown-alert-title` | drawn |
| `h1` | drawn |
| `h2` | drawn |
| `h3` | drawn |
| `h4` | drawn |
| `h5` | drawn |
| `h6` | drawn |
| `ul` | drawn |
| `ul.contains-task-list` | drawn |
| `ol.contains-task-list` | drawn |
| `ol` | drawn |
| `li` | drawn |
| `li.task-list-item` | drawn |
| `blockquote` | drawn |
| `hr` | drawn |
| `pre` | drawn |
| `div.highlight` | drawn |
| `div.snippet-clipboard-content` | drawn |
| `div.zeroclipboard-container` | consumed |
| `clipboard-copy` | consumed |
| `svg.octicon` | consumed |
| `path` | consumed |
| `div.markdown-alert` | drawn |
| `markdown-accessiblity-table` | drawn |
| `table` | drawn |
| `thead` | drawn |
| `tbody` | drawn |
| `tr` | drawn |
| `th` | drawn |
| `td` | drawn |
| `div.Box` | drawn |
| `div.Box-header` | consumed |
| `p.mb-0` | drawn |
| `a.commit-tease-sha` | drawn |
| `div.Box-body` | consumed |
| `table.js-file-line-container` | consumed |
| `div.js-suggested-changes-blob` | drawn |
| `div.f6` | consumed |
| `div.flex-auto` | consumed |
| `div.blob-wrapper` | consumed |
| `div.js-apply-changes` | consumed |
| `table.d-table` | consumed |
| `tr.border-0` | consumed |
| `td.blob-num` | drawn |
| `td.blob-code-inner` | drawn |
| `strong` | drawn |
| `b` | drawn |
| `em` | drawn |
| `i` | drawn |
| `del` | drawn |
| `s` | drawn |
| `strike` | drawn |
| `tt` | drawn |
| `br` | drawn |
| `code` | drawn |
| `a` | drawn |
| `a.user-mention` | drawn |
| `a.issue-link` | drawn |
| `a.commit-link` | drawn |
| `g-emoji` | drawn |
| `span` | drawn |
| `img` | drawn with its bytes, else `missing-media` |
| `img.emoji` | drawn with its bytes, else `missing-media` |
| `themed-picture` | drawn with its bytes, else `missing-media` |
| `picture` | drawn with its bytes, else `missing-media` |
| `source` | drawn with its bytes, else `missing-media` |
| `input.task-list-item-checkbox` | drawn |
| `details` | `unsupported-element` |
| `summary` | `unsupported-element` |
| `kbd` | `unsupported-element` |
| `math-renderer.js-inline-math` | `unsupported-element` |
| `math-renderer.js-display-math` | `unsupported-element` |
| `section.footnotes` | `unsupported-element` |
| `h2.sr-only` | `unsupported-element` |
| `a.data-footnote-backref` | `unsupported-element` |
| `sup` | `unsupported-element` |
| `sub` | `unsupported-element` |
| `ins` | `unsupported-element` |
| `samp` | `unsupported-element` |
| `var` | `unsupported-element` |
| `dl` | `unsupported-element` |
| `dt` | `unsupported-element` |
| `dd` | `unsupported-element` |

### Warnings

Each warning code has one impact. A `loss` warning means the image lost content or styling, and `sosie render` exits 3 unless `--allow-fallback` is set. An `info` warning describes the request or its target. `render` and `explain` report each warning with its origin: `resolve` for a note stored in the resolved file, `render` for one the layout found.

| Code | Impact |
| --- | --- |
| `unsupported-element` | loss |
| `unknown-element` | loss |
| `rtl-unsupported` | loss |
| `missing-media` | loss |
| `suggestion-unresolved` | loss |
| `suggestion-word-marks-approximate` | loss |
| `suggestion-highlight-approximate` | loss |
| `highlight-unavailable` | loss |
| `avatar-missing` | loss |
| `avatar-column-unsupported` | loss |
| `author-association-unknown` | loss |
| `header-special-unsupported` | loss |
| `copilot-suggestion-unsupported` | loss |
| `thread-state-unknown` | loss |
| `outdated-hunk-partial` | loss |
| `reactions-unknown` | loss |
| `overflow-clipped` | info |
| `review-summary-derived` | info |
| `review-size-unverified` | info |
| `write-unverified` | info |
| `review-comment-own-review` | info |
| `repository-renamed` | info |

## Goldens

The reference is Chromium 141.0.7390.37 in the container built from `tools/oracle/ref/Dockerfile` (linux/amd64), with the fonts from `assets/fonts.lock.json`, locale en-US, timezone UTC, a fixed clock and dpr 2. `tools/oracle/ref/verify.sh` checks an image by content: the browser build, the font hashes, the faces Chromium picks, the text geometry and the paint boxes in git, and the 480 paint PNGs of `goldens-2` byte for byte. `capture.sh` and `capture-pages.sh` run only with an image that passed the check on the same host, and each stamp records that run. Before each screenshot, the page, comment and review captures set `overflow: clip` on every `pre` and `table` inside `.markdown-body`. Without it, a horizontally scrolling code block that GitHub's layout moves after the load paints its bottom CSS px row with the page background in some loads. Before each page load, the captures block GitHub's telemetry beacons to `collector.github.com` and `api.github.com/_private/browser/stats`. Chromium never reports some of those beacons as finished, so `networkidle` never comes and the load times out after 30 s. A page or comment capture also reloads the page when a fixture's `box.y` or comment `frame.y` differs from the geometry in git, and after 4 loads it fails with the shift in px, such as `m43-pre-long-line box.y is 1648, git has 1748 (-100 px)`. On one VM, pages at 390 px sometimes lay out 100 px higher.

- Text geometry: `tests/golden/synthetic/text`. Two seeded corpora, 4,224 layouts, block heights, line texts and line widths from Chromium. 192 of them, in `pre-tabs` and `mono-wrap`, end in one to three LF or consist of LF only.
- Paint: `tests/golden/synthetic/paint`. Two seeded case sets of 240 cases each, border boxes from Chromium. The PNGs are in a release asset of `stickerdaniel/sosie-goldens`, pinned by `tests/golden/pixels.lock.json`; `tools/fetch-goldens.sh` downloads and verifies it.
- Inline geometry: `tests/golden/synthetic/inline`. 34 cases in `cases.json`: 32 from the ten sections of issue 4, and section 11 with U+200C after a CJK bracket and U+061C between Arabic letters. The cases hold spans of 10 px Liberation Mono or 14 px Noto Sans with a line height of 80 and a tab size of 1, inline boxes, both directions, `overflow-wrap` `normal` and `anywhere`. `tools/oracle/capture-inline.sh` captures each case at dpr 1 and dpr 2: the block height, the x and baseline of each painted grapheme wider than 1/64 px, the inline box positions and the span background extents. `crates/sosie-core/tests/inline_parity.rs` requires the height exactly and every other value within 1/64 px.
- Text rows: `tests/golden/synthetic/rows`. A `Strike text here` paragraph at 208 font scales from 0.5 to 2, at dpr 1 with page y 0, dpr 2 with 0 and 0.5, and dpr 3 with 0, 1/3 and 2/3: 1,248 cases. `tools/oracle/capture-rows.sh` records the first and last device rows with ink and the text width. The test requires the first and last rows exactly and the width within 1/64 px.
- Line-through rows: `tests/golden/synthetic/strike`. `del`, `s` and `strike` around `Strike text here` and around `Strike <code>code</code> here` with GitHub's `code` style, at 53 font scales from 0.5 to 1, at the dpr and page y phases of the text rows: 1,908 cases. `tools/oracle/capture-strike.sh` records the device rows where at least 3 pixels change by more than 64 levels between the paragraph with `span` and with the tag. The test requires the same rows.
- Markdown pages: `tests/golden/page/markdown`. 123 fixtures from `tests/fixtures/github/markdown`, posted as comments and descriptions to `stickerdaniel/sosie-canary` by `tools/canary/seed.mjs`, captured from github.com at 390 and 800 px in light and dark by `tools/oracle/capture-pages.sh` on 2026-12-05, on a linux/amd64 Boat VM after `verify.sh` passed on the same host. Geometry is in git, the 492 PNGs in `goldens-20`. All 488 PNGs of `goldens-19` are equal byte for byte in `goldens-20`; 4 new PNGs show the fixture `l13-strike-emoji`. Two captures on two Boat VMs gave the same 492 PNGs byte for byte, except the masked copy button of `m58-long-comment` at 390 px. The seeder pins each image's bytes under `tests/fixtures/github/media`, named by SHA-256, and the capture records each visible image's box. The crop is the content box of the comment's innermost `.markdown-body`, with the copy buttons of code blocks masked. `assets/upstream.lock.json` lists the pages and the stylesheet hashes of the capture.
- Comment pages: `tests/golden/page/comment`. 54 of the same posted comments, 30 from issues 3, 4 and 5, 10 from pull request 10, 5 task lists from issue 16, 5 from pull request 17, 2 from issue 19 and 2 from pull request 20 of `stickerdaniel/sosie-canary`, captured whole with their avatars by `tools/oracle/capture-comments.sh` at 390 and 800 px in light and dark, at the clock 2026-12-02T00:00:00Z, and 2026-12-06T00:00:00Z for issues 16 and 19 and pull requests 17 and 20. Geometry is in git, the 216 PNGs in `goldens-14`, the avatar in `tests/fixtures/github/avatars`. The crop is the comment's border box, with the header's menu control and the copy buttons masked. Three captures on three Boat VMs gave the same 216 PNGs byte for byte. Against `goldens-12`, 22 PNGs differ with the same geometry: `m34-rust` to `m37-go` at code block and copy button edges, `m45-mixed-inline` and `m55-release-notes` in the header row. A capture fails when the comment ids on the page differ from the ids that `GET /repos/{repo}/issues/{n}/comments` lists. The stamp records the harness hash the capture ran with; the 2026-12-02 capture ran before that check, and the API listed exactly the 10 fixture ids on each page that day.
- Review pages: `tests/golden/page/review`. 54 review threads and 5 whole reviews with the `COMMENT` event from `tests/fixtures/github/review`, posted to pull request 14 of `stickerdaniel/sosie-canary`, captured logged out by `tools/oracle/capture-reviews.sh` at 390 and 800 px in light and dark, at the clock 2026-12-02T12:00:00Z. The capture waits until GitHub's page has highlighted every deferred diff row and records the line texts and widths of each diff row, body and suggested row. Geometry is in git, the 236 PNGs in `goldens-6`. The crop is the border box of each thread and of each whole review's timeline item, with the comment menu (`.timeline-comment-actions`) masked. The capture ran on a GitHub-hosted `ubuntu-latest` runner (Intel Xeon Platinum 8573C, x86_64, run 46890691869) after `verify.sh` passed on the same runner. Run 46902212168 (Intel Xeon 6973P-C) captured again to add the diff row lines; its 236 PNGs equal `goldens-6` byte for byte. Two captures with the clip on two linux/amd64 Boat VMs on 2026-12-05 also equal `goldens-6` byte for byte, and the stamp records one of them. Pull request 14 also holds review 6184509965 for the link resolver tests; the capture compares the fixture ids with the threads of the reviews that `pull.json` lists. `tests/fixtures/github/review/api/highlight.json` holds the answers of `POST /markdown` for every highlighted block, and `resolved/` the resolved thread and review of each fixture; `resolved_fixtures_equal_a_fresh_resolve` checks both against a fresh resolve.
- Task list review pages: `tests/golden/page/review-tasks`. 2 review threads and 1 whole review from `tests/fixtures/github/review-tasks`, posted to pull request 18 of `stickerdaniel/sosie-canary`, captured logged out by `tools/oracle/capture-reviews.sh <image> <out> tasks` at 390 and 800 px in light and dark, at the clock 2026-12-06T12:00:00Z, on a linux/amd64 Boat VM after `verify.sh` passed on the same host. Geometry is in git, the 12 PNGs in `goldens-10`. Three captures with the clip equal `goldens-10` byte for byte. `resolved/` and `api/` hold the resolve of each fixture as for pull request 14.
- `tests/golden/stamps.json` records the hashes of inputs, geometry, harness, fonts lock and bundle. `node tools/golden-stamp.mjs --check` fails on any drift.
- `tools/oracle/capture.sh <image>` recaptures the synthetic text and paint goldens in the container, `tools/oracle/capture-inline.sh <image>` the inline geometry, `tools/oracle/capture-rows.sh <image>` the text rows, `tools/oracle/capture-pages.sh <image> <out>` the Markdown pages.

## Gates

Every gate compares sosie with the Chromium reference of [Goldens](#goldens). The page captures come from comments and reviews posted to [stickerdaniel/sosie-canary](https://github.com/stickerdaniel/sosie-canary), at 390 and 800 px, in light and dark. The GitHub styles in [`assets/upstream.lock.json`](assets/upstream.lock.json) were captured on 2026-12-05. `crates/sosie-core/tests/spec_claims.rs` checks the two tables below against the gate constants and the goldens.

### Suites

| Suite | Chromium captures |
| --- | --- |
| Comments on issue and pull request pages | 216 |
| Markdown bodies | 444 |
| Synthetic text and fills | 480 |
| Review threads and whole reviews on a pull request page | 228 |

### Gate limits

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

The canary holds reviews with the `COMMENT` event alone, so the `APPROVE` and `REQUEST_CHANGES` summary lines stand outside the gates. A review of more than 10 threads draws every thread with the warning `review-size-unverified`, because the canary measured GitHub's page up to 10 threads. Review threads where sosie's word marks or syntax colors differ from GitHub's stay outside the review pools, and so do whole reviews that hold such a thread. `sosie resolve` reports the same reason as a warning: `suggestion-word-marks-approximate` and `suggestion-highlight-approximate`. A review by the Copilot reviewer draws the ordinary header without labels and warns `header-special-unsupported`, because GitHub draws a header of its own for that account.

### Text

A layout matches when its height is within 1/64 px of Chromium's block height, every line break falls at the same text offset and every line width is within 4/64 px of Chromium's. Chromium's line list omits lines without text, so the block height carries empty lines. The gate requires the 11 strata of stage 0, at least 2,000 gated layouts, and 0 height, break and width mismatches. CJK is reported and not gated. Every layout's height matches Chromium's exactly.

| Stratum | Layouts | Break mismatches | Width mismatches | Max width diff (px) |
| --- | --- | --- | --- | --- |
| arabic | 336 | 0 | 0 | 0.0153 |
| bold-italic | 336 | 0 | 0 | 0.0276 |
| cyrillic | 336 | 0 | 0 | 0.0152 |
| emoji | 336 | 0 | 0 | 0.0154 |
| greek | 336 | 0 | 0 | 0.0149 |
| hebrew | 336 | 0 | 0 | 0.0153 |
| latin-prose | 336 | 0 | 0 | 0.0154 |
| long-tokens | 336 | 0 | 0 | 0.0211 |
| mixed-mono | 336 | 0 | 0 | 0.0168 |
| mono-wrap | 432 | 0 | 0 | 0.0137 |
| pre-tabs | 432 | 0 | 0 | 0.0269 |
| cjk (reported) | 336 | 2 | 7 | 0.7019 |

Gated layouts: 3,888.

### Pixels

A pixel differs when no pixel within 1 px of it in the Chromium PNG lies within 8 levels on every channel. The strict value uses 2 levels and no neighbour and gates nothing.

A pool is one stratum in one theme, over both case sets: 8 pools. Its ratio is the sum of differing pixels over the sum of counted pixels. Budget B is 0.815 % per pool, the largest pooled held-out ratio measured in stage 0, rounded up. The residual comes from curve edges of the analytic AA approximation: `o` and `e` differ on curve pixels, `l`, `H` and `W` match within 8 levels. A single capture may reach 1.5 %.

The gate covers all 480 captures of `goldens-1` (240 authored cases, light and dark), at their recorded box sizes. Cases are keyed by set and case ID. It requires at least 50 text captures, each pool at or below B, each capture at or below 1.5 %, and each case at Chromium's border box size.

| Stratum | Captures | Dark gate / strict | Light gate / strict | Worst capture |
| --- | --- | --- | --- | --- |
| sans-prose | 144 | 0.6575 / 2.9489 % | 0.6100 / 4.3379 % | 0.7902 % (set-2/sans-prose-dark-4) |
| mono-code | 144 | 0.4777 / 3.1385 % | 0.4389 / 3.9189 % | 0.8875 % (set-2/mono-code-dark-pre4) |
| emoji | 96 | 0.2779 / 1.6575 % | 0.2711 / 2.1318 % | 0.4945 % (set-1/emoji-light-22) |
| borders-fills | 96 | 0.0849 / 0.2163 % | 0.0913 / 0.1832 % | 0.4464 % (set-1/fills-dark-0) |

Text captures: 384. Fill captures: 96. 2 captures lie above B, none above 1.5 %. The bundle `goldens-2` holds the same 480 PNG files as `goldens-1`, byte for byte, under the paths `synthetic-paint/<set>/<case>.png`.

### Markdown pages

The 111 parity fixtures in 4 variants give 444 captures. A capture passes when its line breaks match Chromium's, each line width is within 4/64 px, the x of each line in a table cell is within 0.5 px, each block edge within 0.5 px, the surface height within 1 px, the masks cover at most 5 % of it, and its pixel ratio is at most 1.5 %. A pool is one theme over both widths, with budget B as for the synthetic suite.

| Pool | Captures | Gate / strict | Worst capture |
| --- | --- | --- | --- |
| dark | 222 | 0.2709 / 1.1863 % | 0.9905 % (dark-390/m47-link-code) |
| light | 222 | 0.2591 / 1.6313 % | 1.0156 % (light-390/m47-link-code) |

All 444 captures pass every geometry gate. The largest masked share is 4.39 % (light-390/m43-pre-long-line).

The 72 task list captures hold 200 checkboxes. Each checkbox's edges are within 0.5 px and its state equals Chromium's. In the checkbox's box plus 1 px on each side, at most 20 % of the device pixels differ by more than 2 levels; the worst is 18.28 % (dark-800/k20-task-mixed-pull-body#0), on Chromium's native checkbox.

The 48 drawn images in the image captures each have the box Chromium gives them, within 0.5 px per edge. In each image box, at most 2 % of the device pixels differ by more than 8 levels; the worst is 1.69 % (light-800/i10-emoji-image#0). Chromium samples a scaled image from the half-size level that still covers the drawn size, bilinearly, and sosie keeps that level, within the 64 MiB a render retains.

### Comment pages

The 54 comments in 4 variants give 216 captures. Each runs twice, once with the posted body (`posted`) and once with the body marked as `POST /markdown` output (`markdown-endpoint`): 432 captures. A capture passes when the surface width and the header and body edges are within 0.5 px, the surface height within 1 px, the author and time label x within 0.5 px and their widths within 4/64 px, the body's line breaks, line widths and block edges pass the Markdown page gates, the masks cover at most 5 %, and its pixel ratio is at most 1.5 %. A pool is one origin in one theme over both pages and widths, with budget B.

| Pool | Captures | Gate / strict | Worst capture |
| --- | --- | --- | --- |
| posted dark | 108 | 0.1930 / 0.9486 % | 0.4203 % (dark-390/m07-inline-code) |
| posted light | 108 | 0.1849 / 1.2159 % | 0.3907 % (light-390/m07-inline-code) |
| markdown-endpoint dark | 108 | 0.1930 / 0.9486 % | 0.4203 % (dark-390/m07-inline-code) |
| markdown-endpoint light | 108 | 0.1849 / 1.2159 % | 0.3907 % (light-390/m07-inline-code) |

All 432 captures pass every geometry gate. The largest masked share is 3.02 %.

### Review pages

The 51 parity threads and the 3 whole reviews whose threads are all in the parity suite, in 4 variants, give 216 captures. Each runs twice, once with the posted body (`posted`) and once with the body and suggested changes from `POST /markdown` (`markdown-endpoint`): 432 gate runs. A capture passes when the surface width is within 0.5 px and its height within 1 px, the edges of the summary line and of each thread's box, path header, comment header, body and label are within 0.5 px, each diff row's y and height are within 0.5 px, each diff row's, each body's and each suggested row's line breaks match and its line widths are within 4/64 px, the body's block edges are within 0.5 px, the masks cover at most 5 %, and its pixel ratio is at most 1.5 %. For every diff row and suggested row, the set of `pl-*` classes and the word marks of each character equal the page's. A pool is one origin in one theme over both widths, with threads and whole reviews in separate pools and budget B.

| Pool | Captures | Gate / strict | Worst capture |
| --- | --- | --- | --- |
| posted thread dark | 102 | 0.2829 / 1.1992 % | 1.4250 % (dark-390/r4-fenced-body) |
| posted thread light | 102 | 0.2553 / 1.3105 % | 0.4821 % (light-390/r3-no-newline) |
| posted review dark | 6 | 0.3018 / 1.1220 % | 0.3511 % (dark-390/review-6147768842) |
| posted review light | 6 | 0.2606 / 1.2138 % | 0.2812 % (light-390/review-6151527002) |
| markdown-endpoint thread dark | 102 | 0.2829 / 1.1992 % | 1.4250 % (dark-390/r4-fenced-body) |
| markdown-endpoint thread light | 102 | 0.2553 / 1.3105 % | 0.4821 % (light-390/r3-no-newline) |
| markdown-endpoint review dark | 6 | 0.3018 / 1.1220 % | 0.3511 % (dark-390/review-6147768842) |
| markdown-endpoint review light | 6 | 0.2606 / 1.2138 % | 0.2812 % (light-390/review-6151527002) |

`review_page.rs` prints the values of the table. All 432 captures pass every geometry gate, and the classes and marks match on 1,848 of 1,848 rows, the rows of whole reviews included. `crates/sosie-core/tests/review_page.rs` also requires, on pull request 14, at least 40 parity threads, 3 whole reviews whose threads are all in the parity suite, 10 threads with a wrapped suggested row at 390 px, and the one-line, multi-line and across-deleted classes in the parity suite at both widths. The three fallback threads reach 0.30 to 0.94 % (`r1-deletion`), 0.51 to 3.10 % (`r1-wrap`) and 0.56 to 3.31 % (`r2-insertion-wrap`), and the two whole reviews that hold them 0.29 to 0.63 %; the `markdown-endpoint` origin gives the higher value of each. Each fallback thread carries its reason as a resolve warning, which `review_page.rs` checks.

Pull request 18 has its own pools, so its captures leave the pools of pull request 14 unchanged. Its 2 parity threads and 1 whole review in 4 variants give 12 captures and 24 gate runs.

| Pool | Captures | Gate / strict | Worst capture |
| --- | --- | --- | --- |
| posted thread dark | 4 | 0.2453 / 1.1811 % | 0.2830 % (dark-390/t1-task-thread) |
| posted thread light | 4 | 0.2260 / 1.4725 % | 0.2618 % (light-390/t1-task-thread) |
| posted review dark | 2 | 0.5071 / 1.5715 % | 0.5092 % (dark-800/review-6199623565) |
| posted review light | 2 | 0.4678 / 1.8805 % | 0.4702 % (light-800/review-6199623565) |
| markdown-endpoint thread dark | 4 | 0.2453 / 1.1811 % | 0.2830 % (dark-390/t1-task-thread) |
| markdown-endpoint thread light | 4 | 0.2260 / 1.4725 % | 0.2618 % (light-390/t1-task-thread) |
| markdown-endpoint review dark | 2 | 0.5071 / 1.5715 % | 0.5092 % (dark-800/review-6199623565) |
| markdown-endpoint review light | 2 | 0.4678 / 1.8805 % | 0.4702 % (light-800/review-6199623565) |

All 24 gate runs of pull request 18 pass every geometry gate, and the classes and marks match on 48 of 48 rows.

### Determinism

`crates/sosie-core/tests/determinism.json` pins the PNG, the fast PNG and the WebP SHA-256 of each case under `<case>.png`, `<case>.fast.png` and `<case>.webp`:

- four text cases (ASCII, emoji, CJK, RTL) at 784 px and the reference chart in light and dark at 814 px, all at dpr 2;
- `gradient-333x77`, an odd-sized gradient;
- `transparent-64x48`, fully transparent pixels with non-zero RGB;
- `flat-400x200`, more than 256 colors and 78,400 pixels of one color, which reaches the port's `f64::ln` path.

One hash set holds on linux-x64, linux-arm64, darwin-arm64, darwin-x64 and win32-x64. CI runs the test on all five, and on linux-x64 a second time with `IMAGE_WEBP_NO_AVX2=1`, which turns off the port's AVX2 kernels. The release workflow requires the same hashes from the packed binary of each target (`examples/expected.json`).

## Bench

`cargo run --release --example bench_text` renders a 10-line comment at 800 px and dpr 2 (1,600 by 500 px) and reports p50 and p95 over 200 warm runs. See the PR that last changed the numbers for the measuring machine.

`cargo run --release --example bench_comment` renders a whole issue comment with avatar and badges and a 10-line body at 800 px and dpr 2, and reports cold and warm p50 and p95 for layout, raster, PNG and WebP encoding. It also reports the warm total with `Format::PngFast`. With `--check tools/bench-budgets.json` it fails when the warm p50 of layout, raster and PNG exceeds the regression budget in `tools/bench-budgets.json`: twice the slowest p50 measurement on GitHub `ubuntu-latest` runners, whose speed differs by up to 1.9 times between runs.

A comment renders with PNG encoding in at most 10 ms warm p50 on GitHub `ubuntu-latest` with `--fast`. Three runners of run 46830097206 at commit aa9a324975 measured, as warm p50 of layout, raster and PNG:

| Runner CPU | `--format png` | `--format png --fast` | png `Balanced`, before |
| --- | --- | --- | --- |
| AMD EPYC 9V74 | 8.370 ms | 5.851 ms | 20.446 ms |
| Intel Xeon Platinum 8370C | 11.387 ms | 7.578 ms | 23.350 ms |
| AMD EPYC 9V45 | 6.011 ms | 4.304 ms | 15.408 ms |

The default PNG meets 10 ms on two of the three runners.

`cargo run --release --example bench_review` renders a review of 3 threads with suggested changes and a body at 800 px and dpr 2 (832 by 3,184 px) and reports cold and warm p50 and p95 of layout, raster and PNG. With `--check tools/bench-budgets.json` it fails when the warm p50 exceeds the review budget of `tools/bench-budgets.json`, 117 ms. Run 46878645329 measured a warm p50 of 49.412 ms and a p95 of 51.185 ms on GitHub `ubuntu-latest`.
