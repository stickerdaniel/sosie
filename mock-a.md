# sosie

GitHub comments as images, without a browser.

[![release](https://img.shields.io/github/v/release/stickerdaniel/sosie?sort=semver)](https://github.com/stickerdaniel/sosie/releases/latest)
[![ci](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml?query=branch%3Amain)
[![license Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

sosie draws issue comments, review threads and whole reviews the way github.com draws them, in light and dark. One binary does it, with no Chromium and no screenshots. An agent can check its comment as an image before it posts it, or send you the image and post after your OK.

<table>
<tr><td colspan="2"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/hero-dark.webp"><img src="docs/readme/hero-light.webp" width="100%" alt="A review comment with a suggested change, drawn by sosie"></picture></td></tr>
<tr><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="https://sosie.page/renders/issue-comment-390-dark.webp"><img src="https://sosie.page/renders/issue-comment-390-light.webp" width="100%" alt="An issue comment"></picture><br><sub>Issue comment</sub></td><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="https://sosie.page/renders/pull-request-comment-390-dark.webp"><img src="https://sosie.page/renders/pull-request-comment-390-light.webp" width="100%" alt="A pull request comment"></picture><br><sub>Pull request comment</sub></td></tr>
<tr><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="https://sosie.page/renders/review-comment-390-dark.webp"><img src="https://sosie.page/renders/review-comment-390-light.webp" width="100%" alt="A review comment"></picture><br><sub>Review thread</sub></td><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="https://sosie.page/renders/markdown-body-390-dark.webp"><img src="https://sosie.page/renders/markdown-body-390-light.webp" width="100%" alt="A Markdown body"></picture><br><sub>Markdown</sub></td></tr>
<tr><td colspan="2"><picture><source media="(prefers-color-scheme: dark)" srcset="https://sosie.page/renders/metric-chart-814-dark.webp"><img src="https://sosie.page/renders/metric-chart-814-light.webp" width="100%" alt="Before and after bars"></picture><br><sub>Charts</sub></td></tr>
</table>

## Install

On macOS and Linux:

```sh
curl -fsSL https://sosie.page/install | sh
```

On Windows, in PowerShell:

```powershell
irm https://sosie.page/install.ps1 | iex
```

Archives for each platform are on the [releases page](https://github.com/stickerdaniel/sosie/releases/latest).

## Quick start

Draw a posted review comment from its link:

```sh
export GH_TOKEN=$(gh auth token)
sosie resolve \
  "https://github.com/stickerdaniel/sosie-canary/pull/14#discussion_r4767159498" \
  thread.json
sosie render thread.json thread --width 1011
```

`render` writes `thread-light.webp` and `thread-dark.webp`.

To see a comment before you post it, write it as a spec:

```json
{
  "repo": "owner/name",
  "issue": 1,
  "body": "Looks good to me :rocket:",
  "preview": { "author_association": "OWNER" }
}
```

```sh
sosie resolve spec.json comment.json
sosie render comment.json comment
```

## Commands

| Command | Does |
| --- | --- |
| `sosie resolve <spec.json or link> <resolved.json>` | Gets GitHub's HTML for a draft or a posted comment |
| `sosie render <resolved.json> <out-prefix>` | Draws the light and dark image, offline |
| `sosie chart <metrics.json> <out-prefix>` | Draws before and after numbers as bars |
| `sosie explain <resolved.json>` | Prints the layout and its warnings as JSON |

`sosie <command> --help` lists the options and exit codes. [`examples`](examples) holds a sample input for each command.

## Learn more

- [sosie.page](https://sosie.page) shows each kind of render.
- [SPEC.md](SPEC.md#coverage) lists every element sosie draws.
- [CONTRIBUTING.md](CONTRIBUTING.md) explains the checks. [SECURITY.md](SECURITY.md) explains how to report a vulnerability.

## License

[Apache-2.0](LICENSE)
