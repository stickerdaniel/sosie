# Contributing to sosie

sosie measures its output against Chromium. A change is done when the gates in [SPEC.md](../SPEC.md) hold at its commit.

## Toolchain

- Rust: `rust-toolchain.toml` pins the channel and the components `rustfmt` and `clippy`. `rustup` installs them on the first `cargo` call.
- Node.js 22 or newer for the scripts in `tools/`.
- `gh` and `jq` for `tools/fetch-goldens.sh`.
- bun 1.4.5 and Node.js 22.18 or newer for the browser gate in `crates/sosie-web/tests/browser`.

## Checks

CI runs these commands on every pull request that changes a path outside `site/`. The workflow is [`.github/workflows/ci.yml`](workflows/ci.yml). Its `changes` job maps the changed paths to the flags `rust`, `web` and `site` with `tools/changes.mjs`. The jobs `check`, `test` and `determinism` run only when `rust` is set, the job `wasm` only when `web` is set, the job `site` only when `site` is set. The `ci` job is the one required check: it fails when a job fails, is cancelled, or is skipped while its flag is set.

A pull request sets no flag when an earlier green run of `ci.yml` had the same two trees: the tree of its head and the tree of the commit it is compared with. That is the case after a rebase onto the squashed commit of its parent. The `ci` job of a green run keeps an artifact named `green-<head tree>-<base tree>` for 7 days, and `tools/changes.mjs` looks for that name. Each job the pull request needs and the Lighthouse audit have to be green in that run. Runs of forks, of other workflow files and of `main` do not count. Without a clear answer from the API, the paths decide.

```sh
node --test tools/changes.test.mjs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
tools/check.sh
tools/fetch-goldens.sh
cargo test --workspace --release -- --nocapture
cargo test --workspace --lib --test layout --test limits
cargo run --release --example bench_text
cargo build --release --locked -p sosie-cli
tools/check-examples.sh --check target/release/sosie
tools/check-examples.sh --library
node tools/gallery.mjs --check target/release/sosie
```

The tests run on linux-x64 and darwin-arm64. The pixel gate needs the bundle that `tools/fetch-goldens.sh` downloads to `target/goldens`. Without the bundle, the pixel test skips locally and fails in CI.

To check one capture of a review page, name it: `SOSIE_CAPTURE=light-390/r1-one-line cargo test -p sosie-core --test review_page`. A failure prints the name of its capture.

## WebAssembly

`crates/sosie-web` renders resolved surfaces and charts in a browser. It builds for `wasm32-unknown-unknown`; on other targets the crate is empty. `crates/sosie-web/scripts/build-wasm.sh <out-dir>` installs `wasm-bindgen-cli` at the `Cargo.lock` version into `target/wasm-bindgen-cli`, builds the module with `+simd128` in the `wasm` profile of `Cargo.toml` and writes the module without its name section and its JavaScript bindings to `<out-dir>`.

The `wasm` job runs these commands:

```sh
crates/sosie-web/scripts/build-wasm.sh target/sosie-web-pkg
cargo clippy -p sosie-web --target wasm32-unknown-unknown --locked -- -D warnings
cargo build --release --locked -p sosie-cli
cd crates/sosie-web/tests/browser
bun install --frozen-lockfile
bun run check
bunx playwright install --with-deps chromium firefox webkit
bun run test
```

`bun run test` renders the examples, the gallery comments and the canary reviews with ten threads in Chromium, Firefox and WebKit. Each image must equal its hash in `examples/expected.json` or the native binary's output byte for byte. The module must stay within 2,400,000 bytes of brotli. The test server sends the headers of `crates/sosie-web/tests/browser/_headers` on every response, and that file must equal `site/static/_headers`.

## Site

`site/` holds the project site, a SvelteKit app that prerenders to static files. [site/README.md](../site/README.md) lists its commands. The `site` job runs them on a clean runner. It builds the WebAssembly module first when `crates/sosie-web/scripts/build-wasm.sh` exists.

## Goldens

