# sosie site

The project site: the home page, the About, Contact and Privacy pages and a not-found page. SvelteKit prerenders them to static files in `build/`; Cloudflare Pages answers an unknown path with `404.html` and status 404. Tailwind reads its colors from `assets/primer-tokens.json`. The install tabs come from the README's Install section. The release pill and the GitHub links come from `Cargo.toml`.

The build writes `/favicon.ico` (16, 32 and 48 px) and `/apple-touch-icon.png` (180 px) from `static/favicon.svg`: the logo in white on a dark tile. `favicon.svg` switches the logo color with `prefers-color-scheme`. The build also writes eight text files. `/llms.txt` is `README.md` with its relative links and images pointed at GitHub, plus the When to use section from `src/lib/agents.ts` before Install. `/licences.txt` holds the texts of `LICENSE`, `NOTICE`, `assets/fonts/licenses/` and the site fonts in `src/lib/fonts/`. `/index.md` is the home page as Markdown, built from the same copy as the page: `src/lib/home.ts`, `src/lib/surfaces.ts` and the install tabs. `/about.md`, `/contact.md` and `/privacy.md` are the other pages as Markdown, built from `src/lib/pages.ts`, which also feeds the pages. `src/lib/legal.ts` holds the operator's name, address and email. `/robots.txt` allows every path and names `/sitemap.xml`, which lists the four pages. The home page links its canonical URL, `/index.md` and `/llms.txt`, carries Open Graph and Twitter tags with the light hero PNG, and a WebSite, SoftwareApplication and Organization JSON-LD graph that `src/hooks.server.ts` adds at prerender. The Organization names the operator's contact point and postal address. Sosie Sans comes in three files and JetBrains Mono in one. The `ascii` file holds the printable ASCII range, U+0020 to U+007E, plus the ellipsis U+2026 that `text-overflow` draws. The `latin1` file holds U+00A0 to U+00FF, such as the ü in the postal address. The third Sosie Sans file, `arrow`, holds the → U+2192 of the home page headline. The Sosie Sans files hold weights 400 to 700 and widths 100 % to 112 %, the range the pages ask for. The JetBrains Mono file `command` holds weight 500 and the characters of the install commands: the space, the letters, the digits and `$-./:|`. `app.css` gives each file its `unicode-range`, so a browser downloads the `latin1` and `arrow` files only for a page that holds such a character. The build serves the four files from `/_app/immutable/assets/` under names with a content hash. The home page headline draws in Sosie Sans Critical: `plugins/critical-font.ts` cuts the `ascii` and `arrow` files to the headline's characters at build time and puts both subsets into the stylesheet as `data:` URLs, so the headline draws in its own font at first paint, without a font request. The fonts start as subsets of the Fontsource 5.3.0 latin files of Mona Sans and JetBrains Mono, made with `pyftsubset --unicodes=<range> --layout-features='*' --name-IDs='*' --flavor=woff2`. Fontsource leaves out U+2192, so the `arrow` file comes from `fonts/variable/MonaSans[wdth,wght].ttf` at the Mona Sans tag `v2.0`, version 2.000 like the Fontsource file, with the same options and `--unicodes=U+2192`. `fonttools varLib.instancer <file> wght=400:700 wdth=100:112` then cuts each Sosie Sans subset to the used range, and `pyftsubset --unicodes='*' --layout-features=ccmp,kern,liga,locl,tnum --name-IDs='*' --flavor=woff2` drops the unused features. The JetBrains Mono file comes from the `ascii` subset with `wght=500` and `pyftsubset --unicodes='U+0020,U+0024,U+002D-003A,U+0041-005A,U+0061-007A,U+007C' --layout-features=calt,ccmp,locl --name-IDs='*' --flavor=woff2`. `calt` joins the `://` of the URLs. The OFL reserves the name Mona, so the Mona Sans subsets carry the name Sosie Sans in every name record but the copyright notice, which stays.

## Renders

`renders.json` lists the slots the page shows: the hero render and one render per tile. Each slot names a parity fixture or an input file, plus its widths. The hero draws `examples/review-comment/resolved.json`, and its link field names that file. The chart draws `chart.json`. The Markdown slot instead joins top-level blocks of parity fixtures, each named by fixture and index. `tools/slots.mjs` builds each slot's input. `scripts/renders.ts` draws every slot in both themes through the sosie-web module in `static/wasm/` and writes a PNG and a lossless WebP of each to `static/renders/`. It loads the font packs a slot needs from `assets/fonts/`. It stops when a file's SHA-256 differs from `renders.lock.json`. The page shows the WebP files, and the Download PNG link points at the PNG.

