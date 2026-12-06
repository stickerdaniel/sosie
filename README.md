# sosie

GitHub comments as images, without a browser.

[![release](https://img.shields.io/github/v/release/stickerdaniel/sosie?sort=semver)](https://github.com/stickerdaniel/sosie/releases/latest)
[![ci](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml?query=branch%3Amain)
[![license Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

sosie draws issue comments, review threads and whole reviews the way github.com draws them, in light and dark. One binary does it, with no Chromium and no screenshots. An agent can check its comment as an image before it posts it, or send you the image and post after your OK.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/banner/banner-dark.webp">
    <img src="docs/banner/banner-light.webp" width="830" alt="An issue comment, a pull request comment and a review comment, each drawn by sosie">
  </picture>
</p>

## Install

On macOS and Linux:

```sh
curl -fsSL https://sosie.page/install | sh
```

On Windows, in PowerShell:

```powershell
irm https://sosie.page/install.ps1 | iex
```

Archives for each platform are on the [releases page](https://github.com/stickerdaniel/sosie/releases/latest). Checksums, a manual install and a build from source: [docs/install.md](docs/install.md).

## Quick start

`resolve` reads GitHub with a token in `GH_TOKEN`. With the GitHub CLI signed in, in a POSIX shell:

```sh
export GH_TOKEN=$(gh auth token)
```

Draw a posted review comment from its link:

```sh
sosie resolve \
  "https://github.com/stickerdaniel/sosie-canary/pull/14#discussion_r4767159498" \
  thread.json
sosie render thread.json thread --width 1011
```

`render` writes `thread-light.webp` and `thread-dark.webp`.

To see a comment before you post it, save it as `spec.json`, with your repository and issue number in place of `owner/name` and `1`:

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
- [CONTRIBUTING.md](.github/CONTRIBUTING.md) explains the checks.
- Report a bug with an [issue form](https://github.com/stickerdaniel/sosie/issues/new/choose) and a vulnerability as [SECURITY.md](.github/SECURITY.md) describes.

## License

[Apache-2.0](LICENSE)