Every golden comes from Chromium in the reference container. sosie output never becomes a golden.

- `tools/oracle/ref/Dockerfile` defines the reference image. `tools/oracle/ref/verify.sh <image>` checks an image by content and records the run. `tools/oracle/capture.sh`, `tools/oracle/capture-pages.sh` and `tools/oracle/capture-reviews.sh` run on a Docker host and refuse an image without a passing record from that host. A GitHub-hosted `ubuntu-latest` runner is such a host; the stamp then records the runner's CPU and run URL.
- Captures run on linux/amd64. [SPEC.md](../SPEC.md#goldens) names the browser, the fonts, the locale, the clock and the dpr.
- Geometry goldens live in `tests/golden/synthetic`. The PNG goldens live in release assets of [stickerdaniel/sosie-goldens](https://github.com/stickerdaniel/sosie-goldens), which `tests/golden/pixels.lock.json` pins by SHA-256.

To change a golden:

1. On a Docker host, run `tools/oracle/ref/verify.sh <image>` until it passes. Then run `tools/oracle/capture.sh <image>` for the synthetic text and paint goldens and `tools/oracle/capture-inline.sh <image>` for the inline geometry goldens. For the Markdown pages, run `tools/oracle/capture-pages.sh <image> target/pages` and copy each `<variant>/<key>.json` to `tests/golden/page/markdown`. For the review pages, run `tools/oracle/capture-reviews.sh <image> target/reviews` and copy each `<variant>/<key>.json` to `tests/golden/page/review`. A page or comment capture reloads and then fails when a fixture's position differs from its JSON in git. When GitHub's layout moved on purpose, move the affected JSON files out of `tests/golden/page/markdown` or `tests/golden/page/comment` before the capture.
2. Capture a second time from the same commit, on another host where you can, and run `node tools/oracle/same-capture.mjs <first> <second>` on the two output directories. It fails when a JSON file under a variant directory, such as `light-390/`, differs or when a pixel differs outside the masked boxes that the PNG's JSON records. It lists each PNG that differs only inside its masks, such as a copy button. Publish a bundle only from a capture that passes.
3. For new PNGs, pack them with `python3 tools/oracle/mkbundle.py target/oracle <asset>.tar.gz`, or `target/pages` for the pages, publish the asset as a new release `goldens-<n>` in `stickerdaniel/sosie-goldens`, and pin its tag, name and SHA-256 in `tests/golden/pixels.lock.json`.
4. Run `node tools/golden-stamp.mjs --write` with the groups you recaptured. Use `--synthetic text,paint` after `capture.sh`. Add `inline`, `rows` or `strike` to that comma-separated list after running the corresponding `capture-<group>.sh` script. For example, use `--synthetic text,paint,inline` after both scripts in step 1. Each script saves its own capture record under `target/oracle/`. For page captures use `--pages target/pages`, `--comments target/comments`, `--reviews target/reviews` or `--review-tasks <dir>`. Without a capture option, `--write` keeps the original captures and compatibility records, even if old logs remain. If synthetic inputs or geometry changed, include that group in `--synthetic`. Use `--write --verify <verify.json>` to record compatibility with a new reference without claiming a recapture.
5. Commit the goldens, the stamps and the lock in one pull request.

`node tools/golden-stamp.mjs --check` fails when a golden, an input or the harness changes without a new stamp.

A review fixture resolves offline from recorded GitHub answers. After a change to a review fixture, record the highlight blocks it needs and bless the resolved files. The first command fails while a resolved file is stale, and it still lists every block without an answer. The second asks GitHub's Markdown API for those blocks alone and keeps the recorded answers:

```sh
SOSIE_RECORD_HIGHLIGHT=target/blocks.jsonl cargo test -p sosie-resolve --test review resolved_fixtures_equal_a_fresh_resolve
node tools/oracle/highlight.mjs target/blocks.jsonl tests/fixtures/github/review/api/highlight.json
SOSIE_BLESS=1 cargo test -p sosie-resolve --test review resolved_fixtures_equal_a_fresh_resolve
```

A link fixture under `tests/fixtures/github/links` is GitHub's answer for a canary comment, issue or review comment, read without a token. `node tools/canary/record-links.mjs` records them again and checks that the avatar still equals the one in `tests/fixtures/github/avatars`.

## Gallery

[docs/GALLERY.md](../docs/GALLERY.md) shows the images from `docs/gallery`. [docs/gallery/manifest.json](../docs/gallery/manifest.json) names each entry: a comment or review thread by its fixture and page width, a whole review by its id and page width, or a chart by its input and width. A comment or review entry holds the Chromium capture from the pinned bundle and sosie's render in light and dark, a chart entry the render alone.

To add an entry, add it to the manifest, run `node tools/gallery.mjs --write target/release/sosie` after `tools/fetch-goldens.sh`, and show its images in `docs/GALLERY.md`. `--check` fails when a file differs from a fresh render or from the bundle, when a document shows an image the manifest lacks, or when `docs/GALLERY.md` misses an entry.

[SPEC.md](../SPEC.md) states the limits, the suite sizes and the element lists that `crates/sosie-core/tests/spec_claims.rs` checks against the gate constants, the goldens and the fixtures. Change both in one pull request. Start a new line after each sentence of `SPEC.md`.

The README may show images in `docs/readme`, which a line of `examples/commands.sh` writes. `node tools/check-docs.mjs` fails when the README runs a command on an example that `examples/commands.sh` lacks, or when an image in `docs/readme` differs from its hash in `examples/expected.json`. `tools/check-examples.sh --write <sosie binary>` rewrites both. The README banner in `docs/banner` shows three tiles of the site's home page; `bun scripts/readme-banner.ts` in `site/` writes it from `site/build/` after `bun run build` and `bunx playwright install chromium`. `node tools/check-docs.mjs` fails when the README shows an image outside `docs/readme` and `docs/banner`. Use the same official latest stable installer in all current examples and generated instructions.

## Code

- Every crate root carries `#![forbid(unsafe_code)]`. `tools/check-forbid-unsafe.sh` checks this.
- The core opens no file, makes no network call and reads no clock.
- Tests assert what a caller can observe: geometry, pixels, hashes and errors.

## Commits and pull requests

- Commit messages follow `<type>(<scope>): <Subject>`, for example `fix(paint): Clip glyphs at the pixmap edge`. The subject is imperative and capitalized.
- One pull request covers one change. Its description states the problem, the solution and what you verified beyond CI.
- A pull request that changes rendered output shows the images before and after.

## Changelog fragments

[`docs/CHANGELOG.md`](../docs/CHANGELOG.md) describes the `sosie` CLI and library. A pull request adds its entry as a fragment, and the release pull request folds the fragments into a section.

1. A pull request whose title has the type `feat`, `fix` or `perf`, or a `!` before the colon, adds `changelog.d/<PR number>.<type>.md`. The type is `breaking` for a `!` title and the title's type otherwise. A title with the scope `site`, `ci` or `deps` needs no fragment.
2. The file holds one line of at most 90 characters, ending in a newline, that says what changes for a user. The fold adds the PR link and the author. At 90 characters an entry and its link fit one line of the GitHub release page at desktop width, so details go in the PR description.
3. Another pull request, such as `docs(cli)` for `--help` text, may add a fragment when users see the change.

The `changelog` workflow fails until the fragment is there. It checks every fragment a pull request adds, whatever its title, and fails a bump whose merge with `main` still holds a fragment.

Its tests also hold every bullet in `docs/CHANGELOG.md` to 90 characters, without the PR links and the author, so a hand edit in a bump stays within the limit too.

## Releasing

[`.github/workflows/release.yml`](workflows/release.yml) builds and checks the `sosie` binary for linux-x64, linux-arm64, darwin-arm64, darwin-x64 and win32-x64, each on a GitHub-hosted runner of that architecture. It runs on three events:

- A pull request that changes the workflow, `tools/release/`, `examples/`, `Cargo.toml`, `Cargo.lock` or `docs/CHANGELOG.md` starts a validation run.
- A manual dispatch on `main` starts a dry run. It requires a green `ci` run on that commit and keeps the archives and `SHA256SUMS` as workflow artifacts for 7 days.
- A push to `main` that changes `docs/CHANGELOG.md`, such as a merged release pull request, starts the release of the workspace version in `Cargo.toml`. The run ends without a build when that version already has a published GitHub Release.

Every run builds and packs each target, unpacks each archive on its own runner, checks the binary's file format and architecture, and requires the hashes of `examples/expected.json`. It installs `sosie-cli` from the commit into an empty `CARGO_HOME`, checks `SHA256SUMS`, and plants five faults that the checks must catch. Only a push to `main` runs `publish`. It waits up to 60 minutes for a green `ci` run on the same commit, attests each archive's build provenance, creates the tag `v<version>` on that commit and publishes the archives and `SHA256SUMS` as the latest GitHub Release.

### Release pull request

The workflow `release-pr` keeps one pull request `chore(release): Release v<version>` open. It has the version and the changelog section of everything on `main`, and each merge with a fragment updates it. The maintainer approves the release by merging it, and the run creates the tag. Merges into `main` pause until the release is published.

The version follows the fragments. Below 1.0.0, a `breaking` or `feat` fragment raises the minor version, any other the patch version. A run of `release-pr` with `version` replaces it. The checks of the pull request start after "Approve workflows to run". An edit on its branch lasts until the next update, so each change goes to `main`.

This command writes the same changes:

```sh
RELEASE_DATE=<YYYY-MM-DD> tools/release/prepare.sh <version>
```

The script needs `gh` with read access and Node.js, and no Rust build. It sets the version in `Cargo.toml` and in the workspace crates of `Cargo.lock`. Then `node tools/release/changelog.mjs fold <version>` writes a section `## [<version>] - YYYY-MM-DD` with the groups Breaking changes, Added, Fixed and Performance, links each pull request and its author, and deletes the fragments. Without `RELEASE_DATE` the section has today's date. `node tools/release/changelog.mjs fold <version> --dry-run` prints the changelog of the next release and changes no file.

For highlights, a pull request adds `.github/release-highlights.md` to `main` before the release: one to three lines of the form `- **Lead-in.** Sentence. ([#N](<PR URL>) by @<login>)`, each within 90 characters without the link. The fold puts them as `### Highlights` at the top of the section and deletes the file.

The GitHub Release shows the section as its notes, built by `tools/release/notes.sh`, which folds the Fixed group into a `<details>` block with its count when another group sits beside it.

After the release, the job `comment` tells each other author on the merged pull request that the change is live. "Re-run failed jobs" posts only the comments that are missing.

### Release that stopped

The `gate` job stops a release before the build when the section is missing, when `changelog.d/` still holds a fragment, or when the tag `v<version>` is on another commit. The first two also stop a dry run.

- A fragment merged just before the release pull request, or a real `ci` failure on the release commit: open `chore(release): Repair v<version>`. It holds the fix, puts the entry of the fix and each late entry with its link into the section of that version, and deletes their fragments. A late `breaking` entry also raises the version. The changed `docs/CHANGELOG.md` starts the release again from the merge.
- A cancelled `ci` run on the release commit: rerun `ci`, then the failed `publish` job.
- A tag that GitHub refuses with HTTP 403: `main` got a changed workflow file after the release commit, and the token of a run may not tag the older commit. Run `git push origin <commit>:refs/tags/v<version>` with a maintainer's login, then rerun the failed job.
- A failure in `publish` after the tag exists: rerun the failed job or all jobs. The run continues with the tag and the draft on the same commit.

## Reporting

- A rendering mismatch or a bug: open an issue with one of the [issue forms](https://github.com/stickerdaniel/sosie/issues/new/choose).
- A vulnerability: follow [SECURITY.md](SECURITY.md).
