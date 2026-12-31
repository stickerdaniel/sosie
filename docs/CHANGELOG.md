# Changelog

This file lists the changes in each release of the `sosie` CLI. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Each pull request adds its entry to [`changelog.d/`](../changelog.d/README.md), and the version bump folds the entries into a new section.

## [0.7.0] - 2026-12-31

### Added

- Headings in the HTML of a repository file draw like on github.com. ([#438](https://github.com/stickerdaniel/sosie/pull/438) by @stickerdaniel)
- Relative times in a comment, such as "3 hours ago", look the same as on github.com. ([#441](https://github.com/stickerdaniel/sosie/pull/441) by @stickerdaniel)
- Keyboard keys in a comment, such as Ctrl, have the same frame as on github.com. ([#463](https://github.com/stickerdaniel/sosie/pull/463) by @stickerdaniel)
- Resolved JSON with `"page": "file"` draws text at the size of a repository file page. ([#465](https://github.com/stickerdaniel/sosie/pull/465) by @stickerdaniel)
- `sosie preview` draws a Markdown file, such as a README, from its github.com link. ([#473](https://github.com/stickerdaniel/sosie/pull/473) by @stickerdaniel)
- Table cells with valign, nowrap or width have the same place and size as on github.com. ([#479](https://github.com/stickerdaniel/sosie/pull/479) by @stickerdaniel)
- Definition lists have GitHub's terms and indents, also as panels in reviews by CodeRabbit. ([#497](https://github.com/stickerdaniel/sosie/pull/497) by @stickerdaniel)
- Centered and right-aligned paragraphs, headings and `div` blocks look like on github.com. ([#499](https://github.com/stickerdaniel/sosie/pull/499) by @stickerdaniel)
- An image with a size in its `style`, as in a README, has the size it has on github.com. ([#509](https://github.com/stickerdaniel/sosie/pull/509) by @stickerdaniel)
- Colors in inline code have GitHub's color dot. ([#518](https://github.com/stickerdaniel/sosie/pull/518) by @stickerdaniel)
- Workflow badges, avatars and raw files in a README or comment are drawn. ([#519](https://github.com/stickerdaniel/sosie/pull/519) by @stickerdaniel)
- Links to labels are drawn as labels in GitHub's colors. ([#521](https://github.com/stickerdaniel/sosie/pull/521) by @stickerdaniel)
- Videos have GitHub's panel, with an empty player and a missing-media warning. ([#522](https://github.com/stickerdaniel/sosie/pull/522) by @stickerdaniel)
- Table cells over several rows or columns look like on github.com, also in uneven rows. ([#527](https://github.com/stickerdaniel/sosie/pull/527) by @stickerdaniel)
- Text in an ins element is underlined like on GitHub. ([#538](https://github.com/stickerdaniel/sosie/pull/538) by @stickerdaniel)
- Text in samp is in the monospace font, and text in var is in italic. ([#539](https://github.com/stickerdaniel/sosie/pull/539) by @stickerdaniel)
- Lists, code blocks and tables in task items are drawn like on GitHub. ([#540](https://github.com/stickerdaniel/sosie/pull/540) by @stickerdaniel)
- Comments from mails have their line breaks, and the quoted mail is folded. ([#546](https://github.com/stickerdaniel/sosie/pull/546) by @stickerdaniel)
- The header of a comment from a mail has the words "via email" after the time. ([#547](https://github.com/stickerdaniel/sosie/pull/547) by @stickerdaniel)
- A Mac screenshot has the colors that github.com shows. ([#575](https://github.com/stickerdaniel/sosie/pull/575) by @stickerdaniel)
- A PNG with `gAMA`, `cHRM` or `cICP` has the colors that github.com shows. ([#576](https://github.com/stickerdaniel/sosie/pull/576) by @stickerdaniel)
- An image that is too tall for WebP is a PNG, not an error. ([#577](https://github.com/stickerdaniel/sosie/pull/577) by @stickerdaniel)
- An SVG image has the background color of its outer `svg`, such as a dark star chart. ([#580](https://github.com/stickerdaniel/sosie/pull/580) by @stickerdaniel)
- Text in an SVG image has its `letter-spacing`. ([#581](https://github.com/stickerdaniel/sosie/pull/581) by @stickerdaniel)
- An SVG image has its patterns, such as the avatars from contrib.rocks. ([#582](https://github.com/stickerdaniel/sosie/pull/582) by @stickerdaniel)
- A badge from trendshift.io has its text. ([#586](https://github.com/stickerdaniel/sosie/pull/586) by @stickerdaniel)
- A chart from star-history.com has its own font in an SVG image. ([#587](https://github.com/stickerdaniel/sosie/pull/587) by @stickerdaniel)
- A chart from star-history.com has its hand-drawn lines. ([#588](https://github.com/stickerdaniel/sosie/pull/588) by @stickerdaniel)
- Text in an SVG image has the width that its author gave it. ([#589](https://github.com/stickerdaniel/sosie/pull/589) by @stickerdaniel)
- An animated SVG image is drawn as it is 8.5 seconds after its start. ([#669](https://github.com/stickerdaniel/sosie/pull/669) by @stickerdaniel)
- SVG images with `<animate>` or `<animateTransform>` show a moment of their animation. ([#681](https://github.com/stickerdaniel/sosie/pull/681) by @stickerdaniel)
- SVG images read `var()`, and `width`, `height` and the other sides of a shape in CSS. ([#686](https://github.com/stickerdaniel/sosie/pull/686) by @stickerdaniel)
- Text on a path (`<textPath>`) in an SVG image has its letters. ([#687](https://github.com/stickerdaniel/sosie/pull/687) by @stickerdaniel)
- SVG animations start after others, and typing cards have their text. ([#690](https://github.com/stickerdaniel/sosie/pull/690) by @stickerdaniel)
- Emoji in the text of an SVG image are in the image. ([#698](https://github.com/stickerdaniel/sosie/pull/698) by @stickerdaniel)
- SVG images: `paint-order` puts the stroke of a shape or a letter under its fill. ([#715](https://github.com/stickerdaniel/sosie/pull/715) by @stickerdaniel)
- SVG images: a rule with a selector such as `g > rect` or `rect + circle` has an effect. ([#749](https://github.com/stickerdaniel/sosie/pull/749) by @stickerdaniel)
- SVG images: the `font` shorthand in a rule or a `style` has an effect. ([#750](https://github.com/stickerdaniel/sosie/pull/750) by @stickerdaniel)
- A JPEG at half its size or less has the pixels of Chromium and needs less time and memory. ([#755](https://github.com/stickerdaniel/sosie/pull/755) by @stickerdaniel)
- Shapes with a layer blur from Figma have their blur in an SVG, such as in the Vite logo. ([#823](https://github.com/stickerdaniel/sosie/pull/823) by @stickerdaniel)
- Rules for the dark theme inside an SVG have their effect in the dark image. ([#830](https://github.com/stickerdaniel/sosie/pull/830) by @stickerdaniel)
- An SVG shape with `offset-path: path()` is on its line, also in an animation. ([#842](https://github.com/stickerdaniel/sosie/pull/842) by @stickerdaniel)
- Opacity, clips, masks and filters on a part of an SVG text now have an effect. ([#843](https://github.com/stickerdaniel/sosie/pull/843) by @stickerdaniel)
- `sosie preview --file` draws a Markdown file as github.com will show it. ([#866](https://github.com/stickerdaniel/sosie/pull/866) by @stickerdaniel)
- `sosie preview --file` draws images from your disk after `git add`. ([#886](https://github.com/stickerdaniel/sosie/pull/886) by @stickerdaniel)
- `sosie preview --file` keeps the size that an image has in its `style`. ([#890](https://github.com/stickerdaniel/sosie/pull/890) by @stickerdaniel)

### Fixed

- The age of a comment counts calendar days, as on github.com since December 2026. ([#435](https://github.com/stickerdaniel/sosie/pull/435) by @stickerdaniel)
- Arrows and fallback text match GitHub. The warning synthetic-bold-unsupported is gone. ([#437](https://github.com/stickerdaniel/sosie/pull/437) by @stickerdaniel)
- A review with comments on several large files draws instead of failing. ([#440](https://github.com/stickerdaniel/sosie/pull/440) by @stickerdaniel)
- Round letters have the same edge pixels as on GitHub. ([#443](https://github.com/stickerdaniel/sosie/pull/443) by @stickerdaniel)
- On Windows, an update or install removes the files that a stopped run left. ([#454](https://github.com/stickerdaniel/sosie/pull/454) by @stickerdaniel)
- Escapes such as `\n` in the strings of a diff have the same color as on GitHub. ([#460](https://github.com/stickerdaniel/sosie/pull/460) by @stickerdaniel)
- The circle behind a review's icon has the same border as on GitHub. ([#461](https://github.com/stickerdaniel/sosie/pull/461) by @stickerdaniel)
- Line breaks and text directly inside details give no loss warning. ([#464](https://github.com/stickerdaniel/sosie/pull/464) by @stickerdaniel)
- Underlines, emoji, task boxes and table borders are on the same pixels as on GitHub. ([#467](https://github.com/stickerdaniel/sosie/pull/467) by @stickerdaniel)
- The time in the header of an issue comment has an underline, as on github.com. ([#469](https://github.com/stickerdaniel/sosie/pull/469) by @stickerdaniel)
- Round corners, circles and icons have the same edge pixels as on GitHub. ([#472](https://github.com/stickerdaniel/sosie/pull/472) by @stickerdaniel)
- Code in every language GitHub knows draws without a loss warning. ([#480](https://github.com/stickerdaniel/sosie/pull/480) by @stickerdaniel)
- The text of an indented suggested row starts at the same quarter pixel as on GitHub. ([#482](https://github.com/stickerdaniel/sosie/pull/482) by @stickerdaniel)
- Scaled images and the ring of an avatar have the same edge pixels as on GitHub. ([#483](https://github.com/stickerdaniel/sosie/pull/483) by @stickerdaniel)
- Images in a table fit into their column, so a before and after table shows both images. ([#484](https://github.com/stickerdaniel/sosie/pull/484) by @stickerdaniel)
- Symbols such as `✓`, `★`, `①`, `⇒` and `⌘` draw as on GitHub, not as boxes. ([#486](https://github.com/stickerdaniel/sosie/pull/486) by @stickerdaniel)
- The dots, word marks, triangle, label and brackets of a review match GitHub. ([#487](https://github.com/stickerdaniel/sosie/pull/487) by @stickerdaniel)
- An image with `width="100px;"` or `width="50%"` has the size it has on github.com. ([#488](https://github.com/stickerdaniel/sosie/pull/488) by @stickerdaniel)
- Narrow table columns have the exact width they have on github.com. ([#490](https://github.com/stickerdaniel/sosie/pull/490) by @stickerdaniel)
- Tooltips on text and mentions of organizations or Copilot have no loss warning. ([#498](https://github.com/stickerdaniel/sosie/pull/498) by @stickerdaniel)
- Panels in headings have GitHub's text sizes and no loss warning. ([#500](https://github.com/stickerdaniel/sosie/pull/500) by @stickerdaniel)
- Text in a span without a class has no loss warning. ([#516](https://github.com/stickerdaniel/sosie/pull/516) by @stickerdaniel)
- Links from custom autolinks, such as Jira keys, have no loss warning. ([#517](https://github.com/stickerdaniel/sosie/pull/517) by @stickerdaniel)
- An SVG image with a part that sosie cannot draw gives exit 3 and the name of the part. ([#528](https://github.com/stickerdaniel/sosie/pull/528) by @stickerdaniel)
- A gradient in an SVG image has the right colors when a stop has `stop-color:none`. ([#533](https://github.com/stickerdaniel/sosie/pull/533) by @stickerdaniel)
- SVG text is bold and italic also when its font is unknown. ([#537](https://github.com/stickerdaniel/sosie/pull/537) by @stickerdaniel)
- A JPEG with CMYK colors, such as one from a print shop, has the right colors. ([#541](https://github.com/stickerdaniel/sosie/pull/541) by @stickerdaniel)
- Lines under links have the same gaps at descenders as on github.com. ([#544](https://github.com/stickerdaniel/sosie/pull/544) by @stickerdaniel)
- Symbols such as `⌖`, `⊞`, `◷`, `➜`, `❯` and `✗` are symbols, not boxes. ([#566](https://github.com/stickerdaniel/sosie/pull/566) by @stickerdaniel)
- A mention stays on one line, as on GitHub. ([#567](https://github.com/stickerdaniel/sosie/pull/567) by @stickerdaniel)
- A heading with an emoji has the same height as on GitHub. ([#568](https://github.com/stickerdaniel/sosie/pull/568) by @stickerdaniel)
- Table columns with inline code are as wide as on GitHub. ([#569](https://github.com/stickerdaniel/sosie/pull/569) by @stickerdaniel)
- The vertical lines of a table end at its bottom line. ([#570](https://github.com/stickerdaniel/sosie/pull/570) by @stickerdaniel)
- A description with ten Retina screenshots has all of them, before only three. ([#574](https://github.com/stickerdaniel/sosie/pull/574) by @stickerdaniel)
- An image with a side of up to 16,384 px is drawn, before up to 4,096 px. ([#578](https://github.com/stickerdaniel/sosie/pull/578) by @stickerdaniel)
- A crafted SVG image with hidden or repeated parts no longer keeps a render busy. ([#579](https://github.com/stickerdaniel/sosie/pull/579) by @stickerdaniel)
- SVG text that is split with `dx`, `dy` or `tspan` has the right gaps between letters. ([#583](https://github.com/stickerdaniel/sosie/pull/583) by @stickerdaniel)
- An SVG inside an SVG image has the right size without a `viewBox`. ([#584](https://github.com/stickerdaniel/sosie/pull/584) by @stickerdaniel)
- A `use` in an SVG image is no longer missing when it has a clip or a mask. ([#585](https://github.com/stickerdaniel/sosie/pull/585) by @stickerdaniel)
- Small headings at the start of a list item have the same height on the page as on GitHub. ([#597](https://github.com/stickerdaniel/sosie/pull/597) by @stickerdaniel)
- The lines of text in a kbd follow its align attribute, as on GitHub. ([#598](https://github.com/stickerdaniel/sosie/pull/598) by @stickerdaniel)
- Plain items between tasks keep their paragraphs, quotes and margins on issue pages. ([#599](https://github.com/stickerdaniel/sosie/pull/599) by @stickerdaniel)
- On Windows, `install.ps1` waits up to 30 seconds for a free local port. ([#600](https://github.com/stickerdaniel/sosie/pull/600) by @stickerdaniel)
- Italic and bold italic monospace text in SVG images is slanted. ([#602](https://github.com/stickerdaniel/sosie/pull/602) by @stickerdaniel)
- The text of a link with an emoji or code in a heading is as high as on github.com. ([#606](https://github.com/stickerdaniel/sosie/pull/606) by @stickerdaniel)
- Text in SVG images has the browser's size for font size keywords and monospace. ([#607](https://github.com/stickerdaniel/sosie/pull/607) by @stickerdaniel)
- `sosie update` works after an install from a PowerShell window with administrator rights. ([#629](https://github.com/stickerdaniel/sosie/pull/629) by @stickerdaniel)
- The background of inline code ends in the same column as on github.com. ([#632](https://github.com/stickerdaniel/sosie/pull/632) by @stickerdaniel)
- Inline code has the background color of github.com, in dark and on gray table rows. ([#633](https://github.com/stickerdaniel/sosie/pull/633) by @stickerdaniel)
- A pull request description that ends with tasks is as high as on github.com. ([#634](https://github.com/stickerdaniel/sosie/pull/634) by @stickerdaniel)
- Letters after a `tspan` in an SVG image are in the same place as in the browser. ([#637](https://github.com/stickerdaniel/sosie/pull/637) by @stickerdaniel)
- A link name or a paragraph in a heading gives no loss warning, and tables can be centered. ([#639](https://github.com/stickerdaniel/sosie/pull/639) by @stickerdaniel)
- Centered code on the page of a file stands where GitHub puts it. ([#641](https://github.com/stickerdaniel/sosie/pull/641) by @stickerdaniel)
- Dashes with `pathLength` in an SVG image are as long as in the browser. ([#646](https://github.com/stickerdaniel/sosie/pull/646) by @stickerdaniel)
- Text in SVG images with `dominant-baseline` is in the same row as in the browser. ([#647](https://github.com/stickerdaniel/sosie/pull/647) by @stickerdaniel)
- An SVG image or a page with thousands of attributes in one tag no longer blocks a render. ([#653](https://github.com/stickerdaniel/sosie/pull/653) by @stickerdaniel)
- Text in an `a` without `href` has the color of the text around it, not of a link. ([#655](https://github.com/stickerdaniel/sosie/pull/655) by @stickerdaniel)
- An SVG image or a page with endless copies of open tags no longer fills the memory. ([#663](https://github.com/stickerdaniel/sosie/pull/663) by @stickerdaniel)
- An SVG image with strokes on hugely magnified curves no longer takes many seconds. ([#665](https://github.com/stickerdaniel/sosie/pull/665) by @stickerdaniel)
- Scaled images with an odd width or height are as sharp as on GitHub. ([#679](https://github.com/stickerdaniel/sosie/pull/679) by @stickerdaniel)
- Image emoji such as `:octocat:` have the size of the text, as on GitHub. ([#682](https://github.com/stickerdaniel/sosie/pull/682) by @stickerdaniel)
- A blur in an SVG image has the pixels of Chromium. ([#693](https://github.com/stickerdaniel/sosie/pull/693) by @stickerdaniel)
- A blur in an SVG image has the colors of Chromium. ([#695](https://github.com/stickerdaniel/sosie/pull/695) by @stickerdaniel)
- SVG images have the same smooth edges on shapes, clips and thin frames as in Chromium. ([#699](https://github.com/stickerdaniel/sosie/pull/699) by @stickerdaniel)
- A path with thousands of crossing lines in an SVG image ends sooner at the work limit. ([#709](https://github.com/stickerdaniel/sosie/pull/709) by @stickerdaniel)
- Letters in SVG text with a gradient, stroke or turn have the edges of Chromium. ([#710](https://github.com/stickerdaniel/sosie/pull/710) by @stickerdaniel)
- SVG shapes across the edge of an image or a clip have the edges of Chromium. ([#712](https://github.com/stickerdaniel/sosie/pull/712) by @stickerdaniel)
- SVG text with a `textLength` counts a ligature, an accent or an emoji as one letter. ([#714](https://github.com/stickerdaniel/sosie/pull/714) by @stickerdaniel)
- SVG images: a gradient on a curved shape has the colors of Chromium. ([#716](https://github.com/stickerdaniel/sosie/pull/716) by @stickerdaniel)
- SVG images: the sides and corners of shapes have the pixels of Chromium. ([#718](https://github.com/stickerdaniel/sosie/pull/718) by @stickerdaniel)
- SVG images: curves in lines of at most 1 px have the pixels of Chromium. ([#721](https://github.com/stickerdaniel/sosie/pull/721) by @stickerdaniel)
- SVG images: a PNG or JPEG in them has the pixels of Chromium. ([#723](https://github.com/stickerdaniel/sosie/pull/723) by @stickerdaniel)
- SVG images: strokes, dashes and turned round shapes have the pixels of Chromium. ([#727](https://github.com/stickerdaniel/sosie/pull/727) by @stickerdaniel)
- SVG images: clips have the sharp sides of Chromium. ([#733](https://github.com/stickerdaniel/sosie/pull/733) by @stickerdaniel)
- JPEG images have the pixels of Chromium. ([#735](https://github.com/stickerdaniel/sosie/pull/735) by @stickerdaniel)
- JPEG and PNG photos with an EXIF orientation are upright. ([#743](https://github.com/stickerdaniel/sosie/pull/743) by @stickerdaniel)
- A pattern in an SVG image repeats like in Chromium, without a missing column of pixels. ([#744](https://github.com/stickerdaniel/sosie/pull/744) by @stickerdaniel)
- A photo with an EXIF orientation is decoded once for all its places. ([#747](https://github.com/stickerdaniel/sosie/pull/747) by @stickerdaniel)
- SVG images: groups in a clip and the regions of masks have the sides of Chromium. ([#748](https://github.com/stickerdaniel/sosie/pull/748) by @stickerdaniel)
- The columns of a scaled image are at the same places as in Chromium. ([#753](https://github.com/stickerdaniel/sosie/pull/753) by @stickerdaniel)
- A photo with an EXIF resolution has the box of Chromium, such as half the size at 144 dpi. ([#754](https://github.com/stickerdaniel/sosie/pull/754) by @stickerdaniel)
- SVG images: numbers in paths, points and transforms have the values of Chromium. ([#761](https://github.com/stickerdaniel/sosie/pull/761) by @stickerdaniel)
- Turned shapes in nested SVG groups have the same sides as in Chromium. ([#766](https://github.com/stickerdaniel/sosie/pull/766) by @stickerdaniel)
- SVG images: polygons draw when their points have no space before a minus sign. ([#768](https://github.com/stickerdaniel/sosie/pull/768) by @stickerdaniel)
- SVG images: transforms and view boxes with no space before a minus sign work. ([#769](https://github.com/stickerdaniel/sosie/pull/769) by @stickerdaniel)
- Boxes of linked code are 240 px high at most, as on github.com. ([#774](https://github.com/stickerdaniel/sosie/pull/774) by @stickerdaniel)
- Boxes of linked code have 8 px above and below them in quotes and alerts. ([#775](https://github.com/stickerdaniel/sosie/pull/775) by @stickerdaniel)
- An SVG with a `viewBox` of zero width or height is empty, as in Chromium. ([#777](https://github.com/stickerdaniel/sosie/pull/777) by @stickerdaniel)
- Half circles in an SVG have the same sides as in Chromium. ([#778](https://github.com/stickerdaniel/sosie/pull/778) by @stickerdaniel)
- Round shapes in SVG groups with `opacity` or a `mask` have the sides of Chromium. ([#781](https://github.com/stickerdaniel/sosie/pull/781) by @stickerdaniel)
- An SVG with only one side and the aspect ratio `none` is as large as in Chromium. ([#784](https://github.com/stickerdaniel/sosie/pull/784) by @stickerdaniel)
- A draft names why GitHub refused it, such as a used-up limit, as a link does. ([#785](https://github.com/stickerdaniel/sosie/pull/785) by @stickerdaniel)
- Turned round shapes in an SVG have the sides of Chromium after a `translate`. ([#787](https://github.com/stickerdaniel/sosie/pull/787) by @stickerdaniel)
- Turned SVG shapes with `S` or `T` in their path have the sides of Chromium. ([#789](https://github.com/stickerdaniel/sosie/pull/789) by @stickerdaniel)
- An SVG in an `<image>` is empty when a side of its size is under half a pixel. ([#790](https://github.com/stickerdaniel/sosie/pull/790) by @stickerdaniel)
- SVG dashes and stroke widths with a unit or a percentage are those of Chromium. ([#791](https://github.com/stickerdaniel/sosie/pull/791) by @stickerdaniel)
- SVG path arcs have the edges of Chromium where the last bit of a sine decides. ([#792](https://github.com/stickerdaniel/sosie/pull/792) by @stickerdaniel)
- Skewed SVG patterns have the edges of Chromium. ([#793](https://github.com/stickerdaniel/sosie/pull/793) by @stickerdaniel)
- An SVG without a `viewBox` and with a size in percent has the scale of Chromium. ([#794](https://github.com/stickerdaniel/sosie/pull/794) by @stickerdaniel)
- Turned shapes in SVG groups with `transform-box: fill-box` have the sides of Chromium. ([#800](https://github.com/stickerdaniel/sosie/pull/800) by @stickerdaniel)
- A `clipPath` in shares of its shape has the `transform` of Chromium. ([#801](https://github.com/stickerdaniel/sosie/pull/801) by @stickerdaniel)
- SVG images with a transform on their outer element are where Chromium has them. ([#803](https://github.com/stickerdaniel/sosie/pull/803) by @stickerdaniel)
- SVG text keeps its size and spacing after an invalid value, such as `30` in a rule. ([#805](https://github.com/stickerdaniel/sosie/pull/805) by @stickerdaniel)
- Rectangles drawn as a path have the edge pixels of GitHub under a soft clip. ([#809](https://github.com/stickerdaniel/sosie/pull/809) by @stickerdaniel)
- In an SVG, the font weights bolder and lighter have the same steps as on GitHub. ([#810](https://github.com/stickerdaniel/sosie/pull/810) by @stickerdaniel)
- In an SVG, `!important` wins over other rules and over an animation, as on GitHub. ([#811](https://github.com/stickerdaniel/sosie/pull/811) by @stickerdaniel)
- On a file page, an h6 has the text position and the height of github.com. ([#812](https://github.com/stickerdaniel/sosie/pull/812) by @stickerdaniel)
- Rectangles drawn as a path have the edge pixels of GitHub in a masked layer. ([#817](https://github.com/stickerdaniel/sosie/pull/817) by @stickerdaniel)
- Tasks inside a task break their lines where GitHub breaks them. ([#819](https://github.com/stickerdaniel/sosie/pull/819) by @stickerdaniel)
- Under a clip path at whole pixels, narrow bars in an SVG have the edge rows of GitHub. ([#821](https://github.com/stickerdaniel/sosie/pull/821) by @stickerdaniel)
- Blurred SVG shapes keep their color at the edge of the image and of the filter region. ([#829](https://github.com/stickerdaniel/sosie/pull/829) by @stickerdaniel)
- An SVG image that is not valid XML is a broken image, as on GitHub, and adds a warning. ([#833](https://github.com/stickerdaniel/sosie/pull/833) by @stickerdaniel)
- An inner SVG with a clip, a mask or a blur is cut only at that clip. ([#838](https://github.com/stickerdaniel/sosie/pull/838) by @stickerdaniel)
- An inner SVG with a visible `overflow` is no longer cut at its box. ([#839](https://github.com/stickerdaniel/sosie/pull/839) by @stickerdaniel)
- A clip, mask or filter on a use with x or y is in its place. ([#840](https://github.com/stickerdaniel/sosie/pull/840) by @stickerdaniel)
- Rules, paragraphs, lists and headings inside an `em`, a `del` or a link look as on GitHub. ([#844](https://github.com/stickerdaniel/sosie/pull/844) by @stickerdaniel)
- The tick of a checked task is in the same pixel row as on GitHub at every page height. ([#845](https://github.com/stickerdaniel/sosie/pull/845) by @stickerdaniel)
- An emoji in italic text leans like the letters around it. ([#846](https://github.com/stickerdaniel/sosie/pull/846) by @stickerdaniel)
- The underline of a link is behind an emoji in the link, as on GitHub. ([#847](https://github.com/stickerdaniel/sosie/pull/847) by @stickerdaniel)
- Gradients, clips and masks on SVG text are in place when a letter reaches past its width. ([#848](https://github.com/stickerdaniel/sosie/pull/848) by @stickerdaniel)
- A line breaks between an emoji such as ⚠️ and the word or code after it, as on GitHub. ([#850](https://github.com/stickerdaniel/sosie/pull/850) by @stickerdaniel)
- The bullet of a list item that starts with a table is in the same place as on GitHub. ([#851](https://github.com/stickerdaniel/sosie/pull/851) by @stickerdaniel)
- In a pull request description, long lines in a linked code box wrap as on GitHub. ([#852](https://github.com/stickerdaniel/sosie/pull/852) by @stickerdaniel)
- A mention in a quote, a footnote or an h6 has the color of normal text, as on GitHub. ([#853](https://github.com/stickerdaniel/sosie/pull/853) by @stickerdaniel)
- An image in an SVG without a width or a height has its natural size. ([#857](https://github.com/stickerdaniel/sosie/pull/857) by @stickerdaniel)
- `sosie preview` and `sosie resolve` load images uploaded to GitHub in a `<picture>`. ([#858](https://github.com/stickerdaniel/sosie/pull/858) by @stickerdaniel)
- Formulas break and sit in lists, headings and tables as on github.com before math loads. ([#864](https://github.com/stickerdaniel/sosie/pull/864) by @stickerdaniel)
- In a wrapped key, the letters are over the frame of a key inside it, as on GitHub. ([#875](https://github.com/stickerdaniel/sosie/pull/875) by @stickerdaniel)
- A rule at the start of a list item is beside its bullet, as on GitHub. ([#878](https://github.com/stickerdaniel/sosie/pull/878) by @stickerdaniel)
- A `clip-path` on a `clipPath`, or on a shape in it, now has an effect. ([#882](https://github.com/stickerdaniel/sosie/pull/882) by @stickerdaniel)
- A paragraph in the title of a panel is below the title, as on GitHub. ([#883](https://github.com/stickerdaniel/sosie/pull/883) by @stickerdaniel)
- The mention of a team is bold in the text color, as on GitHub. ([#885](https://github.com/stickerdaniel/sosie/pull/885) by @stickerdaniel)

### Performance

- `sosie preview` and `sosie resolve` of a text with many images take less time. ([#489](https://github.com/stickerdaniel/sosie/pull/489) by @stickerdaniel)
- Long task lists draw in linear time, 96 % faster for 32,000 tasks. ([#496](https://github.com/stickerdaniel/sosie/pull/496) by @stickerdaniel)
- `sosie render` is faster: 33 % for a short comment with emoji, 16 % for five screenshots. ([#571](https://github.com/stickerdaniel/sosie/pull/571) by @stickerdaniel)
- Filled areas draw faster, a long review takes 13 % less time. ([#572](https://github.com/stickerdaniel/sosie/pull/572) by @stickerdaniel)
- Text without pictures packs faster, and the WebP of a long review is up to 15 % smaller. ([#573](https://github.com/stickerdaniel/sosie/pull/573) by @stickerdaniel)
- SVG images with many translucent shapes draw faster, and large ones are no longer blank. ([#591](https://github.com/stickerdaniel/sosie/pull/591) by @stickerdaniel)
- An SVG in a README has one drawing for both themes instead of up to four. ([#824](https://github.com/stickerdaniel/sosie/pull/824) by @stickerdaniel)
- A comment with thousands of classes on one element is drawn in less than a second. ([#832](https://github.com/stickerdaniel/sosie/pull/832) by @stickerdaniel)
- Large blurs in SVG images draw faster, the Vite logo takes 26 % less time. ([#834](https://github.com/stickerdaniel/sosie/pull/834) by @stickerdaniel)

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

[0.7.0]: https://github.com/stickerdaniel/sosie/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/stickerdaniel/sosie/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/stickerdaniel/sosie/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/stickerdaniel/sosie/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/stickerdaniel/sosie/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/stickerdaniel/sosie/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/stickerdaniel/sosie/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/stickerdaniel/sosie/releases/tag/v0.1.0
