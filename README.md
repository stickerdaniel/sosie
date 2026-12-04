# sosie

[![ci](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/stickerdaniel/sosie/actions/workflows/ci.yml?query=branch%3Amain)
[![release](https://img.shields.io/github/v/release/stickerdaniel/sosie?sort=semver)](https://github.com/stickerdaniel/sosie/releases/latest)
[![license Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

sosie draws GitHub comments, review threads and whole reviews as github.com shows them, in light and dark, without a browser. An agent can check its comment as an image before it posts it.

[sosie.page](https://sosie.page) shows each kind of render that sosie draws.

## Install

The [v0.3.0 release](https://github.com/stickerdaniel/sosie/releases/tag/v0.3.0) holds one archive per platform. On an Apple silicon Mac:

```sh
curl -fsSLO https://github.com/stickerdaniel/sosie/releases/download/v0.3.0/sosie-0.3.0-darwin-arm64.tar.gz
tar -xzf sosie-0.3.0-darwin-arm64.tar.gz
sudo mkdir -p /usr/local/bin
sudo mv sosie-0.3.0-darwin-arm64/sosie /usr/local/bin/
sosie --version
```

| Platform | Archive |
| --- | --- |
| macOS, Apple silicon | `sosie-0.3.0-darwin-arm64.tar.gz` |
| macOS, Intel | `sosie-0.3.0-darwin-x64.tar.gz` |
| Linux x86-64, glibc 2.35 or newer | `sosie-0.3.0-linux-x64.tar.gz` |
| Linux arm64, glibc 2.35 or newer | `sosie-0.3.0-linux-arm64.tar.gz` |
| Windows x86-64 | `sosie-0.3.0-win32-x64.zip` |

The release lists each archive's SHA-256 in `SHA256SUMS`, and GitHub attests each archive's build. To build from source with Rust and Cargo:

```sh
cargo install --git https://github.com/stickerdaniel/sosie --tag v0.3.0 --locked sosie-cli
```

## Example

In a clone of this repository:

```sh
sosie render examples/comment/resolved.json comment
```

The command writes `comment-light.webp` and `comment-dark.webp`:

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/comment-dark.webp"><img src="docs/readme/comment-light.webp" width="488" alt="An issue comment with typed emoji and greetings in Chinese, Arabic and Hebrew, drawn by sosie"></picture>

## Commands

| Command | Arguments | Options and defaults | Prints |
| --- | --- | --- | --- |
| `sosie render` | `<resolved.json> <out-prefix>` | `--width 800`, `--dpr 2`, `--font-scale 1`, `--format webp`, `--fast` off and PNG only | the two image paths |
| `sosie explain` | `<resolved.json>` | `--width 800`, `--dpr 2`, `--font-scale 1` | the layout report as JSON |
| `sosie resolve` | `<spec.json> <resolved.json>`, or a GitHub link in place of `<spec.json>` | none | the path of the resolved file |
| `sosie chart` | `<metrics.json> <out-prefix>` | `--width 978`, `--format webp` | the two image paths |

- `resolve` sends the Markdown of a spec through GitHub's Markdown API. From a link, it reads the posted HTML of a description or a comment, and rebuilds a review comment or a whole review at the pull request's head. It creates nothing on GitHub.
- `render` draws a resolved file offline: a comment, a Markdown body, a review comment or a whole review. `chart` draws before and after numbers as bars.
- `render` and `chart` write `<out-prefix>-light.webp` and `<out-prefix>-dark.webp`, lossless WebP. `--format png` writes PNG for a receiver without WebP support, such as Slack image blocks, Outlook for Windows or a LinkedIn or Facebook `og:image`.
- An input path of `-` reads stdin. With `-` as its output, `resolve` prints the JSON, so `resolve` can pipe into `render`.
- `resolve` reads a token from `GH_TOKEN`, then `GITHUB_TOKEN`, and sends it to `api.github.com` only.
- Exit status 0 means success, also with warnings. 2 means the input is wrong. 1 means a file, encoder, network or GitHub error.
- `sosie <command> --help` lists the arguments, the options and their ranges. [`examples`](examples) holds a sample of each input file.

[SPEC.md](SPEC.md#coverage) lists the elements sosie draws, and [CONTRIBUTING.md](CONTRIBUTING.md) the checks. Report a bug with an [issue form](https://github.com/stickerdaniel/sosie/issues/new/choose) and a vulnerability as [SECURITY.md](SECURITY.md) describes.

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE). The fonts in [`assets/fonts`](assets/fonts) are under the SIL Open Font License 1.1.
