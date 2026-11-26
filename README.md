# sosie

sosie is a renderer in progress for GitHub write actions, such as a comment or a review. Its goal is a PNG that matches github.com, drawn by a Rust core with no browser and no network.

Status: `main` holds the text layout and paint core with its Chromium gates. It draws no GitHub surface yet.

## Layout

| Path | Content |
| --- | --- |
| `crates/sosie-core` | text layout, font selection, display list, raster, WebP and PNG |
| `crates/sosie-cli` | the `sosie` binary: `sosie chart <metrics.json> <out-prefix>` writes metric bars as WebP or PNG |
| `assets/fonts` | the pinned fonts and their licenses |
| `tests/golden` | Chromium goldens: geometry in git, PNGs in a pinned release asset |
| `tools/oracle` | the reference container and the capture harness |

`SPEC.md` lists the rules the core follows and the gate numbers.

Pixel parity against Chromium: budget B is 0.815 % of pixels per pool of stratum and theme, and each capture may reach 1.5 %. On the synthetic suite the worst pool is sans-prose dark at 0.8080 %, and the worst capture is 0.9656 %.

## Checks

```sh
tools/fetch-goldens.sh
cargo test --workspace --release
node tools/golden-stamp.mjs --check
cargo run --release --example bench_text
```

`tools/fetch-goldens.sh` needs `gh` and `jq`. Without the bundle the pixel test skips locally and fails in CI.

## License

Apache-2.0. See `LICENSE` and `NOTICE`. The fonts in `assets/fonts` are under the SIL Open Font License 1.1.