`renders.lock.json` holds the hashes of the native renders. After a change to a slot or to the renderer, write it again from the repository root:

```sh
cargo build --release -p sosie-cli
node tools/slots.mjs --bless target/release/sosie
```

CI checks the lock natively (`node tools/slots.mjs --check`), in the browser gate of `crates/sosie-web`, in the prebuild, and against the files in `build/renders/`. A build test draws each WebP and its PNG on a Chromium canvas and requires equal pixels.

## Commands

Node.js 22.17 or newer and bun at the version in `package.json`. Run these in `site/`, after `crates/sosie-web/scripts/build-wasm.sh site/static/wasm` from the repository root:

```sh
bun install --frozen-lockfile
bun run check
bun run lint
bun run build
bun run build:other
bunx playwright install chromium firefox webkit
bun run test
```

- `bun run check` runs `svelte-check`.
- `bun run lint` runs ESLint. It fails on `{@html}`.
- `bun run build` draws the renders, then fails on a broken internal link or a missing fragment. It moves every inline script to `build/_app/immutable/scripts/`, so the page runs under `script-src 'self'`. `src/hooks.server.ts` lists each page's script preloads after every other head link with `fetchpriority="low"`, so the styles and the hero image load first.
- `site/demo.json` holds `{ "enabled": false }` or `{ "enabled": true }`. `build/` follows it: with `true` the home page carries the link demo, which loads the renderer worker and module after the page's `load` event. `bun run build:other` runs after `bun run build` and writes the other variant to `build-other/`, which never enters the deploy artifact. `bun plugins/demo.ts on` prints the directory, staged root and test port of the variant with the demo. Each build writes its chunk graph to `.chunk-graph/on.json` or `.chunk-graph/off.json`.
- While the demo draws a link, the image slot shows a pulsing dot field at the expected image width. WebGL draws each dot from `src/lib/demo/on/dots-1x.png`, `dots-2x.png` or `dots-3x.png`, Chromium's raster of one dot at 128 sizes. `bun scripts/dot-atlas.ts` bakes the three files again after a change to `src/lib/demo/on/atlas.ts`.
- `bun run test` serves a copy of `build/` on port 8788 and a copy of `build-other/` on port 8789 with `wrangler pages dev`, which applies `static/_headers`. The copy adds the Content Security Policy check page from `tests/csp/` under `/csp-check/`; `build/` stays without it. The `chromium`, `firefox` and `webkit` projects check the page's colors, keyboard order, axe rules, renders and headers. `site-preview.yml` deploys the `site-build` artifact of each successful pull request run of `ci.yml` in this repository to a Pages preview with `--branch` and reports the commit status `Lighthouse`. `tests/lighthouse.ts` from `main` audits the deployment URL over HTTP/2 five times as mobile and five times as desktop, each time in a fresh Chromium without QUIC, in all five categories, agentic browsing included, and compares the highest performance score, the lowest LCP and the medians of the other values with `lighthouse-budget.json`. Lighthouse simulates LCP from the requests that finished before the observed paint. The fonts arrive close to the hero paint, so one run counts them and the next does not, and a run that counts both fonts adds up to 600 ms of LCP to the same build. The lowest LCP leaves out that race. FCP has no such race and stays near 925 ms on mobile, so the mobile FCP cap of 1050 ms catches new render-blocking bytes. Every category must score 100. `minScore` is the performance floor and `max` caps FCP, LCP, TBT, CLS and Speed Index. Pages sends `X-Robots-Tag: noindex` on previews, so the preview job appends `! X-Robots-Tag` to `_headers` before the deploy and fails when `_headers` sets `X-Robots-Tag` itself. The audit fails when the URL serves another build's `_app/version.json`. A failure lists each run's failing audit IDs. The file has the format of the saas-starter budget.

## Headers

