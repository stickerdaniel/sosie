# Gallery

Each pair shows a comment captured from github.com in Chromium 141.0.7390.37 on the left and sosie's render of the same HTML on the right. GitHub shows the dark images when your system uses a dark theme. Each image links to its light version at full size.

`node tools/gallery.mjs --check <sosie binary>` runs in CI: it renders every sosie image again and requires the same bytes, and it requires each Chromium image to equal its file in the pinned capture bundle. [`gallery/manifest.json`](gallery/manifest.json) names the fixture and the width of each entry.

## Comments at 800 px

<table>
<tr><th width="50%">github.com</th><th width="50%">sosie</th></tr>
<tr><td colspan="2"><b>Issue comment, wrapped prose</b></td></tr>
<tr>
<td><a href="gallery/m02-prose-wrap-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m02-prose-wrap-800-dark-chromium.png"><img src="gallery/m02-prose-wrap-800-light-chromium.png" width="488" alt="Issue comment, wrapped prose, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m02-prose-wrap-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m02-prose-wrap-800-dark-sosie.png"><img src="gallery/m02-prose-wrap-800-light-sosie.png" width="488" alt="Issue comment, wrapped prose, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Issue comment, typed emoji</b></td></tr>
<tr>
<td><a href="gallery/m12-emoji-typed-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m12-emoji-typed-800-dark-chromium.png"><img src="gallery/m12-emoji-typed-800-light-chromium.png" width="488" alt="Issue comment, typed emoji, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m12-emoji-typed-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m12-emoji-typed-800-dark-sosie.png"><img src="gallery/m12-emoji-typed-800-light-sosie.png" width="488" alt="Issue comment, typed emoji, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Issue comment, mention</b></td></tr>
<tr>
<td><a href="gallery/m09-mention-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m09-mention-800-dark-chromium.png"><img src="gallery/m09-mention-800-light-chromium.png" width="488" alt="Issue comment, mention, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m09-mention-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m09-mention-800-dark-sosie.png"><img src="gallery/m09-mention-800-light-sosie.png" width="488" alt="Issue comment, mention, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Issue comment, nested quotes</b></td></tr>
<tr>
<td><a href="gallery/m29-blockquote-nested-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m29-blockquote-nested-800-dark-chromium.png"><img src="gallery/m29-blockquote-nested-800-light-chromium.png" width="488" alt="Issue comment, nested quotes, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m29-blockquote-nested-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m29-blockquote-nested-800-dark-sosie.png"><img src="gallery/m29-blockquote-nested-800-light-sosie.png" width="488" alt="Issue comment, nested quotes, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Issue comment, TypeScript block</b></td></tr>
<tr>
<td><a href="gallery/m35-typescript-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m35-typescript-800-dark-chromium.png"><img src="gallery/m35-typescript-800-light-chromium.png" width="488" alt="Issue comment, TypeScript block, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m35-typescript-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m35-typescript-800-dark-sosie.png"><img src="gallery/m35-typescript-800-light-sosie.png" width="488" alt="Issue comment, TypeScript block, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Pull request comment, bold and italic</b></td></tr>
<tr>
<td><a href="gallery/m05-strong-em-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m05-strong-em-800-dark-chromium.png"><img src="gallery/m05-strong-em-800-light-chromium.png" width="416" alt="Pull request comment, bold and italic, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m05-strong-em-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m05-strong-em-800-dark-sosie.png"><img src="gallery/m05-strong-em-800-light-sosie.png" width="416" alt="Pull request comment, bold and italic, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Pull request comment, nested lists</b></td></tr>
<tr>
<td><a href="gallery/m22-nested-ol-ul-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m22-nested-ol-ul-800-dark-chromium.png"><img src="gallery/m22-nested-ol-ul-800-light-chromium.png" width="416" alt="Pull request comment, nested lists, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m22-nested-ol-ul-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m22-nested-ol-ul-800-dark-sosie.png"><img src="gallery/m22-nested-ol-ul-800-light-sosie.png" width="416" alt="Pull request comment, nested lists, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Pull request comment, Rust block</b></td></tr>
<tr>
<td><a href="gallery/m34-rust-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m34-rust-800-dark-chromium.png"><img src="gallery/m34-rust-800-light-chromium.png" width="416" alt="Pull request comment, Rust block, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m34-rust-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m34-rust-800-dark-sosie.png"><img src="gallery/m34-rust-800-light-sosie.png" width="416" alt="Pull request comment, Rust block, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Pull request comment, release notes</b></td></tr>
<tr>
<td><a href="gallery/m55-release-notes-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m55-release-notes-800-dark-chromium.png"><img src="gallery/m55-release-notes-800-light-chromium.png" width="416" alt="Pull request comment, release notes, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m55-release-notes-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m55-release-notes-800-dark-sosie.png"><img src="gallery/m55-release-notes-800-light-sosie.png" width="416" alt="Pull request comment, release notes, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Pull request comment, headings and a list</b></td></tr>
<tr>
<td><a href="gallery/m57-bug-report-800-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m57-bug-report-800-dark-chromium.png"><img src="gallery/m57-bug-report-800-light-chromium.png" width="416" alt="Pull request comment, headings and a list, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m57-bug-report-800-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m57-bug-report-800-dark-sosie.png"><img src="gallery/m57-bug-report-800-light-sosie.png" width="416" alt="Pull request comment, headings and a list, drawn by sosie"></picture></a></td>
</tr>
</table>

## Comments at 390 px, the phone width

<table>
<tr><th width="50%">github.com</th><th width="50%">sosie</th></tr>
<tr><td colspan="2"><b>Issue comment with a Python block</b></td></tr>
<tr>
<td><a href="gallery/m36-python-390-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m36-python-390-dark-chromium.png"><img src="gallery/m36-python-390-light-chromium.png" width="358" alt="Issue comment with a Python block, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m36-python-390-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m36-python-390-dark-sosie.png"><img src="gallery/m36-python-390-light-sosie.png" width="358" alt="Issue comment with a Python block, drawn by sosie"></picture></a></td>
</tr>
<tr><td colspan="2"><b>Pull request comment with release notes</b></td></tr>
<tr>
<td><a href="gallery/m55-release-notes-390-light-chromium.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m55-release-notes-390-dark-chromium.png"><img src="gallery/m55-release-notes-390-light-chromium.png" width="358" alt="Pull request comment with release notes, captured from github.com in Chromium"></picture></a></td>
<td><a href="gallery/m55-release-notes-390-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/m55-release-notes-390-dark-sosie.png"><img src="gallery/m55-release-notes-390-light-sosie.png" width="358" alt="Pull request comment with release notes, drawn by sosie"></picture></a></td>
</tr>
</table>

## Charts

A chart imitates no GitHub page, so no Chromium capture stands beside it.

Metric bars at the default width, 978 px:

<a href="gallery/chart-978-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/chart-978-dark-sosie.png"><img src="gallery/chart-978-light-sosie.png" width="978" alt="Metric bars at the default width, drawn by sosie"></picture></a>

Metric bars at the narrowest width, 646 px:

<a href="gallery/chart-646-light-sosie.png"><picture><source media="(prefers-color-scheme: dark)" srcset="gallery/chart-646-dark-sosie.png"><img src="gallery/chart-646-light-sosie.png" width="646" alt="Metric bars at the narrowest width, drawn by sosie"></picture></a>
