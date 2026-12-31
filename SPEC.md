# sosie spec

This file states what the core guarantees, how each guarantee is checked, and the numbers the checks measured.
The core is `crates/sosie-core`.

## Scope of the text and paint core

- Input: a paragraph of styled inline spans and inline boxes, laid out at a CSS width.
- Output: line geometry, a display list, and an RGBA pixmap, WebP or PNG at a device pixel ratio from 1 to 4.
- The core opens no file, makes no network call, and reads no clock.
  Every crate root carries `#![forbid(unsafe_code)]`, checked by `tools/check-forbid-unsafe.sh`.

## Output

`encode(&pixmap, Format)` writes WebP or PNG.
Both are lossless and decode to the pixmap byte for byte, checked by `encoded_images_decode_to_the_pixmap`.

- WebP: VP8L lossless from image-webp 0.2.4, a Rust port of libwebp 1.6.0's lossless encoder (`github.com/marcbachmann/image-webp`, commit `f99a7c20abce962bfcc7950792fe27e1d1a9b6bc`), with 8 commits of the fork `github.com/stickerdaniel/image-webp`, commit `bc242cbb2614e4f52756a0e637173ec5306a59b5`, that make it faster and keep every byte.
  Settings: method 4, quality 75, `exact` on, so fully transparent pixels keep their RGB, near-lossless 100, fast mode off.
  The predictor and cross-color transforms are on only when the image holds a picture larger than 32 CSS px on a side.
  For text and flat areas the encoder often chose them although the file is smaller without them.
  Each side is at most 16,383 px, else `EncodeError::TooLarge`.
- Taller images: when `sosie render`, `sosie preview` or `sosie chart` runs without `--format` and the light or the dark image is over 16,383 px tall, both images are `Format::Png` and their paths end in `.png`.
  stderr warns `too-tall-for-webp` with the height of the taller image, and the exit status stays the one of the content.
  Existing `.webp` files at the two default paths are moved away in the same step that puts the PNG files in place, so a failed write restores them.
  All four paths must be regular files or free.
  With `--format webp`, a taller image is an encoder error and no file changes.
  An image over 32,768 px or 64 million pixels fails with `output-too-large`.
  `sosie render`, `sosie preview` and `sosie explain` then name the largest `--dpr` with one decimal at which both images fit, or say that none does.
- PNG: 8-bit RGBA.
  Each row takes the filter whose bytes, read as signed, have the smallest sum of absolute values, tried in the order Up, Sub, Average, Paeth.
  The first filter with a sum of 0 wins at once; otherwise the later filter wins a tie.
  zlib-rs 0.6.9, pure Rust, compresses the filtered rows.
  Filtered rows of at most 256 KiB form one zlib stream at level 9.
  Larger ones split into 256 KiB pieces: each piece is a raw deflate stream at level 6, primed with the 32 KiB before it and ended by a sync flush, the last piece by a finish, and the pieces join into one zlib stream with the combined Adler-32.
  The pieces depend only on the image, so the bytes are the same for every thread count; `encode_png` uses one thread per available core.
  On the 432 comment page renders and the Determinism set, no PNG is more than 1 % larger than png 0.18's `Balanced` level with `Adaptive` filters, and each set is smaller in total, checked by `png_is_no_larger_than_png_balanced_on_the_page_renders` and `png_is_no_larger_than_png_balanced_on_the_determinism_set`: 15,897,944 against 16,170,164 bytes and 201,800 against 204,561 bytes.
  `encode_png` returns the same bytes as `Format::Png`.
- PNG fast (`Format::PngFast`, `sosie render --format png --fast`): png 0.18's `Fast` level (fdeflate) with the `Paeth` filter on every row.
  The 10-line bench comment is 209,886 bytes, against 112,824 bytes from `Format::Png`.
- `encode` checks the pixmap before it calls an encoder: a zero side is `EncodeError::Empty`, an RGBA length other than width × height × 4 is `EncodeError::Buffer`.
  An encoder failure or empty output is `EncodeError::Encoder`.
- `sosie render`, `sosie preview` and `sosie chart` draw the light and the dark image at the same time, each with its own layout, raster and encoder run on its own thread.
  When both fail, the error is the first of: light layout, dark layout, light raster, dark raster, a target path that is not a regular file, light encoder, dark encoder.
- The port computes some entropy estimates with `f64::ln`, a system libm call, for histogram counts of 65,536 and more.
  The raster rule that no float library call reaches the output therefore does not cover WebP bytes.
  The cross-platform hash gate in Determinism covers them.
- The port's SIMD kernels use `unsafe`.
  On x86_64 it picks AVX2 at runtime unless `IMAGE_WEBP_NO_AVX2` is set.

## Fonts

| Pack | Faces | Loading |
| --- | --- | --- |
| core | Noto Sans regular, bold; Liberation Mono regular, bold; Noto Sans Symbols2 regular for `⌖`, `◷`, `❯`, `➜`, `✗` and 182 more symbols; Noto Sans Math regular for `⊞`, `⋮`, `⨯`, `𝕏`, `⟹` and 14 more symbols; Noto Sans CJK JP regular for `−`, `→`, `≥`, `●`, `├` and 188 more symbols | embedded in the binary |
| emoji | Noto Color Emoji (CBDT) | host registers the bytes |
| cjk | Noto Sans CJK and Noto Sans Mono CJK regular, each for JP, KR, SC, TC and HK | host registers the bytes |
| arabic | Noto Sans Arabic regular | host registers the bytes |
| hebrew | Noto Sans Hebrew regular | host registers the bytes |
| sansitalic | Noto Sans italic | host registers the bytes |
| sansbolditalic | Noto Sans bold italic | host registers the bytes |
| monoitalic | Liberation Mono italic | host registers the bytes |
| monobolditalic | Liberation Mono bold italic | host registers the bytes |
| thai-words | Chromium's `thaidict.dict` | host registers the bytes |
| lao-words | Chromium's `laodict.dict` | host registers the bytes |
| khmer-words | Chromium's `khmerdict.dict` | host registers the bytes |
| burmese-words | Chromium's `burmesedict.dict` | host registers the bytes |
| armenian, bengali, devanagari, georgian, khmer, lao, tamil, thai | Noto Sans Armenian, Bengali, Devanagari, Georgian, Khmer, Lao, Tamil and Thai regular | host registers the bytes |

- `assets/fonts.lock.json` pins each file by SHA-256, size and Ubuntu package version.
  `Fonts::register` accepts only bytes with a pinned hash and returns the pack they complete.
  `NotoSansSymbols2-Subset.ttf` holds the glyphs, metrics and names of `NotoSansSymbols2-Regular.ttf` from `fonts-noto-core` for 187 symbols that no other pinned face covers: `⬡` (U+2B21), `⬢` (U+2B22), the mark U+102E0 and those of U+2300 to U+23FF, U+25A0 to U+25FF and U+2700 to U+27BF, such as `⌖`, `◷`, `▸`, `❯`, `➜` and `✗`.
  Its lock row names the source hash and the subset command.
  Chromium 141 draws them in Noto Sans Symbols2 in GitHub's sans and mono stacks.
  `NotoSansMath-Subset.ttf` holds the same of `NotoSansMath-Regular.ttf` for `⇤ ⇥ ⊞ ⊟ ⊡ ⋮ ⋰ ⋱ ⟨ ⟩ ⟵ ⟶ ⟷ ⟸ ⟹ ⟺ ⨉ ⨯ 𝕏`.
  These 19 are a deliberate difference: the reference container has no glyph for them, so Chromium draws a box there, 8.40625 px wide at 14 px, while every desktop has a glyph.
  The `boxes` in `crates/sosie-core/tests/symbol-faces.json` hold the 19 characters, which `a_symbol_that_chromium_draws_as_a_box_in_the_container_draws_in_noto_sans_math` checks.
  `NotoSansCJKjp-Subset.otf` holds the same of `NotoSansCJK-Regular.ttc` for 193 symbols that Noto Sans lacks: the 96 that Liberation Mono also has, such as `−`, `→`, `≥`, `●` and `├`, and 97 common ones that it lacks, such as `✓`, `★`, `①`, `⇒`, `∈` and `⌘`.
  Chromium 141 draws them in Noto Sans CJK JP in body text, and the subset draws them without the 19.5 MB cjk pack.
  `≠` (U+2260) is not among them, because Chromium draws it as `=` and U+0338 in Noto Sans.
- A surface needs the emoji, cjk, arabic and hebrew packs by the scripts of its text, the emoji pack also for a character that among the pinned faces only Noto Color Emoji covers, such as `↩` (U+21A9), or only Noto Color Emoji and Liberation Mono, such as `☺` (U+263A), and the cjk pack also for a symbol at the start of a grapheme cluster that among the pinned faces only Noto Sans CJK covers, such as `Ⅷ` (U+2167).
  U+20E3 needs the emoji pack only in an emoji cluster.
  A cluster of exactly `−` (U+2212) and one acute (U+0301 or U+0341) needs the cjk pack, even in monospace.
  A character that only Noto Color Emoji and Noto Sans CJK cover, such as `⚠` (U+26A0), needs the emoji pack when its grapheme cluster goes to Noto Color Emoji by the fallback rule below, such as `☝` (U+261D) or the arrow in `🚶‍➡` (U+1F6B6 U+200D U+27A1), else the cjk pack, so `☝︎` with VS15 and without VS16 needs the cjk pack.
  `crates/sosie-core/tests/emoji-cjk-faces.json` holds the face Chromium draws for each, captured by `tools/oracle/capture-emoji-cjk.sh`.
  A surface needs the sansitalic, sansbolditalic, monoitalic or monobolditalic pack when an italic element, a syntax class that GitHub draws italic or italic SVG text picks that face as its primary face or by its family list for a cluster.
  The CLI embeds the four packs and loads the two Noto Sans packs before the first layout.
  The site fetches the packs before it draws.
  After its first picture it loads the two Noto Sans packs for the next comment, unless the browser saves data (`navigator.connection.saveData`).
  A surface needs the thai-words, lao-words, khmer-words or burmese-words pack for a Thai, Lao, Khmer or Myanmar letter of class SA.
  `draw::packs` returns them.
  `assets/dictionaries.lock.json` pins the four word lists; the CLI embeds them, and the site fetches them like a font pack before it draws.
  `crates/sosie-web/tests/thai-lao.json` holds the native PNG hashes of a Thai and a Lao paragraph that the WASM gate and the site demo test draw.
  A surface needs a script pack for a character that the core faces miss and the pack's face covers: the pack of the character's resolved script when it covers the character, else the first covering pack in the table's order, such as `₹` (U+20B9) next to Devanagari.
  A run without a letter also needs the first covering pack, so `।` after bold Tamil needs the Bengali pack.
  `fonts::script_cover` lists each script face's characters beyond the core faces, generated from the fonts by `script_cover_lists_what_each_script_face_adds_to_the_core_faces` with `SOSIE_BLESS=1`.
  The CLI embeds the script packs, and the site fetches them before it draws.
- A CSS family list keeps the names it knows and drops the rest.
  `sans-serif` expands to Noto Sans, the 193 symbols of the core pack, Noto Sans CJK and Noto Color Emoji.
  `serif` maps to Noto Sans, `monospace` to Liberation Mono.
  `Noto Sans CJK` and `Noto Sans Mono CJK` with `JP`, `KR`, `SC`, `TC` or `HK` name their own face, which also draws Latin letters, and a text that starts its list with one of them requests the cjk pack.
  These faces are regular: Chromium has a bold file for each of them, sosie gives them a synthetic bold edge from weight 600.
  An SVG with such text above weight 500 adds `svg[font-weight]`.
  `crates/sosie-core/tests/cjk-names.json` holds Chromium's faces and widths for the ten names, captured by `tools/oracle/capture-cjk-names.sh`.
  `families()` and primary face lookup use the expanded list without duplicates.
  Two lists with the same expansion can compare unequal if they differ in where or whether they name `Noto Sans CJK JP`.
  This distinction carries through to `TextStyle`, `Inline` and `Paragraph`.
  In GitHub's stacks only `Noto Sans`, `Liberation Mono`, `sans-serif` and `monospace` match.
- Face choice follows CSS weight matching and the italic flag.
- Fallback runs per grapheme cluster.
  A mark with a script of its own is a cluster of its own when the letter before it has another script, so `a` with U+093C draws in Noto Sans and Noto Sans Devanagari.
  VS16 selects Noto Color Emoji and requests its pack only when the first character after any `Grapheme_Cluster_Break=Prepend` characters has the Unicode `Emoji` property.
  For example, `⚠️` selects the emoji face, but `ក` followed by VS16 stays in Noto Sans Khmer.
  For `#`, `*` and ASCII digits, VS16 immediately after the base selects Noto Color Emoji.
  If U+20E3 follows VS16 directly, the result is a color keycap.
  An intervening mark keeps the base in color and puts the remaining marks in the primary face.
  In a single style, U+20E3 directly after the base or its VS15 draws as a missing-glyph box in the primary face, even with the emoji pack loaded.
  U+20E3 on its own or in a different face or size directly after the base uses Noto Color Emoji.
  A skin tone between VS15 and U+20E3 also uses Noto Color Emoji with the mark, leaving the base in the text face.
  Without a keycap or variation selector, a cluster goes to Noto Color Emoji when it starts with emoji presentation, an emoji modifier base or two regional indicators, or is a ZWJ sequence with an emoji presentation character.
  If Noto Color Emoji lacks a base character, the primary text face shapes that base and its marks.
  Supported parts of the same grapheme keep their emoji ligatures.
  Every run of combining marks after an emoji draws after it in the text face of each mark's span, with that span's style and color.
  U+0301 and U+0341 add no advance there.
  A ZWJ between the marks and the next pictograph stays with the marks, so `👨` with U+0301, U+200D and `👩` draws two emoji.
  A next pictograph with text presentation and without VS16, such as `➡`, is part of the marks and has their face, a missing-glyph box in Noto Sans.
  An emoji with U+20E0 directly after it is text, so both characters draw as missing-glyph boxes of the primary face.
  A single regional indicator with a mark is text too: `🇩` with U+0301 is a missing-glyph box with an acute, and a `🇪` after it is a color letter.
  An emoji or a digit with VS15 ends before the marks after it: the base has the face it has without the marks, and the marks have their own.
  A mark no face covers draws as a missing-glyph box of the text face, and the report counts it as missing.
  A change of face inside a grapheme never adds a line break opportunity.
  Other clusters try the primary face, then the families the list names.
  After these, one system face stands for the cluster: the first that covers the letter of its run, in the order Noto Sans, the 193 symbols of the core pack, Noto Sans CJK, Noto Sans Arabic, Noto Sans Hebrew, the eight script faces in alphabetical order, Noto Color Emoji, Liberation Mono, Noto Sans Symbols2 and Noto Sans Math.
  A run ends where the script, the direction, the family, the size, the weight, the slope or the letter spacing changes, at an emoji, and in an SVG at a character with an `x` or `y` of its own.
  Its letter is the first character with a script other than Common and Inherited.
  So a vowel mark after a space between two Arabic words draws in Noto Sans Arabic, and `1⃝` next to `漢` in Noto Sans CJK.
  If the run has no letter or that face lacks a character of the cluster, the first system face that covers the first character of the cluster comes next.
  Else the primary face draws the whole cluster with missing-glyph boxes.
  `sans-serif` names only Noto Sans here.
  An unloaded pack is skipped.
  A text face must cover the base and its combining marks.
  `−` with U+0301 or U+0300 draws in Noto Sans CJK in the sans stack, and `−` with U+0302 in Noto Sans.
  A cluster has the same faces whatever packs another paragraph loads.
  `crates/sosie-core/tests/mark-faces.json` holds the faces and widths Chromium 141 draws for 19 characters with 10 marks, for pairs of marks, joined emoji, text in five scripts beside them and four marks with script extensions in ten places, captured by `tools/oracle/capture-mark-faces.sh`.
  `։` (U+0589) draws in Noto Sans Armenian next to every script.
  Coverage skips default ignorables such as U+200C, U+200D and variation selectors.
  If all characters are default ignorable, as with a lone U+061C, coverage requires a mapping for each of them, and such a cluster takes the primary face if it covers it, else the face of the cluster before if that covers it, else the primary face.
  If no face covers the cluster, the primary face is used.
  For `ក` followed by U+0301 in the sans stack, Chromium 141 and sosie draw the acute over Noto Sans’s missing-glyph box.
  The report counts the Khmer letter as missing.
- sosie resolves the script of each character over Unicode Script_Extensions.
  A character with a real script continues the run when the run's script is among its extensions, so `।` (U+0964) inside Bengali draws in Noto Sans Bengali.
  Else it takes the extension with the lowest ICU code, so `꣱` (U+A8F1) alone draws in Noto Sans Bengali.
  A Common character with extensions takes the next real script when that script is among its extensions, else the extension with the lowest ICU code.
  An Inherited character takes the script of the character before it, so U+0951 after an Arabic letter is Arabic.
  After a Common character such as a space, both take the next real script when it is among the extensions of the mark, else the extension of the mark with the lowest ICU code.
  At the start of a text an Inherited character takes the next real script whatever its extensions are, so U+0951 before an Arabic word has no dotted circle.
  sosie resolves the extensions of each character on its own, where Blink intersects the extension sets along a run, so a run of several such characters can resolve to another script than in Chromium.
  `crates/sosie-core/tests/script-faces.json` holds the faces Chromium 141 draws for every character of the eight scripts' blocks alone, and for 12 shared characters such as `।`, `॥`, `₹` and `։` before, after and between words of the eight scripts and Latin, plus 17 mixed texts, captured by `tools/oracle/capture-script-faces.sh` with the eight fonts in `sosie-ref`.
  The 2,604 rows cover 2,602 distinct text and stack pairs: `।हिंदी` occurs twice in each stack.
  sosie matches every row with all packs and with only the requested packs.
  ICU4X has Unicode 18 script data, Chromium's ICU 74 has Unicode 15.1.
  `script.rs` holds the 68 characters that got script extensions since, and sosie reads them without extensions.
  `draw::packs_for` collects the packs for each paragraph using the requested width, dpr and font scale.
  With media it checks both themes and any specified redraw view.
  An image over 32,768 device px on either side shows its alt text, which can change the script of adjacent punctuation.
  The CLI lays both themes out with the core fonts first and draws these layouts if `draw::packs_after` finds that they need no pack.
  Else it registers the packs and lays both themes out again.
  If a first layout fails, it takes the packs from `draw::packs_for`.
  The site requests both 390 and 1,011 CSS px from WASM `packs(resolved, width, redrawWidth)` before the first draw, so a redraw needs no download.
  Callers with one view pass only its width.
  The older widthless calls use the endpoints of the allowed range, not every intermediate layout.
  Output pixel limits apply to the requested render, not to pack discovery.
  HTML, nesting and image limits apply to both.
- The report counts missing characters once per script under `glyph-missing`, such as `Sinhala, 7 characters`.
  It excludes unassigned characters, noncharacters and private use other than U+F8FF.
  An outline `.notdef` counts if any ink is visible inside the clip.
  For a bitmap font, the same rule applies to the sprite.
  A missing combining mark uses the first available emoji bitmap in its cluster and counts only if some of that bitmap's ink is visible inside the clip.
  For U+1FAEA the pinned emoji font has no glyph.
  The primary face draws its `.notdef` box, and only visible ink counts toward `Common`.
  If a missing glyph still has no bitmap or outline to check in a bitmap run, any visible part of its reserved space counts.
  `render` and `explain` show equal counts once.
  A count unique to one theme has a `light:` or `dark:` prefix.
  Chrome 158 on macOS draws Thai, Bengali, Devanagari and Khmer in a system fallback face, U+F8FF as the Apple logo of its primary face, and U+0378, U+E000, U+F0000 and U+FDD0 as the primary face's `.notdef` box; `sosie-ref:stage0` has no fallback face for those samples.
  `sosie-ref:stage1` adds the four script faces.
  `tests/fixtures/github/notdef.json` contains both the Chromium reference and the macOS measurements.
  `characters_github_draws_and_sosie_draws_as_boxes_are_a_loss_by_script` uses only the macOS face names, ink and width to decide which samples are boxes.
  Before rendering, the host registers every pack that `draw::packs_for` returns for the requested view.
- A character that the family list lacks draws in the regular face of the first fallback face that has it, at every weight and in italic text.
  That holds for `►` in bold body text, drawn in Liberation Mono regular, and for `‽` in bold `code`, drawn in Noto Sans regular.
  A color emoji has no bold form.
  In italic text it leans like the other glyphs of a regular face, and a `g-emoji` stays upright, because GitHub gives it `font-style: normal !important`.
  sosie makes the other glyphs of a regular face bold and italic itself, as Chromium does.
  From weight 600 a glyph has an outline of `size × (1/24 to 1/32)` CSS px at 9 to 36 px with miter joins.
  In italic text it leans by 1/4 of its height.
  Its advance stays the same.
  `crates/sosie-core/tests/symbol-faces.json` holds Chromium's faces and widths, captured by `tools/oracle/capture-symbol-faces.sh`.
  `glyph-coverage.json` holds its pixels for a glyph of Noto Sans CJK, Arabic, Hebrew, each of the eight script faces, Noto Sans Symbols2 and Liberation Mono in regular, bold, italic and bold italic text.
  In an SVG image each such bold glyph counts as 4,096 units of work.
  Faces not in the lock are refused.

## Text layout

- Line breaking: ICU4X UAX #14 at `line-break: auto` (Normal strictness), with Blink's ASCII fast path.
  A sign of class PR or PO after `/`, `.`, `,`, `:`, `;` or a closing bracket stays on the line of the number before them, such as the `−` in `+620/−7`, as in ICU's number rule.
  After any other text, as in `a/−7`, and between two characters up to U+00FF, as in `5/±7`, Chromium breaks there.
  U+00B7 counts as a letter there.
  `crates/sosie-core/tests/number-signs.json` holds Chromium's breaks in 1,452 such texts, captured by `tools/oracle/capture-number-signs.sh`.
  For a Thai, Lao, Khmer or Myanmar run of class SA with its word list loaded, sosie uses ICU 74.2's word boundaries.
  The lists in `assets/chromium/icu` come from Chromium 141.0.7390.37: `thaidict.dict`, `laodict.dict`, `khmerdict.dict` and `burmesedict.dict`.
  The Khmer engine uses Chromium's `khmer-dictbe.patch` thresholds.
  It joins unknown text to the preceding dictionary word if that word has fewer than 10 characters and the next lookup finds no word after examining fewer than 5 characters.
  The next plausible word boundary ends the search.
  The other engines use 3 for both thresholds.
  With the word list loaded, a Thai run of at most 4 characters or a Lao, Khmer or Myanmar run of at most 3 has no internal break.
  `กข` and `ประเทศไทย` stay whole.
  `สวัสดีครับ` breaks after `สวัสดี`.
  Adjacent runs with both word lists loaded have no break between them, so `ภาษาไทยភាសាខ្មែរ` breaks only inside `ภาษาไทย`.
  Without a required word list, core layout keeps ICU4X 2.4's script boundaries.
  At 0 px `กក` splits if either list is missing.
  Without the Lao list, `ຝຣັ່ງ` splits before `ຣ` (U+0EA3), which ICU4X excludes from its Lao slice.
  WASM `render` returns `pack-missing` instead.
  sosie carries no LSTM model.
  `crates/sosie-core/tests/khmer-breaks.json` holds Chromium's lines of 14 Khmer texts at 0, 60, 120 and 240 px and `crates/sosie-core/tests/burmese-breaks.json` those of 12 Myanmar texts at 0 px, captured by `tools/oracle/capture-khmer-burmese.sh`; the reference image has no Myanmar font, so only 0 px, where every opportunity ends a line, is independent of glyph widths.
  `crates/sosie-core/tests/script-lines.json` holds Chromium's line starts and widths of 10 Devanagari, Bengali, Tamil, Thai, Lao, Khmer, Georgian and Armenian paragraphs in GitHub's sans and mono stacks at 0, 120, 240 and 454 px, captured by `tools/oracle/capture-script-lines.sh`; sosie matches the line starts of all 80 cases and their widths within 1/64 px.
  `crates/sosie-core/tests/thai-lao-breaks.json` holds Chromium's lines of 39 Thai and Lao texts at 0, 60, 120 and 240 px, captured by `tools/oracle/capture-thai-lao.sh`.
- `Paragraph::word_break`: `WordBreak::Normal`, or `WordBreak::BreakAll` for CSS `word-break: break-all`.
  `BreakAll` adds the opportunities of Chromium 141.0.7390.37's break-all class table to the normal ones.
  For example: between two letters or digits, before `-`, `(` or `$` after a letter or digit, after `/`, `.`, `)`, `}`, `!` or `%` before a letter or digit, after `-` only before a digit, and never before `/` or `.`.
  `+` counts as a letter, U+058A, U+05BE, U+1400, U+2010, U+2E17, U+2E40, U+2E5D and U+10EAD as class BA as in Chromium's ICU, a combining mark keeps the class before it, and spaces, tabs and newlines take no part.
  A line that starts inside a word takes its first opportunity from the text from the line start on, as Chromium restarts its break iterator there: `-§`, `-ก` and `-Ö` have no break opportunity after the `-` at the start of such a line, and have one elsewhere unless a Hebrew letter comes before the `-`.
  With `Normal` sosie rechecks only a line whose first grapheme starts with a character of class HY or BA, with the classes above, also with combining marks after it.
  A `-` before a digit there has no opportunity, because no letter or digit precedes it on the line, so a 13.9 px line keeps `-2` of `humboldt-2024` together.
  After the other characters the recheck gives the opportunity Chromium has, so `־` of `בדיקה־https` ends its line at 41 px, as do U+2012 and U+10EAD after `תקלה`.
  `crates/sosie-core/tests/line-start-dashes.json` keeps 1,051 text and width pairs at 12 to 65 px from 6,137 lines measured around 34 dash characters in Chromium 141.0.7390.37 on `sosie-ref:stage0`.
  `tools/oracle/line-start-dashes.mjs` remeasures the same pairs on `sosie-ref:stage1`, where 68 results change and 1,049 distinct text and line splits remain.
  The original selection excludes 47 lines where sosie differed from Chromium: 37 after a soft hyphen, 6 after a maqaf and 4 after U+2027.
  Every other `Normal` line keeps the paragraph's break opportunities unless it starts inside a Thai, Lao, Khmer or Myanmar run.
  In that case, sosie segments the run again from the line start until a break coincides with a paragraph break opportunity or the run ends.
  At 0 px `ภาษาขร้า-` breaks after `ภาษา` and keeps `ขร้า-` whole.
  `crates/sosie-core/tests/thai-line-starts.json` holds Chromium's 18 lines of a Thai sentence at 40 px under `overflow-wrap: anywhere`.
  `overflow-wrap: anywhere` can still split them.
- Shaping: harfrust per run of face, size, script and direction.
  A span boundary splits a run only when padding sits at it, so equal adjacent spans keep kerning and Arabic joining.
  Each run is shaped with the five characters before and after it as context, so Arabic letters join across a mark in another face, a span and a line end as in Blink.
  Paint splits each shaped run back into its spans.
  A span piece starts at the leftmost layout position of all graphemes its glyph clusters cover, so an RTL ligature paints from its visual left edge.
  Each CJK face gets the `chws` feature.
  A CJK open bracket after punctuation, and a CJK closing bracket or full stop before punctuation, lose half of their own font size in advance, at most their whole advance.
  The punctuation beside them counts in any face: full-width signs, `·`, `‧`, narrow brackets and `“”‘’`, an open bracket only after an opening, middle or full-width closing sign, a closing one only before a closing or middle sign.
  In the SC, TC and HK faces `“”‘’` are full-width brackets, in the SC faces `：` and `；` close like a full stop, and in the TC and HK faces `、。，．` are middle signs.
  An SVG text has the same rule across its elements, up to a character with an `x` or `y` of its own.
  Paint removes the trim on the glyph's blank side: the left of an open bracket and the right of a closing bracket or full stop.
  A right-to-left run mirrors brackets, so their sides swap there; full stops and commas keep theirs.
  A closing bracket at the end of an overflowing line loses half its size too, on any line under a wrapping strut and on a soft-wrapped line under a `pre` strut.
  An RTL paragraph aligns the line by its trimmed width.
- Effective size: shaping, CJK trims, vertical metrics and glyphs use the font size truncated to 1/100 px in f32, `floor(size × 100) / 100`, as Blink 141's `FontDescription::EffectiveFontSize` does.
  8.5386 px becomes 8.53 px, and 10.11 px becomes 10.1 px, because 10.11 × 100 is 1010.99994 in f32.
  Line height uses the unrounded size.
  Blink caches fonts by `floor(effective size × 100)` once more, so 16.38 px shares an entry with 16.37 px, and the size the renderer saw first, also on an earlier page, wins for both; sosie uses the effective size of each run.
  `tests/golden/synthetic/rows` holds the Chromium rows and widths that `text_sits_on_chromiums_baseline_row_and_width_at_every_font_scale_and_dpr` checks.
- Sizes are truncated to 26.6 fixed point (`floor64(size * dpr)`).
  Advances come from that size, or from the strike ppem for a bitmap face.
  A glyph with zero advance after shaping, such as a mark or a hidden variation selector, has exactly zero here too.
  `Paragraph::advances` picks the outline advance: `Advances::Exact` scales the font units by the 26.6 size, `Advances::FreeType` takes FreeType's fixed-point `linearHoriAdvance` as Chromium does, `FT_MulDiv(units, FT_DivFix(floor(size × 64), upem), 64)`, rounded at both steps.
  The Markdown engine uses `FreeType`.
  The chart and the synthetic gates use `Exact`.
- Line fitting follows Blink: item widths rounded up to 1/64 px, a fit check with 1/64 px tolerance on every line, a reshape at each candidate break, and an `overflow-wrap: anywhere` fallback.
  Each line starts without that fallback and turns it on when a wrapping span or the strut applies its style on that line.
  An overflow in a `pre` span that starts the line therefore gets no retry.
  A candidate whose cut HarfBuzz marks safe to break reuses the last reshape's advances.
  Measuring one line's candidates reshapes at most 6 times over the normal pass and the `overflow-wrap: anywhere` pass together, and later candidates reuse the last reshape's advances.
  The fallback measures each prefix with the same 1/64 px tolerance.
  It breaks only where the white-space rules allow a break, and at the first such position when no break fits.