`static/_headers` sets the Content Security Policy, `Referrer-Policy: no-referrer`, `X-Content-Type-Options: nosniff` and HSTS on every path. Files under `/_app/immutable/` carry a content hash in their name and cache for a year as `immutable`. `font-src` allows `data:` for the headline font in the stylesheet. Each Markdown twin is served as `text/markdown` with a canonical `Link` to its page. Files under `/_md/` are served as `text/markdown`: the build copies every Markdown twin there under its page's name, `/index.md` to `/_md/index.html`, and writes `/_md/404.html`, a Markdown not-found page that links `/index.md`, `/llms.txt` and `/sitemap.xml`. Cloudflare Pages answers an unknown path under `/_md/` with that page and status 404. `style-src` allows two inline styles by hash: SvelteKit's route announcer style and the style WebKit uses to wrap long lines in plain text.

## Deploy

A push to `main` that runs the `site` job uploads `build/` and its `manifest.sha256` as the artifact `site-build`. After that `ci` run succeeds, `.github/workflows/site-deploy.yml` deploys the artifact to the Pages project `sosie`. It first checks the run, the artifact digest and the manifest, and it deploys only a commit ahead of the one in production. Before production it deploys the same files to a preview named `rehearsal` and fetches the demo's module there. After the deploy it compares the served bytes and headers with the manifest. The Cloudflare token lives in the `production` environment, which only `main` can use.

Both deploy workflows pack the module `/demo/sosie_web.<hash>.wasm` with Brotli 11 and add `Content-Encoding: br` for `/demo/sosie_web.*` to `_headers`. The rule names no hash, because Pages serves a module of an earlier deployment with the rules of the current one. No other file in `demo/` may match it. For a minute or more after a deploy, Pages also answers with the rules of the previous deployment. A rule that a new file needs therefore goes live one deploy before the file. A rollback goes back to [#419](https://github.com/stickerdaniel/sosie/pull/419) at most: an older deployment has no rule, and an open page then gets raw Brotli bytes. Cloudflare compresses a plain file with a faster setting, which makes it 36 % larger. It unpacks the file for a client without Brotli. `node tools/site-artifact.mjs module <origin> <dir>` fetches the module with Brotli, with gzip and without compression and compares the unpacked bytes with the manifest. `build/` keeps the plain file, because `wrangler pages dev` packs it a second time.

Browsers keep the module and its headers for a year. A change to how it is served needs a new name in `scripts/demo.ts`, because the hash in the name is the hash of the plain file.

## Markdown negotiation

Two Transform Rules of the zone `sosie.page` serve Markdown at the page URLs. A URL rewrite sends a request whose `Accept` contains `text/markdown` and not `text/html`, for a path without a dot other than `/install`, to `/_md` plus the path: `/` gets `/_md/`, the home page's Markdown, and an unknown path gets the Markdown 404 with status 404. A response header rule adds `Vary: Accept` on those paths. The Free plan has no regular expressions in rules, so the rewrite matches `Accept` with `contains` and ignores q-values: `text/html;q=0.5, text/markdown` gets HTML. The rules belong to the zone, so `pages.dev` previews do not negotiate on `Accept`. `tools/zone-rules.mjs` holds both rules. It prints the change against the zone, and `--apply` writes it. It reads the token from `CLOUDFLARE_API_TOKEN`. In bash or zsh, type the token at a hidden prompt inside a subshell, so it stays out of the shell history and out of later commands:

```bash
(
  read -rs CLOUDFLARE_API_TOKEN && export CLOUDFLARE_API_TOKEN &&
    node tools/zone-rules.mjs [--apply]
)
```

The token can edit only the Transform Rules of `sosie.page`. It stays out of CI.

## Sign-in worker

`bun run build` bundles `auth/worker.ts` into `build/_worker.js` and writes `build/_routes.json`, which sends only `/auth/*` to the worker. Every other path stays a static file. The bundle carries the commit SHA, the OAuth client id from `auth.json` and the `/*` headers of `static/_headers`. The worker reads the Pages secrets `GITHUB_CLIENT_SECRET` of the GitHub OAuth App `sosie.page` and `AUTH_COOKIE_KEY`, 32 random bytes in base64. Rotating `AUTH_COOKIE_KEY` signs every visitor out. `bun run test:auth` runs the worker tests against a stub GitHub. `tools/site-artifact.mjs` accepts `_worker.js` and the fixed `_routes.json` and rejects `functions/`. After a deploy, the served-bytes check skips `_headers`, `_worker.js` and `_routes.json`, and `/auth/health` on the deployment URL must name the deployed commit.
