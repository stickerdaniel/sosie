# sosie site

The project site. SvelteKit prerenders every page to static files in `build/`. Tailwind reads its colors from `assets/primer-tokens.json`, the install blocks from the README's Install section, and the licences page from `LICENSE`, `NOTICE` and `assets/fonts/licenses/`.

## Commands

Node.js 22.17 or newer and bun at the version in `package.json`. Run these in `site/`:

```sh
bun install --frozen-lockfile
bun run check
bun run lint
bun run build
bunx playwright install chromium firefox webkit
bun run test
```

- `bun run check` runs `svelte-check`.
- `bun run lint` runs ESLint. It fails on `{@html}`.
- `bun run build` fails on a broken internal link or a missing fragment, and when the README's Install section holds no command block or `tools/check-docs.mjs` reports an install line error. It moves every inline script to `build/_app/immutable/scripts/`, so the pages run under `script-src 'self'`.
- `bun run test` serves a copy of `build/` with `wrangler pages dev`, which applies `static/_headers`. The copy adds the Content Security Policy check page from `tests/csp/` under `/csp-check/`; `build/` stays without it.

## Headers

`static/_headers` sets the Content Security Policy, `Referrer-Policy: no-referrer` and `X-Content-Type-Options: nosniff` on every path. `style-src` allows one inline style by hash: the style attribute of SvelteKit's route announcer.
