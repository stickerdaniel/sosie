import { fileURLToPath } from "node:url";
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";
import { externalScripts } from "./plugins/external-scripts.ts";
import { repo } from "./plugins/repo.ts";

const out = "build";

export default defineConfig({
  plugins: [
    tailwindcss(),
    repo(fileURLToPath(new URL("..", import.meta.url))),
    sveltekit({
      adapter: externalScripts(adapter({ pages: out, assets: out, strict: true }), out),
      paths: { relative: false },
      prerender: { handleHttpError: "fail", handleMissingId: "fail" },
    }),
  ],
});
