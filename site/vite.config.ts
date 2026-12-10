import { fileURLToPath } from "node:url";
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";
import { chunkGraph, chunkGraphAdapter } from "./plugins/chunk-graph.ts";
import { criticalFont } from "./plugins/critical-font.ts";
import { building, demo, demoEnabled } from "./plugins/demo.ts";
import { externalScripts } from "./plugins/external-scripts.ts";
import { siteIcons } from "./plugins/icons.ts";
import { markdownMirror } from "./plugins/markdown-mirror.ts";
import { publish, repo } from "./plugins/repo.ts";

const site = fileURLToPath(new URL(".", import.meta.url));
const root = fileURLToPath(new URL("..", import.meta.url));
const out = building().dir;
const enabled = demoEnabled(site);
const fonts = fileURLToPath(new URL("src/lib/fonts", import.meta.url));

export default defineConfig({
  build: { assetsInlineLimit: (file) => (file.endsWith(".woff2") ? false : undefined) },
  plugins: [
    tailwindcss(),
    repo(root),
    criticalFont(fonts),
    publish(root, enabled),
    demo(site, enabled),
    chunkGraph(),
    siteIcons(site),
    sveltekit({
      adapter: chunkGraphAdapter(markdownMirror(externalScripts(adapter({ pages: out, assets: out, strict: true }), out), out), site, out, enabled ? "on" : "off"),
      paths: { relative: false },
      prerender: { handleHttpError: "fail", handleMissingId: "fail" },
    }),
  ],
});
