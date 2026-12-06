import { fileURLToPath } from "node:url";
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";
import { chunkGraph, chunkGraphAdapter } from "./plugins/chunk-graph.ts";
import { building, demo, demoEnabled } from "./plugins/demo.ts";
import { externalScripts } from "./plugins/external-scripts.ts";
import { siteIcons } from "./plugins/icons.ts";
import { markdownMirror } from "./plugins/markdown-mirror.ts";
import { publish, repo } from "./plugins/repo.ts";

const site = fileURLToPath(new URL(".", import.meta.url));
const root = fileURLToPath(new URL("..", import.meta.url));
const out = building().dir;
const enabled = demoEnabled(site);

export default defineConfig({
  plugins: [
    tailwindcss(),
    repo(root),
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
