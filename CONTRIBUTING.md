# Contributing to sosie

sosie measures its output against Chromium. A change is done when the gates in [SPEC.md](SPEC.md) hold at its commit.

## Toolchain

- Rust: `rust-toolchain.toml` pins the channel and the components `rustfmt` and `clippy`. `rustup` installs them on the first `cargo` call.
- Node.js 22 or newer for the scripts in `tools/`.
- `gh` and `jq` for `tools/fetch-goldens.sh`.

## Checks

CI runs these commands on every pull request. The workflow is [`.github/workflows/ci.yml`](.github/workflows/ci.yml).

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
tools/check-forbid-unsafe.sh
node tools/golden-stamp.mjs --check
node tools/check-docs.mjs
node --test tools/check-docs.test.mjs
tools/fetch-goldens.sh
cargo test --workspace --release -- --nocapture
cargo test --workspace --lib --test layout --test limits
cargo run --release --example bench_text
```

The tests run on linux-x64 and darwin-arm64. The pixel gate needs the bundle that `tools/fetch-goldens.sh` downloads to `target/goldens`. Without the bundle, the pixel test skips locally and fails in CI.

## Goldens

Every golden comes from Chromium in the reference container. sosie output never becomes a golden.

- `tools/oracle/ref/Dockerfile` defines the reference image. `tools/oracle/ref/verify.sh <image>` checks an image by content and records the run. `tools/oracle/capture.sh` and `tools/oracle/capture-pages.sh` run on a Docker host and refuse an image without a passing record from that host.
- Captures run on linux/amd64. [SPEC.md](SPEC.md#goldens) names the browser, the fonts, the locale, the clock and the dpr.
- Geometry goldens live in `tests/golden/synthetic`. The PNG goldens live in a release asset, which `tests/golden/pixels.lock.json` pins by SHA-256.

To change a golden:

1. On a Docker host, run `tools/oracle/ref/verify.sh <image>` until it passes. Then run `tools/oracle/capture.sh <image>` for the synthetic goldens. For the Markdown pages, run `tools/oracle/capture-pages.sh <image> target/pages` and copy each `<variant>/<key>.json` to `tests/golden/page/markdown`.
2. For new PNGs, pack them with `python3 tools/oracle/mkbundle.py target/oracle <asset>.tar.gz`, or `target/pages` for the pages, publish the asset as a new prerelease `goldens-<n>`, and pin its tag, name and SHA-256 in `tests/golden/pixels.lock.json`.
3. Run `node tools/golden-stamp.mjs --write`, with `--pages target/pages` after a page capture. `tests/golden/stamps.json` then records the hashes of the inputs, the geometry, the harness, the fonts lock and the pixel bundle.
4. Commit the goldens, the stamps and the lock in one pull request.

`node tools/golden-stamp.mjs --check` fails when a golden, an input or the harness changes without a new stamp.

## Code

- Every crate root carries `#![forbid(unsafe_code)]`. `tools/check-forbid-unsafe.sh` checks this.
- The core opens no file, makes no network call and reads no clock.
- Tests assert what a caller can observe: geometry, pixels, hashes and errors.

## Commits and pull requests

- Commit messages follow `<type>(<scope>): <Subject>`, for example `fix(paint): Clip glyphs at the pixmap edge`. The subject is imperative and capitalized.
- One pull request covers one change. Its description states the problem, the solution and what you verified beyond CI.
- A pull request that changes rendered output shows the images before and after.

## Reporting

- A rendering mismatch or a bug: open an issue with one of the [issue forms](https://github.com/stickerdaniel/sosie/issues/new/choose).
- A vulnerability: follow [SECURITY.md](SECURITY.md).
