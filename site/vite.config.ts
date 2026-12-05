import { fileURLToPath } from "node:url";
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";
import { externalScripts } from "./plugins/external-scripts.ts";
import { siteIcons } from "./plugins/icons.ts";
import { markdownMirror } from "./plugins/markdown-mirror.ts";
import { publish, repo } from "./plugins/repo.ts";

const out = "build";
const site = fileURLToPath(new URL(".", import.meta.url));
const root = fileURLToPath(new URL("..", import.meta.url));

export default defineConfig({
  plugins: [
    tailwindcss(),
    repo(root),
    publish(root),
    siteIcons(site),
    sveltekit({
      adapter: markdownMirror(externalScripts(adapter({ pages: out, assets: out, strict: true }), out), out),
      paths: { relative: false },
      prerender: { handleHttpError: "fail", handleMissingId: "fail" },
    }),
  ],
});