- `white-space`: `normal`, `pre`, `pre-wrap` and `break-spaces`, with `tab-size`.
  Line breaking ports Blink's `LineBreaker` from Chromium 141.0.7390.37 (`line_breaker.cc`, `shaping_line_breaker.cc`); NOTICE carries Chromium's license.
  - Items: every span gives an open and a close item that carry its inline padding, text items split at span, bidi level, tab and newline boundaries, tab runs, CR and LF items, and one item per inline box.
    Spaces that start the paragraph or follow a preserved newline in a `pre-wrap` or `break-spaces` span get a generated break opportunity after them and form their own item, so their width rounds up to 1/64 px on its own.
  - Lines: each line walks the items through Blink's states (continue, trailing, overflow, done) and handlers for text, trailing spaces, forced breaks, controls, inline boxes, open and close tags, overflow and rewind.
    After an overflow, the breaker walks back to the last break opportunity and breaks text inside an item where it may.
    `normal` trailing spaces collapse, `pre-wrap` trailing spaces hang, and `break-spaces` trailing spaces take space and may break after each one.
  - Opportunities: after a run of spaces, tabs and newlines (UAX #14 LB7 and LB18), after each of them under `break-spaces` (CSS Text 3), never at another control character, and else UAX #14.
    A space run also allows a break before a CRLF that follows it, as before a lone CR.
    Between `-` and a digit only when an ASCII letter or digit precedes the `-`, as Chromium 141 breaks.
    Never after a `-` or U+2010 that starts the text or follows a break opportunity, with any combining marks after it, before a character of class AL, AI, SA or XX; after `-` only before a non-ASCII one, because the ASCII table decides ASCII pairs.
    Chromium 141 keeps `a -Ödem` together this way, and `crates/sosie-core/tests/hyphen-breaks.json` holds 1,901 texts with their line starts in Chromium 141.0.7390.37.
    A close tag moves the opportunity of the item before it behind itself.
    A close tag of a wrapping span allows a break before a following space or tab; under a `pre-wrap` or `break-spaces` strut only when a space or tab also precedes it.
  - Line boxes: a line takes height when its last item carries Blink's `should_create_line_box`.
    Text, preserved trailing spaces, a forced break, an inline box and a span edge with padding set it, and every later item on the line keeps it.
  - A run of tabs in one span at one bidi level forms one item and rounds up to 1/64 px as a whole.
    In LTR its first tab, in RTL its last tab, advances to the next tab stop of the strut's font from the run's position on the line; every other tab advances by the full tab width.
    That position counts the padding of a span with no text only when the span's open item is on the same line.
    LF and CRLF end a preserved line, and one at the end of the text adds no line.
    A CR and an LF in different spans stay two characters with no break opportunity between them.
    The `overflow-wrap: anywhere` retry breaks at every grapheme boundary, so it may break between a lone CR and a CRLF that follows it.
    A lone preserved CR paints nothing, takes no width and adds no break opportunity.
    A `normal` space after a preserved newline collapses.
    A `normal` space at a line start, alone or after preserved CRs, paints nothing and takes no width, also when the breaker measures the line.
    A tab size of 0 gives a tab no advance.
  - Collapse follows Blink's `InlineItemsBuilder`: a collapsible run that holds a newline disappears when U+200B precedes or follows it, also across spans.
    The generated break opportunity after spaces that start the paragraph or follow a preserved newline in a `pre-wrap` or `break-spaces` span counts as a U+200B before such a run.
    A space that an earlier span lost this way comes back when later text or an inline box follows.
    An empty text span is transparent to collapsing.
    A collapsible space at the end of the paragraph is removed, also behind close items.
  - Padding: a span whose text collapses to nothing keeps both paddings before the next content, on the line that also holds its open or close item.
    The padding of a `normal` trailing space removed at a line end stays on the line.
- Font size: 0 to 256 CSS px, else `layout` returns `LayoutError::FontSize`.
  256 px times the maximum dpr of 4 is 1,024 device px, the largest size the glyph raster draws.
  GitHub's largest text, 32 px, times D6's largest font scale, 2, is 64 px.
- Vertical metrics: ascent and descent round to whole px, as Blink's `FontMetrics::AscentDescentWithHacks` does.
  Above a `Paragraph::dpr` of 1, Chromium on Linux turns on subpixel positioning, and a descent that rounded down then takes 1 px from the ascent.
  `above = ascent + floor((line-height - ascent - descent) / 2)`.
  A line takes the maximum over the strut, every span with a grapheme or an open or close item on it, and the span of the preserved newline that ends it.
  An inline box counts as its height above the baseline.
- Line height: a unitless `line-height` multiplies the font size rounded to 1/64 px, and the product truncates to 1/64 px, as Blink 141 does in LayoutUnits (`ComputedStyle::ComputedLineHeightAsFixed` with `ComputedFontSizeAsFixed`, `MinimumValueForLength`).
  Inline code at 11.9 px gets 11.90625 × 1.5 = 17.859375 px.
- Bidi: unicode-bidi per paragraph, with rule L1, so tabs and the whitespace before them take the paragraph level.
  U+200B and other BN characters take the level of the next character before a paragraph or segment separator.
  A preserved CR takes the level of the next character in its span other than CR or LF, else of the previous character in its span, else of the next character, else of the previous one unless that is an LF.
  CRs at the end of a line with nothing after them take the paragraph level.
  A `normal` space removed at a line start, and the CRs before it, take the level of what follows.
  Runs on a line are placed in visual order.
  Each visual run of one span carries the span's inline-start and inline-end padding; in an RTL paragraph inline-start is on the right.
  A `normal` space that stays in the line results at a line end and is followed by preserved hanging whitespace forms its own run at the paragraph level, and that run carries the end padding of its span.
  The same holds when a CR follows that space on the line: the space takes the paragraph level and its run carries the end padding.
  Before an LF alone the end padding stays with the span's text.
  A `normal` space that the breaker skips at the end of an overflowing line, after an `overflow-wrap: anywhere` break, belongs to no line result: it takes no width, takes the level of the text before it in its span, and leaves the end padding with that text.
  An RTL base paragraph aligns to the right edge.

## Raster

- Glyph outlines: every point is on a grid of 1/64 device px, and the y of every line end rounds to 1/4 device px, with halves rounded down the page as Skia's `SkAnalyticEdge::SnapY` does.
- Glyph curves: a quadratic or cubic curve is cut at its y extrema, and each part becomes 2 to 64 lines from its top to its bottom, stepped in 16.16 fixed point as in Skia's `SkAnalyticQuadraticEdge` and `SkAnalyticCubicEdge`.
  A line of a quadratic curve that falls 2 device px or more ends on a whole device row.
  In an outline that is not convex, each line starts where the line before it ended after the rounding.
- Coverage of a glyph and of a shape in an SVG image: that of Skia's `SkScan_AAAPath.cpp` in integers, in `paint/walk.rs`.
- Coverage of any other shape: analytic area coverage with 16 y-subsamples per pixel.
- Glyphs: x quantized to 1/4 device px, baseline y rounded to the device pixel.
- Mask gamma: Skia's preblend with contrast 0.2 and gamma 76/64, which is 1.2 rounded down to 1/64 as in Skia's `SkScalerContextRec::setDeviceGamma`.
  The table is chosen by the top 3 bits of the luminance `(r*54 + g*183 + b*19) >> 8`.
  Each channel first keeps its top 3 bits, repeated to fill the byte, as in Skia's `SkMaskGamma::CanonicalColor`, so `#1f2328` has the table of black.
  The 8 tables are embedded as bytes, so no float library call reaches the output.
- Emoji: the 109 ppem CBDT strike with premultiplied 8-bit texels, one 2 by 2 box mip level per halving, rounded down, then Skia's bilinear sampling with weights in sixteenths and clamped edges for each pixel whose center is in the image.
  The texel positions step in 32.32 fixed point along a row, from a new start every 127 columns as in Skia, and in 16.16 down the rows.
- Images: the smallest level that still covers the drawn size, with the same sampling as for an emoji.
  Level k has 1/2^k of the width and height, rounded up, as in Chromium's `cc::MipMapUtil`.
  The texel positions come from the width of the level as `whole × (level / whole)` in `f32`, so a level of 303 px for an image of 1210 px counts as 302.99997 px.
  A JPEG has the pixels of libjpeg's smaller inverse DCT at 1/2, 1/4 and 1/8, as in Chromium, when the whole image is drawn and both sides are whole blocks of 8 px times its largest sampling factor, such as 16 px for 4:2:0.
  When a halving meets an odd side, Skia draws the level bilinearly, with weights in 1/65536, from the mip level floor(log2(√(w × h / (W × H)))) of the w × h image, where W × H is the size of the level.
- Blending of an emoji, per channel: `s + (d*(256 - a) >> 8)` with premultiplied `s`.
  A glyph or a fill has the same formula after `s` and `a` are scaled by the coverage `c` of the pixel, `s*(c + 1) >> 8`, as in Skia's `blit_mask_d32_a8` and `SkARGB32_Blitter::blitAntiH`.
  The `c` of a glyph comes from the gamma table.
  An image with clip coverage `c` has `(s*(c + 1) + d*b) >> 8`, where `b` is Skia's `SkAlphaMulInv256(a, c + 1)`.
  The page background must be opaque.
- Rounded rects: each corner has a horizontal and a vertical radius, as CSS `border-radius` does.
  When the radii along a side sum past its length, every radius shrinks by the smallest ratio of length to sum over the four sides, as CSS does.
  A corner with a zero radius is square.
  Each round corner is one conic of weight √2/2 as in Skia, cut into halves until quadratic curves are within 1/4 device px of it, and `paint/curve.rs` turns those curves into lines.
  A border's inner radii are the fitted outer radii minus `width`, each at least 0.
  Under an opaque border, the fill of a round box ends in the middle of the border, as Blink's `kBackgroundBleedShrinkBackground` does.
- Icons: the path of an octicon becomes lines at its device size, with the same steps as a glyph.
  An arc in it is one conic for each 120°, as in Skia's `SkPathBuilder::arcTo`.
- Clipped fills: the fill's mask and the clip's mask cover the fill's device bounds, and each pixel takes `(a*b + 127) / 255` of both.
- Open-left borders: one contour along the top, right and bottom of the rect, `width` thick, with the outer right radii fitted as for fills and the inner right radii reduced by `width`.
  Its mask, non-zero, times the clip's mask, as for clipped fills.
- Polygons: the polygons of one item fill as one path with the non-zero rule, so overlapping polygons blend once.
- Hatches: a clipped fill that paints only the 135° stripes of a CSS `repeating-linear-gradient(135deg, color 0 stripe, transparent stripe period)`.
  A device pixel paints when `((x + 0.5 - x0) + (y + 0.5 - y0)) / dpr * √2/2` modulo `period` is below `stripe`, with (x0, y0) the shape's device top-left corner.
  Stripe edges get no antialiasing, as in Chromium.
- Inline code backgrounds: device rows from `ceil(base - ascent - padding)` to `floor(base + descent + padding)`, horizontal edges rounded.
  The Markdown engine draws them as fills snapped on the page grid instead (GitHub Markdown).

## Limits

`Limits::default()` accepts a dpr from 1 to 4, a device width up to 8,192 px, a device height up to 32,768 px and up to 64M pixels.
`rasterize` checks the device size with saturating arithmetic before it allocates.
A size whose RGBA byte count exceeds `isize::MAX` fails with `LimitError::Bytes`.
A fill mask covers only the part of a shape inside the pixmap.
Glyph and emoji blits clip with saturating 64-bit spans, so a glyph at any finite position outside the pixmap is skipped.
The glyph cache holds at most 12 MiB and the emoji strike cache at most 64 MiB; a cache that would exceed its budget is emptied.
A failed emoji lookup is not cached.
Text length has no cap yet.

Images: an encoded avatar may hold at most 5 MiB, at most 8,192 px per side and 16M pixels, and decode to at most 256 MiB (`image-too-large`).
For a PNG, sosie walks the chunks without allocating and reserves the frame, its RGBA copy, a bound on png's uncounted unfiltering buffer, one output row, twice the bytes of every chunk other than IDAT for the metadata copies png keeps, and 64 KiB for the decoder setup.
The decoder gets the rest as its own limit, and a budget below the reservation fails before png runs.
`tests/decode_budget.rs` measures the peak allocation of each decode with a counting allocator, accepted or refused, and keeps it under the budget.
It also keeps the peak of an SVG with a long text, many `tspan` or a font with 256 glyphs for a letter under 96 MiB, drawn or refused.
PNG and JPEG decode; any other format fails with `image-unsupported`, a truncated PNG, a JPEG without its whole header or a corrupt file with `image-corrupt`.
A body image may hold at most 10 MiB, 16,384 px per side and 16M pixels.
PNG, JPEG, WebP, the first frame of a GIF and SVG decode, picked by their first bytes.
An ICC profile with a matrix and curves converts a PNG, JPEG or WebP to sRGB while it decodes, before it scales, also a gray profile of a gray image.
`an_image_with_a_profile_has_the_colors_of_chromium` keeps each channel within 1 level of Chromium 141.
`a_jpeg_has_the_pixels_of_chromium` keeps a JPEG equal to Chromium 141, with halved colors, gray, RGB and print colors.
A baseline JPEG with the sampling factors 3x1, 1x1 and 1x1 in one scan has the pixels of Chromium 141, also at 1/2 and 1/4, as `a_jpeg_with_three_samples_has_the_pixels_of_chromium` checks.
A JPEG without its last bytes has its whole decoded rows and is transparent below them, as in Chromium, in an SVG too.
  A row of blocks counts when its last code is at least one refill of libjpeg's bit buffer before the end of the file.
  A 4:2:0 or 4:4:0 image loses one more pair of rows, and the first scan of a progressive image two more rows of blocks.
  A file cut in a later scan has all rows, and that scan ends at the block where libjpeg-turbo waits for more bytes (`paint/suspended.rs`).
  The last block of a row can be a few levels off when a refining scan ends in it.
  `a_cut_jpeg_has_the_rows_of_chromium` keeps cut files, baseline and progressive, at four sizes within 1 level of Chromium 141, and those cut in a later scan within 10 levels.
  `a_jpeg_cut_in_a_later_scan_has_the_pixels_of_chromium` keeps small files with restarts, or with one scan per color, within 1 level.
A JPEG or PNG is turned by its EXIF orientation in a comment, a review and an SVG, and its box has the turned size; a WebP stays as it is stored, as in Chromium.
A JPEG has the size of its EXIF resolution, as in Chromium: `PixelXDimension` × `PixelYDimension` counts as its size when the unit is inches and both sides are `round(pixels × 72 / resolution)`.
The orientation is that of the first `Exif` block before the pixels, from its first directory or the EXIF directory inside, as one short from 1 to 8; any other block leaves the image as it is stored.
Its decoder and its smaller level have the stored rows, and only the samples are turned, so a PNG still decodes row by row.
`a_photo_is_turned_by_its_orientation_like_in_chromium` keeps the eight orientations within 1 level of Chromium 141, and `a_photo_has_the_orientation_that_chromium_reads` keeps the box for whole and broken blocks.
A profile that keeps every color within 1 level counts as sRGB, and so does a broken one, as in Chromium.
A PNG without a profile is converted by its `cICP`, or else by its `gAMA` and `cHRM`, unless it has `sRGB`.
A `cICP` counts before a profile.
sosie reads the colors of `sRGB`, Display P3 and BT.2020 with the curves of `sRGB` and BT.709, and any other `cICP` that Chromium knows, such as PQ and HLG, adds the warning.
A `gAMA` within 5 % of 1/2.2 without `cHRM` counts as sRGB, as in Chromium.
A profile with tables, with PQ or HLG, over 1 MiB, or of a CMYK image is not applied and adds `unsupported-element` with `img[color-profile]`.
A GIF's profile has no effect in Chromium either.
An SVG may hold at most 100,000 elements, match its elements against its style rules at most 1,048,576 times, with `g > rect` as two rules and `&` as one more for each selector around it, nest at most 128 deep, also through its `use` references and masks, and visit at most 131,072 elements with its `use` references followed 8 deep.
Its coverage work, the covered area plus 16 units for each pixel row an edge crosses, once more for each factor of 16 in the mean number of edges in a row, the area of a turned image or an image in a pattern once more, its layer and blur work, 8 units for each pixel of a turned blur, 4 units for each pixel column or row of a line at most 1 device px wide, or 16 with a gradient or a pattern, 16 units for each attribute, style value and text byte of every visited element, 16 units for each byte it parses, 1,024 units for each letter of a text each time sosie places it and 4,096 for each `tspan`, `a` and `textPath` in it, 200 units for each step of a gradient in Oklab, for each emoji 16,384 units and 8 to 16 for each device pixel of its em square, 1,024 units for each dash, 1 for each number in the dash list of a shape, 128 units for each chord that measures a shape with dashes, 128 units for each part sosie tries for the outline of a stroked curve, and the decoded size of its embedded images stay within 268,435,456 units and within what is left of the 256 MiB work budget, which all SVGs of one render share, and its layers, clips, masks and embedded images share the 256 MiB decode budget.
The search for the boxes of its layers has one eighth of both limits on top, and past that a layer has the box of the clip around it.
The natural size lookup reads the whole SVG and charges 16 units per input byte before it.
A tag with n attributes takes n² units, and long names and long namespaces take more.
An SVG has at most 262,144 elements, texts and comments and 1,024 `<!ENTITY>` declarations.
Each reference to an entity counts as many input bytes as the longest entity has, and 256 times as many when an entity has a reference in it.
It also takes one unit for each `<!ENTITY>`.
Each tag and each attribute takes 4 units for each namespace prefix, and each `xmlns` attribute takes 512 more.
The renderer checks the available bytes before allocating a layer, clip, mask, coverage bitmap, blur line buffer or embedded image payload.
It draws hairline segments one at a time.
Past a limit, the SVG draws as absent.
Before it rasterizes, the renderer charges the drawn size against the 256 MiB work budget per render.
The renderer decodes one image at a time, and the light and the dark image share the pixels.
They share the drawing of an SVG too, and each of them charges its work.
sosie draws an SVG before the layout, at the device size its box has at the top of a page, and once more only where the box has another device size.
Before it decodes, it charges the decoded size its header names, a GIF's first frame included, against 640 MiB per render, and the charge stays when the decode fails.
That is room for 32 screenshots of 2880 × 1800 px, more than the tallest image holds at 800 px and dpr 2.
The renderer reads a PNG row by row unless it is interlaced, so its whole frame is never in memory.
At dpr 1, 2 and 4 it scales an image that the body holds once to the drawn device size while it decodes, when that size is smaller, and keeps 3 bytes a pixel for an opaque one.
`an_image_scaled_while_it_decodes_draws_the_pixels_of_the_whole_image` checks that the output is the same.
Any other image keeps the half-size level that still covers its drawn device size.
Each kept pixel counts 4 bytes against 192 MiB per render.
For a `picture` in a table cell, the drawn size follows from the column width that the headers of all images in the table give, before any `picture` decodes, so three 4096 × 3900 pictures in one row of a 1,200 px table come from their level of 1024 × 975 px.
When a broken image leaves its neighbours more room, the renderer decodes a `picture` again at the finer level.
A review's body and threads share both budgets.
An image past a limit, or drawn wider or taller than 32,768 device px, draws as absent.
The 32,768 device px bound is the same in the CLI and in the browser, which caps its output height at 16,384 device px.

## Chart

`chart::render` draws one bar per metric from a `Chart` at a whole CSS width W and returns the display list with the indices and line counts of wrapped names.
The reference uses W = 814 px.
Colors are 12 of the `@primer/primitives` 11.10.0 tokens in `assets/primer-tokens.json`; `node tools/extract-tokens.mjs` refreshes the file from npm, and a test compares it with `Palette::LIGHT` and `Palette::DARK`.
Text uses the primer system font stack, which resolves to Noto Sans.

- Box: a 1 px `borderColor-default` border with radius 6, on `bgColor-default`.
  Content starts 17 px inside each side.
- Header, only for a non-empty title: 12 px padding above and below, 14/21 px text at weight 600 wrapped at W - 34, a `bgColor-muted` background with top radii 5, and a 1 px `borderColor-default` bottom border.
- Row: one per metric, 10 px padding above and below, and a 1 px `borderColor-muted` top border on every row after the first.
  Four columns with 16 px gaps: name 250 px, track, value 150 px and change.
  Each cell is centered vertically in the row's content height, the tallest of its cells.
- Name: 14/21 px at weight 600 in `fgColor-default`, wrapped at 250 px.
  A wrapped name makes its row taller, and `render` reports it.
- Track: 10 px high, radius 6, which CSS fits to 5, in `bgColor-neutral-muted`, W - 482 px minus the change column wide.
  Metrics whose units match after white space collapses share one scale: the largest |before| or |after| among them.
  A chart that mixes ms, kB and a score draws each unit at full length.
  Segments are rectangles clipped by the track's rounded rect.
- Decrease, |after| < |before|: a solid tone fill from 0 to max(|after|, 0.5 % of the track), then the removed part from |after| to |before|: a 1 px open-left outline of the tone fill at 55 % alpha with right radii 6, and inside it a hatch of 3 px tone fill at 45 % alpha and 3 px clear with right radii 5.
  The stripes start at the outline's inner top-left corner, so they never cross the outline, and the removed part has no edge toward the solid fill.
  Increase: a solid `borderColor-emphasis` segment from 0 to |before|, then a solid tone fill from |before| to |after|.
  Equal magnitudes: one tone fill from 0 to max(|before|, 0.5 % of the track).
  The tone fill is `bgColor-success-emphasis`, `bgColor-danger-emphasis` or, at 0 %, `borderColor-emphasis`.
- Value: 12/18 px, right-aligned in 150 px: `format_value(before, "")` in `fgColor-muted` at weight 400, a drawn arrow, then `format_value(after, unit)` in `fgColor-default` at weight 600.
  The arrow's 18.75 px advance counts toward the 150 px.
- Arrow: an inline box 18.75 px wide with 5 px on each side of the ink.
  The ink is 8.75 px long in `fgColor-muted`, filled as three quads: a shaft 0.95 px thick and two arms at 45° whose outer edges run 3.35 px back and 3.35 px up or down from the tip.
  Each arm is 0.95 px thick, so its horizontal width is 0.95 × √2 px.
  The shaft's center lies 4.25 px above the baseline.
  The numbers come from U+2192 in the 12 px system font of the design mock at dpr 2: ink 8.42 px to the blunt tip and 8.68 px to the miter point, stroke 0.96 px, arms reaching 3.37 px above and 3.35 px below the center, center 4.23 px above the baseline, and 5 px of ink gap on each side.
- Change: 14/21 px at weight 600 in the tone's text color, right-aligned and ending at W - 17.
  The column is as wide as the widest change of the chart and at least 64 px.
- Width: W from 646 to 4096 CSS px.
  646 = 34 + 250 + 150 + 64 + 3 × 16 + 100 leaves a 100 px track beside a 64 px change column.
- Height: 1 + header + rows + separators + 1, with each row 20 + its content height.
  A one-line row is 41 px.
  The reference input of four metrics with a title is 814 by 215 CSS px.
- Formatting: `format_value` matches `Intl.NumberFormat('en-US', { maximumFractionDigits: 2 })` with U+2212 as minus.
  It rounds the decimal that JS `Number.prototype.toString` picks: the shortest round-trip digit count, and of those the decimal nearest the binary value, ties to even.
  The value text collapses whitespace runs to one space and trims both ends, as `white-space: nowrap`, and stays on one line.
  `percent_change` rounds the exact binary value to 0 digits at 10 % or more and to 1 digit below, ties away from zero, as `toFixed`.
  `tests/chart-format.json`, generated by Bun from the JS functions, pins both.
- Tone: neutral at 0 %, success when the sign of the change matches `lower_is_better`, danger otherwise.
- Errors: no metrics, an empty name, a non-finite value, before 0, a change that is not finite or reaches 1e21 (JS would switch to exponent notation), W outside 646 to 4096 CSS px, a dpr 2 surface beyond `Limits::default()`, a title or name line wider than its width plus the line breaker's 1/64 px tolerance, a value wider than 150 px, and a change column that leaves the track below 100 px.
  A metric error carries the metric index.
- Warning: `sosie chart` prints one stderr line per wrapped name, still writes both files and exits 0.
- The Chromium gates do not cover charts.
  Tests check the geometry against numbers derived from the CSS.

## GitHub Markdown

`github::render_markdown(fonts, body_html, options)` draws the HTML that GitHub serves for a comment body (`body_html`).
html5ever parses it as a fragment.
The result holds the display list, a report (width, height, warnings, clipped lines) and the block and line geometry the gates compare.

- Options: width 200 to 2,000 CSS px, dpr 1 to 4, font scale 0.5 to 2, theme light or dark, `page_y` from 0 to below 1.
  Each value outside its range fails with its code: `width-out-of-range`, `dpr-out-of-range`, `font-scale-out-of-range`, `page-y-out-of-range`.
- Input limits: at most 1 MiB of HTML (`html-too-large`, checked before parsing), at most 33,554,432 comparisons of attribute names with the names before them in their tag (`html-too-large`, counted before parsing; 8,192 attributes in one tag are allowed, 8,193 are not), at most 262,144 elements, texts and comments (`html-too-large`, checked after every 512 bytes of parsing) and an element depth of at most 128 (`nesting-too-deep`, checked after every 512 bytes of parsing, so a deeper body stops the parse early).
  The parser may add copies of open tags, as it does for each paragraph after an open `<b>`, up to 16,384 bytes more than the size of the input, and stops above that with `html-too-large`.
  An element name above 128 bytes, a class list above 512 bytes and more than 64 `pl-` classes around an element each count as `?`, so the element has the warning `unknown-element`.
  The output limits of Limits apply to the drawn surface (`output-too-large`).
- Blocks drawn: `p`, `h1` to `h6`, `ul`, `ol`, `li`, `blockquote`, `hr`, `pre`, `div.markdown-alert`, `table` with `thead`, `tbody`, `tfoot`, `tr`, `th` and `td`, `details` with its `summary`, `dl` with `dt` and `dd`, `section.footnotes`, and the `div.Box` of a permalink snippet.
  An empty block without padding or border lets its margins collapse with the margins around it, as the empty `p` that GitHub puts after a permalink snippet does.
  Inline: `strong`, `b`, `em`, `i`, `del`, `s`, `strike`, `code`, `tt`, `a`, `g-emoji`, `br`, `span`, `sub`, `sup`, `kbd`, `relative-time`, and `img` with its bytes.
  Top-level lists draw disc and decimal markers, a list inside a list circle and lower roman, deeper lists square and lower alpha.
  A list number has the weight and slant of the text around its list.
- Headings: the `.3em` bottom padding of `h1` and `h2` is 0.3 times the heading's scaled font size, truncated to 1/64 px, as Blink 141 converts a fixed length with `LayoutUnit(float)` in `MinimumValueForLength`.
  At font scale 1, an `h1` gets 8.390625 px, an `h2` 6.296875 px; at 1.875, an `h1` gets 15.75 px.
  `tests/fixtures/github/heading-padding.json` holds Chromium's heading heights at 159 font scales from 0.5 to 2.
- Heading blocks: a repository file wraps each heading in a `div.markdown-heading` with an `a.anchor` after it.
  The anchor takes no space and stays invisible until the pointer is on it.
  The heading keeps its margins: only as the first element of the body it has no top margin, and as the last one it keeps its 16 px below.
  `tests/fixtures/github/file-headings.json` holds Chromium's boxes for the block in the body, a list, a quote, an alert, a panel and a `summary`, captured with `tools/oracle/capture-details.sh <image> tests/fixtures/github/file-headings.json`.
- Code blocks: the `pl-*` classes of GitHub's highlighter map to the prettylights tokens of `assets/primer-tokens.json`, with the class map of github-markdown-css 5.9.0.
  A token without a color of its own, such as `pl-cce` or `pl-kos`, keeps the color, weight and background of the token around it, in code blocks, diff rows and suggested changes.
- Tables: GitHub lays a table out as a block of `width: max-content; max-width: 100%` with collapsed 1 px borders.
  Each line starts and ends at the outer edges of the first and last line across it, each at a whole CSS px on the page, as `the_lines_of_a_table_end_together` checks.
  Each column's minimum is its widest unbreakable run plus padding and border, its maximum its widest unwrapped line.
  The width of a run is the difference between its end and its start in the text item, each rounded up to 1/64 px, as in Blink's `ShapeResult::CachedWidth`; `tests/fixtures/github/column-rounding.json` holds 11 tables on github.com, which `columns_are_as_wide_as_on_github` checks.
  When a text item ends at a break opportunity, its padding at the end, such as that of inline code, counts with each of its runs that starts a line without padding before it, as in Blink's `LineBreaker::HandleTextForFastMinContent`; `tests/fixtures/github/code-columns.json` holds 12 tables with inline code on github.com, which `columns_with_code_are_as_wide_as_on_github` checks.
  A table whose maximum fits takes the maximum widths; otherwise each column gets its minimum plus a share of the free width in proportion to its maximum minus its minimum, in 1/64 px, with the rest on the last column, as in Blink's `DistributeInlineSizeToComputedInlineSizeAuto`.
  The `width` of a cell is read like the `width` of an image, except that a cell ignores 0.
  In px it is the maximum of its column with padding and border.
  A column with a `width` in percent gets that share of the table width, at least its minimum.
  The free width goes to the percent columns first, then to the px columns, then to the others.
  `nowrap` keeps the text of a cell on one line.
  `tests/fixtures/github/cell-attributes.json` holds 26 tables with these attributes on github.com, which `cells_with_sizes_sit_where_github_draws_them` checks.
  `th` is bold and centered, cells take `align` or `style="text-align: …"`, cell content is vertically centered in its row or takes `valign` `top`, `middle` or `bottom`, and every even body row takes the muted background.
  A cell can contain paragraphs, ordinary lists, flat unordered task lists, code blocks and `details` panels.
  Only the marker and summary of a closed panel contribute to the column width and row height.
  An open panel includes its body.
  A `pre` can be a direct child or sit inside `div.highlight` or `div.snippet-clipboard-content`.
  In a flat task list, every item has a checkbox and inline content only.
  Paragraphs and each line of code use the cell's alignment.
  The cell's content height includes the last block's border box, even for an empty paragraph.
  A `th` keeps the last block's bottom margin.
  A `td` removes it.
  The column's minimum and maximum widths include the ordinary list indent of 2 em or the space for a task's handle, checkbox, gaps and actions.
  Code lines do not wrap.
  The widest code line plus 16 px of padding on each side determines the minimum width.
  Each newline ends a line, including a blank one, without adding width.
  Only highlighted blocks have a minimum height of 52 px.
  A bare `pre` has no bottom margin at the end of a `td`.
  A clipboard wrapper keeps the 16 px margin inside the cell, including for the equivalent `POST /markdown` input.
  A heading `h1` to `h6` in a cell has its font, its margins and its line, and its bottom margin counts for the height of the row when a `div.markdown-heading` is around it, as `headings_in_cells_sit_where_github_draws_them` checks for 4 tables of `tests/fixtures/github/cell-headings.json`.
  Other blocks in a cell appear as paragraph text with `unsupported-element`.
  `tests/fixtures/github/table-cells.json` contains Chromium's block boxes and text positions for ten cases at 390 and 800 px in both themes.
  Row groups draw in source order; Chromium moves a `tfoot` below the body.
  GitHub's pipe tables have no `tfoot`.
- Cells over several columns and rows: `colspan` and `rowspan` place cells as HTML does.
  A cell takes the first free column of its row, `rowspan="0"` lasts until the end of its `thead` or `tbody`, and no cell goes past that end.
  Cells of one column set the column widths first.
  Then each wider cell adds the width that it lacks to its columns, the narrowest span first, with the rules that divide the width of the table; a column in `px` grows only for a cell with a width in px.
  A column in which only wide cells start counts as an empty one.
  Cells of one row set the row heights first.
  Then each taller cell adds the height that it lacks, the shortest span first: to the rows after its first in which another tall cell starts, else to its rows in proportion to their heights, else to its last row.
  A row without a cell of its own has no height.
  A line is drawn on each edge of a cell and on no other place, and a cell has the ground of the row in which it starts.
  Above a missing cell without a cell above it, the row's own top border is visible, in `--borderColor-muted`.
  `tests/fixtures/github/table-spans.json` holds 58 tables on github.com, which `cells_over_several_columns_and_rows_sit_where_github_draws_them` and `only_the_edges_of_a_cell_have_a_line` check.
  A table with overlapping cells or with more than 1,000 columns under spans adds `unsupported-element`, and each of its cells covers one column and one row.
  The same holds for each table with spans or gaps after the grids of such tables in the document have 262,144 places together.
  A list marker beside a table that starts its item takes the first row's bottom content edge as its baseline; `tests/fixtures/github/table-markers.json` holds the Chromium rows that `a_list_marker_sits_on_the_first_table_row_baseline` checks.
- Overflow: GitHub scrolls a code block, a table or a diff row wider than its box, and the page shows the left part.
  sosie draws that view: the content is clipped at the box edge, each clipped line counts in `clipped_lines`, and the render adds the warning `overflow-clipped` with the element `pre`, `table` or `diff`.
  The copy button hides code too: when ink of a code character lies under it, the render adds `overflow-clipped` with the element `clipboard-copy`, as `code_under_the_copy_button_is_reported_once_per_line` checks.
  Spaces under the button add no warning.
  Such a line counts once in `clipped_lines`, also when the block's or the table's edge clips it as well.
- A block inside inline elements, such as an `hr` in an `em` or a heading in a link, is a block of the page in the style of these elements, as `blocks_in_inline_elements_sit_where_github_draws_them` checks for 52 bodies of `tests/fixtures/github/inline-blocks.json`.
  A link with a `p`, a plain `div`, a `pre` or a `blockquote` directly in it is a block as wide as its content, at most as wide as the space around it, and at the left, in the middle or at the right of an aligned block, as GitHub has `width: fit-content` for it.
  A link with a `pre` directly in it has the whole width.
  In a `sub`, `sup` or `samp`, the size of a heading, the indent of a list and the padding of a quote are in `em` of the smaller letters.
  An underline or a strike of such an element has the thickness and the place for the letters of the block.
- A formula is its TeX with the `$`, as on github.com before the script of `math-renderer` loads.
  In a line it is an inline block: it moves to the next line as a whole, breaks inside only when it is wider than the line, and has no underline or strike from the elements around it.
  A display formula is a block without margins.
  In a `sub` or `sup`, github.com hides the formula before the script loads, and sosie draws it.
  `math_sits_where_github_draws_it_before_load` checks this for the bodies of `tests/fixtures/github/math-places.json`.
- Any other element draws its text content in the style around it: a block as one paragraph, an inline element as one run.
  It adds the warning `unsupported-element` with the element name, and for a `div` or `section` its first class.
  Inside a code block every element except `span` and `code` adds the warning.
  Inline `code` draws all its text as one padded box; each element inside it except `span` adds the warning.
  An `img` or `picture` without decoded bytes for its selected source draws its alt text and adds `missing-media`.
  When its host answered with an error, or its bytes are corrupt or in no image format, and the `img` has no `width` or `height`, Chromium's 16 px broken-image icon comes first, its top on the top of the line's strut.
  An uploaded image whose address answers with an error has no icon, because its repository can be private.
  The 7 fallback fixtures (broken image, inline and block math, dl, ins, samp, var) check this code.
- Every element of a drawn fragment ends in one recorded outcome: drawn, consumed by the parent that draws it, hidden in a closed `details`, or a fallback with its warning.
  A hidden element adds no warning, because GitHub does not show it either.
  An element whose tag, class, attribute value, parent or child order is not in the [Markup](#markup) table adds `unknown-element`, also when sosie draws it.
  Diff and suggestion rows are checked before their spans are read, in `sosie resolve` and in `render`.
- Layout runs left to right.
  The adapter reads no `dir` attribute, so a right-to-left body keeps its list markers, indents and quote borders on the left.
  A block whose resolved direction is right to left adds `rtl-unsupported`.
  The direction follows HTML: `dir="rtl"` and `dir="ltr"` set it, `dir="auto"` takes the first character of bidi class L, R or AL outside descendants with their own `dir` and is left to right without one, and an element without `dir` takes its parent's direction.
- Images: an `img` with decoded bytes is an inline box at its natural size, sized by its `width` and `height`, as attributes or in `px`, `%` or `em` of its `style`, and by GitHub's `max-width: 100%` and `max-height` style, capped at its container, with its bottom on the baseline.
  In a table cell its container is the column: the image adds its own width to the greatest width of the column and nothing to the least width.
  `tests/fixtures/github/cell-images.json` holds 12 tables with images on github.com, which `images_in_cells_are_as_large_as_on_github` checks.
  sosie reads both attributes as Chromium does: white space, digits with an optional fraction, then `%` for a percentage.
  Any other text after the number has no effect, so `100px;` is 100 px, and neither has a value without a digit at its start, such as `-50` or `auto`.
  A percentage `width` is a share of the container's width, rounded down to 1/64 px, and counts toward the greatest width of a column as if it were absent.
  A percentage `height` has no effect.
  `tests/fixtures/github/image-widths.json` holds github.com's sizes of 262 images with such values and styles in paragraphs, lists, quotes and table cells, which `images_take_their_width_and_height_like_on_github` checks.
  In a repository file, GitHub keeps `width` and `height` in the `style` of an `img`.
  A value in px or percent there replaces the attribute, and a percentage `height` counts as `auto`.
  Any other unit, such as `em`, draws the attribute and warns `unknown-element` with `img[style]`.
  GitHub plays an image with `data-animated-image`, which its HTML has on each GIF outside a `picture`, in an `animated-image` element, an `inline-block`.
  That player is as wide as the `width` attribute says, in digits, `px` or percent of the container, and as wide as the image without one, up to the container.
  The image is as wide as the player, a percentage in its `style` is a share of the player, and the text after it starts at the end of the player.
  In a table cell, a player with a `width` in px adds its width to the least width of the column.
  `tests/fixtures/github/animated-images.json` holds github.com's boxes of such images in a file and a comment, which `animated_images_sit_where_github_plays_them` checks.
  GitHub hides a GIF when its link holds a second element, such as a `br`, or when another element of the link is around it; sosie draws it.
  `align="top"` puts its top at the top of the line, `align="middle"` its middle on the baseline and `align="absmiddle"` its middle half an x-height above the baseline, as Blink maps them to `vertical-align`.
  `valign="top"` and `valign="middle"` on an image have the effect of `align="top"` and `align="absmiddle"`; a tall `top` image grows the line downward.
  `tests/fixtures/github/aligned-images.json` holds github.com's boxes of 49 such images in paragraphs, tables, headings, lists, quotes, links, bold text, `sup` and a summary, which `aligned_images_sit_where_github_draws_them` checks.
  `align="left"` and `align="right"` float an image on github.com; sosie draws it in the line and warns `unknown-element`.
  A height that follows from the width and the aspect ratio is rounded down to 1/64 px, as Chromium's layout units are, so a 1331 × 311 image at 324 px is 75.703125 px tall.
  Without a `width` attribute, the width then follows from that height, so a 1200 × 240 image at 324 px is 323.984375 px wide.
  sosie computes that height in f64 before it rounds, so a 336 × 315 image at 324 px is 303.75 px tall, as in Chromium, and not one step below.
  An image with GitHub's fallback styling for some private uploads, the class `js-gh-image-fallback` with `border-radius: 6px`, `background-color: var(--bgColor-muted)` and an `aspect-ratio`, is clipped to that radius, with the muted background, `#f6f8fa` in light and `#151b23` in dark, behind its bytes.
  Its declared `aspect-ratio` sizes it, as in Chromium, also where the file differs: `2000 / 479` on a 2904 × 696 upload makes it 108.71875 px tall at 454 px.
  `tests/fixtures/github/private-images.json` holds Chromium 141.0.7390.37's corners of such images from a github.com issue, opaque and transparent, in light and dark, and `a_private_upload_image_takes_github_s_rounded_corners_and_muted_background` checks that each corner cuts the same area within 4 device px².
  `an_image_takes_its_declared_aspect_ratio_over_its_natural_one_like_github` checks that size against Chromium for an upload from a microsoft/vscode issue.
  An emoji image (`img.emoji`) is as wide and as high as the font size of its text, and its top is at the top of the text.
  A `themed-picture` draws the `source` whose `prefers-color-scheme` matches the theme, else its `img`, also when another theme's source has bytes.
  The image keys are the URLs without their query.
- Aligned blocks: `align` on `p`, `div` and `h1` to `h6` aligns the lines of the block and of every block inside it, also of list items, quotes, code blocks and summaries, until another `align`.
  `align` on a `kbd` aligns the lines of the key, and a key without it takes the alignment of its block, as `the_text_of_a_key_is_aligned_like_on_github` checks for 5 texts of `tests/fixtures/github/key-align.json`.
  `middle` counts as `center`, and capital letters count too; `justify` adds `unknown-element`.
  A list marker stays at the start of its item.
  A table narrower than the block moves as a whole, and its cells keep their own alignment.
  `align="center"` on a `table` centers the table in its block.
  `align="left"` and `align="right"` on a `table` float it on github.com; sosie draws it in the flow and warns `unknown-element`.
  A plain `div` has no margin, and its text, line breaks and inline elements form lines between its blocks.
  On an issue page the last element of a `div` directly in the body has no bottom margin.
  On an image, `align="center"` is `absmiddle`, and `bottom` and `baseline` change nothing.
  `tests/fixtures/github/aligned-blocks.json` holds github.com's boxes and lines of 18 texts on the three kinds of page, which `aligned_blocks_sit_where_github_draws_them` and `aligned_lines_start_where_github_starts_them` check.
- SVG images: sosie parses an SVG as XML with roxmltree and rasterizes it at the drawn device size.
  As in Chromium 141, a file that is not well-formed is a broken image, such as one with `&nbsp;`, a bare `&`, an attribute without quotes, a missing end tag, a prefix without `xmlns:` or a root without `xmlns="http://www.w3.org/2000/svg"`.
  It adds `invalid-svg` with the file name, the reason and mostly the line and the column, such as `logo.svg: unknown entity reference 'nbsp' at 2:11`.
  The names of elements and attributes are case-sensitive, and an element or an attribute of another namespace has no effect.
  The text is UTF-8, or UTF-16 after its byte order mark, and the `encoding` of the XML declaration has no effect.
  An entity in another file is empty, as in Chromium.
  In sosie a default value in an `<!ATTLIST>` has no effect, and an SVG with more than 128 elements inside each other is missing.
  An entity with more than 10 entities inside each other or with more than 255 references is broken in sosie.
  An entity with a bare `&` in it, or one with an element that stands in an attribute, is drawn in sosie and broken in Chromium.
  `an_svg_is_broken_where_chromium_cannot_read_it` compares the 187 files in `tests/fixtures/svg/xml.json` with Chromium's verdict and with the color of one of its pixels.
  Its natural size follows Chromium 141: `width` and `height` in every unit, where a unit of the font follows the outer `svg` and a viewport unit is 0, a missing side from the `viewBox` ratio, and the container width when only a `viewBox` is set.
  With `preserveAspectRatio="none"` and one side missing, it has no size of its own.
  Without a ratio, which also holds for a `viewBox` with `preserveAspectRatio="none"`, a missing side is 300 or 150 px, also when the `img` sets the other side, and `max-width` or `max-height` shrink one side only.
  Its natural sides round to 1/64 px, and the sides from attributes round down.
  With a ratio, a height without an attribute follows from the width and rounds down to 1/64 px, and without both attributes the width then follows from that height, so an 800 × 533.333 image is 799.984375 × 533.328125 px, as `the_sides_of_an_image_are_as_long_as_in_chromium` checks for 17 images.
  In a table cell, the `img` of a `picture` whose SVG has only a ratio adds no width to its column and fills the cell's content width.
  Past a limit, it stays blank and adds `missing-media`.
  `a_ratio_only_svg_fills_its_table_cell_like_chromium` checks Chromium's 80.46875 × 32.1875 px under a `Build result` header and 0 × 0 px in an empty column.
  A picture whose snapped box differs from `round(width × dpr)` draws again at the snapped size, so the content scales like Chromium's to the CSS px box.
  The renderer draws `g`, `a`, `svg`, `switch`, `use`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, `text`, `tspan`, `textPath` and `image`, with fills, strokes, dashes, linear and radial gradients, patterns, `clipPath`, luminance and alpha `mask`, `opacity`, `transform`, `shape-rendering: crispEdges` and `<style>` rules.
  A `fill` or `stroke` with a URL outside the SVG is the color after the URL, or `none` without one.
  `a_paint_from_outside_the_svg_is_its_fallback_as_in_chromium` compares `far-paints.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 4 levels.
  A shape with only a fill or only a stroke has its `opacity` in the color of that fill or stroke.
  In Chromium 141 both forms of a plain color have the same pixels.
  A CSS `transform` wins over the attribute, and both take `transform-origin` and a `transform-box` of `view-box` or `fill-box`.
  An element with an `offset-path` of `path()` has the point `offset-anchor`, or else its `transform-origin`, at `offset-distance` of the line, turned by `offset-rotate`.
  The `transform` comes after it.
  `offset-distance` also changes in `@keyframes`.
  Any other function in `offset-path` adds the warning `svg[offset-path]`.
  `a_shape_on_a_line_is_where_chromium_has_it` compares `motion.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  The box of a group or a `use` has the position and the size of Blink's `gfx::RectF` in 32-bit floats, also after a union.
  `groups_turned_in_their_own_box_are_those_of_chromium` compares `unions.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  A `clip-path`, `mask` or `filter` on a `use` is in the space after its `x` and `y`.
  `effects_on_a_use_come_after_its_x_and_y` compares `uses.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 3 levels.
  On a gradient or a `pattern`, a CSS `transform` has no effect and adds `svg[transform]`.
  A `transform` on the outer `svg` has the middle of the image as its origin and CSS px of the image's box as its units.
  The content has its cut at the box of the image before the move.
  `an_image_with_a_transform_on_its_outer_element_is_that_of_chromium` compares `outers.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: at most 1 of 3,000 pixels is more than 8 levels away.
  `an_element_with_a_css_transform_is_where_chromium_has_it` checks shapes, groups, `use` and `clipPath`.
  In CSS, `x`, `y`, `width` and `height` win over the attributes of `rect`, `image` and `foreignObject`, `rx` and `ry` over those of `rect` and `ellipse`, `cx` and `cy` over those of `circle` and `ellipse`, `r` over that of `circle`, `x` and `y` over those of `use`, and `width` and `height` over those of an inner `svg`.
  A `width` or `height` without a unit counts in a `style` and is invalid in a rule, and `auto` for one of `rx` and `ry` takes the other.
  A negative `rx` or `ry` attribute takes the other one too, and an invalid one such as `ry="auto"` is 0, as `an_invalid_or_a_negative_radius_is_that_of_chromium` checks: an `ellipse` is then absent and a `rect` has square corners.
  On an inner `svg`, a negative or an invalid `width` or `height` attribute is 100 %, and a negative function in CSS is 0, as `an_inner_svg_with_a_negative_side_is_as_large_as_in_chromium` checks.
  `opacity`, `fill-opacity`, `stroke-opacity`, `stop-opacity` and `flood-opacity` have the same functions with numbers or with percentages, also in `@keyframes`, and the result is between 0 and 1.
  One with both or with a unit such as `0px` is invalid, and `offset` on a `stop` has no functions, as `an_opacity_with_a_function_is_that_of_chromium` checks.
  A length in an attribute or in CSS has every unit of Chromium 141 and the functions `calc()`, `min()`, `max()`, `clamp()` and `abs()`, also inside each other, as `lengths_in_every_unit_and_function_are_those_of_chromium` checks.
  A viewport or container unit is a share of the box of the image, and `ex`, `ch`, `cap`, `ic` and `lh` follow the font of the element.
  A `letter-spacing` attribute with a function has no effect, as in Chromium.
  Another function such as `round()`, one with more than 256 values, `inherit` and a keyword such as `min-content` leave the attribute and add a warning such as `svg[width]`.
  A name without parentheses such as `NaN` or `pi` is invalid as in Chromium and adds no warning.
  A length in a unit of the font inside the target of a `use` adds that warning too when the `use` has another font than the target.
  `a_shape_with_its_sides_in_css_is_where_chromium_has_it` checks 15 of 1,836 measured shapes.
  A `font-size` or `letter-spacing` without a unit also counts in a `style` and is invalid in a rule.
  `a_letter_size_without_a_unit_counts_where_chromium_reads_it` checks 13 of 67 measured values.
  A selector has a type, classes, an id and `:root`, or several of these with a space, `>`, `+` or `~` between them.
  `a_selector_with_several_parts_has_the_elements_of_chromium` checks 28 selectors.
  A rule may be in another rule, at most 8 deep, also with a condition such as `@media` around it or in it.
  There `&` is the selector list around it with the highest specificity of that list, and a selector without `&` starts below it.
  A declaration after a nested rule comes after that rule, and `&` outside of a rule is the root.
  `rules_in_rules_have_the_elements_of_chromium` compares 160 style sheets of `nested-rules.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is equal.
  A rule has no effect when one selector of its list is invalid, such as `.a,%{…}`.
  A selector may start with `>`, `+` or `~` only in a rule that is in another rule.
  A name that sosie does not know after `:` or `::`, such as `::nope`, counts as valid and adds `svg[selector]`.
  `a_rule_with_an_invalid_selector_has_no_effect_as_in_chromium` compares 98 style sheets of `selector-lists.svg` in `tests/fixtures/svg` the same way: every pixel is equal.
  `font` in a rule or a `style` sets `font-style`, `font-weight`, `font-size` and `font-family` and resets the other font properties, and a later one of them wins.
  `the_short_form_font_has_the_parts_of_chromium` checks 26 valid values and 22 without an effect.
  A system font such as `caption` adds `svg[font]`.
  A declaration with `!important` wins over every other rule, over a `style` attribute without it and over an animation, also for a custom property, and it has no effect in a keyframe, as `important_declarations_win_as_in_chromium` checks for 32 shapes of `important.svg` in `tests/fixtures/svg`.
  `bolder` is 400 under 350, 700 under 550 and 900 under 900, and `lighter` is 100 from 100 on, 400 from 550 on and 700 from 750 on, as `bolder_and_lighter_step_to_the_weights_of_chromium` checks.
  `var()` in a rule, a `style`, a presentation attribute or a keyframe has the value of the custom property at that element, else its fallback.
  A custom property in a cycle has no value, and a declaration with a `var()` without a value leaves the inherited or the initial value.
  The tests in `vars.rs` check 32 values of Chromium 141.
  The custom properties of one SVG have 524,288 units: one for each 8 bytes of a value with `light-dark()` at each element, one for each byte of a value with `var()` and of a custom property that sosie reads, and one for each byte of a name at each element that declares it and at each one around an element where sosie looks it up.
  Each unit is 64 units of the work budget.
  Past the limit, and for more than 64 values inside each other, the property keeps its value from around it and adds a warning such as `svg[fill]`.
  An animated image shows the moment 8.5 s after its start, and an SVG in an `image` its first, as in Chromium 141.
  An SVG in an `image` has the size of its box, or with `preserveAspectRatio="none"` its concrete object size in that box, and it is empty when a side of that size rounds to 0.
  The properties of `@keyframes` are `opacity`, `fill-opacity`, `stroke-dashoffset`, `font-size`, `fill` and `transform`, with every timing function except `linear()`.
  A `}`, `{`, `;` or `/*` in parentheses, brackets, a string or a URL is a part of the value, and the end of the text closes everything that is open.
  A backslash at the end of the text is an unknown character, so a value that ends in it is invalid.
  An attribute with a CSS value, such as `fill` or `x`, ends the same way, and a comment is no part of it.
  `attributes_end_where_they_do_in_chromium` compares 131 values of `attribute-ends.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 4 levels.
  `rules_and_declarations_end_where_they_do_in_chromium` compares 100 style sheets and `style` attributes of `rule-ends.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  Rules in `@media (prefers-reduced-motion: no-preference)` apply.
  Rules in `@media (prefers-color-scheme: dark)` apply in the dark theme and those in `@media (prefers-color-scheme: light)` in the light theme, also in the `media` attribute of a `style` and in an SVG in an `image`, as `rules_for_a_color_scheme_are_those_of_chromium` checks.
  `light-dark(a, b)` in a color is `b` where the `color-scheme` of its element is `dark`, or `light dark` in the dark theme, and `a` everywhere else, also without a `color-scheme`.
  It counts in every color that sosie reads, in custom properties and inside another `light-dark()`, up to 16 deep, and one with an invalid color makes its declaration invalid.
  In `@keyframes`, `light dark` always takes `a`, as in Chromium 141.
  A `color-scheme` holds for the elements inside, and an SVG in an `image` has the theme of the `color-scheme` there.
  The first `color` is white where the scheme is dark.
  A `use` in another `color-scheme` than its source adds the warning `svg[color-scheme]`.
  `a_pair_of_colors_shows_the_one_that_chromium_takes` compares 99 images of `color-pairs.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 1 level.
  A condition may have the types `all`, `screen` and `print`, with `only`, `not`, `and`, `or` and commas.
  A condition that depends on another feature, such as `min-width`, adds the warning `svg[@media]`, and its rules have no effect.
  Rules in `@supports` apply when Chromium knows the declarations of the condition, with `not`, `and`, `or` and parentheses.
  A condition with a property that sosie does not check, or with `selector()`, adds the warning `svg[@supports]`.
  `rules_with_a_condition_are_those_of_chromium` compares `supports.svg` in `tests/fixtures/svg` with Chromium's capture: every pixel is equal.
  Two `transform` lists have the functions in common that stand at the same place in both, and the rest of each list is one matrix that moves, turns, skews and scales to the other, as in Chromium 141.
  `a_transform_between_unlike_lists_is_that_of_chromium` compares 96 shapes of `mixes.svg` in `tests/fixtures/svg` with Chromium's capture.
  Without a keyframe at 0 % or 100 %, the animation takes the value of the element, else 1 for `opacity` and `fill-opacity`, 0 for `stroke-dashoffset`, `medium` for `font-size`, black for `fill` and `none` for `transform`.
  The image adds `svg[animation]`, and the element keeps its value without the animation, for another property, a relative value, `currentColor`, a color outside sRGB, a function such as `calc()`, a start value from an element around it, `animation-composition` and `animation-timeline`.
  An `<animate>` changes the `opacity` or the `d` of the element around it, and an `<animateTransform>` of the type `translate` its `transform`.
  Both have `values` and `dur`, and they may have `keyTimes`, `repeatCount`, `fill="freeze"` and a list of starts in `begin`.
  A start is a time, or the `begin` or `end` of another animation with an offset, such as `a.end+1s`.
  The last start before the moment counts, and of two animations of one attribute the one that began last.
  An animation that is over keeps its last value with `fill="freeze"` and has no effect without it.
  An animation that starts again before its end has two ends for the animations after it, as in Chromium 141.
  An animation never starts after a name without an animation, after one that never ends, or with an offset that is no time, such as `a-b.end`.
  An `opacity` from `<animate>` wins over CSS rules and `style` and loses to `@keyframes`, and a `transform` in CSS wins over `<animateTransform>`.
  Every other `<animate>`, `<animateTransform>`, `<animateMotion>` and `<set>` adds `svg[animation]`, such as one with `from`, `calcMode="spline"`, `additive="sum"`, `restart`, `min`, `max` or `end`, an event in `begin`, a negative time beside another start, a start before the one it waits for, or two paths with different commands.
  An element that is transparent at that moment adds no warning, except for an animation of its `opacity`.
  The tests in `moment.rs` and `timed.rs` check 110 values of Chromium 141.
  The animations of one SVG have 524,288 units: one for each byte of a keyframe value that an element uses or sosie reads, 8 for each keyframe and each of its values that sosie reads, 256 for each animated element, 256 and one for each byte of `values`, `keyTimes` and `begin` for each `<animate>` and `<animateTransform>`, 16 for each of its starts and each animation that waits for it, 64 for each of its animations and each entry of `animation`, 8 for each function of a `transform` that a later animation starts from, and one for each attribute of an element around it that sosie asks for a value.
  Each unit is 64 units of the work budget, and an animation past the limit adds `svg[animation]`.
  A color in `background` or `background-color` of the outer `svg` fills the whole image, also when that `svg` is hidden or has an `opacity`.
  An SVG in an `image` also ends at the whole units around the `image`, without soft edges, as with the `clipRect` in Blink's `SVGImage::DrawInternal`.
  A pixel is inside when its center is, so an `image` at whole units in a group with a fraction in its `transform` has no soft edge at its end.
  `an_svg_image_ends_at_whole_units_as_in_chromium` compares `image-cuts.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 4 levels.
  An SVG with such a color in an `image` has two cuts at the edge of the `image`, one for the color and the content and one more for the content, as in Blink's `CombineClip`.
  `an_svg_image_with_a_background_has_the_edges_of_chromium` compares `image-grounds.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 3 levels.
  Colors are hex values, names, `rgb()`, `hsl()`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()` and `color()` with `srgb`, `srgb-linear`, `display-p3` or `rec2020`.
  sosie converts each to sRGB and clips each channel, as Chromium 141 does on an sRGB page.
  When a gradient has a stop in `lab()`, `lch()`, `oklab()`, `oklch()` or `color()`, its stops mix in Oklab, in 256 steps per pair of stops, and otherwise in sRGB.
  A `radialGradient` goes from a circle at `fx` and `fy` with the radius `fr` to the one at `cx` and `cy` with the radius `r`, as Skia's two-point conical gradient.
  When neither circle is inside the other, the pixels outside the cone around both have no color.
  When the start and the end of a gradient are less than 1/32768 apart, `pad` is the color of the last stop, and `reflect` and `repeat` are the mean of all stops.
  When `fr` is also equal to `r`, `pad` has the first color inside the circle and the last one outside.
  A gradient has its fallback color, or none without one, on a shape with no width or no height when its units are those of the box, and everywhere when its `gradientTransform` has no area.
  `gradients_with_two_circles_or_no_length_are_those_of_chromium` compares 83 shapes of `cones.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 3 levels.
  A declaration with an invalid color, such as `stop-color: none`, counts as absent, so the one before it or the attribute applies.
  The same holds for a valid color sosie cannot read, and it adds `unsupported-element` with `svg[fill]`, `svg[stroke]`, `svg[stop-color]`, `svg[flood-color]` or `svg[color]`, as `a_color_sosie_cannot_read_adds_a_warning` checks.
  `svg_colors_match_chromium` keeps every channel of 218 swatches and 6 gradients within 6 levels of Chromium.
  A gradient has the 8 x 8 dither pattern of Skia, from the corner of its image, layer, mask or `pattern`.
  `gradients_have_the_dither_pattern_of_chromium` compares 20 gradients of `gradient-dither.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: at most 1 of 3,000 pixels differs, by 1 level.
  A `pattern` draws its tile once, at the device size rounded up to whole pixels as in Skia, and repeats it with bilinear sampling.
  The device size has the lengths of the two axes of the tile, which `skewed_patterns_are_those_of_chromium` checks for 9 tiles.
  A tile moved by whole device pixels repeats without bilinear sampling.
  A sample repeats by `x - floor(x × (1 / n)) × n` in `f32` as in Skia, so between two tiles of 41 px a sample is the last pixel of the tile before.
  A tile is an `RGBA_8888` image in Skia, so its colors round as in the raster pipeline: up in `(v + 255) >> 8` where an opaque color mixes with the one below by its coverage and where a color meets its coverage or opacity, and to the nearest value for the color below a soft edge or a layer.
  `the_tiles_of_a_pattern_are_those_of_chromium` keeps every channel of 8 patterns within 1 level of Chromium, and `layers_in_a_pattern_are_those_of_chromium` those of 4 patterns with stacked edges and layers.
  A raster `image` is the level of Chromium's `cc::MipMapUtil` that still covers its device size, with Skia's bilinear samples: weights in sixteenths, or in 1/65536 for a turned image.
  A scale within 1/32768 of 1 counts as 1, and such an image within 1/256 device px of whole pixels keeps its pixels.
  The level is that of the part `slice` leaves, and the edges of the image have the coverage of a `rect`.
  In a `pattern` the image is a mix of Skia's two mip levels around log2(√(w × h / (W × H))) - 0.5, where W × H is the device size of the w × h image, and a part that `slice` leaves has no mip level.
  `raster_images_in_an_svg_are_those_of_chromium` keeps every channel within 2 levels of Chromium.
  It inherits its styles from the elements around it, not from the shape that uses it.
  A fill closes each open subpath.
  The coverage of a shape is that of Skia's `SkScan_AAAPath.cpp` in integers, in `paint/walk.rs`: from row to row between the left and the right edge, with one way for a convex shape and one for all others.
  A shape is convex when Skia's `SkPath::computeConvexity` calls its points convex in 32-bit floats, both in its own units and on the device.
  The outline of a stroke is convex when its device points are, and an upright circle, ellipse or rounded rectangle always is.
  The box of a shape and its number of points count the control points of its conics too.
  `round_shapes_in_an_svg_are_those_of_chromium` compares `rounds.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 1 level.
  `half_circles_in_an_svg_are_those_of_chromium` compares `halves.svg` the same way: every pixel is within 1 level.
  `arcs_in_an_svg_are_those_of_chromium` compares `arcs.svg` the same way: every pixel is within 2 levels.
  A round shape and an arc of a path are made of conics, each cut into quadratic curves within 1/4 device px.
  An arc has the points of Skia's `SkPath::arcTo` in 32-bit floats, with the `sinf`, `cosf` and `tanf` of glibc 2.39, the version of the reference image, and the matrix of a `transform` is a product in 64-bit floats, rounded once.
  The translates and scales before the first rotation, skew or `matrix()` of a list are a product in 32-bit floats, as in Blink's `gfx::Transform`, with `transform-origin` as the first translate.
  A list with only translates has no `transform-origin`.
  The mirrored control point of `S` and `T` is `c + (c - l)` in 32-bit floats, as in Blink's `SVGPathBuilder`.
  `mirrored_curves_in_an_svg_are_those_of_chromium` compares `mirrors.svg` the same way: every pixel is within 1 level.
  A stroke has the outline of Skia's `SkPathStroker`: quadratic curves on both sides, and conics for round caps and corners.
  `stroke-width`, `stroke-dashoffset` and each part of `stroke-dasharray` are a number, a length or a percentage of `sqrt((w² + h²) / 2)`, with `w` and `h` of the `viewBox` or the `svg` around the element, and a child takes the percentage itself.
  An invalid value such as `-1 5`, `5.` or `15,,5` leaves the earlier declaration or the value of the parent.
  A part in `rem`, `ex` or a viewport unit and a function such as `calc()` add a warning such as `svg[stroke-dasharray]`.
  `lengths_of_svg_strokes_are_those_of_chromium` compares `dashes.svg` the same way: every pixel is within 2 levels.
  `strokes_in_an_svg_are_those_of_chromium` compares `strokes.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 5 levels.
  A shape with a side outside its clip is cut at the box of the clip first, as in Skia's `SkEdgeClipper`: each curve is split at its turns in x and y, then at the four sides, and each piece has its own edge.
  The pieces of a curve are in the order left side, inside, right side, and those of a line are in the direction of the path, because two upright edges next to each other are one edge.
  `curves_cut_at_a_clip_are_those_of_chromium` compares `cut-curves.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 8 levels.
  The box is the whole image, or that of a `clipPath` or of an inner `svg`.
  The box of a `clipPath` is from its first to its last row and column with coverage, as in Skia's `SkAAClip::trimBounds`.
  An inner `svg` is cut at its box when the first word of its `overflow` is `hidden`, `scroll` or `clip`, and also without a valid `overflow`.
  With `visible`, `auto`, `initial` or `unset` it is whole, and `inherit` is the value of the element around it.
  At a width or a height of 0 such an `svg` has its shapes at their own size, without the scale of its `viewBox`.
  `an_inner_svg_is_cut_only_where_chromium_cuts_it` compares `overflow.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  Each shape of an inner `svg` with `opacity` has the cut on its own, inside the layer, and the layer has the clip around the `svg` once.
  `each_shape_of_a_faded_inner_svg_is_cut_as_in_chromium` compares `faded-svg.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 3 levels.
  An inner `svg` with a `clip-path`, a `mask` or a `filter` has only the cut of that element and none at its own box, as with Blink's `ScopedSVGPaintState`.
  `an_inner_svg_with_a_clip_has_the_cuts_of_chromium` compares `viewports.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 3 levels.
  An upright rectangle that is a clip, such as a lone `rect` in a `clipPath` or the box of an inner `svg`, has its sides at whole pixels when all four are within 1/8 device px of one, as in Skia's `SkRasterClip::op`, unless a clip around it has soft sides.
  Any other path is a clip with soft edges, also with all sides at whole pixels.
  Up to 42 shapes in one `clipPath`, also together with the `clipPath` around it, are one outline with one coverage per pixel, as with Skia's `SkOpBuilder`.
  The outline is an upright rectangle only when its first point is a corner, as in Skia's `SkPath::isRect`: two `rect` that touch side by side have soft edges, and two that touch one above the other have hard ones.
  `shapes_of_a_clip_are_joined_as_in_chromium` compares `joined-shapes.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  Only one with coverage 255 everywhere and its first row at the top of the image has hard edges, as in Skia's `SkAAClip::isRect`.
  Rectangles inside each other with no transform between them are one rectangle first, as in Blink's `CombineClip`.
  After a shape, a text, an `image` or a layer that has only the outer rectangle, the inner one is a second clip in it, and an edge of both has the product of their shares.
  `nested_clips_are_one_only_with_nothing_drawn_between_as_in_chromium` compares `clips-between.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 4 levels.
  A clip of any other shape also ends at its box, with the sides at whole units of its coordinates, and a lone shape is cut at that box first.
  The box is around the shape before its `transform` and that of the `clipPath`, and each of them has the box around the turned box, as in Blink's `ResourceBoundingBox`.
  A lone round shape, a shape with a stroke and text have no such box.
  `a_clip_path_is_cut_at_its_own_box_as_in_chromium` compares `clip-frames.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  A `clip-path` with `inset()`, `circle()`, `ellipse()`, `polygon()` or `path()` is a clip with this one shape.
  Its percentages and its origin are those of the box around the element with its stroke, or without the stroke after `fill-box`, `padding-box` or `content-box`.
  The stroke of a line, a polygon or a path counts with its joins and caps and without its dashes, and the stroke of a text with its whole width on each side.
  The box around a `tspan`, an `a` or a `textPath` in a text is without a stroke.
  An attribute takes a length without a unit, such as `inset(5)`, and a `style` does not.
  Corners that are too large for a side of `inset()` all shrink by the same factor, as in Blink's `ConstrainRadii`.
  `rect()`, `xywh()`, `view-box`, `closest-corner`, `farthest-corner`, units other than `em` and absolute ones, a shape on the outer `svg`, and one on a `clipPath` or in it add `svg[clip-path]`.
  `a_basic_shape_cuts_an_element_as_in_chromium` compares the 77 clips of `basic-shapes.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  A shape or an `image` is absent when its box has no part inside the box of its clip, as in Blink's `PaintChunksToCcLayer`, so one that starts exactly at the edge of the clip has no pixel.
  The box is at whole units around the shape and its stroke, with room for the corners of a stroke with `miter`.
  The shapes of a group with `opacity`, a `mask` or a `filter` are drawn also without such a part.
  `a_shape_with_no_box_in_its_clip_is_absent_as_in_chromium` compares `empty-clips.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 4 levels.
  A path with the shape of an upright rectangle and up to 32 px wide has the exact share of each edge pixel, and under a clip with soft edges it has rows at a multiple of 1/4 px, as in Skia's `AAAFillPath`; `bars_under_a_soft_clip_are_those_of_chromium` compares `bars.svg` within 2 levels.
  The content of an element with a `mask` is under such a clip when the region of the `mask`, at whole units, has an edge inside a pixel.
  A rectangular clip in the content with the same coordinates is one rectangle with that region, and the content has the exact share when all sides of this rectangle are at whole pixels.
  Any other clip in the content has soft edges too, also with its sides at whole pixels.
  The content of a `<mask>` and of an element that also has a `clip-path` has the exact share.
  `bars_in_a_layer_with_soft_edges_are_those_of_chromium` compares `soft-layers.svg` within 2 levels.
  `clips_in_an_svg_are_those_of_chromium` compares `windows.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  A `transform` on a `clipPath` with `clipPathUnits="objectBoundingBox"` has the units around the shape, and the box of the shape comes after it.
  The box has the `width` and `height` of a `rect` or an `image` and twice the radius of a `circle` or an `ellipse`, without a detour over its right and bottom sides.
  `chains_of_clips_are_scaled_by_the_exact_box_as_in_chromium` compares `box-widths.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  An element with a flat box, such as a horizontal line, is absent under a clip, a mask or a filter with a region in units of that box.
  `units_of_a_flat_box_and_of_a_blur_are_those_of_chromium` compares `box-units.svg` the same way: every pixel is within 2 levels.
  `clips_in_shares_of_a_shape_move_like_those_of_chromium` compares `shares.svg` the same way: every pixel is within 8 levels.
  A `clip-path` on a `clipPath` cuts all its shapes, in the space and with the box of the clipped element.
  The shapes of both are one path, as in Blink, so an edge in both has one coverage value.
  A `clip-path` on a shape or a `use` in a `clipPath` cuts only that shape.
  On a `use`, it is in the space after `x` and `y`.
  The content of a `mask`, `clipPath` or `pattern` inherits from the elements around it in the document, and not from the element that has the `mask` or `clip-path`.
  `masks_and_clips_inherit_where_they_stand` compares `own-place.svg` the same way: at most one of 3,000 pixels is over 8 levels off.
  A text in a `mask`, `clipPath` or `pattern` has its layout in the scale of the place of that element in the document, which a `transform` on a `defs` or on the `mask`, `clipPath` or `pattern` does not change.
  `texts_in_a_definition_have_the_scale_of_its_place` compares `own-scale.svg` the same way: every pixel is within 4 levels.
  A text in an SVG image has its layout in the scale of the transforms and the `viewBox` in that SVG, and the scale outside the `image` is for the finished letters, as in Blink.
  `texts_in_an_svg_image_are_those_of_chromium` compares `image-texts.svg` the same way: every pixel is within 4 levels.
  That scale is a product in double precision, because the size of the letters is cut to 1/100 px: 13.375 px in a scale of 80/107 and one of 0.8 are 7.99 px.
  `texts_under_two_scales_have_the_size_of_chromium` compares `double-scales.svg` the same way: every pixel is within 4 levels.
  A percentage in a `mask`, `clipPath`, `pattern`, `filter` or gradient is a share of the `viewBox` or the `svg` around that element, also with its default values and with `userSpaceOnUse`.
  `percentages_in_a_definition_are_those_of_its_own_place` compares `own-percent.svg` the same way: every pixel is within 4 levels.
  Only shapes, texts and a `use` of one are part of a clip, without any that `display` or `visibility` hides, and the target of the `use` inherits from the `use`.
  A cut shape is also in the `clip-path` of its `clipPath` a second time, in the space of that `clipPath` and with the box of its shapes.
  One that leads back to an open `clipPath` has no effect.
  A `clipPath` with a cut shape, a text or more than 42 shapes in it, or in the `clipPath` that cuts it, is a mask in Blink: the content is one layer, and the clip applies to it once.
  A mask also cuts the content at the box of its shapes, with its sides at whole units of the clipped element.
  `a_clip_is_cut_by_the_clips_on_it_and_on_its_shapes` compares `nested-clips.svg` the same way: every pixel is within 3 levels.
  `a_clip_with_text_cuts_a_group_once` compares `text-clips.svg` the same way: at most one of 3,000 pixels is over 8 levels off.
  A group with `opacity` or a `mask` is a layer with the box of its shapes, their strokes and the region of the `mask`, as in Blink, and with the box of the clip around it as its limit.
  The box of a shape has its sides at whole units of its coordinates, and the layer has its sides at whole pixels around all boxes.
  The shapes of a layer are cut at its box, and their points are 32-bit floats from its corner.
  A layer with one shape and no `mask`, which Chromium draws without a layer, and one with a text, a `foreignObject` or a `filter` has the box of the clip around it.
  The region of a `mask` has hard sides at whole pixels, also a turned one, as in Skia without antialiasing.
  Where a side of a layer with a `mask` is inside a pixel, that pixel has the square of the coverage of the layer once more, as in Chromium.
  The shapes in such a layer are also cut at the pixels that its box covers, so a turned edge has the same steps of 1/16 px as in Skia.
  `shapes_fade_at_the_edges_of_their_mask` compares `mask-edges.svg` the same way: every pixel is within 4 levels.
  `groups_in_an_svg_are_those_of_chromium` compares `groups.svg` the same way: every pixel is within 4 levels.
  `layers_in_an_svg_are_those_of_chromium` compares `layers.svg` the same way: every pixel is within 6 levels.
  Chromium also cuts at its raster tiles of 256 device px, which depend on the place of the image on the page; sosie leaves that cut out, and the captures in `tests/fixtures/svg/chromium` have one tile.
  `shapes_across_the_edge_of_their_svg_are_those_of_chromium` compares `cuts.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: at most 1 of 3,000 pixels is more than 8 levels away.
  `svg_shapes_are_filled_like_those_of_chromium` does the same for `fills.svg`, with slanted, round, crossing and clipped shapes: every pixel is within 4 levels.
  A `rect` without radii that stays upright covers its pixels exactly, with its sides at the nearest 1/256 device px, and so does its stroke with a miter limit of at least √2 and without dashes, with its sides cut to 1/256 device px, as in Skia's `antifilldot8` and `AntiFrameRect`.
  Another path that is one upright rectangle covers its pixels exactly when its pixel box is 3 to 32 px wide and, with rows padded to 4 bytes, holds at most 1,024 bytes.
  For any other shape in a larger pixel box or in a clip with soft sides, a pixel with coverage from parts of a row has 0 below 8 of 255 and 255 above 247.
  A turn by a multiple of 90° is exact.
  `svg_shapes_have_the_edges_of_chromium` compares `edges.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  A crispEdges fill covers a device pixel fully when the antialiased coverage reaches half and leaves it empty otherwise.
  `paint-order` puts the stroke of a shape or of letters under their fill when it names `stroke` before `fill`.
  `marker-start`, `marker-mid`, `marker-end` and the CSS shorthand `marker` draw a `marker` at the points of a `line`, `path`, `polygon` or `polyline`, after its fill and stroke or where `paint-order` names `markers`.
  An arc has a marker at its two ends, and the point that closes a contour points between its last and its first line.
  Text in a marker, `opacity`, `clip-path` and `overflow` on it, markers on its own lines and `orient` in every angle unit count; a marker inside itself draws once.
  `context-fill` and `context-stroke` are the paint of the line, or of the `use` around the element; a gradient or a `pattern` there adds the warning `svg[context-fill]` or `svg[context-stroke]`.
  `a_line_has_its_markers_where_chromium_draws_them` compares 146 images in `markers.svg` with Chromium.
  A value with an unknown or a repeated name has no effect.
  `the_stroke_is_under_the_fill_where_chromium_has_it` compares `paint-order.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: at most 1 of 1,000 pixels is more than 8 levels away.
  The letters of a text are above each other in the order of the text, and an emoji is one of them.
  Letters of one element up to the next own `x`, `y`, `dx` or `dy` have all their fills below all their strokes, as in one fragment of Blink.
  `letters_of_a_text_are_in_the_order_of_chromium` compares `letter-order.svg` in the same way: every pixel is within 4 levels.
  The letters of a text are in the visual order of UAX 9, with `direction` as the paragraph level and `unicode-bidi` as its embeddings, overrides and isolates.
  Each second `x` or `y` and each `textPath` starts an isolate, as in Blink's `InlineItemsBuilder`.
  A right-to-left text with `text-anchor="start"` ends at its `x`, `textLength` spreads the letters from left to right, and `x`, `y`, `dx` and `dy` count the letters in reading order.
  Arabic letters stay joined across the elements of a text and take no `letter-spacing`.
  `right_to_left_text_is_that_of_chromium` compares the 56 texts of `right-to-left.svg` in the same way: at most 2 pixels are more than 4 levels away.
  A stroke at most 1 device px wide draws like Skia's hairline: each pixel column or row along the line splits its coverage between the two nearest pixels.
  The alpha of its color is first multiplied by the stroke width in device px, in steps of 1/256.
  On a slanted line these two pixels have the blend of `blitAntiH2` and `blitAntiV2`.
  A curve is at most 32 lines, or 512 for each part of a cubic curve, which splits where it bends most, and each line goes onto the image on its own.
  A square cap makes such a line longer by 1/2 device px and a round one by π/8.
  `thin_lines_in_an_svg_are_those_of_chromium` compares `thin.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 5 levels.
  `thin_strokes_in_every_color_are_those_of_chromium` compares the 78 strokes and discs of `thin-strokes.svg` in the same way: at most 8 pixels differ.
  With `pathLength`, each dash, each gap and the offset are longer by the length of the shape divided by its value.
  The length is that of Skia's contour measure: a curve splits in half, at most 8 times, until its control points are at most 0.5 units from the chord, and circles, ellipses and rounded corners are conics.
  A `rect` with dashes and without radii is an open line around its sides, as in Skia's `SkDashPath`, with a corner at its start when a dash ends there and another begins.
  A `pathLength` of 0 or with an invalid value gives a line without gaps, and a negative one has no effect.
  `a_dash_pattern_counts_in_the_path_length_of_the_author` checks 11 shapes and 4 values.
  A filter with a lone `feGaussianBlur` has Skia's triple box blur, with one rounding per axis.
  It has the pixels of Chromium 141 up to a device σ of 135 and is within 2 of 255 levels above.
  A σ over 532 counts as 532, and one below 0.798 has no effect.
  It also has the source up to 3 σ outside the image, the box of its clip and the filter region, and it is cut at the filter region afterwards.
  `a_blur_has_the_part_of_its_shape_past_the_edges` compares `blurs.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  It mixes colors in linear RGB, or in sRGB where `color-interpolation-filters` is `sRGB` or `auto`, and is then within 1 level of Chromium.
  Under a rotation or a skew, the shape and its blur have a layer with the scale of the matrix alone, with the lengths of its columns, and the finished layer is turned with bilinear samples, as in Skia.
  A side of that layer has at most 2,048 px, or twice the longer side of the image when that is more.
  `a_blur_turns_with_its_shape_as_in_chromium` compares `turned-blurs.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 3 levels.
  Outside a pattern tile, a color is multiplied by its coverage plus 1 and the color below by 256 minus the alpha of the result, and both products lose their fractions, as in the blitters of Skia for `kN32` surfaces.
  A curve may cover up to one column beside its bounds, as the edges of Skia do at the tip of a circle.
  Where the side of a curve covers two pixels of a row, their two products are added before the fraction is lost, as in `blitAntiH2`, and on the transparent ground of an image only over opaque pixels.
  This is also so inside a clip without soft edges that has the whole shape in it.
  The result of a filter in linear RGB turns into sRGB as it meets the page, and a turned blur gets its bilinear samples there: each mixes with the page in floating point and rounds once to the nearest value, as in Skia's raster pipeline.
  `the_edges_of_a_blurred_shape_have_the_colors_of_chromium` compares `dark-edges.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: all but 2 pixels are within 3 levels.
  `faint_blurs_round_like_those_of_chromium` compares 5 blurs and a circle on opaque grounds in `faint-blurs.svg`: every pixel is within 1 level, and at most 100 differ at all.
  The layer blur of Figma has two primitives in front of its `feGaussianBlur`: a `feFlood` with a `flood-opacity` of 0 and a `feBlend` of the source over it.
  It is the blur of the source inside the filter region, and `layer_blurs_of_figma_are_those_of_chromium` compares `layer-blurs.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 4 levels.
  A filter of `feColorMatrix` primitives that change no color cuts its shape at the filter region, and a filter without primitives or with a region without an area draws nothing.
  In a turned space the cut is along the turned sides of the region, and Blink softens those sides more than sosie.
  `a_filter_that_changes_no_color_cuts_its_shape` compares `idle-filters.svg` in `tests/fixtures/svg` with Chromium's capture in the same way: every pixel is within 2 levels.
  sosie reads `feBlend`, `feColorMatrix`, `feComposite`, `feDropShadow`, `feFlood`, `feGaussianBlur`, `feMerge`, `feMorphology` and `feOffset` one by one, each with its `in`, `in2`, `result`, color space and `x`, `y`, `width` and `height`.
  An `in` that names no earlier `result` is the result before it, and the parts that do not lead to the last result have no effect.
  A chain of color changes keeps its fractions, up to 8 in a row, until a blur, a `feMorphology` or a mix, as in Skia.
  A `feOffset` moves its input by whole pixels, half a pixel up, and at the end of an upright filter the edge of the image that it leaves has the coverage of the exact move.
  `shadows_and_other_filter_chains_are_those_of_chromium` compares `shadows.svg` in `tests/fixtures/svg`, 65 shapes with the drop shadows and inner shadows of Figma and each of these primitives, with Chromium's capture at dpr 1 and 2 in light and dark: all but 12 pixels are within 2 levels.
  A `feTurbulence` with one octave of `fractalNoise` that moves the source through `feDisplacementMap` draws as in Chromium 141 in linear RGB, as the only two parts of an upright filter.
  The noise is that of SVG 1.1 at the center of each device pixel plus half a unit, and each pixel takes the color of the nearest pixel it points to.
  Text takes `x`, `y`, `dx`, `dy`, `text-anchor`, `letter-spacing` and `textLength` with `lengthAdjust="spacing"`: each letter after the first moves by its index times the length difference over the letter count minus 1, before the anchor applies.
  A ligature, a letter with its accents and an emoji of several code points are one letter each, and the text of each element starts a new one, also inside a ligature.
  For the anchor, the characters inside such a letter are one gap after its start.
  `letters_of_a_text_with_a_length_are_where_chromium_has_them` compares `lengths.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: at most 1 of 4,000 pixels is more than 8 levels away.
  With `lengthAdjust="spacingAndGlyphs"`, the letters and gaps of the text scale to its `textLength`, and text with a second `x` or `y` gives the warning.
  Such a text scales around its start before the cut to 1/64 px, as in Blink's `BuildSvgTransformForLengthAdjust`.
  Chromium lays text out at its size on the page: the scale is the root of half the sum of the squares of the four factors in the matrix from the text to the CSS px of the `img`, and 1 for `text-rendering="geometricPrecision"`.
  A text joins its spaces, and drops those at its start and end, unless `xml:space="preserve"` or a `white-space` of `pre`, `pre-wrap` or `break-spaces` keeps them.
  A line break or a tab is a space in both, also with `pre-line`.
  `xml:space` counts only on `text`, `tspan` and `textPath`, each of its other values joins the spaces, and a `text` takes neither from the elements around it.
  Any other `white-space` adds `svg[white-space]`.
  `a_text_keeps_its_spaces_as_in_chromium` compares the 50 texts of `kept-spaces.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  A part of a text starts at each text node and at each `x`, `y`, `dx` or `dy`, and with `textLength` and `lengthAdjust="spacing"` at each letter.
  The width of each part rounds up to 1/64 px at that scale, and its start truncates to 1/64 px at that scale before the transform, as in Blink's `LayoutUnit::FromFloatCeil` and `PhysicalRect::FastAndLossyFromRectF`.
  Letters in one font and size keep their kerning across `dx`, `dy` and, at scale 1, `tspan`, and a `dx` on the first letter moves the anchored text.
  `the_letter_after_many_parts_of_a_text_is_where_chromium_has_it` checks the letter after the parts of 13 texts.
  A `textPath` in a `text`, or in an `a` directly in it, takes the `path` its `href` names, with the `transform` and `pathLength` of that `path`, and a `startOffset` in lengths or percent of the path.
  Each letter turns to the direction of the path at the middle of the letter, and a letter with its middle before the start or after the end of the path is not drawn.
  An arc is a conic there, and chords within 0.5 units of a curve give its length, as in Skia.
  `x`, `y`, `dx` and `dy` on `textPath` have no effect, and neither has `y` on a `tspan` in it.
  Text after a `textPath` starts at the end of the path.
  `a_letter_on_a_path_is_where_chromium_has_it` checks the middle and the angle of a letter in 38 texts.
  `dominant-baseline` and `alignment-baseline` move a text down by a rise in the px of that scale, from the whole ascent A, the whole descent D and the x-height X of the first font of the text: (A − D) / 2 for `central`, X / 2 for `middle`, 4 A / 5 for `hanging`, A / 2 for `mathematical`, A for `text-before-edge` and `before-edge`, and −D for `text-after-edge`, `after-edge` and `ideographic`.
  `middle` and `hanging` round to 1/64 px, `alignment-baseline` wins, and any other value has no effect.
  In a `tspan`, with the rise L of the baseline of its `text`, d of its own `dominant-baseline` and a of its `alignment-baseline` or else its `dominant-baseline`, all in its own font, the text moves by d − L + round(a − d + L), and `auto` counts as L before the rounding and as 0 in it, as measured in 815 texts in Chromium 141.
  `text_with_a_baseline_is_in_the_row_where_chromium_has_it` checks 25 texts at 10 heights each.
  For `text-rendering="geometricPrecision"`, the glyph scale on each axis rounds to 1/1024 as in Skia's `sk_relax`.
  Glyph positions keep the original transform.
  A letter up to 256 device px in size draws as a mask, as in Skia: along the baseline its place rounds to 1/4 device px, across an upright baseline to a whole device px, and in turned text both round to 1/4 device px.
  Its coverage goes through the gamma table of the paint color, for a gradient of the mean of its stops, including the copy at 0 or 1 where the first or last stop is elsewhere, and for a `pattern` of the gray `#7f807f`.
  In a `clipPath` that color is black.
  A larger letter draws as a path at its exact place, from its outline at 64 px.
  Before that, the left side and the top of the box of each part of a text round to 1/64 px toward 0, in the px of the font scale.
  The box of a shape for a gradient, a `pattern`, a clip, a mask and a filter is around its curves, without their control points, as in Skia's `computeTightBounds`.
  `the_box_of_a_curve_is_that_of_chromium` compares `boxes.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: at most 1 of 200 pixels is more than 8 levels away.
  The box of a gradient or `pattern` on text is the box of the whole `text`, also in a `tspan`.
  That box is around each letter from its start to its advance, with the ascent and the descent of its first font, and around its ink, as in Blink's `FragmentItem::ObjectBoundingBox`.
  The ascent and the descent round to whole px of the font scale, and the ink rounds out to whole px after its outline rounds to 1/64 px.
  `boxes_of_svg_texts_are_those_of_chromium` compares `text-boxes.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 5 levels.
  An `opacity`, a `clip-path`, a `mask` or a `filter` on a `tspan`, an `a` or a `textPath` changes its letters and the parts in it, as with Blink's `LayoutSVGInline`.
  The box for their units is the box of the whole `text`, as in Blink's `SVGResources::ReferenceBoxForEffects`.
  `effects_on_a_part_of_a_text_are_those_of_chromium` compares `text-parts.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 3 levels.
  A stroke has the detail and the dashes of the font scale, without the device scale.
  `svg_letters_are_those_of_chromium` compares `letters.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: at most 1 of 2,000 pixels is more than 8 levels away.
  An emoji in text keeps its colors: a fill and a stroke draw it once each, with the alpha of their paint.
  In a `clipPath`, the alpha of the emoji is the shape.
  Under a turn, a skew, a mirror or on a path, each device pixel takes its color from the place in the bitmap that its center maps to, with the bitmap level of an upright emoji.
  The weights of the mix are sixteenths, or 1/65536 for a turned or skewed emoji.
  The matrix of an emoji at its size in device px rounds to 1/1024, as in Skia's `sk_relax`.
  On a path, the left end and the top of each part are cut to 1/64 px before the turn, as in Blink.
  The family list resolves as for HTML, so Shields' `Verdana,Geneva,DejaVu Sans,sans-serif` gives Noto Sans, the face Chromium picks in the reference container.
  Text without a known family is Noto Sans in its own weight and slant.
  A size keyword such as `small` has the size of Chromium's table, and text without a size is `medium`, 16 px.
  With `monospace` as the only family, `medium` is 13 px, and `em` and `%` follow it.
  A `foreignObject` draws one line of text: one `div` in the XHTML namespace that has only text and no other attribute, in the font, color, `text-align`, `letter-spacing` and `line-height` of the `style` of the `foreignObject`.
  Text that needs a second line, any other content and an SVG with `<style>` rules give the warning.
  An `@font-face` rule with a `data:` font in WOFF 1, TrueType or OpenType counts: at most 4 rules per SVG and 1 MiB per unpacked font.
  sosie shapes at most 1,024 letters of such a font at once, so a longer run has no kerning or ligature across that point.
  Text at a weight of 600 or more has a synthetic bold edge, as in Skia.
  Each run, glyph and outline of such a font counts against the work limit of the SVG.
  A rule with other descriptors than `font-family`, `src`, `font-display` and normal values, WOFF 2, a broken font and italic text give `svg[@font-face]`.
  An `image` draws only a `data:` URL, an SVG nested at most 2 deep or a raster format; sosie loads nothing from outside the SVG's bytes.
  An `image` with damaged data, or with a URL outside the SVG, has Chromium's broken-image icon of 14 by 16 px as its natural size.
  Damaged data also gives `svg[image]`.
  With `preserveAspectRatio="none"`, or without a `width` or `height`, there is no icon.
  A relative URL counts as no URL.
  `a_broken_image_in_an_svg_has_the_icon_of_chromium` compares `broken-images.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  An AVIF, BMP or ICO image and a PNG that ends after the start of its pixels have no icon, because Chromium draws them.
  Only an `image` with the type `image/svg+xml` in its URL is an SVG, and one with this type and other data is damaged.
  The format of a raster image comes from its data, also when its URL has the type of another one.
  A nested SVG fills the frame of its `image`: with a `viewBox` by its own `preserveAspectRatio`, without one stretched on each side that has a size and at its own scale on the others, or on both when a size is 0.
  Without a `viewBox`, a size in percent is that part of the frame, so the content of an SVG with `width="50%"` is twice as wide.
  An `image` without a `width` or `height`, or with a negative one, has its natural size there: from the other side and its ratio, or without a ratio its own side or 300 × 150.
  A side with an invalid attribute is 0, and `auto` in CSS is a missing side.
  `an_image_without_a_side_has_the_size_of_chromium` compares `natural-images.svg` in `tests/fixtures/svg` with Chromium's capture at dpr 1 and 2 in light and dark: every pixel is within 2 levels.
  `preserveAspectRatio="none"` on the `image` stretches its natural size.
  An outer SVG without a `viewBox` follows the same rule in the box of its `img`.
  An `svg` whose `viewBox` has a width or height from 0 to 8 × 2⁻²³ draws nothing except the color behind the outer `svg`, as in Chromium 141, and a `pattern` with such a `viewBox` gives way to the fallback color.
  A `viewBox` with a negative side counts as missing.
  Trigonometry goes through `libm`, and tiny-skia's path code builds with `no-std-float`, so the Determinism set holds an SVG render.
  `svg_images_draw_like_chromium` renders 22 SVGs of `tests/fixtures/svg` in a Markdown body at dpr 1 and 2 in light and dark and compares each box with Chromium's capture in `tests/fixtures/svg/chromium`, taken by `tools/oracle/capture-svg-images.sh`: each of the 88 captures has a mean absolute RGB difference of at most 0.6 levels.
  At most 0.3 % of its pixels differ by more than 32 levels in any channel.
  `emoji_in_svg_text_are_those_of_chromium` compares `emoji.svg` in the same folder in the same way and keeps every channel within 1 level.
- `page_y` is the fractional page y of the surface's top in CSS px.
  Chromium rounds paint positions on the page grid, so the page gate passes the y of the captured body.
  A standalone render uses 0.

| Rule | Status | Evidence |
| --- | --- | --- |
| Fonts, sizes, line heights, margins, paddings, borders, radii and colors of each element | captured | `crates/sosie-core/rules/github-web.json`, computed styles from 8 github.com pages in 4 variants by `tools/oracle/capture-rules.mjs`; `tools/oracle/gen-rules.mjs` writes `src/github/rules.rs`, CI checks it is current. Every captured `h6` is a last child, so h6 takes the bottom margin that h1 to h5 share |
| `pl-*` class to token | source | github-markdown-css 5.9.0, `github-markdown.css` |
| Alerts: padding 8 px by 16 px, the quote border width, a 16 px bottom margin, a title row of weight 500 and line height 1 with the 16 px octicon of the kind, drawn from a built-in path, 8 px before the text, both centered on the row; border and title colors are the `borderColor-*-emphasis` and `fgColor-*` tokens of `assets/primer-tokens.json` for accent (note), success (tip), done (important), attention (warning) and danger (caution) | source, captured | github-markdown-css 5.9.0, `.markdown-alert`; computed styles on github.com on 2026-12-04 in `tests/fixtures/github/alerts.json`; the `f02-alert` page captures |
| Tables: cell padding 6 by 13 px, 1 px collapsed borders in `borderColor-default`, `th` weight 600, even body rows in `bgColor-muted`, 16 px bottom margin; column widths from Blink's auto table layout; the content box of a cell starts 1 px plus its padding right of its column edge | source, captured | github-markdown-css 5.9.0, `.markdown-body table`; Blink `core/layout/table/table_layout_utils.cc`, `DistributeInlineSizeToComputedInlineSizeAuto`; computed styles in `crates/sosie-core/rules/github-web.json`; the `f01` and `t01` to `t07` page captures |
| Text y: the top of the text's parent box, the line box, a `code` box or a label, rounds to whole CSS px on the page, then the integer ascent is added | source, probe | Blink `PhysicalBoxRect`, `core/paint/text_fragment_painter.cc:60` to 87, parent offset `core/paint/box_fragment_painter.cc:735` to 747 and 2096 to 2108; reference probe: 16 of 16 predicted glyph rows |
| Glyph row `floor(y × dpr + 0.5)`, glyph x in 1/4 device px | source | Skia `5eefbe51`, `src/core/SkGlyph.cpp:690` to 715, `src/core/SkGlyphRunPainter.cpp:125` to 150 |
| Glyph curves become lines in Skia's steps, from top to bottom | source, captured | Skia `5eefbe51`, `src/core/SkAnalyticEdge.cpp`, `src/core/SkEdge.cpp`; `crates/sosie-core/tests/glyph-coverage.json`: 22 glyphs at 14 px in regular and in italic text, every pixel equal |
| A round corner is a conic, cut into quadratic curves within 1/4 device px. A border of one width is a stroked rounded rect. | source, captured | Skia `5eefbe51`, `src/core/SkGeometry.cpp` (`SkConic::computeQuadPOW2`); Blink `GraphicsContext::FillDRRect`, `platform/graphics/graphics_context.cc`; the `borders-fills` pools of `tests/golden/synthetic/paint` |
| The coverage of a shape in an SVG image, from row to row between its edges | source, captured | Skia `5eefbe51`, `src/core/SkScan_AAAPath.cpp`, `src/core/SkAnalyticEdge.cpp`, `src/core/SkEdgeBuilder.cpp`; `fills.svg`, `edges.svg` and `cuts.svg` in `tests/fixtures/svg` |
| Glyph edge y snapped to 1/4 device px with halves rounded down the page | source, captured | Skia `5eefbe51`, `src/core/SkAnalyticEdge.h:52`; `tests/golden/synthetic/rows`: 1,248 of 1,248 first rows |
| A glyph whose outline is one upright rectangle covers its pixels exactly when its pixel box is 3 to 32 px wide and, with rows padded to 4 bytes, holds at most 1,024 bytes. Coverage below 8 of 255 is 0 and above 247 is 255. Other glyphs snap as in the row above. | source, captured | Skia `try_blit_fat_anti_rect` in `src/core/SkScan_AAAPath.cpp`; `crates/sosie-core/tests/glyph-coverage.json`: 180 cases of `−`, `-`, `_`, `|`, `l` and `.` within 1 of 255 levels, captured by `tools/oracle/capture-glyph-coverage.sh` |
| A bold or italic glyph of a regular face: its outline on the grid of 1/64 device px leans by 1/4. The bold stroke runs along it at the CSS size and joins it under the nonzero rule. | source, captured | Skia `useStrokeForFakeBold` in `src/core/SkScalerContext.cpp` and `SkStroke::strokePath` in `src/core/SkStroke.cpp`; `crates/sosie-core/tests/glyph-coverage.json`: 19 glyphs at 14 px within 7 of 255 levels, except `►` in bold italic and `あ` in bold within 25 |
| Each inline item starts at the sum of the earlier items' widths, each rounded up to 1/64 px, with FreeType advances. The preserved spaces at the start of a wrapping text are an item of their own. | source, probe | Blink `ShapeResult::SnappedWidth`, `platform/fonts/shaping/shape_result.h:173`, `core/layout/inline/line_breaker.cc:1437` to 1454; `InsertBreakOpportunityAfterLeadingPreservedSpaces`, `core/layout/inline/inline_items_builder.cc:987`; reference probe: `del` starts at 84.671875 and 203.296875 px |
| Underline at ascent + round(`text-underline-offset`), thickness `floor(size / 10)` at least 1 px, y snapped with `floor(y + 0.5)` on the page grid. The underline of a link takes its color, size and ascent from the link, also under inline code in the link, and starts at the unrounded text top of the link. An `a` without `href` has the color of the text around it, and its underline too. The underline of a token takes them from the token. A `g-emoji` is an inline block on github.com and takes no line-through or underline from its parents. Its text top rounds after its `vertical-align`. A `pl-corl` span in a code block, diff row or suggested change has `text-underline-offset: auto`. Its underline sits at ascent + max(1, ceil(size / 20)) in its token color, on every line it wraps to. An `ins` has the same offset and its own color, also under a link in it, which keeps its own line. An `ins` in a link has the offset of the link. `tests/fixtures/github/inserted-text.json` holds the rows and columns of these lines on github.com, which `inserted_text_sits_where_github_draws_it` checks. An underline is behind the text of its line, so an emoji covers it, which `an_emoji_covers_the_underline_of_its_link` checks. Every underline skips ink, as `text-decoration-skip-ink: auto` does. The band reaches from offset + 0.5 to offset + size / 10 − 0.5 CSS px below the baseline, with the unrounded thickness size / 10, and moves with each glyph's vertical offset. A glyph whose outline crosses the band, or has a point inside it, cuts the line from the leftmost to the rightmost such x, widened on both sides by size / 10, at most 13 CSS px. The outline is the one at 64 px, with its points on 1/64 px, scaled to the font size, so a descender can cross the band by less than 1/64 px. Both ends of a cut round to whole device pixels, and the two ends of the line do not. Glyphs of `/`, `\`, `_`, of CJK ideographs and symbols, of emoji presentation characters and of the Hangul and Linear B blocks cut nothing. The band also moves by the distance from the unrounded top of the text's parent box to its whole-px top on the page, so an h4 link over a `g` cuts on a line at y 32.5 and not on a line at y 15 | source, probe, captured | Blink `core/paint/text_decoration_info.cc:79`, `core/paint/decoration_line_painter.cc:19` to 27, `core/layout/text_decoration_offset.cc:16` to 34 and 105 to 108, `core/paint/text_decoration_info.cc:342` to 352 (`OffsetFromDecoratingBox`), `core/paint/text_painter.cc:46` and 578 to 615, `platform/text/character.cc:220` to 244 with `platform/text/character_property_data.h:12` to 140; Skia `src/core/SkGlyph.cpp` `calculate_path_gap` and `src/core/SkTextBlob.cpp` `get_glyph_run_intercepts`, with the path size `kCanonicalTextSizeForPaths` in `src/core/SkFontPriv.h`; `.markdown-body a:not([href])` on github.com on 2026-12-27; computed styles and underline pixels on github.com on 2026-12-10, and the skipped columns of each line in Chromium 141 on 2026-12-12, in `tests/fixtures/github/corl-underline.json`, which `corl_underlines_draw_like_github` checks, and the cuts of `pl-corl` spans, links and h1 links with these characters in `tests/fixtures/github/skip-ink-exceptions.json`, which `underlines_skip_ink_where_chromium_does` checks, and the cuts of six lines at y fractions 0, .25, .5 and .75 in `tests/fixtures/github/skip-ink-lines.json`, which `each_line_moves_the_skip_band_with_its_subpixel_top` checks, and the cuts of 18 texts at 64 page heights 1/64 CSS px apart in `tests/fixtures/github/skip-ink-heights.json`, which `underlines_skip_ink_at_the_same_page_heights_as_in_chromium` checks. All these tests want the same device px columns as in Chromium |
| Line-through at 2 × ascent / 3 − max(1, size / 10) / 2 below the text top of the run it crosses, thickness `floor(size / 10)` at least 1 px. The text top is the parent box top rounded on the page plus the run's offset in it; the line's y is that value plus the offset, snapped with `floor(y + 0.5)` on the page, so a line at exactly half a pixel goes down. A line-through takes its color, size and ascent from its `del`, `s` or `strike`, also over a nested link or inline code. An inline `code` whose parent is `del`, `s` or `strike` inside a `del` draws a second line-through from its own font (`.markdown-body del code { text-decoration: inherit }`) | source, captured | Blink `core/paint/text_fragment_painter.cc:78` to 81, `core/paint/text_decoration_painter.cc:102` to 108, `core/paint/text_decoration_info.cc:207` to 272, 400 and 464 to 485, `core/paint/decoration_line_painter.cc:23` to 27; `tests/golden/synthetic/strike`: 1,908 of 1,908 cases |
| Disc, circle and square markers in CSS px: `offset = A * 2 / 3` with `A` the text's integer ascent, size `(offset + 1) / 2`, x `content - offset - 7`, y `text top + 3 * (A - offset) / 2`, the rect snapped to whole CSS px on the page. Every pending marker sits on the first line laid out inside its item, also when that line is in a nested list. When an item's children give no line, every pending marker sits on an empty line at the item's top, and the item is at least that line tall. When the baseline of a marker is lower than that of the first line, as beside an `h4`, `h5` or `h6`, the content of the item starts lower, so that both baselines are one, as `a_heading_in_a_list_item_sits_where_github_draws_it` checks for 5 lists of `tests/fixtures/github/list-headings.json`. The baseline of an `hr` is its top, so a marker stands beside it and moves it down by the ascent of the marker, as `a_rule_in_a_list_item_sits_where_github_draws_it` checks for 12 texts of `tests/fixtures/github/list-rules.json` | source, probe | Blink `core/layout/list/list_marker.cc:400` to 463; reference probe at dpr 1, 2 and 4 and font scales 0.5, 1 and 2: same CSS position at every dpr |
| Inline code backgrounds, block fills, borders, checkboxes and the clip of a wide table snap to whole CSS px on the page | probe, captured | reference probe: code background rows 48 to 85 for layout 48.97 to 86.47; the `k11` to `k17`, `t03` and `t05` captures |
| Horizontal ends of the background of inline text, such as inline code or a changed row in a `diff` block: a piece ends at the width of its text, rounded up to 1/64 px, plus its padding, and that edge rounds to a whole CSS px | captured | `tests/fixtures/github/code-edges.json` from github.com on 2026-12-27, which `a_background_of_inline_text_ends_in_the_column_of_github` checks |
| The check mark of a GitHub task box fills the snapped rect of its mask, for a 12 by 9 image at 75 % of the width. The mask is 10.5 by 7.875 px, 1.75 and 3.0625 px from the left and the top of the 14 px box. Its corner snaps to whole CSS px on the page from the unsnapped place of the box, so on some page heights the mark is 1 px lower in the box | source, captured | Blink `core/paint/background_image_geometry.cc` `SetNoRepeatX` and `SetNoRepeatY`; `tests/fixtures/github/task-ticks.json` from Chromium 141, a task list on an issue page of github.com at 64 page heights, where `a_tick_sits_where_github_draws_it_at_every_page_height` checks the first and last row and column of each mark |
| Color dots: github.com adds a dot to inline code that holds a hex, `rgb()` or `hsl()` color, a `span.circle` of 8 by 8 px with that color, a 4 px left margin and a 1 px border in `borderColor-muted`. It stands on the baseline inside the background of the code. A line can end before it. For another color, or without text before it, the dot adds a loss | captured | `tests/fixtures/github/color-dots.json` from github.com on 2026-12-24, which `color_dots_sit_where_github_draws_them` checks |
| Issue labels: `a.IssueLabel` is a box without a line break in it. The line breaks before and after it as around a letter, and a space at its start stays in it directly after a character. It has 0.85 em text of weight 500 on 18 px lines, 0.5 em by 0.12 em padding, a 1 px border and round ends. In light it has the label color as its background, white text up to a perceived lightness of 0.453 and black text above, and a visible border from 0.96. In dark the background has the opacity 0.18 and the border 0.3, and text and border have the hue of the label, lightened below a perceived lightness of 0.6. The `tool-tip` after it is visible only under the pointer, so sosie draws none | captured | `.hx_IssueLabel` and `.Label--inline` on github.com; `tests/fixtures/github/issue-labels.json` from github.com on 2026-12-24, which `issue_labels_sit_where_github_draws_them` checks |
| Wrapped inline code keeps the 6 px radius at the two ends of the span. The corners at line breaks are square (`box-decoration-break: slice`). A part narrower than 6 px, such as a line with the padding alone, has its width in whole CSS px as radius: 4 px for 4.75 px, at 1x and 2x. | captured | `tests/fixtures/github/wrapped-code.json` records the fragment edges relative to the table or blockquote on github.com at 390 and 800 px in both themes. `wrapped_inline_code_rounds_only_its_first_and_last_ends` compares the four edges within 0.5 px and the radii exactly in document order. |
| Commit links: `a.commit-link` and its `tt` take weight 400 and the link color, also inside `strong` and headings; the `tt` keeps the inline code box, and the link's underline runs under it | source, captured | `.commit-link { font-weight: normal }` on github.com; computed styles on github.com on 2026-12-10 in `tests/fixtures/github/commit-links.json`, which `commit_links_draw_like_github` checks |
| Mentions: `a.user-mention` and `a.team-mention` have weight 600 and `fgColor-default`, also in muted text such as a quote, a footnote or an `h6`. With `white-space: nowrap` a mention stays on one line, also when it is wider than the body. In a table cell it counts with its whole width toward the least width of the column | captured | `tests/fixtures/github/mention-lines.json`, which `a_mention_stays_on_one_line_like_on_github` checks; computed styles in 10 contexts of an issue, a pull request and a file on github.com on 2026-12-29, which `a_mention_in_muted_text_has_the_default_color` checks |
| Text in its line: the space above the ascent is half of the line height without the ascent and the descent. The half is cut to 1/64 px toward zero and then rounded down to a whole px. An `h6` on a file page has 17 px of text on a line of 16.98 px, so its half is 0 and its text starts at the top of the line | source, captured | Blink `core/layout/inline/line_utils.cc` `CalculateLeadingSpace`; `tests/fixtures/github/file-h6.json` from Chromium 141, where `an_h6_on_a_file_page_sits_where_github_draws_it` checks the rows with ink |
| Emoji in a line: a `g-emoji` is an inline block at 1.25 em with line height 1. Its `vertical-align: -0.075em`, truncated to 1/64 px, moves its box down in the line, so the line can be higher than its line height: a heading with a `g-emoji` is 0.14 to 1.38 px higher. No font on the page has a name from its font list, so the box has the ascent and descent of Noto Sans, rounded without the px that Blink moves from the ascent to the descent of other text at a subpixel position. The baseline of the emoji rounds to a whole CSS px on the page, separate from the text around it. A line can break before and after the box in every case, also beside a no-break space or a letter of a link or of code | captured | `tests/fixtures/github/emoji-breaks.json`, which `a_line_breaks_beside_an_emoji_where_github_breaks_it` checks, `tests/fixtures/github/emoji-headings.json`, which `a_heading_with_an_emoji_is_as_high_as_on_github` checks, and `tests/fixtures/github/emoji-rows.json`, which `an_emoji_is_drawn_in_the_same_rows_as_on_github` checks |
| Text around an inline element: the glyphs of a text round to a whole CSS px on the page together with the top of the nearest box around them. That box is the line, or an inline element with a box of its own: `sub`, `sup`, `span.issue-keyword`, and an element with an `img`, `kbd`, `g-emoji`, `code`, `tt`, `samp`, `sub` or `sup` directly in it, such as a link with an emoji. The top of such an element is a whole number of px above its baseline, and the top of a line with a fractional height is not. So a link with an emoji can stand 1 CSS px higher or lower than the text after it | captured | `tests/fixtures/github/inline-boxes.json` from github.com on 2026-12-27, which `the_text_around_an_inline_element_is_in_the_same_rows_as_on_github` checks |
| Closing keywords: in a pull request description, GitHub puts the word before a closing issue link into `span.issue-keyword`, with a label and the classes `tooltipped` and `tooltipped-se` or without them. `POST /markdown` returns plain text for the same word. The word has a dotted bottom border in `borderColor-default`, 1 CSS px thick, or 2 at font scale 2, because Blink rounds a border width above 1 px down. The box of the word is its ascent and descent plus the border, snapped to whole CSS px on the page, and the border is its last CSS px. A dot sits at each end of the box. The dots between them are as wide and as far apart as the border is thick, so at 1 px and an even width the second dot touches the first. The border changes neither the line height nor the width of the word | source, captured | `.issue-keyword` on github.com on 2026-12-23; Blink `core/paint/box_border_painter.cc:399` to 470; the `p01-closing-keywords` page captures, whose border pixels `closing_keywords_take_every_border_pixel_of_their_captures` compares one by one; `tests/fixtures/github/issue-keyword.json`, the dots at four font scales, which `closing_keyword_dots_match_chromium_at_other_font_scales` checks |
| References in list items: github.com puts the state icon and the title of an issue, pull request or discussion in front of the number of each `a.issue-link` inside an `li`, `span.reference` with an `svg.octicon`, the title and `span.issue-shorthand`. The icon is 16 px wide and tall with a 4 px right margin at `vertical-align: text-bottom`, in the `fgColor-*` token of its class, snapped to whole CSS px on the page. On a pull request page and in a review the title has weight 600, the number has weight 400 in `fgColor-muted`, and the icon stays on the line of the title's first word; on an issue page both keep the weight around them and the link color, and a line can end after the icon. The underline runs under title and number in the link color | source, captured | `.comment-body .reference` and `.comment-body .issue-link` on github.com; `tests/fixtures/github/list-references.json` holds github.com's boxes, line texts, icon positions and colors for 11 icons, wrapped titles and nested, numbered and quoted items on the three kinds of page. `list_references_sit_where_github_draws_them` compares them |
| `sub` and `sup`: 75 % of the font size around them, line height 0, moved down by 0.25 em or up by 0.5 em of their own font size, truncated to 1/64 px. They keep the height of their line, and a nested one adds its move to the one around it. The top of the text box rounds to whole CSS px on the page after the move. An inline `code` background and an image move with them. The underline of a link sits on the box of the link, also under a `sub` or `sup` inside it. A line-through crosses a `sub` or `sup` at the text top of that element | source, captured | `sub, sup` on github.com on 2026-12-23; Blink `core/paint/text_decoration_info.cc:343` to 402; the `f10-sup` and `f11-sub` page captures; `tests/fixtures/github/scripts-footnotes.json`, which `scripts_and_footnotes_sit_where_github_draws_them` checks |
| Sample text: the text of a `samp` is in the monospace font at 0.85 em, without a background. The text of a `var` is in italic | captured | `tests/fixtures/github/sample-text.json` from github.com on 2026-12-24, which `sample_text_and_variables_sit_where_github_draws_them` checks |
| Blocks in task items: a task item also holds plain lists, headings, quotes, code blocks, tables, rulers and panels. On an issue page, the text of a plain item in a task starts 32 px right of the text of its task, or 28 px in a numbered list. All lists of a task are in one container there, so its numbers count the items of the lists before them, too. The text of a task inside a task ends 20 px left of the right side of the outer list there. On an issue page, a plain item beside tasks holds the same blocks, and its margins collapse with the margins around it. A task has a padding, so the margins of its last block stay inside it. The marker of a plain item that starts with a nested task sits on the lower edge of that task. An empty plain item is one line tall, and the margin above it also counts below it | captured | `tests/fixtures/github/task-blocks.json` holds 10 task lists from github.com on 2026-12-24, which `blocks_in_task_items_sit_where_github_draws_them` checks. `tests/fixtures/github/task-bullets.json` holds 7 lists of tasks and plain items from an issue page on 2026-12-27, which `items_between_tasks_sit_where_github_draws_them` checks. `tests/fixtures/github/nested-tasks.json` holds 4 lists with nested tasks at 390 and 800 px, which `tasks_in_tasks_break_their_lines_where_github_breaks_them` checks |
| Mail comments: a comment sent by mail holds its text in `div.email-fragment`, with its spaces and line breaks. A `div.email-quoted-reply` or `div.email-signature-reply` has the text color `fgColor-muted`, a 4 px left border in `borderColor-default`, 16 px padding on both sides and 16 px margins. github.com folds a `div.email-hidden-reply`, so sosie draws none of it and adds no warning for its content. The `span.email-hidden-toggle` before it is a box 12 px high, with three dots of 12 px and weight 600 between 8 px of padding, on `bgColor-neutral-muted` with radius 1. Its middle is half an x-height above the baseline | captured | five real comments on issue and pull request pages of github.com on 2026-12-24; `tests/fixtures/github/mail-comments.json`, which `mail_comments_sit_where_github_draws_them` checks |
| Keys: `kbd` is an inline block with 11 px monospace text of weight 400 in `fgColor-default`, line height 10 px, 4 px padding, a 1 px border in `borderColor-muted` with radius 6 and an inset line of the same color at the bottom, on `bgColor-muted`. Its middle is half an x-height above the baseline around it. It is as wide as its text up to the width of the block, where the text wraps, also inside a long word. In a table, the longest word is the least width of its column. The underline of a link and a line-through do not cross it. A `kbd` holds one more level of `kbd`; a deeper one draws its text and warns `unsupported-element`. The text of a line is over the keys of the line above it, as `the_text_below_a_nested_key_is_over_its_frame` checks | source, captured | `.markdown-body kbd` on github.com on 2026-12-23; the `f06-kbd` page captures; `tests/fixtures/github/keys.json` with 68 keys, which `keys_sit_where_github_draws_them` checks |
| Definition lists: `dl` has a 16 px bottom margin. `dt` is italic with weight 600 and a 16 px top margin, and directly after another `dt` it has none. `dd` has 16 px of padding on both sides and a 16 px bottom margin. Both hold text, inline elements and every block of a section, so a `dl` with one `dd` works as an indent in the panels of review bots | source, captured | `.markdown-body dl`, `dl dt` and `dl dd` on github.com on 2026-12-24; the `f12-dl` page capture; `tests/fixtures/github/definition-lists.json`, which `definition_lists_sit_where_github_draws_them` checks |
| Times: `relative-time` draws the label that `relative-time-element` computes from its `datetime` and the current time, as in the header of a comment, in the style around it and with no line break inside. The current time is `now` in the resolved JSON. sosie reads a `datetime` in UTC such as `2026-12-23T08:28:36.910Z`. For another `datetime`, or without `now`, it draws the text inside the element and warns `unsupported-element` | captured | `tests/fixtures/github/relative-times.json` holds the text and box of 42 labels on github.com on 2026-12-23, which `relative_times_read_and_sit_as_on_github` checks |
| Footnotes: a reference is a link in a `sup`, with `[` before and `]` after its number from GitHub's stylesheet. Lines in the geometry leave these brackets out, as the capture does. `section.footnotes` has a 1 px top border in `borderColor-default`, 12 px text in `fgColor-muted` and a list indent of 16 px, and in a pull request description the 24 px of its other lists. Its heading is for screen readers alone, so sosie draws none. The back link is the emoji `↩` with the underline of a link. GitHub lays a `ul` inside a footnote out as an inline block; sosie draws it as a block and adds `unsupported-element` | source, captured | `.markdown-body .footnotes` and `[data-footnote-ref]` on github.com on 2026-12-23; the `f09-footnote` page capture; `tests/fixtures/github/scripts-footnotes.json` |
| Permalink snippets: GitHub's `body_html` holds a `div.Box` with the file, the line range, the short SHA and each highlighted line when GitHub expands a link to lines of a file, also in the `POST /markdown` answer, so a render needs no extra call. sosie draws it as GitHub does: 8 px vertical margin, a 1 px `borderColor-default` border with radius 6, a header in `bgColor-muted` with 8 by 16 px padding and a 1 px bottom border, the file link at 12 px weight 600 and the range at 12 px in `fgColor-muted` with the SHA link in mono at 90 % in `fgColor-default`, line height 1.25; one 20 px row per line with a line number column of at least 50 px and 16 px padding, numbers right-aligned in `fgColor-muted`, code at 12 px mono with an 8-space tab, unwrapped and clipped at the box edge with `overflow-clipped` for `table`; in a pull request description, a long line wraps as `pre-wrap` with `overflow-wrap: anywhere`, and its number stays at its first line; the rows end after 239 px, because `.blob-wrapper` has `max-height: 240px` with its 1 px bottom border, and each hidden or cut row counts in `clipped_lines`; a pending list marker sits on the first header line. A box directly in an issue body keeps a 1 px bottom border under the rows with rounded corners; a box in a list, quote or pull request comment ends on its own border, as `.Box-body:last-of-type { margin-bottom: -1px }` makes it 1 px shorter | captured | computed styles and boxes on github.com on 2026-12-12 at 390 and 800 px in light and dark, and a `POST /markdown` answer with the snippet at the start of a list item, in `tests/fixtures/github/permalink-snippet.json`, which `permalink_snippets_draw_like_github` checks; boxes of 12 and 13 lines on an issue and a pull request page at 390 px in `tests/fixtures/github/permalink-long.json`, which `a_long_permalink_snippet_ends_after_240_px_of_code` checks; 8 boxes in a description at 390 and 800 px in `tests/fixtures/github/permalink-wrap.json`, which `a_permalink_snippet_wraps_in_a_description_like_on_github` checks |
| Collapsed sections: `details` is a block with GitHub's 16 px bottom margin. Text, line breaks and inline elements directly inside it form lines between its blocks, as `text_directly_in_details_sits_where_github_draws_it` checks for 11 bodies of `tests/fixtures/github/details-text.json`. Its first `summary` is drawn first, as a block whose first line starts with Chromium's disclosure marker: a triangle in the summary's color in a box `floor64(0.66 × font size)` wide and tall, the box bottom on the line's baseline, pointing right when closed and down when `open` (at 14 px its ink is 8 × 9.5 px closed and 9.5 × 8.5 px open), then a gap of `floor64(0.4 × font size)` before the text; later lines start at the summary's left edge. A heading `h1` to `h6` in the summary is an inline block in the heading's font and color without border or padding: as wide as its text up to the summary width, with its 24 px top margin and its bottom margin inside the line, and the marker on its last baseline. A heading wider than the space after the marker starts on the next line. A paragraph in the summary is a block of its own below the title, and all after it is below it too. In a closed panel, its 16 px bottom margin adds to the margin of the panel, and in an open panel the larger margin between it and the next block counts, as `paragraphs_in_a_summary_sit_where_github_draws_them` checks for 10 bodies of `tests/fixtures/github/summary-paragraphs.json`. An `open` panel draws its other children after the summary in normal flow. A closed panel paints nothing else: like Chromium, sosie lays its content out below the summary for the geometry and adds no height, no paint and no warning for it, and fetches and decodes none of its images. A panel in a heading has the font size, weight and color of the heading. The list indent, the quote padding, the quote border and the size of a heading inside it are in `em` of that size, truncated to 1/64 px and the border to 1 px. Inline code inside it has the look of code in a heading. `panels_in_headings_sit_where_github_draws_them` checks 12 such panels in `tests/fixtures/github/heading-panels.json`. | probe, captured | reference probe of a summary at 13 font sizes from 10 to 32 px: text start, marker area and centroid, closed and open; `tests/fixtures/github/details.json` from `tools/oracle/capture-details.sh`: 13 bodies on an issue comment, a pull request comment and a pull request description at 390 and 800 px in both themes, which `details_panels_draw_like_github` checks; the `f05-details` page capture |
| Video panels: `details.details-reset` is a box with a 1 px border in `borderColor-default`, radius 6 and a 16 px bottom margin. Its title has 8 by 16 px padding, the 16 px camera icon at `vertical-align: text-bottom`, the file name with a 4 px margin on both sides and an 8 by 4 px arrow. The video area below is 300 by 200 px, at most as wide as the box, which is Chromium's size before the first data arrive. It has Chromium's shade from `#333333` to black, the play symbol, `0:00` from a width of 240 px, the menu dots and an empty track. The moving loading circle and the gray mute and full screen buttons are missing. After loading, github.com shows the first frame, often at another height, so an open panel adds `missing-media` for `video`. A closed one adds no warning. The README endpoint of the REST API returns the panel without its `<video>` element, and sosie draws it like the panel with the element | captured | `tests/fixtures/github/video-panels.json` from github.com on 2026-12-24 and `video-readme.json` on 2026-12-30, without an answer to the request for the video, which `video_panels_sit_where_github_draws_them` and `a_video_panel_of_a_readme_sits_where_github_draws_it` check |
| Code blocks: a `pre` in a `div.highlight` is at least 52 px tall, because GitHub's page adds a copy button after it; any other `pre` has no minimum height, so an empty one is 32 px and one line at 14 px is 49.25 px. Each newline ends a line, including a blank one, without adding width. Both `line\n\n` and `\n\n` are 66.5 px tall at 14 px. Outside a `div.highlight`, GitHub adds a scrolling `snippet-clipboard-content` wrapper when `code` is the only element child of `pre`. A newline after `</code>` does not count as an element. The 16 px bottom margin stays inside that block, even at the end of a list item or quote. Before a heading, those 16 px add to the heading's 24 px top margin. A `pre` without a wrapper follows normal block margin rules | source, captured | github.com `repository-*.css`, `.markdown-body .highlight pre:has(+.zeroclipboard-container){min-height:52px}`; `tests/fixtures/github/code-blocks.json` from `tools/oracle/capture-code-blocks.sh`: 24 bodies in their posted form on an issue comment, a pull request comment and a pull request description at 390 and 800 px in both themes, which `code_blocks_draw_like_the_posted_comment_from_either_origin` checks with the posted body and the `POST /markdown` answer |
| Copy button: GitHub's page script adds a copy button to each `div.highlight` and `div.snippet-clipboard-content` and shows it logged out and without hover. `body_html` and the `POST /markdown` answer hold no button, so sosie draws one on each block that has a wrapper on the page, for either origin. The button is 34 × 35 px and sits 8 px from the top and right edges of the block, with a 1 px `button-default-borderColor-rest` border, a radius of 6 px, a `button-default-bgColor-rest` fill and the 16 px `copy` octicon in `fgColor-muted` at (9, 9). The fill is opaque and covers the code under it, which the render reports (Overflow). A block narrower than 42 px in a table cell cuts off the button's left side, and a clipped table cuts it at the table's right edge. A `pre` without a wrapper, a closed `details` panel, a permalink snippet, a diff row and a suggested change have no button | source, captured | github.com `core-fd2d5e6207800fa9.js` and the template `snippet-clipboard-copy-button` on 2026-12-23; the `buttons` of `tests/fixtures/github/code-blocks.json`, which `code_blocks_draw_like_the_posted_comment_from_either_origin` checks; the `clipboard-copy` boxes in the PNGs of the page captures, which `page_fixtures_within_the_gates` checks; `a_copy_button_stays_inside_its_block_and_table` checks the two cuts |
| Page of a repository file (`Surface::File`): the text has 16 px on 24 px lines, and each length that GitHub sets in `em` grows with it: headings, code at 13.6 px, a list indent of 32 px and 16 px of padding on both sides of a quote. Margins and the padding of table cells keep their px. The border of a quote or an alert is 4 px wide. An `img.emoji` is as wide and as tall as the text around it. A code block with a wrapper has square corners and keeps its 16 px bottom margin at the end of a quote, a list, an alert, a panel or a cell; only at the end of the body it has none. Its copy button has no frame: the code stops 44 px before the right edge of the block, `align` places its lines within the width of its widest line, and the 16 px `copy` octicon in `fgColor-muted` has 16 px to that edge and 14 px to the top. A line cut there counts as clipped (Overflow), and a cell is 44 px wider than its code. A task list has Chromium's native checkboxes | captured | `tests/fixtures/github/file-page.json` from `tools/oracle/capture-file-page.sh`: 199 bodies in the article of a file page on github.com at 390 and 800 px, 17 of them with a definition list. `a_repository_file_draws_like_its_page` checks each box within 1/128 px and each line of aligned code within 1/16 px; `code_in_a_file_stops_before_the_copy_icon` and `a_copy_icon_of_a_file_stops_at_the_edge_of_its_table` check the cuts |

## GitHub comment

`github::render_comment(fonts, comment, options)` draws a whole timeline comment: the border box, the header with avatar, author, relative time and badges, and the body through `render_markdown` at the box width minus 34 px.
`options.width` is the page width, from which the box width follows GitHub's layout: below 768 px the page width minus 32 on both pages; from 768 px the page width minus 312 on an issue page and minus 384 on a pull request page.
`tests/fixtures/github/box-widths.json` holds the widths of an issue comment, a pull request comment, a whole review and its review thread measured on github.com at 543, 544, 600, 700, 767 and 768 px, and `boxes_are_as_wide_as_github_draws_them_around_the_544_and_768_px_steps` compares them with `render_comment`, `render_review` and `render_thread` within 0.5 px.

- Issue page: a header on the subtle canvas with a 24 px circular avatar at x 9 and its 1 px ring, centered in the header's height, the author at x 41 in 14 px weight 500, then a footer: the time label in the `micro` format ("4h ago") with an underline in `fgColor-muted` and, for a comment an app posted (`performed_via_github_app`), " – with " and the app's name in `fgColor-accent` with an underline, all 12 px below a 768 px page, else 14 px.
  The badges are 12 px labels 8 px apart, right-aligned at W minus 37.
  The footer follows the author 3.6 px apart on the author's row when both fit the author column, else it takes the next row and wraps in the column's width.
  The time label stays on one line, as GitHub's `relative-time` sets `white-space: nowrap`, and runs past a narrower column.
  The author column is half the width right of the avatar below a 544 px page and the width left of the badges and the menu below 768 px.
  From 768 px it is as wide as the author and the footer, and when the row overflows, the avatar and the column shrink in proportion to their widths, as GitHub's flex items do.
  From 544 px the badges, the edit button and the menu keep their widths, as GitHub's actions container keeps `min-width: auto`; when they need more than the header leaves, below 768 px the column shrinks to 0 first and then the avatar, from 768 px both shrink in proportion, and the badges and the menu run past the header's right edge on GitHub.
  sosie's image ends at the comment box, so it crops them there.
  The login is never narrower than its widest character, as the author link keeps its min-content width under `overflow-wrap: anywhere`, and the column clips what runs past it, as `overflow: hidden` does.
  A one-row header is 37 px high and the body starts at (17, 54); each further row grows the header and moves the body down.
- Pull request page: the header row wraps; it holds the author in weight 600, "commented" and the underlined time label in the relative format ("4 hours ago").
  Badges hide below a 544 px page.
  No avatar is drawn at 390 to 1,011 px; from 1,012 px the page shows the avatar in a column outside the box, which sosie leaves out with the warning `avatar-column-unsupported`.
- The time label follows `relative-time-element` 5.4.0 and 5.5.0, which github.com ships since December 2026: from 21 hours on, an age counts the UTC dates between the two times, at least 1.
  At noon, 21 to 36 hours read as yesterday and 37 hours as 2 days; at midnight, 25 hours read as 2 days.
  `time_labels_count_calendar_days_like_github` compares 320 pairs of labels at five clock times; a future time less than a month ahead reads as 1 minute ago in the micro format, 30 days or more read as a date.
- Badges come from the author association: `Owner`, `Member`, `Collaborator` or `Contributor`, `Bot` for an app, and `Author` for the issue author.
- Mail marker: a comment sent by mail has "via email" after the time label, in the style of the header text and without underline.
  GitHub's `body_html` holds a `div` with a class that starts with `email-` for such a comment and escapes one that a user types, so a render needs no extra call.
  In 1,026 comments of five repositories, the 8 with such a `div` are the 8 with `createdViaEmail` in the GraphQL API.
  On an issue page the words follow the time label after a space, in its line.
  On a pull request page they are one flex item, and the 16 px `mail` octicon in `fgColor-muted` is the next one, each 4 px after the item before it.
  `tests/fixtures/github/mail-headers.json` holds 24 headers read from github.com at 390, 800 and 1,280 px, which `via_email_follows_the_time_of_a_mail_where_github_draws_it` checks.
- Edited marker: `Comment::edited` draws GitHub's edit history button after the time label on a pull request page: a bullet, " edited " and the 16 px `triangle-down` octicon at `vertical-align: middle`, 14 px on 21 px lines in `fgColor-muted` (`#59636e` light, `#9198a1` dark), without underline.
  It is one flex item 4 px after the time label, and it starts the next row at the header's left edge when it does not fit.
  With Noto Sans it is 70.234 px wide.
  An issue page draws "Last edited by" and the editor's login instead, as the next item describes.
  `tests/fixtures/github/edited.json` holds the marker's rects, colors and caret read from github.com at 390 and 800 px in light and dark on 2026-12-11, also with a long login and with labels.
- Last edited marker: on an issue page, `Comment::editor` draws GitHub's edit history button left of the badges: "Last edited by " in 12 px weight 500 and the editor's login in weight 600 on a 19.5 px line in `fgColor-muted`, then 4 px apart the 16 px `triangle-down` octicon, in a 28 px button with 9 px before the text and 5 px after the caret.
  The button belongs to the right block, so it narrows the author column below 768 px, and from 768 px the avatar and the column shrink by its width.
  Below 544 px the author column keeps half the width, the button runs left, and GitHub's `EditsContainer` clips its text and the caret's triangle to the space from 8 px after the author column to the badges; sosie draws no button when that space is empty.
  An edited comment without an editor draws no marker and adds `header-special-unsupported` with the element `edit-history`.
  `tests/fixtures/github/last-edited.json` holds 72 headers measured logged out on github.com in the reference Chromium, with equal layout in light and dark: a 4- and a 34-character author with a 7- and a 34-character editor, each with no badge, `Member`, and `Member` and `Author`, at 330, 390, 544, 568, 600 and 800 px.
  `an_issue_comment_draws_last_edited_by_where_github_draws_it` compares the button, the header, the avatar, the author, the menu and the badges within 0.5 px, the visible part of the caret within 1 px and the text color.
  `a_narrow_issue_header_paints_nothing_of_the_marker_left_of_its_container` rasterizes each header below 544 px with and without the marker and compares the pixels left of the `EditsContainer`.
  `an_author_column_clips_the_login_past_its_width` rasterizes each header from 544 px whose login is wider than its column and finds no ink of it past the column.
- Bot authors: on a pull request page, in a review summary and in a review thread, a bot's login drops its `[bot]` suffix and the `Bot` label follows it inline after a space, 1 px below the top of the 21 px line; the other badges stay on the right.
  The login wraps anywhere, as the class `css-overflow-wrap-anywhere` sets, in the width left of the badges and the menu, and the time label then takes the next row.
  A review thread draws a bot's avatar as a square with a 6 px radius, as GitHub's `avatar` class without `circle` does.
  An issue page drops the suffix too and draws the `Bot` label 4 px after the login, centered on the login's lines; the login then wraps anywhere in the author column, and the avatar stays a circle.
  `tests/fixtures/github/author-header.json` holds 116 headers measured logged out on github.com in the reference Chromium at 390 and 800 px, and issue comments also at 600 px, equal in light and dark: thread comments, pull request comments and issue comments of a bot and of a 34-character login with each set of `Contributor`, `Member`, `Owner` and `Author`, and the review summary line of both.
  The bot's issue comments carry " – with GitHub Actions".
  `author_headers_sit_where_github_draws_them` compares the login lines, the `Bot` label, the time label, the app name, the badges and the avatar within 0.5 px, and `header_labels_never_cover_the_author_or_the_time_at_any_width` renders these headers at every third width from 200 to 1,000 px, an issue comment from 544 px, and allows a 1 px touch, as between a login line and the time below it on GitHub.
  Below 544 px GitHub's issue page lets wide badges run left over the author column, and sosie draws them the same way.
  `an_issue_time_label_is_12_px_below_a_768_px_page_and_14_px_from_it` checks the time label's font size from 390 to 800 px.
- A comment on an issue page without avatar bytes draws a placeholder in the avatar's shape and adds `avatar-missing`.
  The avatar decodes under the image limits, scales bilinearly and is clipped as GitHub's `border-radius: 50%` clips it: a circle at 24 px, and an ellipse with half the width and half the height as radii when the header shrinks the avatar.
  Its 1 px ring is the `box-shadow` spread of those radii: a radius r of at least 1 px grows to r + 1, a smaller one to r + 1 + (r - 1)³, as CSS spreads a shadow, so a 0 px wide avatar keeps a square-cornered ring 2 px wide.
  `tests/fixtures/github/avatar-ellipse.json` holds 36 avatars with a solid red image, measured logged out on github.com in the reference Chromium at 544, 563, 564, 565, 568, 768 and 800 px: 35 shrunk to between 0 and 23.98 px, and one 24 px circle.
  Each case has the red coverage of each device row and the ink the ring adds.
  `a_shrunken_issue_avatar_clips_to_an_ellipse_like_github` compares each row within 1 device px, and `an_issue_avatar_ring_spreads_its_radii_like_a_css_box_shadow` compares the ring's ink within 3 % for 35 of them.
  The ring of the 1.19 px avatar has 8 % less ink than on GitHub.
  At 563 px a 0.92 px avatar's ring differs from r + 1 by only 0.02 of ink, so `a_ring_around_an_avatar_narrower_than_its_spread_takes_the_css_shadow_radius` checks its corner instead: 1.3042 px across and 13 px down, as the CSS rule gives for r = 0.4609 px.
  The shadow is under the image, and its coverage is multiplied by the inverse of the avatar's, as Blink clips a shadow out of its box.
  The avatar of a review in light has an opaque background on GitHub, so its shadow is a full circle.
- Reactions: `Comment::reactions` holds the count of each of GitHub's eight reactions.
  A pull request page draws them as a row 16 px below the body, at the body's left edge, and the box grows by the 26 px row and 16 px below it.
  Each reaction with a count above 0 draws a 26 px pill in the order 👍 👎 😄 🎉 😕 ❤️ 🚀 👀, 4 px apart, with a 1 px `borderColor-default` border, the 12 px emoji image at (7, 6) and the full count, such as 1237, in 12 px `fgColor-muted` text at x 27; the pill is 36 px plus the count's width.
  The images are GitHub's own fallback PNGs for these emoji, kept as near-lossless WebP in `assets/github/reactions`.
  When the pills would take more than 40 px of height in the row's width, the box width minus 18, sosie follows the script on GitHub's page: it keeps the pills that fit, in order, into 70 % of that width minus the 80 px of an "All reactions" link in 14 px `fgColor-accent` weight 500, and draws the link 4 px after the last pill kept.
  An issue page draws a Primer bar 12 px below the body instead: 28 px pills filled #eff2f5 in light and #212830 in dark, with the emoji as 12 px text, a 4 px gap in both directions and wrapping, and the box grows by the bar's height.
  Neither page draws the add-reaction button, which GitHub shows only to signed-in viewers.
  `tests/fixtures/github/reactions.json` holds 34 rows of comments, review bodies, threads and issue comments measured on github.com at 390 and 800 px, and `reaction_rows_sit_where_github_draws_them` compares each pill and link within 0.5 px.
- Linked comment: `options.linked` draws the comment as GitHub draws the target of a link.
  The box gets a 1 px ring outside its border, `box-shadow: 0 0 0 1px` in `fgColor-accent` (`#0969da` light, `#4493f8` dark) with radius 7, and the surface grows by 1 px on each side to hold it.
  On a pull request page the border also takes `borderColor-accent-emphasis` (`#0969da` light, `#1f6feb` dark), as the rule `:target .timeline-comment` sets; an issue page keeps the default border.
  `tests/fixtures/github/outline.json` holds the ring and border colors and edge pixels read from github.com at 390 and 800 px in light and dark on 2026-12-10.
- `Origin::MarkdownEndpoint` marks HTML from `POST /markdown`.
  sosie draws the same spacing as in the posted comment.
  GitHub adds the copy-content attribute to `div.highlight`.
  Outside highlights, the raw `pre` blocks in [the Dioxus table](https://github.com/DioxusLabs/dioxus/pull/6171) stay bare.
  In [github/markup issue 1017](https://github.com/github/markup/issues/1017), the first table has a `pre` with both `code` and `p` children and no wrapper.
  In the second table, `code` is the only element child of `pre`, so the clipboard wrapper keeps the 16 px margin.

## GitHub review

`github::render_thread(fonts, author, created_at, now, thread, options)` draws one review thread as the Conversation tab of a pull request page shows it.
`github::render_review(fonts, review, options)` draws a whole review: the summary line, the optional body, and each thread.
Both take the pull request page's box width (GitHub comment).

- Thread box: 40 px inside the review's timeline item, 16 px between threads, a 6 px radius.
  The header holds the `chevron-right` octicon, turned by 90° in an open thread, and the path at x 45 on the subtle canvas.
  The path is 12 px mono on 18 px lines with `white-space: normal` and `word-break: break-all`, as GitHub's `wb-break-all` link: it fills a box 15 px narrower than the header's inner width right of x 45, 8 px less than the text column for the link's right margin, and takes as many lines as it needs.
  The chevron stays at the top of the header.
  A range adds the label row "Comment on lines +16 to +18", 35 px tall.
- Thread state: a thread may carry the label "Outdated" (`fgColor-attention` text, `borderColor-attention-emphasis` border) or "Resolved" (muted text, default border), a 20 px pill 8 px right of the path, or on its own line below the path when the two do not fit in one line or the path takes more than one, as GitHub's wrapping flex row places it.
  A collapsed thread draws its header alone, with the chevron pointing right, as GitHub loads a resolved thread on the pull request page.
- Replies: each reply of a thread follows the first comment in the same box with its own avatar, author, time label, badges and body.
  The first comment has 16 px above its header and 8 px below its body, a reply 8 px above and the last one 16 px below.
  A 3 px line in the header color runs 31 px below the top of each comment but the last, 23 px right of the box edge, under the avatars.
  These numbers come from read-only captures of github.com at 390 and 800 px in light and dark (`vercel/next.js` pull request 103084, `cli/cli` pull request 15223, `renovatebot/osv-offline` pull request 2084, 2026-12-10).
- Edited marker: the first comment and each reply of a thread draw the marker of GitHub comment when GitHub reports an edit, as a flex item after the time label.
  The review body box draws it after "left a comment".
- Review body header: a wrapping flex row with a 4 px gap, as GitHub's `d-flex flex-wrap gap-1`, holds the 24 px avatar with its 8 px margin below a 768 px page, the author, "left a comment" and the edited marker, each centered in its row.
  Its badges have muted text, unlike those of the comments in a thread.
  An item that does not fit starts the next row.
  An author wider than the row takes a row alone and wraps anywhere, and "left a comment" wider than the row takes a row alone and wraps between words.
  The badges and the menu stay in the first row, the badges 9 px below the header's top, as GitHub's `flex-items-start` header places them.
  `tests/fixtures/github/review-header/flex-wrap.json` holds these items and the badges for 44 headers read on github.com at 200, 390 and 800 px: five logins, with and without labels and marker.
- Reactions: the review body box draws its row as a pull request comment does, 16 px below the body.
  The first comment and each reply of a thread draw it 8 px below their body at the body's left edge, with the body's width for wrapping, and the comment grows by the row.
  A collapsed thread draws no reactions.
- Diff rows: two 50 px number columns, then the marker at x 8, 1 px below the code line as GitHub's `top: 1px`, and the code at 12 px mono with a 4-space tab, 22 px from the column edge.
  A row is 20 px tall, a hunk header 28 px.
  The numbers and the dots of a hunk header are 10 px from the right edge of their column.
  Each span of a row's HTML is an inline item of its own, also next to a span with the same class, as on GitHub's page.
  Line numbers on addition and deletion rows use the default foreground, on context rows the muted one.
  GitHub gives a file the `soft-wrap` table when a Linguist language with `wrap: true` claims its path, by path alone: a language that lists the exact file name decides, else the longest extension, case-insensitive, that any language lists, and that extension wraps when any of its languages wraps.
  `CMakeLists.txt` stays on one line, because the CMake language claims it, while `LICENSE`, `.mdx`, `.rst`, `.adoc`, `.tex`, `.org` and `.1` wrap, and so does an Apex `.cls` file, because TeX also claims `.cls`.
  `tests/fixtures/github/soft-wrap.json` holds 74 threads on 45 file kinds of public pull requests, read logged out by `tools/canary/record-soft-wrap.mjs`, and a test renders each path and compares the wrap.
  `tools/extract-soft-wrap.mjs` writes the 40 file names and 95 extensions that decide from `linguist-languages` 9.5.0 to `crates/sosie-core/src/github/soft_wrap.rs`; Linguist's `main` gives the same tables.
  Rows of such a file wrap with `white-space: pre-wrap` from the rule `.soft-wrap .blob-code-inner` and `overflow-wrap: anywhere` from the rule `.blob-code-inner`, both in the captured `global-0205e15f8e92a107.css` (SHA-256 `c7c140cc6157f4ec7d9c5146d5e9e9736abb3dcd8b8ac15eaef2ee7bf07cabe1` in all four capture variants), with 4-space tabs, and continuation lines carry no number.
  Every other row has `white-space: pre`, stays on one line and is clipped at the inner edge of the thread's border, as the captures show: in `r2-long-range` and `r4-short` at 390 px, Chromium draws text into the last CSS pixel inside the 1 px border.
  Each clipped row counts in `clippedLines`.
  GitHub's page draws no "No newline at end of file" row, so sosie draws none.
- Word marks: a marked word keeps the base foreground on a fill with a radius of 0.2 em, 2.4 px at 12 px.
  Marks that touch within 1/64 px merge into one box, as GitHub rounds only the ends of a run of `x` spans.
  The box is square where a line break or the edge of a clipped row cuts the run.
  It covers the spaces that hang at a line break, up to the edge of the row.
  `marks::word_marks` derives the marks of a changed row pair: it trims the common prefix and suffix on single-character tokens, then diffs the middle with runs of `-+*/=<>!&|%^~` as one token, by patience diff without spaces as anchors and without a longest-common-subsequence fallback.
  On the canary it reproduces 18 of 18 diff rows and 32 of 34 suggestion pairs; the two others are the fallback fixtures.
  `sosie-resolve` adds `suggestion-word-marks-approximate` when the marks of a suggested pair cover more than 40 % and less than all of its deleted row: the two misses mark 46 and 68 %, the parity pairs at most 37.5 %.
- Suggested change: a box with the header "Suggested change", the deleted rows, then the added rows, 18 px per line at 12 px mono with an 8-space tab.
  The cells of the last row have square bottom corners over the box's round border, as on GitHub.
  The first row and every second row after it have the page background below their cells, so the border shows through a translucent cell only in the other rows.
  Each suggested line takes the syntax classes of its own highlighted block, as on GitHub's page.
  A suggestion on a whole file pairs its empty deleted row with the first added row only.
  GitHub's suggestion row of a single deleted comment line has no classes while `POST /markdown` gives `pl-c`, so `sosie-resolve` adds `suggestion-highlight-approximate` to a suggestion without added lines whose deleted line is wholly a comment.
- Summary line: a round 32 px badge with a 2 px border in the page color and the event's octicon (`eye` for `COMMENT`, `check` for `APPROVE`, `file-diff` for `REQUEST_CHANGES`), the author, the action ("reviewed", "commented" when the reviewer wrote the pull request, "approved these changes", "requested changes"), the time label and the "View reviewed changes" button.
  The button's 12 px text has GitHub's button color, `#25292e` in the light theme, and a 19.5 px line, centered in 28 px.
  The canary holds `COMMENT` reviews alone, so `APPROVE` and `REQUEST_CHANGES` follow read-only captures of other public pull requests and add `review-summary-derived`.
- Linked thread: `options.linked` in `render_thread` draws the 1 px `fgColor-accent` ring with radius 7 around the first comment, as GitHub's rule `.review-comment:target` does.
  The comment spans the thread's inner width, from 16 px above its header to the top of the first reply, 8 px below its body or reaction row, or to the thread's inner bottom without replies, and the ring covers the thread border on both sides.
  The thread keeps its size.
- Linked review: `options.linked` in `render_review` draws the body box with a `borderColor-accent-emphasis` border and caret and the `fgColor-accent` ring outside it, and the surface grows by 1 px on the left and right.
  The ring encloses the body's reaction row.
  A review without a body draws no ring, as GitHub outlines nothing for it.
- Body triangle: on a page of 768 px or more, a triangle stands over the body box at x 17, 16 px wide and 8 px high, with its base 1 px below the top edge of the box.
  A second one in the header color lies 2 px lower.
- Limits: each HTML field, the body and each diff or suggested row, holds at most 1 MiB (`html-too-large`) and nests at most 128 elements (`nesting-too-deep`).
  Before layout the diff rows are charged their minimum height, 20 px a row and 28 px a hunk header, against the output limits.
- A review of more than `VERIFIED_THREADS` (10) threads draws every thread and adds `review-size-unverified`: the canary measured GitHub's page up to 10 threads per review.

## Resolve

`sosie-resolve` turns a spec (`repo`, optional `issue`, `body`, optional `preview` with `login`, `author_association`, `created_at`, `now`) into resolved JSON through an injected `Fetch`, `Cache` and `Clock`.
Without `issue` it checks that the context repository exists and renders the body.
With `issue` it reads the issue for the page kind and its author, reads the user (`preview.login`, a bot login such as `dependabot[bot]` included, else the token's user; without both it fails with `login-required`), takes the avatar at 48 px for an issue page, and renders the body with `POST /markdown` in `gfm` mode with the repository as context.
All of these requests except the avatar go out at the same time through `Fetch::fetch_all`, together with one GraphQL request for the titles of the references in its list items; the avatar follows because the user's answer names its URL.
Before them, `Fetch::open_avatars` opens the connection to `avatars.githubusercontent.com`, also for a pull request, whose page has no avatar.
The answers are read in the order of this paragraph, so the first failure in that order is the error, also when a later request failed sooner.
The association badge follows `preview.author_association` alone; without it no association badge is drawn and the report warns `author-association-unknown`.
A body whose answer holds a `<pre lang="…">` lost its highlighting and is rendered once more; a second loss adds `highlight-unavailable`.
GitHub never colours `log`, `math`, `mermaid`, `none`, `output`, `plain`, `plaintext`, `release-note`, `release-notes`, `suggestion`, `terminal` and `text`, so these names keep the first answer.
A `div.highlight` without `pl-` spans is code that has no colours on GitHub, and it keeps the first answer too.
Every answer must fit the render limits: HTML up to 1 MiB, except the highlight answer of a review below, the avatar up to 5 MiB, the resolved JSON up to 32 MiB (`resolved-too-large`).
An answer outside 200 to 299 fails with the name that a link gives it below.
The result records calls, milliseconds, context, origin and warnings.
A spec has no reactions.

A spec with `pr` resolves a review (`event` and `comments`) or, with `path`, `line`, `subject_type` or `in_reply_to`, one review comment.
A review without `event` or with an empty one fails with `pending-review-unsupported`, and a spec with `in_reply_to` with `reply-unsupported`.
`sosie-resolve` reads the pull request and fails with `stale-commit` when `commit_id` is not its head.
It reads the changed files with their patches and places each comment in the diff: `path-outside-pull`, `file-without-patch`, `line-outside-diff`, `range-across-hunks` and `range-reversed` name the comments GitHub would refuse.
A one-line comment shows its line and up to 3 rows above it in its hunk, with the hunk header when fewer rows exist; a range shows its rows.
For syntax classes it reads each commented file side through the contents API, the head for RIGHT and the merge base for LEFT, and sends each side and each suggested line as its own fenced block to `POST /markdown`, followed by a Rust sentinel block, at most 50 blocks and 256 KiB per call.
Each block of the answer holds at most 1 MiB of HTML, and a larger one fails with `html-too-large` and the path of its file.
The whole answer holds at most 8 MiB: on 13 file types and 6 dense samples the HTML was at most 28.7 times the size of the code, which is 7.2 MiB for 256 KiB.
sosie parses one block at a time.
An answer with another number of blocks than the call falls under the 1 MiB limit as a whole.
An answer whose sentinel has no `pl-` span is asked once more.
A review spec sends its requests in rounds through `Fetch::fetch_all`: the pull request; the changed files; the compare call; the file sides; the highlight calls, the comment bodies and the user; the avatar and the review body.
The answers are read one by one in that order, so the first failure in it is the error, and no round follows a failed one.
A page of changed files after the first and a repeated highlight or body call go out alone.
A link sends every request alone.
A file side whose lines differ from the answer, a side above the limit and a second lost answer stay plain and add `highlight-unavailable`.
The Copilot reviewer (`Copilot`, a Bot user) has a header of its own on GitHub's page; its review draws the ordinary header without labels and adds `header-special-unsupported`.
A review comment link or a review link whose comment has `is_copilot_code_review: true` in GitHub's REST answer adds `copilot-suggestion-unsupported` with the comment's path.
GitHub's page draws a title above such a comment, a notice that Copilot uses AI and, when Copilot wrote a fix, a suggested changeset with its commit state; neither the REST nor the GraphQL API returns these parts, and sosie draws the body alone.
Every resolved review carries `write-unverified`, because sosie checks the comments without posting them, and a single review comment carries `review-comment-own-review`, because GitHub wraps it in a review of its own.

`resolve_url` resolves a GitHub link through the same injected `Fetch`, `Cache` and `Clock`.
`Target::parse` accepts `github.com` links with or without the scheme and `www.`, ignores the query, decodes percent-encoded path parts and the fragment, and reads four shapes: `/<owner>/<repo>/issues/<n>` or `/pull/<n>` without a fragment (the description), the same with `#issuecomment-<id>` (a comment), `/pull/<n>#discussion_r<id>` or `/pull/<n>/files#r<id>` (a review comment), and `/pull/<n>#pullrequestreview-<id>` (a review).
Every other URL fails with `url-unsupported` before any request, except a file link (below).
A comment link reads the comment and then the link's issue, both with `application/vnd.github.html+json`, and the avatar for an issue page.
The comment's `issue_url` must name the link's number, and the issue's `url` must name the same repository, otherwise `link-mismatch`.
The body is the comment's `body_html` with the origin `posted`; an answer without `body_html` fails with `github-answer`; author, `author_association`, bot type and `created_at` come from the comment, and the name of `performed_via_github_app` becomes the optional key `app`, left out when the comment has none, the page kind and the author badge from the issue.
A deleted author resolves as `ghost` without avatar, and a deleted issue author leaves the comment without the author badge.
A comment, review comment or review link sets `linked` in the resolved JSON, and `sosie render` then draws GitHub's outline of the link target; a description link and a spec leave it out.
The comment's `reactions` rollup gives its reaction counts.
GitHub draws the edited marker when GraphQL reports a `lastEditedAt`; on 353 issue comments of 100 pull requests the REST answer showed the same edits as an `updated_at` later than `created_at`, except on minimized comments, whose `updated_at` moves without an edit.
A comment link therefore sets `edited` when `updated_at` differs from `created_at` and `minimized` is null.
An edited comment on an issue page then asks GraphQL once for the comment's `editor` by its `node_id`, when one call still fits the cap, and the resolved JSON holds its login as `editor`; without an answer, as without a token, the field stays out.
A timeout of that call leaves the field out too and keeps the comment; every other GraphQL call keeps its handling below.
On 40 pull request pages read logged out, GitHub drew the marker on exactly the 82 of 287 descriptions, comments, reviews and review comments with a `lastEditedAt`.
The resolved JSON of a comment, a review, a thread and a reply holds `"edited": true` for an edited comment and leaves the field out otherwise, so resolved JSON from an older version draws no marker.
A description link reads the issue alone and resolves to a `markdown` body.
Its `page` is `issue` or `pull`; with `file` sosie draws the body as on the page of a repository file, and without a `page` as on an issue page.
An owner or repository name that differs from the link in more than case resolves under GitHub's name and adds `repository-renamed`.
A review comment link reads the comment with `application/vnd.github+json`.
Its `pull_request_url` must name the link's number, otherwise `link-mismatch`; it fails with `reply-unsupported` when it answers another comment.
With fewer than 4 calls left in `X-RateLimit-Remaining`, or 5 when the link names another repository, it fails with `rate-limited`.
When the `pull_request_url` names another repository than the link, `resolve_url` reads the link's repository, and its `full_name` must name the comment's repository, otherwise `link-mismatch`.
The answer becomes a review comment spec in the comment's repository: a `file` comment keeps its path and body and drops the `line`, `side`, `start_line` and `start_side` GitHub reports for it; a `line` comment keeps them.
The author comes from `user.login`, `ghost` when it is null, with `author_association` and `created_at`.
An answer that fails both the spec checks and the outdated comment checks below fails with `github-answer`.
The link then reads the pull request, then the pull request's review comments, 100 a page, for the replies (`in_reply_to_id` equal to the comment's id), and asks for the thread's state.
A comment with a `position` whose `commit_id` and `original_commit_id` both equal the pull request's head draws on the current diff as a spec does, without `write-unverified` and `review-comment-own-review`; the placement refusals become `review-outdated`.
Any other comment resolves from its original commit, as GitHub's Conversation tab draws it: a comment on the head written on an older commit shows the rows of its `diff_hunk` in the original line numbers, also when its `line` equals its `original_line`.
The link draws the thread open, also when it is resolved, because GitHub opens the thread a link points to.
The author, avatar, `author_association` and `created_at` come from the comment, so the link reads no `/users/` answer.
A review link reads the review with `application/vnd.github+json`.
Its `pull_request_url` follows the review comment rule for the link's number and repository.
`COMMENTED`, `APPROVED` and `CHANGES_REQUESTED` become the events `COMMENT`, `APPROVE` and `REQUEST_CHANGES`; `DISMISSED` and `PENDING` fail with `url-unsupported`.
With fewer than 3 calls left in `X-RateLimit-Remaining`, or 4 when the link names another repository, it fails with `rate-limited`.
It then reads the pull request's review comments, 100 a page, and keeps those whose `pull_request_review_id` is the review's, in id order; GitHub's list of one review's comments lacks `line`, `side`, `start_line` and `subject_type`.
A comment that answers another fails the review with `reply-unsupported` and names the comment's id.
When the review sits on the pull request's head and each of its comments has a `position` and an `original_commit_id` equal to the head, each comment becomes a thread on the current diff through the review comment rule, a `file` comment without a line.
Otherwise every comment of the review is outdated and becomes a thread from its original commit.
Each thread takes the replies the comment list holds for it and its state, as below.
The review's body is Markdown, sent to `POST /markdown` like the comment bodies, and the author, avatar, `author_association` and `submitted_at` come from the review, so the link reads no `/users/` answer; a deleted author resolves as `ghost` without avatar.
The `reactions` rollup of each review comment and reply gives the reactions of its thread comment.
GitHub's REST answer for a review lacks reactions, so after the threads a review with a nonblank body asks GraphQL once for the review's `lastEditedAt` and `reactionGroups` by its `node_id`, when one call still fits the cap.
When no answer comes, as for the thread state below, the body draws no row and no edited marker, and the render warns `reactions-unknown` with the element `review`.
A review with a nonblank body and no comments of its own on another commit than the pull request's head reads no changed files and resolves with no threads, as GitHub shows its summary on the pull request page.
A review without comments and with a blank body on another commit fails with `review-outdated` naming the review, and a placement refusal fails with `review-outdated` naming the comment's id and the refusal's code.
A link makes at most 5 calls through `Fetch` for a comment, 3 for a description, 20 for a review comment and 30 for a review, the avatar counted and redirects inside a call not counted; the call past the cap fails with `request-budget-exceeded` before it is sent, except the second query for titles below.
GitHub counts GraphQL calls against a limit of their own, so the site reserves 3 calls of the REST limit for a comment link, 2 for a description link and the cap for every other link.
A review comment link needs 20 because it reads the comment list and the thread state and draws every reply with its body and avatar: the heaviest canary comment on the head takes 10 calls without replies.
Before each page of changed files, a review comment link keeps the calls it still needs: one `POST /markdown` for the comment and each reply, the avatar of each reply author and the author's avatar.
A page that would cut into them fails with `request-budget-exceeded` before it is sent.
Before each page of review comments, a review link keeps the pull request, the first page of changed files, one `POST /markdown` per comment kept so far and for a non-empty body, and the avatar unless the author is deleted; before the pull request it checks the same sum for all comments.
A review link that fails either check sends nothing more and returns no review.
When the compare call, the file sides and one highlight call no longer fit beside those calls, the link reads no file side and adds `highlight-unavailable` for each side, and for `pre` when a suggestion has lines to highlight.
A second highlight or body call that does not fit is not sent; the first answer stays and adds `highlight-unavailable`.
A spec has no cap, so these limits never apply to it.
The URL of each call of a link starts with `https://api.github.com/` or `https://avatars.githubusercontent.com/`; any other URL fails with `fetch-refused` before it is sent.
A request that the transport refuses with `fetch-refused`, as the browser driver refuses every `POST` outside `/markdown` and `/graphql` and a `POST /graphql` without a token, counts as no call.
The native transport follows a redirect inside a call to another public HTTPS host, without the token.
Only a request with a body, such as the text of a draft, stays on `api.github.com`: where a 307 or 308 leads it to another host, the call ends with `fetch-refused`.
Answers outside 200 to 299 take the first matching row: 403 or 429 with `Retry-After` fails with `rate-limited-secondary` and that wait; a 403 or 429 whose message names the secondary rate limit with `rate-limited-secondary`, until `X-RateLimit-Reset` when `X-RateLimit-Remaining` is 0 and the reset is valid, else 60 s; with `X-RateLimit-Remaining: 0` with `rate-limited` until `X-RateLimit-Reset`, 3,600 s without a valid reset; any other 429 with `rate-limited-secondary` and 60 s; another 403 with `forbidden`; a 404 with `not-found-or-private`.
Other statuses keep `github-status`.
A comment answer with `X-RateLimit-Remaining: 0` fails with `rate-limited` before the issue request.
A spec gives these answers the same names and has no request cap.

For the state of each thread of a review or review comment link, `sosie-resolve` asks GitHub's GraphQL API for the pull request's `reviewThreads`, 100 a page, with `isResolved`, `isCollapsed` and the `databaseId` and `lastEditedAt` of up to 100 comments, keyed by the first comment's `databaseId`; GraphQL answers only a request with a token and refuses one without it with 403 and `x-ratelimit-limit: 0`.
When no answer comes, because the request had no token, failed with any status, ended with `fetch-refused` or `fetch-failed`, as in the browser, whose driver sends `POST /graphql` only with a signed-in visitor's token, or would not fit the link's cap, each thread draws open and the render warns `thread-state-unknown` with the thread's path.
A thread's first comment and each reply take `edited` when the answer holds a `lastEditedAt` for them; without an answer they draw no edited marker.
A collapsed thread draws its header alone and makes no further call.
A thread takes the label "Resolved" when GitHub reports it resolved, else "Outdated" when it is outdated and its `line` is null, else none; GitHub shows no label for an outdated comment whose `line` still sits in the current diff, nor for an open thread on the head.
Each reply becomes a reply of its thread with its own author, avatar, `author_association`, `created_at` and body, sent to `POST /markdown`.
`tests/fixtures/github/head-threads.json` holds the label, the collapsed state and the shown comments of three threads on the head, measured on github.com logged out at 390 and 800 px in light and dark: a resolved thread, collapsed in its review and open under its link, a moved thread open under its link, and an open thread with a reply in its review.
A test resolves the recorded links and compares each thread.
`tests/fixtures/github/head-hunks.json` holds the diff rows and suggested change numbers of five such threads on the head, measured the same way: two moved down, one moved up, two on an unchanged line whose rows above changed.
A test resolves the recorded links and compares the rows.

An outdated thread comes from the comment's `original_commit_id`, `original_line`, `original_start_line`, `side`, `start_side` and `diff_hunk`.
For an open line comment it reads `compare/<base>...<original commit>` once per original commit, and takes the hunk of the comment's file whose header and rows start with the `diff_hunk`, so word marks see the whole change block.
When the compare answer lacks that hunk, the rows come from the `diff_hunk` alone, and when its last row cuts a change block the render warns `outdated-hunk-partial`.
A 404 of the compare call leaves the thread on its `diff_hunk`.
The comment is then placed on its original line as above and draws up to 3 rows above it in the original line numbers.
Syntax classes come from the file at the original commit for RIGHT and at the compare answer's merge base for LEFT, as for current threads.
A suggested change numbers its rows from the comment's current `start_line` or `line`, and draws no numbers when the comment left the diff.

The page of a posted body holds the state and the title of each reference in a list item, and neither `body_html` nor `POST /markdown` does.
For a draft body, `sosie-resolve` first reads the references from the source text and asks for their titles in the first batch: `#1`, `GH-1`, `owner/name#1` and github.com links to an issue, pull request or discussion in the text of a list item, outside code and named links.
After the last body, it collects each `a.issue-link` inside an `li` of every body except the summary body of a review, which github.com leaves plain, and skips those in a closed `details` panel.
It asks GraphQL once more, only for the targets it has not asked for yet, such as a discussion written as `#1`.
A link and a review have no first batch with titles, so this is their only request for them.
Each request has up to 100 different targets: the `titleHTML`, `state`, `stateReason` and `status` of an issue, the `titleHTML`, `state` and `isDraft` of a pull request, and the `title` of a discussion, each with the name and the `visibility` of the repository that holds it now.
It then writes github.com's markup into the body: the state icon, the title and the number.
The number loses its repository when the target is in the body's repository, loses its owner when only the owner is the same, and keeps a suffix such as ` (comment)`.
An open issue takes its icon from its status as github.com's page does.
The `status` field is in preview: when GitHub refuses the query because of it, `sosie-resolve` sends the query once more without `status`, one call past a link's cap if need be, and draws the icon from `state` and `stateReason`.
A discussion of an organization has a link without a repository, `https://github.com/orgs/<owner>/discussions/<n>`; its repository comes from the text of the link, such as `community/community#65496`, or from the body's repository when the text is the number alone.
An issue closed as not planned or as a duplicate draws `skip`.
A reference stays as it is and adds `reference-title-unknown` with its text when GraphQL answers nothing for it, as for a private, deleted or missing target, when the request had no token, failed or timed out, when it would not fit the link's cap, or past the 100 targets.
A body without such a reference sends no request.
A title enters the body only when the item is in a public repository or in the body's own, because the user's token can read titles that readers of the posted body cannot; a reference to an item in any other repository, also one that moved there, keeps its number and adds the warning.
`tests/fixtures/github/reference-titles.json` holds recorded links, GraphQL answers and the markup of their pages, and a test compares each reference.

`sosie resolve` then fetches the images of every body, in body order, through the same `Fetch`: each `img` source and each `picture` source once, keyed by its URL without the query, except the sources in a closed `details` panel outside its `summary`.
The key of a workflow badge on `github.com` and of an avatar keeps the query, because `?branch=dev` or `?s=40` names another image.
It sends at most 256 image requests per resolve in waves of 8, which `sosie-resolve-net` runs on 8 threads at once.
24 MiB, the bytes that fit the 32 MiB file in base64, is the threshold for starting a wave: no wave starts once the successful image answers of up to 10 MiB reach 24 MiB, counted before they enter the JSON.
The check runs before a wave, so the last wave can add up to 8 answers of 10 MiB past it; the admission below still keeps the resolved JSON within 32 MiB.
Each request follows at most 3 redirects, shares the 30 s budget of the whole resolve, and goes only to `camo.githubusercontent.com`, `private-user-images.githubusercontent.com`, `user-images.githubusercontent.com`, `github.githubassets.com`, `raw.githubusercontent.com`, `avatars.githubusercontent.com`, `avatars0.githubusercontent.com` to `avatars3.githubusercontent.com`, and to three kinds of paths on `github.com`: the badge of a workflow, `/<owner>/<repo>/actions/workflows/<file>/badge.svg` or `/<owner>/<repo>/workflows/<name>/badge.svg`, a file, `/<owner>/<repo>/raw/<ref>/<path>`, and an uploaded image, exactly `/user-attachments/assets/<UUID>`, which GitHub leaves unsigned in a `picture`, and everywhere in an answer of `POST /markdown` with `mode: markdown`.
A part of such a path that is empty, `.` or `..`, or that holds a slash, a backslash or a control character, also after a second percent-decoding, makes it no image address.
These requests count toward no link cap.
An image request and each of its redirects stay on these addresses and carry no token, so a redirect to GitHub's login page leaves the image `unfetched`.
Only an uploaded image can also redirect to its signed file on `github-production-user-asset-6210df.s3.amazonaws.com`, which cannot redirect again and is no image address in a body.
The resolved JSON records each key as `loaded` with its bytes, `broken` after an answer of 400 or more, or `unfetched` for another address, an answer of 429, an answer of 400 or more for an uploaded image, because GitHub answers 404 without a login when its repository is private, the pointer file of Git LFS, a request past the 256 or in a wave that would start past the 24 MiB, an image over 10 MiB or a failed request.
An image is admitted only while the whole resolved JSON stays within 32 MiB; otherwise it is `unfetched`.
A missing image never fails the resolve.
The query of an image URL on the first four hosts, such as the `jwt` that GitHub adds to a signed `private-user-images` URL, reaches no resolved file.
An author writes the URLs on the other hosts, so their query stays in the HTML as on GitHub's page.
No error text has the query of an image URL.
The browser resolver fetches no images, so its renders report `missing-media`.

`resolve_file` resolves a link to a Markdown file, `/<owner>/<repo>/blob/<ref>/<path>`.
`FileTarget::parse` takes the first part after `/blob/` as the ref, or the ref that the caller names (`--ref` in the CLI), which can hold a slash.
In a link with `/blob/refs/heads/` or `/blob/refs/tags/`, as GitHub also writes it, the ref is that prefix with the part after it, and the caller may leave the prefix out.
Only `sosie resolve` and `sosie preview` read such a link; `Target::parse` refuses it, so the demo does too.
Without `--width`, `sosie preview` draws a linked file and a file with `--file` 838 px wide, like a README on the page of its repository in a window of 1280 px, and `sosie render` draws every resolved JSON 800 px wide.
A path becomes a `RepoPath`: its parts without `.` and empty ones, each percent-encoded again.
A `..`, a backslash or a control character, also in its percent-encoded form, fails with `url-unsupported` before any request.

1. `GET /repos/<owner>/<repo>` gives today's name.
   Another name than the link's adds `repository-renamed`.
2. `GET /repos/<today's name>/contents/<path>?ref=<ref>` with `application/vnd.github.html+json` gives the HTML of the file.
   The answer must hold one `article.markdown-body` in `div#file`; a folder and a source file fail with `url-unsupported`.
   A 404 fails with `not-found-or-private` and names the repository, the path and the ref; when the ref is a guess and the path has a folder, the message says that `--ref` names a ref with a slash.
   GitHub answers 403 with the error `too_large` for a file over 1 MB, which fails with `file-too-large`.
   The HTML has the limit of every other body, 1 MiB.
3. Each image with a relative address is one request to the same contents address with `application/vnd.github.raw+json`.
   The address resolves in the folder of the file, and one with a leading `/` in the root of the repository, as on GitHub's page.
   An address that leaves the repository gets no request and is `unfetched`.
   Only a 404 makes such an image `broken`; any other failure and a Git LFS pointer, which the API answers in place of the image, make it `unfetched`.
   With fewer calls left than the file has such images, the resolve fails with `rate-limited` before the first of them.

An absolute address follows the rules above.
The request for a file on `github.com` or `raw.githubusercontent.com` has no token, so an image of a private repository stays missing.
The addresses stay in the HTML as the API returns them, and they are the keys of the images.
A file asks for no titles, because its page shows none in front of the references in its lists.
The API answers a symbolic link with the content of its target, while GitHub's page shows the path of the target.
`tests/fixtures/github/files` holds the answers for five files, a folder and a source file of the canary with the HTML of their pages, recorded by `tools/canary/record-files.mjs`, and `a_recorded_file_draws_like_the_html_of_its_page` compares the drawings.

`resolve_file_draft` resolves a Markdown file that is not pushed: its text, the repository, the path the file will have there and an optional ref (`--repo`, `--file` and `--ref` of `sosie preview`).
The caller reads the text, and `sosie-resolve` opens no file.
A text of 400,000 bytes or more fails with `file-too-large` before any request, because GitHub's API refuses it.
The API also refuses a request body over about 401 KiB, in which each line break and quote of the text takes two bytes, and that fails with the same name.

1. `GET /repos/<owner>/<repo>` and `POST /markdown` with `mode: markdown` go out together.
   Another name than the draft's adds `repository-renamed`.
2. `github::file_page::from_markdown` turns the answer into the HTML of the file's page, with the text of the draft beside it.
   The result has the limit of every other body, 1 MiB.
3. Each image with a relative address follows step 3 above, from the ref, or from the default branch without one.
   An image that is not pushed there is `broken`.
   An image that the caller has on the disk comes first and sends no request.

`sosie-cli` reads those images (`local.rs`) and names each one on stderr as `local image`, with control and direction characters escaped.
The author of a README can be a stranger, so the text alone opens no file:

- **Root:** the first folder above `<input>` with a `.git`.
  `git rev-parse --show-toplevel` has to name the same folder, because the `core.worktree` of a repository can name any other one.
- **Repository:** one remote of `git remote -v` is `--repo` on `github.com`.
- **Index:** `git ls-files -z --cached --sparse` lists the path of the image, or a link above it, and also its real path after all links.
  The real path is below the root.
  A folder outside the sparse checkout stays one entry, so a tracked file in it needs `--local-image`.
- **Git:** version 2.36 or later, because an older one lacks `ls-files --sparse`.
  Each call ends after 10 seconds or 64 MiB of output, and then no image comes from the disk.
  Neither bounds the memory of `git` itself, which the index of a crafted `.git` can fill.
- **File:** a regular file of at most 10 MiB, the limit for every image.
  sosie checks this before it opens the file.

`--local-image <path>` allows one more file and needs none of the first four rules.
In a work tree the file stands for its own path there, elsewhere for each image whose path in the repository is the end of its own path.
With `--ref` or a draft from stdin, only `--local-image` reads from the disk.

Each `git` starts in that root, without the `GIT_` variables of the caller.
`git ls-files` can start a program that the configuration of the repository names: the one in `core.fsmonitor`, and the transport of a remote when an object is missing.
`core.fsmonitor=false` prevents the first, `GIT_NO_LAZY_FETCH=1` and `GIT_ALLOW_PROTOCOL=none` the second.
An image on the disk that a rule refuses gives the warning `local-image` with the reason, and the request goes to GitHub as for any other image.
Without `git`, only `--local-image` reads from the disk.

The page of a file differs from the answer in seven ways, and `from_markdown` applies them:

- **Alert:** a `blockquote` outside every other element whose first paragraph starts with a line that holds only `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` or `[!CAUTION]`, in any case, becomes a `div.markdown-alert` with its title and icon.
  One with nothing after the marker stays a quote.
- **Title of a panel:** a `details` without a `summary` among its children gets `<summary>Details</summary>`.
- **Linked picture:** in the answer, the image of a `picture` inside a link stands behind that link in a link of its own.
  It moves back into the `picture`.
  Where the text has a space between `</picture>` and `</a>`, the link gets it back, because GitHub underlines it.
  This needs as many `</picture>` in the text as in the answer; otherwise the space stays outside the link.
- **Round corners:** an image outside a `picture` whose address is on a host under `githubusercontent.com` or starts with `https://github.com/user-attachments/assets/`, with a `width` and a `height` of digits only, gets their ratio, a muted background and corners of 6 px.
- **Clean picture:** an image inside a `picture` has no link of its own, and only the `style` that its author wrote.
- **Size of the author:** the answer drops the `width` and `height` in the `style` of an image, and the page keeps them in front of `max-width: 100%`.
  A height replaces `height: auto; max-height`, a width alone leaves both.
  GitHub keeps a number from 1 up with a unit or `%`, so `0.5em`, `40` and `calc(…)` have no effect.
  `pulldown-cmark` finds the images in the raw HTML of the text, outside code and comments, and `from_markdown` matches them to the answer by address and `alt`.
  sosie draws a size in `px`, `%` or `em`.
  Another unit or `!important` gives `unknown-element` for `img[style]`, as in a pushed file.
  Where equal images have two sizes, or an image with a size is missing from the answer, the answer's own style stays and `unsupported-element` names `image size`.
- **Table:** a `table` outside every other table stands in a `markdown-accessiblity-table`, so the last one of the file keeps its bottom margin.

GitHub draws some parts with a script or before the Markdown, and the answer holds only their source.
Each gives a loss, read from the text of the draft:

- `unsupported-element` for `mermaid`, `geojson`, `topojson` and `stl`, as the language of a fenced block or of a `pre`, and for `math`: a `math` block, `$$…$$` and `$…$`.
  An inline expression counts where GitHub typesets it: after a space, `(`, `*`, `|`, `$` or the start of the text, and in front of anything but a letter or a digit.
  Of 47 recorded texts, three have math on GitHub without this loss: `$x $`, `<p>$x$</p>` and `\$x$`.
- `unsupported-element` for `front matter`: a mapping, or broken YAML, between a first line `---` and the next one.
  GitHub draws a table or an error in its place.
- `missing-media` for `video`: a link on `github.com/user-attachments/assets/` that shows its own address.
- A footnote section warns as in every other body, and an uploaded image that GitHub shows only after a login is `unfetched`.

Four differences give no warning:

- the full address of an issue, which the page shortens to `#1750`
- `&nbsp` without its semicolon
- a last `<br>` in a paragraph, which the answer drops
- text between a linked `picture` and the end of its link, which the answer puts behind the link

A `suggestion` block in a file is a code block like any other.
`tests/fixtures/github/files/drafts.json` holds the text, the answer and the posted HTML of 58 files of the canary, recorded by `tools/canary/record-drafts.mjs`, and `a_draft_draws_like_the_same_file_after_its_push` compares the drawings of 49 of them.
Of the other 9, 8 differ as listed above, and the page of `attachments.md` has signed addresses.

`sosie-resolve-net` fetches over HTTPS only, follows at most 3 redirects, allows 10 s per request and 30 s in total, connects only to the public address it validated (no loopback, private, link-local or unspecified address, also after a redirect) and sends the token only to `api.github.com`, never with a `.` or `..` in the path, also percent-encoded, and never to a path that is still encoded after 8 rounds of decoding.
A redirect of a contents request keeps the token only to `/repositories/<number>/contents/` with the same path and ref.
The early connection to the avatar host passes the same address check and carries no byte of HTTP until the avatar request, which has no token.
When it fails, closes or gives no answer within 3 s, the avatar request opens a connection of its own in the rest of its 10 s.
Each request names its media type: `application/vnd.github+json`, `application/vnd.github.html+json`, `application/vnd.github.raw+json` for an image of a repository, or `*/*` for an avatar.
Each answer carries `X-RateLimit-Remaining`, `X-RateLimit-Reset` and `Retry-After` as non-negative integers, or none when a header is missing or malformed.
The token comes from `GH_TOKEN`, then `GITHUB_TOKEN`.
It sends at most 6 requests to `api.github.com` at a time.
It is the only crate that builds C, through `ring`; CI checks that `sosie-core` depends on no C build.

## Coverage

sosie draws the comment box with its header, avatar, author, relative time and badges on issue and pull request pages.
On a pull request page it draws review threads with their path, diff rows and line numbers, and whole reviews from the summary line to the last thread.
`crates/sosie-core/tests/spec_claims.rs` checks the lists and tables below against the fixtures, the markup registry and the warning codes.

### Drawn within the gates

- `p` and `br`: paragraphs and hard line breaks
- `h1`, `h2`, `h3`, `h4`, `h5` and `h6`: headings
- `strong`, `em`, `del` and `ins`: bold, italic, struck-through and underlined text
- `code`: inline code
- `samp` and `var`: sample output and variables
- `a`, `a.user-mention` and `a.issue-link`: links, mentions and issue references
- `span.issue-keyword`: the closing keyword before an issue link in a pull request description, with GitHub's dotted line
- `kbd`: keys, also with links, images and code inside
- `dl`: definition lists, also as an indent in panels
- `sub` and `sup`: subscript and superscript text, also nested, with links, code and emphasis inside
- `section.footnotes`: footnotes with their references, separator and back links
- `g-emoji`: emoji
- `img`, `img.emoji`, `themed-picture`, `picture` and `source`: images with their bytes, PNG, JPEG, WebP, GIF and SVG, sized by their attributes and capped at the container, linked images, emoji images and theme-dependent pictures
- `ul`, `ol` and `li`: bulleted and numbered lists, also nested
- `ul.contains-task-list`, `ol.contains-task-list`, `li.task-list-item` and `input`: task lists, checked and unchecked, with inline formatting, nested under a task or a plain item, mixed with other items, numbered and loose; issue pages and standalone Markdown draw GitHub's Primer checkbox rows, pull request pages, review threads, whole reviews and the page of a repository file draw Chromium's native checkbox.
  A pull request description also takes GitHub's rules for reorderable task lists: a task item reaches 15 px past both sides of its list with padding 2 px 15 px 2 px 42 px and no gap to the next task item, a plain item starts 24 px right of its list, and its lists have no padding.
  With two or more task items in the description, each has a floating handle that is 24 px high and starts 2 px below the top of the item, so a description or a table cell that ends with a one-line item is 1 px higher than its list.
  A task item whose text is a permalink to file lines holds the checkbox, then the snippet box: a tight item holds both directly, a loose item puts the checkbox in a paragraph of its own.
  Issue pages draw the snippet, and any text after it, in the task row at the text column, and empty paragraphs there let their margins collapse
- `blockquote`: quotes, also nested
- `div.markdown-alert`: alerts; the page captures cover the note kind, and a raster test checks the border color, octicon and title color of all five kinds against github.com
- `table`, `th` and `td`: tables with aligned columns, inline content in cells, wrapped and clipped columns, also inside lists and quotes
- `hr`: horizontal rules
- `pre` and `div.highlight`: code blocks with GitHub's syntax colors and copy button
- `details` and `summary`: collapsed sections in their initial state, closed or open, also nested, in lists, quotes and headings, with inline formatting or a heading in the summary
- `one-line`, `multi-line` and `across-deleted`: suggested changes on one line, on several lines and across a deleted line
- `file-one` and `file-three`: suggested changes in a comment on a whole file
- `insertion`, `deletion`, `identical`, `whitespace`, `tabs`, `crlf` and `two-blocks`: suggested changes that add, remove, keep or reindent lines
- `plain-context`, `plain-range`, `plain-left`, `plain-hunk-start` and `plain-prose`: review threads without a suggested change
- `COMMENT`: whole reviews with the comment event

### Drawn as a fallback

A fallback element draws its text in the style around it, and the render reports a warning.
A review with the `APPROVE` or `REQUEST_CHANGES` event draws its summary line from read-only captures of other pull requests and reports a warning too.

| Element | Content | Warning |
| --- | --- | --- |
| `img` | images without decoded bytes, drawn as their alt text | `missing-media` |
| `math-renderer` | inline and block math | `unsupported-element` |
| `APPROVE` | the summary line of an approving review | `review-summary-derived` |
| `REQUEST_CHANGES` | the summary line of a review that requests changes | `review-summary-derived` |

### Not drawn

- Pending reviews and links to a reply: `sosie resolve` refuses them with `pending-review-unsupported` and `reply-unsupported`
- The frame of issue and pull request descriptions: a description link resolves to its body alone
- README files
- The frames after the first of an animated GIF
- Videos: sosie fetches none and draws the panel around it as github.com does before the first data arrive, with the warning `missing-media`
- In SVG images: symbols, `foreignObject` with more than one line of text, scripts, `calc()` and other functions, colors from `color-mix()` or another color, system colors, `color()` in other spaces, the animations named above, filters with another primitive than those above, with `FillPaint` or `StrokePaint`, with a `flood-color` of `currentcolor` or with a `feBlend` in the modes `color`, `color-burn`, `color-dodge`, `hue`, `luminosity`, `saturation` and `soft-light`, selectors with an attribute or a pseudo-class other than `:root`, at-rules, embedded fonts in WOFF 2, emoji with an em square of more than 3,200 device px on a side, and the CSS properties in `UNREAD` of `unread.rs`, such as `word-spacing`.
  When such a part changes the image in Chromium 141, the image adds `unsupported-element` with its name, such as `svg[foreignObject]`, `svg[word-spacing]` or `svg[@font-face]`.
  A `zoom` on the outer `svg` has no effect when the `svg` has a ratio, from a `viewBox` or from two sides in px or em, so it adds no warning there, as `a_zoom_of_the_outer_svg_adds_a_warning_when_the_image_has_no_ratio` checks.
  `tabular-nums` and `lining-nums` are the default of every embedded font, so they add a warning only in an SVG with a font of its own.
- Right-to-left block layout: list markers, indents and quote borders stay on the left, and the render warns `rtl-unsupported`
- Characters no pinned font covers: the render reports `glyph-missing` for visible `.notdef` ink, with the exceptions under [Fonts](#fonts)
- The add-reaction button, which GitHub shows only to signed-in viewers, and the reactions of a review body resolved without a token, with the warning `reactions-unknown`
- The state icon and the title of a reference in a list item that GitHub does not name, as without a token, with the warning `reference-title-unknown`
- The avatar column beside a pull request comment on pages 1,012 px and wider, with the warning `avatar-column-unsupported`

### Markup

`crates/sosie-core/src/github/markup.rs` holds the markup sosie has reviewed against the fixtures: per selector the classes, attribute values and parents it accepts, and the outcome it records.
A consumed element is drawn by its parent, such as the octicon of an alert title.
Metadata that GitHub draws no differently is accepted: `title` on every element, and for its element `rel="noopener noreferrer"` on a link, `lang` on `pre`, the `data-hovercard-type` values `advisory` and `discussion` on a link and `organization` and `copilot` on a mention, `notranslate` and `rel` on the `a.issue-link` that GitHub makes for a custom autolink such as `JAVASCRIPT-36XK`, the class of the language on `div.highlight`, such as `highlight-source-powershell`, `name` on a link, `type="discussions-op-text"` on `div`, `valign` on `p`, and `dir="ltr"` on `code`.
`tests/fixtures/github/harmless-markup.json` holds 11 such fragments from github.com, one with a `title` on each element sosie draws, one with a custom autolink in a list and in bold text, and 6 short bodies with an attribute from github.com, each with the same fragment without that metadata.
In Chromium 141.0.7390.37 on a github.com comment at 800 px, both draw the same pixels in light and dark.
Every computed style is equal too, except `-webkit-locale` under `lang` and `unicode-bidi` under `dir`.
`metadata_that_github_draws_no_differently_adds_no_loss_and_no_ink` checks that the metadata adds no `unknown-element` warning and leaves the display list unchanged, and `metadata_outside_the_measured_values_stays_a_loss` checks that `rel="ugc"`, another hovercard type, a class that names no language, another `type` on a `div` and `dir="rtl"` on `code` still add `unknown-element`.
`tests/fixtures/github/accepted-parents.json` holds 37 texts with an element in a parent that Markdown alone does not give, such as a `p` in a heading or in a `ul`, a table in a `ul`, and bold text or code outside a `p`.
`accepted_parents_add_no_loss_and_draw_like_github` checks that each has the places it has in Chromium 141 and no loss warning.
`tests/fixtures/github/code-languages.json` holds the 693 classes that `POST /markdown` gives for the 869 languages of github-linguist/linguist.
They begin with `highlight-source-`, `highlight-text-`, `highlight-objdump-`, `highlight-go-`, `highlight-file-` or `highlight-config-`, and no stylesheet of github.com has a rule for them.
`a_code_block_of_every_github_language_has_no_warning` checks each.
A `span` without a class has no look on github.com.
sosie accepts it wherever a link can stand, and inline content in it counts as content of the element around it.
A paragraph, list or other block in such a `span` adds `unknown-element`.
`tests/fixtures/github/plain-spans.json` holds 4 texts with such spans on github.com, which `plain_spans_sit_where_github_draws_them` checks.
A `br` or an `a` directly under the comment root is accepted too.
GitHub leaves a raw-HTML `<br>` or a linked image between blocks at the root, and Chromium lays it out as a line of an anonymous block.
`tests/fixtures/github/root-inline.json` holds 3 such fragments from github.com with their blocks, image boxes and height in Chromium 141.0.7390.37 at 390 and 800 px.
`inline_elements_at_the_root_lay_out_like_github` checks sosie against them within 1/128 px, and `inline_elements_at_the_root_report_no_loss` checks that no warning names `#root`.
An `img` also accepts the class `js-gh-image-fallback`, with and without which Chromium draws the same pixels, and the declarations `aspect-ratio`, `background-color: var(--bgColor-muted)` and `border-radius: 6px`.
`spec_claims.rs` checks this table against the registry in both directions.

| Selector | Outcome |
| --- | --- |
| `p` | drawn |
| `div` | drawn |
| `p.markdown-alert-title` | drawn |
| `h1` | drawn |
| `h2` | drawn |
| `h3` | drawn |
| `h4` | drawn |
| `h5` | drawn |
| `h6` | drawn |
| `div.markdown-heading` | drawn |
| `a.anchor` | consumed |
| `span.octicon` | consumed |
| `ul` | drawn |
| `ul.contains-task-list` | drawn |
| `ol.contains-task-list` | drawn |
| `ol` | drawn |
| `li` | drawn |
| `li.task-list-item` | drawn |
| `blockquote` | drawn |
| `div.email-fragment` | drawn |
| `div.email-quoted-reply` | drawn |
| `div.email-signature-reply` | drawn |
| `div.email-hidden-reply` | drawn |
| `span.email-hidden-toggle` | drawn |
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
| `details` | drawn |
| `details.details-reset` | drawn |
| `summary.py-2` | consumed |
| `span.m-1` | consumed |
| `span.dropdown-caret` | consumed |
| `video` | `missing-media` |
| `summary` | drawn |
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
| `ins` | drawn |
| `samp` | drawn |
| `var` | drawn |
| `tt` | drawn |
| `br` | drawn |
| `code` | drawn |
| `a` | drawn |
| `a.user-mention` | drawn |
| `a.team-mention` | drawn |
| `span.reference` | drawn |
| `span.issue-shorthand` | drawn |
| `a.issue-link` | drawn |
| `a.IssueLabel` | drawn |
| `tool-tip` | consumed |
| `a.commit-link` | drawn |
| `span.issue-keyword` | drawn |
| `relative-time` | drawn with the current time, else `unsupported-element` |
| `g-emoji` | drawn |
| `span` | drawn |
| `span.circle` | drawn |
| `img` | drawn with its bytes, else `missing-media` |
| `img.emoji` | drawn with its bytes, else `missing-media` |
| `themed-picture` | drawn with its bytes, else `missing-media` |
| `picture` | drawn with its bytes, else `missing-media` |
| `source` | drawn with its bytes, else `missing-media` |
| `input.task-list-item-checkbox` | drawn |
| `kbd` | drawn |
| `math-renderer.js-inline-math` | `unsupported-element` |
| `math-renderer.js-display-math` | `unsupported-element` |
| `section.footnotes` | drawn |
| `h2.sr-only` | consumed |
| `a.data-footnote-backref` | drawn |
| `sup` | drawn |
| `sub` | drawn |
| `dl` | drawn |
| `dt` | drawn |
| `dd` | drawn |

### Warnings

Each warning code has one impact.
A `loss` warning means the image lost content or styling, and `sosie render` exits 3 unless `--allow-fallback` is set.
An `info` warning describes the request or its target.
`render` and `explain` report each warning with its origin: `resolve` for a note stored in the resolved file, `render` for one the layout found.

| Code | Impact |
| --- | --- |
| `unsupported-element` | loss |
| `unknown-element` | loss |
| `rtl-unsupported` | loss |
| `glyph-missing` | loss |
| `missing-media` | loss |
| `invalid-svg` | loss |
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
| `reference-title-unknown` | loss |
| `overflow-clipped` | info |
| `review-summary-derived` | info |
| `review-size-unverified` | info |
| `write-unverified` | info |
| `review-comment-own-review` | info |
| `repository-renamed` | info |

## Goldens

The reference is Chromium 141.0.7390.37 in the container built from `tools/oracle/ref/Dockerfile` (linux/amd64), with the fonts from `assets/fonts.lock.json`, locale en-US, timezone UTC, a fixed clock and dpr 2.
`tools/oracle/ref/verify.sh` checks an image by content: the browser build, the font hashes, the faces Chromium picks, the text geometry and the paint boxes in git, and the 480 paint PNGs of `goldens-2` byte for byte.
`capture.sh` and `capture-pages.sh` run only with an image that passed the check on the same host, and each stamp records that run.
Before each screenshot, the page, comment and review captures set `overflow: clip` and `min-width: 0` on every `pre` and `table` inside `.markdown-body`.
Without it, a horizontally scrolling code block that GitHub's layout moves after the load paints its bottom CSS px row with the page background in some loads.
Without `min-width: 0`, a clipped `pre` on a file page is as wide as its code and pushes the copy button out of its block.
Then each capture takes screenshots until two of them leave the boxes of all bodies unchanged and no text has the ascent of a stand-in font.
In about half of the loads of an issue page with task lists, the first one or two screenshots have such an ascent, and a line with inline code is 1 px taller.
Before each page load, the captures block GitHub's telemetry beacons to `collector.github.com` and `api.github.com/_private/browser/stats`.
Chromium never reports some of those beacons as finished, so `networkidle` never comes and the load times out after 30 s.
A page or comment capture also reloads the page when a fixture's `box.y` or comment `frame.y` differs from the geometry in git, and after 4 loads it fails with the shift in px, such as `m43-pre-long-line box.y is 1648, git has 1748 (-100 px)`.
On one VM, pages at 390 px sometimes lay out 100 px higher.

- Text geometry: `tests/golden/synthetic/text`.
  Two seeded corpora, 4,224 layouts, block heights, line texts and line widths from Chromium.
  192 of them, in `pre-tabs` and `mono-wrap`, end in one to three LF or consist of LF only.
- Paint: `tests/golden/synthetic/paint`.
  Two seeded case sets of 240 cases each, border boxes from Chromium.
  The PNGs are in a release asset of `stickerdaniel/sosie-goldens`, pinned by `tests/golden/pixels.lock.json`; `tools/fetch-goldens.sh` downloads and verifies it.
- Inline geometry: `tests/golden/synthetic/inline`.
  34 cases in `cases.json`: 32 from the ten sections of issue 4, and section 11 with U+200C after a CJK bracket and U+061C between Arabic letters.
  The cases hold spans of 10 px Liberation Mono or 14 px Noto Sans with a line height of 80 and a tab size of 1, inline boxes, both directions, `overflow-wrap` `normal` and `anywhere`.
  `tools/oracle/capture-inline.sh` captures each case at dpr 1 and dpr 2: the block height, the x and baseline of each painted grapheme wider than 1/64 px, the inline box positions and the span background extents.
  `crates/sosie-core/tests/inline_parity.rs` requires the height exactly and every other value within 1/64 px.
- Text rows: `tests/golden/synthetic/rows`.
  A `Strike text here` paragraph at 208 font scales from 0.5 to 2, at dpr 1 with page y 0, dpr 2 with 0 and 0.5, and dpr 3 with 0, 1/3 and 2/3: 1,248 cases.
  `tools/oracle/capture-rows.sh` records the first and last device rows with ink and the text width.
  The test requires the first and last rows exactly and the width within 1/64 px.
- Line-through rows: `tests/golden/synthetic/strike`.
  `del`, `s` and `strike` around `Strike text here` and around `Strike <code>code</code> here` with GitHub's `code` style, at 53 font scales from 0.5 to 1, at the dpr and page y phases of the text rows: 1,908 cases.
  `tools/oracle/capture-strike.sh` records the device rows where at least 3 pixels change by more than 64 levels between the paragraph with `span` and with the tag.
  The test requires the same rows.
- Markdown pages: `tests/golden/page/markdown`.
  124 fixtures from `tests/fixtures/github/markdown`, posted as comments and descriptions to `stickerdaniel/sosie-canary` by `tools/canary/seed.mjs`, captured from github.com at 390 and 800 px in light and dark by `tools/oracle/capture-pages.sh` on 2026-12-27, on a linux/amd64 server after `verify.sh` passed on the same host.
  Geometry is in git, the 496 PNGs in `goldens-23`.
  492 PNGs of `goldens-21` are equal byte for byte in `goldens-23`; the 4 PNGs of `i10-emoji-image` show the image emoji at 14 px instead of 20 px.
  Two captures on that server gave the same 496 PNGs byte for byte.
  The seeder pins each image's bytes under `tests/fixtures/github/media`, named by SHA-256, and the capture records each visible image's box.
  The crop is the content box of the comment's innermost `.markdown-body`, with the copy buttons of code blocks masked.
  `assets/upstream.lock.json` lists the pages and the stylesheet hashes of the capture.
- Comment pages: `tests/golden/page/comment`.
  54 of the same posted comments, 30 from issues 3, 4 and 5, 10 from pull request 10, 5 task lists from issue 16, 5 from pull request 17, 2 from issue 19 and 2 from pull request 20 of `stickerdaniel/sosie-canary`, captured whole with their avatars by `tools/oracle/capture-comments.sh` at 390 and 800 px in light and dark, at the clock 2026-12-02T00:00:00Z, and 2026-12-06T00:00:00Z for issues 16 and 19 and pull requests 17 and 20, on a linux/amd64 server on 2026-12-24 after `verify.sh` passed on the same host.
  Geometry is in git, the 216 PNGs in `goldens-22`, the avatar in `tests/fixtures/github/avatars`.
  The crop is the comment's border box, with the header's menu control and the copy buttons masked.
  Two captures gave the same geometry and the same 216 PNGs byte for byte.
  The geometry and the 68 PNGs of pull request comments equal those of `goldens-14`.
  The 148 PNGs of issue comments differ from it in the header alone, where github.com has underlined the time since December 2026.
  A capture fails when the comment ids on the page differ from the ids that `GET /repos/{repo}/issues/{n}/comments` lists.
  The stamp records the harness hash the capture ran with.
- Review pages: `tests/golden/page/review`.
  54 review threads and 5 whole reviews with the `COMMENT` event from `tests/fixtures/github/review`, posted to pull request 14 of `stickerdaniel/sosie-canary`, captured logged out by `tools/oracle/capture-reviews.sh` at 390 and 800 px in light and dark, at the clock 2026-12-02T12:00:00Z.
  The capture waits until GitHub's page has highlighted every deferred diff row and records the line texts and widths of each diff row, body and suggested row.
  Geometry is in git, the 236 PNGs in `goldens-6`.
  The crop is the border box of each thread and of each whole review's timeline item, with the comment menu (`.timeline-comment-actions`) masked.
  The capture ran on a GitHub-hosted `ubuntu-latest` runner (Intel Xeon Platinum 8573C, x86_64, run 46890691869) after `verify.sh` passed on the same runner.
  Run 46902212168 (Intel Xeon 6973P-C) captured again to add the diff row lines; its 236 PNGs equal `goldens-6` byte for byte.
  Two captures with the clip on two linux/amd64 Boat VMs on 2026-12-05 also equal `goldens-6` byte for byte, and the stamp records one of them.
  Pull request 14 also holds review 6184509965 for the link resolver tests; the capture compares the fixture ids with the threads of the reviews that `pull.json` lists.
  `tests/fixtures/github/review/api/highlight.json` holds the answers of `POST /markdown` for every highlighted block, and `resolved/` the resolved thread and review of each fixture; `resolved_fixtures_equal_a_fresh_resolve` checks both against a fresh resolve.
- Task list review pages: `tests/golden/page/review-tasks`.
  2 review threads and 1 whole review from `tests/fixtures/github/review-tasks`, posted to pull request 18 of `stickerdaniel/sosie-canary`, captured logged out by `tools/oracle/capture-reviews.sh <image> <out> tasks` at 390 and 800 px in light and dark, at the clock 2026-12-06T12:00:00Z, on a linux/amd64 Boat VM after `verify.sh` passed on the same host.
  Geometry is in git, the 12 PNGs in `goldens-10`.
  Three captures with the clip equal `goldens-10` byte for byte.
  `resolved/` and `api/` hold the resolve of each fixture as for pull request 14.
- `tests/golden/stamps.json` records the hashes of inputs, geometry, harness, fonts lock and bundle.
  `node tools/golden-stamp.mjs --check` fails on any drift.
  `--write --verify <record>` keeps each original capture, including its font hash and reference image, and records the newer reference font hash and passing `verify.sh` run in `compatible`.
  `--check` compares the current reference fonts with `compatible.fonts` when present, otherwise with `capture.fonts`.
  A fresh capture replaces the old record and clears `compatible` only for the groups named in `--write`.
  Use `--synthetic text,paint` for `capture.sh` or a comma-separated list of the recaptured groups (`text`, `paint`, `inline`, `rows`, `strike`).
  Each synthetic capture script saves the verified image, font hash, date and file hashes in `target/oracle/synthetic-<group>.json`.
  Shared logs and image metadata never identify a new capture.
- `tools/oracle/capture.sh <image>` recaptures the synthetic text and paint goldens in the container, `tools/oracle/capture-inline.sh <image>` the inline geometry, `tools/oracle/capture-rows.sh <image>` the text rows, `tools/oracle/capture-pages.sh <image> <out>` the Markdown pages.

## Gates

Every gate compares sosie with the Chromium reference of [Goldens](#goldens).
The page captures come from comments and reviews posted to [stickerdaniel/sosie-canary](https://github.com/stickerdaniel/sosie-canary), at 390 and 800 px, in light and dark.
The GitHub styles in [`assets/upstream.lock.json`](assets/upstream.lock.json) were captured on 2026-12-23.
`crates/sosie-core/tests/spec_claims.rs` checks the two tables below against the gate constants and the goldens.

### Suites

| Suite | Chromium captures |
| --- | --- |
| Comments on issue and pull request pages | 216 |
| Markdown bodies | 484 |
| Synthetic text and fills | 480 |
| Review threads and whole reviews on a pull request page | 228 |

### Gate limits

| Check | Limit |
| --- | --- |
| Line breaks | 0 mismatches |
| Line width | within 4/64 px |
| Block edges | within 0.5 px |
| Surface height | within 1 px |
| Differing pixel | more than 8 levels from Chromium's on any channel |
| Differing pixels, `sans-prose` pools | at most 0.0017 % |
| Pixels more than 2 levels off, `sans-prose` pools | at most 0.002 % |
| Differing pixels, `mono-code` pools | at most 0.0005 % |
| Pixels more than 2 levels off, `mono-code` pools | at most 0.0033 % |
| Differing pixels, `emoji` pools | at most 0 % |
| Pixels more than 2 levels off, `emoji` pools | at most 0 % |
| Differing pixels, `borders-fills` pools | at most 0.025 % |
| Pixels more than 2 levels off, `borders-fills` pools | at most 0.1 % |
| Differing pixels, `markdown` pools | at most 0.0011 % |
| Pixels more than 2 levels off, `markdown` pools | at most 0.0075 % |
| Differing pixels, `comment` pools | at most 0.0056 % |
| Pixels more than 2 levels off, `comment` pools | at most 0.033 % |
| Differing pixels, `thread` pools | at most 0.0029 % |
| Pixels more than 2 levels off, `thread` pools | at most 0.037 % |
| Differing pixels, `review` pools | at most 0.0045 % |
| Pixels more than 2 levels off, `review` pools | at most 0.033 % |
| Differing pixels per capture | at most 0.3 % |
| Masked area per capture | at most 5 % |

The canary holds reviews with the `COMMENT` event alone, so the `APPROVE` and `REQUEST_CHANGES` summary lines stand outside the gates.
A review of more than 10 threads draws every thread with the warning `review-size-unverified`, because the canary measured GitHub's page up to 10 threads.
Review threads where sosie's word marks or syntax colors differ from GitHub's stay outside the review pools, and so do whole reviews that hold such a thread.
`sosie resolve` reports the same reason as a warning: `suggestion-word-marks-approximate` and `suggestion-highlight-approximate`.
A review by the Copilot reviewer draws the ordinary header without labels and warns `header-special-unsupported`, because GitHub draws a header of its own for that account.

### Text

A layout matches when its height is within 1/64 px of Chromium's block height, every line break falls at the same text offset and every line width is within 4/64 px of Chromium's.
Chromium's line list omits lines without text, so the block height carries empty lines.
The gate requires the 11 strata of stage 0, at least 2,000 gated layouts, and 0 height, break and width mismatches.
CJK is reported and not gated.
Every layout's height matches Chromium's exactly.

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

A pixel differs when it is more than 8 levels from the same pixel of the Chromium PNG on any channel.
The strict value uses 2 levels.

A pool is one stratum in one theme, over both case sets: 8 pools.
Its ratio is the sum of differing pixels over the sum of counted pixels.
Both limits of each kind of pool are at most one half above the ratio its worst pool reaches, so a change that makes a pool worse fails.
The residual comes from single glyphs one quarter pixel to the side and from round corners at the edges of Chromium's raster tiles.
A single capture may reach 0.3 %.

The gate covers all 480 captures of `goldens-1` (240 authored cases, light and dark).
Cases are keyed by set and case ID.
It requires at least 50 text captures, each pool and each capture at or below its limit, and each case at Chromium's border box size.
The comparison checks the fractional case height (`rawH`) separately from the screenshot height (`h`, rounded up).
The case and `pre` backgrounds end at the nearest CSS pixel.
The full screenshot counts, including the white page below the case.

| Pool | Captures | Gate / strict | Worst capture |
| --- | --- | --- | --- |
| sans-prose dark | 72 | 0.0012 / 0.0014 % | 0.1009 % (set-2/sans-prose-dark-9) |
| sans-prose light | 72 | 0.0011 / 0.0014 % | 0.1000 % (set-2/sans-prose-light-9) |
| mono-code dark | 72 | 0.0004 / 0.0023 % | 0.0285 % (set-2/mono-code-dark-17) |
| mono-code light | 72 | 0.0004 / 0.0009 % | 0.0272 % (set-2/mono-code-light-17) |
| emoji dark | 48 | 0.0000 / 0.0000 % | 0.0000 % (none) |
| emoji light | 48 | 0.0000 / 0.0000 % | 0.0000 % (none) |
| borders-fills dark | 48 | 0.0180 / 0.0686 % | 0.2194 % (set-1/fills-dark-0) |
| borders-fills light | 48 | 0.0079 / 0.0507 % | 0.1627 % (set-2/fills-light-23) |

Text captures: 384.
Fill captures: 96.
`pixel_parity.rs` compares the table with the measured values.
No capture exceeds the limit of 0.3 %.
The bundle `goldens-2` holds the same 480 PNG files as `goldens-1`, byte for byte, under the paths `synthetic-paint/<set>/<case>.png`.

### Markdown pages

The 121 parity fixtures in 4 variants give 484 captures.
A capture passes when its line breaks match Chromium's, each line width is within 4/64 px, the x of each line in a table cell is within 0.5 px, each block edge within 0.5 px, the surface height within 1 px, the masks cover at most 5 % of it, and its pixel ratio is at most 0.3 %.
The gate skips the 1 px wide `h2` of a footnote section, which GitHub's page shows to screen readers alone.
A pool is one theme over both widths.

| Pool | Captures | Gate / strict | Worst capture |
| --- | --- | --- | --- |
| dark | 242 | 0.0008 / 0.0051 % | 0.0132 % (dark-390/m18-ul) |
| light | 242 | 0.0008 / 0.0045 % | 0.0132 % (light-390/m18-ul) |

All 484 captures pass every geometry gate.
The largest masked share is 4.39 % (light-390/m43-pre-long-line).

The 72 task list captures hold 200 checkboxes.
Each checkbox's edges are within 0.5 px and its state equals Chromium's.
In the checkbox's box plus 1 px on each side, at most 5 % of the device pixels differ by more than 2 levels; the worst is 3.91 % (light-390/k04-task-ordered).

In the box of each emoji in the captures, plus 1 px on each side, every device pixel is within 8 levels.

In the box of each of the 36 tables in the captures, plus 1 px on each side, at most 0.1 % of the device pixels differ by more than 8 levels.

The captures hold 196 pieces of link underlines.
In the box of each piece plus 1 px on each side, at most 5 % of the device pixels differ by more than 8 levels; the worst is 3.33 % (light-390/m08-links).

The 48 drawn images in the image captures each have the box Chromium gives them, within 0.5 px per edge.
In each image box, at most 0.5 % of the device pixels differ by more than 8 levels; the worst is 0.03 % (dark-800/i07-raw-height).
Chromium samples a scaled image from the half-size level that still covers the drawn size, and sosie samples the same level.

The masks leave the copy buttons out of these ratios, so the same PNGs give each button a check of its own.
The 68 copy buttons in the captures each have the box Chromium gives them, within 0.5 px per edge.
In each button's box plus 1 px on each side, every device pixel is within 8 levels.

### Comment pages

The 54 comments in 4 variants give 216 captures.
Each runs twice, once with the posted body (`posted`) and once with the body marked as `POST /markdown` output (`markdown-endpoint`): 432 captures.
A capture passes when the surface width and the header and body edges are within 0.5 px, the surface height within 1 px, the author and time label x within 0.5 px and their widths within 4/64 px, the body's line breaks, line widths and block edges pass the Markdown page gates, the masks cover at most 5 %, and its pixel ratio is at most 0.3 %.
A pool is one origin in one theme over both pages and widths.

| Pool | Captures | Gate / strict | Worst capture |
| --- | --- | --- | --- |
| posted dark | 108 | 0.0038 / 0.0223 % | 0.0265 % (dark-800/m27-blockquote) |
| posted light | 108 | 0.0038 / 0.0171 % | 0.0259 % (light-800/m27-blockquote) |
| markdown-endpoint dark | 108 | 0.0038 / 0.0223 % | 0.0265 % (dark-800/m27-blockquote) |
| markdown-endpoint light | 108 | 0.0038 / 0.0171 % | 0.0259 % (light-800/m27-blockquote) |

All 432 captures pass every geometry gate.
The largest masked share is 3.02 %.
The copy button check of the Markdown pages covers the 28 buttons of these captures from both origins.
The review captures have no mask over the copy button of `r4-fenced-body`, so its pixels count in the review pools.

### Review pages

The 51 parity threads and the 3 whole reviews whose threads are all in the parity suite, in 4 variants, give 216 captures.
Each runs twice, once with the posted body (`posted`) and once with the body and suggested changes from `POST /markdown` (`markdown-endpoint`): 432 gate runs.
A capture passes when the surface width is within 0.5 px and its height within 1 px, the edges of the summary line and of each thread's box, path header, comment header, body and label are within 0.5 px, each diff row's y and height are within 0.5 px, each diff row's, each body's and each suggested row's line breaks match and its line widths are within 4/64 px, the body's block edges are within 0.5 px, the masks cover at most 5 %, and its pixel ratio is at most 0.3 %.
For every diff row and suggested row, the set of `pl-*` classes and the word marks of each character equal the page's.
Each corner of a word mark is on the device pixel of the page's, round or square as there.
The bottom corners of each box with a 6 px radius are within 18 of 255 levels of the page's, next to an edge of a raster tile.
Each pixel of a thread's arrow and label, of the number and marker cells of a diff row and of the 8 px above a review's body is within 32 levels of the page's.
At most 16 pixels of a summary line are not.
In the box of a review's badge every pixel is within 8 levels of the page's.
The text of its button has the page's color.
A pool is one origin in one theme over both widths, with threads and whole reviews in separate pools.

| Pool | Captures | Gate / strict | Worst capture |
| --- | --- | --- | --- |
| posted thread dark | 102 | 0.0005 / 0.0181 % | 0.0029 % (dark-390/r4-one-line-ts) |
| posted thread light | 102 | 0.0004 / 0.0141 % | 0.0027 % (light-800/r3-no-newline) |
| posted review dark | 6 | 0.0006 / 0.0159 % | 0.0015 % (dark-800/review-6151527002) |
| posted review light | 6 | 0.0005 / 0.0127 % | 0.0013 % (light-800/review-6151527002) |
| markdown-endpoint thread dark | 102 | 0.0005 / 0.0181 % | 0.0029 % (dark-390/r4-one-line-ts) |
| markdown-endpoint thread light | 102 | 0.0004 / 0.0141 % | 0.0027 % (light-800/r3-no-newline) |
| markdown-endpoint review dark | 6 | 0.0006 / 0.0159 % | 0.0015 % (dark-800/review-6151527002) |
| markdown-endpoint review light | 6 | 0.0005 / 0.0127 % | 0.0013 % (light-800/review-6151527002) |

`markdown.rs`, `comment.rs` and `review_page.rs` compare the tables for their pages with the measured values.
All 432 captures pass every geometry gate, and the classes and marks match on 1,848 of 1,848 rows, the rows of whole reviews included.
`crates/sosie-core/tests/review_page.rs` also requires, on pull request 14, at least 40 parity threads, 3 whole reviews whose threads are all in the parity suite, 10 threads with a wrapped suggested row at 390 px, and the one-line, multi-line and across-deleted classes in the parity suite at both widths.
The three fallback threads reach 0.00 to 0.71 % (`r1-deletion`), 0.03 to 2.59 % (`r1-wrap`) and 0.02 to 2.80 % (`r2-insertion-wrap`), and the two whole reviews that hold them 0.01 to 0.33 %; the `markdown-endpoint` origin gives the higher value of each.
Each fallback thread carries its reason as a resolve warning, which `review_page.rs` checks.

Pull request 18 has its own pools, so its captures leave the pools of pull request 14 unchanged.
Its 2 parity threads and 1 whole review in 4 variants give 12 captures and 24 gate runs.

| Pool | Captures | Gate / strict | Worst capture |
| --- | --- | --- | --- |
| posted thread dark | 4 | 0.0020 / 0.0249 % | 0.0029 % (dark-390/t1-task-thread) |
| posted thread light | 4 | 0.0011 / 0.0194 % | 0.0018 % (light-390/t1-task-thread) |
| posted review dark | 2 | 0.0031 / 0.0223 % | 0.0038 % (dark-800/review-6199623565) |
| posted review light | 2 | 0.0023 / 0.0185 % | 0.0031 % (light-800/review-6199623565) |
| markdown-endpoint thread dark | 4 | 0.0020 / 0.0249 % | 0.0029 % (dark-390/t1-task-thread) |
| markdown-endpoint thread light | 4 | 0.0011 / 0.0194 % | 0.0018 % (light-390/t1-task-thread) |
| markdown-endpoint review dark | 2 | 0.0031 / 0.0223 % | 0.0038 % (dark-800/review-6199623565) |
| markdown-endpoint review light | 2 | 0.0023 / 0.0185 % | 0.0031 % (light-800/review-6199623565) |

All 24 gate runs of pull request 18 pass every geometry gate, and the classes and marks match on 48 of 48 rows.

### Determinism

`crates/sosie-core/tests/determinism.json` pins the PNG, the fast PNG and the WebP SHA-256 of each case under `<case>.png`, `<case>.fast.png` and `<case>.webp`:

- four text cases (ASCII, emoji, CJK, RTL) at 784 px and the reference chart in light and dark at 814 px, all at dpr 2;
- `gradient-333x77`, an odd-sized gradient;
- `transparent-64x48`, fully transparent pixels with non-zero RGB;
- `flat-400x200`, more than 256 colors and 78,400 pixels of one color, which reaches the port's `f64::ln` path.

One hash set holds on linux-x64, linux-arm64, darwin-arm64, darwin-x64 and win32-x64.
CI runs the test on all five, and on linux-x64 a second time with `IMAGE_WEBP_NO_AVX2=1`, which turns off the port's AVX2 kernels.
The release workflow requires the same hashes from the packed binary of each target (`examples/expected.json`).

## Bench

`cargo run --release --example bench_text` renders a 10-line comment at 800 px and dpr 2 (1,600 by 500 px) and reports p50 and p95 over 200 warm runs.
See the PR that last changed the numbers for the measuring machine.

`cargo run --release --example bench_comment` renders a whole issue comment with avatar and badges and a 10-line body at 800 px and dpr 2, and reports cold and warm p50 and p95 for layout, raster, PNG and WebP encoding.
It also reports the warm total with `Format::PngFast`.
With `--check tools/bench-budgets.json` it fails when the warm p50 of layout, raster and PNG exceeds the regression budget in `tools/bench-budgets.json`: twice the slowest p50 measurement on GitHub `ubuntu-latest` runners, whose speed differs by up to 1.9 times between runs.

A comment renders with PNG encoding in at most 10 ms warm p50 on GitHub `ubuntu-latest` with `--fast`.
Three runners of run 46830097206 at commit aa9a324975 measured, as warm p50 of layout, raster and PNG:

| Runner CPU | `--format png` | `--format png --fast` | png `Balanced`, before |
| --- | --- | --- | --- |
| AMD EPYC 9V74 | 8.370 ms | 5.851 ms | 20.446 ms |
| Intel Xeon Platinum 8370C | 11.387 ms | 7.578 ms | 23.350 ms |
| AMD EPYC 9V45 | 6.011 ms | 4.304 ms | 15.408 ms |

The default PNG meets 10 ms on two of the three runners.

`cargo run --release --example bench_review` renders a review of 3 threads with suggested changes and a body at 800 px and dpr 2 (832 by 3,184 px) and reports cold and warm p50 and p95 of layout, raster and PNG.
With `--check tools/bench-budgets.json` it fails when the warm p50 exceeds the review budget of `tools/bench-budgets.json`, 117 ms.
Run 46878645329 measured a warm p50 of 49.412 ms and a p95 of 51.185 ms on GitHub `ubuntu-latest`.
