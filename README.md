# sosie

Render GitHub issues, pull requests, comments and reviews as images, so maintainers get the contributions they wish for.

[![release](https://img.shields.io/github/v/release/stickerdaniel/sosie?sort=semver)](https://github.com/stickerdaniel/sosie/releases/latest)
[![ci](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml?query=branch%3Amain)
[![license Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

Agents show contributors a draft exactly as GitHub will show it, before they post. Pull requests carry before and after charts for the numbers they change. sosie is a single Rust binary and needs no browser.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/banner/banner-dark.webp">
    <img src="docs/banner/banner-light.webp" width="100%" alt="An issue comment, a pull request comment and a review comment, each drawn by sosie">
  </picture>
</p>

## Install

```sh
npx skills add stickerdaniel/sosie
```

This adds the [sosie skill](skills/sosie/SKILL.md) to your agent.

## Ask your agent

`sosie preview` shows a reply before it is posted:

```text
Reply to issue 12 in owner/name. Show me a sosie preview before you post.
```

`sosie preview body.md --repo owner/name` draws the body of a new issue or pull request before it exists:

```text
Draft a new issue in owner/name about the failing build.
Show me a sosie preview of the body before you open it.
```

`sosie resolve` and `sosie render` turn a posted review comment into a PNG for Slack or email:

```text
Render this review comment as a PNG with sosie:
https://github.com/owner/name/pull/3#discussion_r4
```

`sosie chart` draws the numbers of a pull request as bars:

```text
Draw the build time before and after this PR as bars with sosie chart.
```

## Manual install

Interactive installs:

On macOS and Linux:

```sh
curl -fsSL https://sosie.page/install | sh
```

On Windows, in PowerShell:

```powershell
irm https://sosie.page/install.ps1 | iex
```

Update this install to the latest stable release with [`sosie update`](docs/install.md#update).

Archives for each platform are on the [releases page](https://github.com/stickerdaniel/sosie/releases/latest). A manual install and a build from source: [docs/install.md](docs/install.md).

<details>
<summary><b>Run the CLI by hand</b></summary>

Let's draw a sample comment from [`examples/comment`](examples/comment) as a WebP image. `render` works offline and needs no token.

On macOS and Linux:

```sh
curl -fsSL https://github.com/stickerdaniel/sosie/raw/main/examples/comment/resolved.json \
  | sosie render - comment
```

On Windows:

```powershell
curl.exe -fLO https://github.com/stickerdaniel/sosie/raw/main/examples/comment/resolved.json
sosie render resolved.json comment
```

`render` writes `comment-light.webp` and `comment-dark.webp`.

`resolve` reads GitHub with a token in `GH_TOKEN`. Draw a comment from its link, with the GitHub CLI signed in:

```sh
export GH_TOKEN=$(gh auth token)
sosie resolve \
  "https://github.com/stickerdaniel/sosie-canary/pull/14#discussion_r4767159498" - \
  | sosie render - thread --width 1011
```

To see a comment before you post it, save its Markdown as `body.md`:

```sh
sosie preview body.md --repo owner/name --issue 1 --author-association OWNER
```

To see a README before you push it, name its path in the repository:

```sh
sosie preview README.md --repo owner/name --file README.md
```

A new image is in the drawing after `git add`.

`preview` sends the body to GitHub's Markdown API and posts nothing. It prints the paths of the light and dark image in a new `sosie-preview-N` directory in the system temp directory.

</details>

## Commands

| Command | Does |
| --- | --- |
| `sosie preview <input>` | Draws a draft, file or link in light and dark in one step |
| `sosie resolve <link> -` | Prints GitHub's HTML for a link or spec.json as JSON |
| `sosie render - <out-prefix>` | Draws that JSON as a light and a dark image, offline |
| `sosie chart <metrics.json> <out-prefix>` | Draws before and after numbers as bars |
| `sosie explain -` | Prints the layout of that JSON and its warnings |

`-` is standard input or output, so you can pipe `resolve` into `render`. A file path works in its place, and Windows PowerShell 5.1 needs one: its pipe loses characters outside ASCII.

`sosie <command> --help` lists the options and exit codes. [`examples`](examples) holds a sample input for each command.

## License

[Apache-2.0](LICENSE)
