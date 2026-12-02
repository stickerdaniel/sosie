# sosie

sosie is a renderer in progress for GitHub write actions, such as a comment or a review. Its goal is a PNG that matches github.com, drawn by a Rust core with no browser and no network.

Status: `main` draws a whole GitHub issue or pull request comment, with its header, author badges and avatar, from HTML that `sosie resolve` fetches through GitHub's API. The Markdown body and the comment each have their Chromium gates. Reviews and review comments are not drawn yet.

## Layout

| Path | Content |
| --- | --- |
| `crates/sosie-core` | text layout, font selection, display list, raster, WebP and PNG; `src/github` draws GitHub Markdown bodies and comments |
| `crates/sosie-resolve` | turns a spec into resolved JSON through `POST /markdown`, with injected fetch, cache and clock |
| `crates/sosie-resolve-net` | the HTTPS fetch for `sosie resolve`: HTTPS only, public addresses only, the token for `api.github.com` alone |
| `tests/fixtures/github` | the Markdown fixtures, the canary comments they were posted as, their avatars and recorded API answers |
| `crates/sosie-cli` | the `sosie` binary: `chart` draws metric bars, `resolve` fetches a comment's HTML, `render` draws resolved JSON offline, `explain` prints its layout report; `sosie --help` lists the options |
| `examples` | inputs for `chart` and `render`, the commands that run them and the hashes of their output |
| `assets/fonts` | the pinned fonts and their licenses |
| `tests/golden` | Chromium goldens: geometry in git, PNGs in a pinned release asset |
| `tools/oracle` | the reference container and the capture harness |

`SPEC.md` lists the rules the core follows and the gate numbers.

Pixel parity against Chromium: budget B is 0.815 % of pixels per pool of stratum and theme, and each capture may reach 1.5 %. On the synthetic suite the worst pool is sans-prose dark at 0.8080 %, and the worst capture is 0.9656 %. On the Markdown parity suite, 60 comment bodies with paragraphs, headings, lists, quotes, rules, code blocks and inline styles in 4 variants (240 captures), the worst pool is dark at 0.3355 %, and the worst capture is 1.1511 %. The 15 fallback fixtures with unsupported elements count in no pool.

## Checks

```sh
tools/fetch-goldens.sh
cargo test --workspace --release
node tools/golden-stamp.mjs --check
cargo run --release --example bench_text
cargo run --release --example bench_comment -- --check bench-budgets.json
cargo build --release -p sosie-cli && tools/check-examples.sh --check target/release/sosie
```

`tools/fetch-goldens.sh` and `tools/check-examples.sh` need `jq`; the fetch uses `gh` when it is logged in. Without the bundle the pixel test skips locally and fails in CI.

## License

Apache-2.0. See `LICENSE` and `NOTICE`. The fonts in `assets/fonts` are under the SIL Open Font License 1.1.
