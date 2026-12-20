import { copyFileSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { Adapter } from "@sveltejs/kit";

export const MIRROR = "_md";

export const NOT_FOUND = [
  "# 404 Not Found",
  "",
  "There's no page at this address.",
  "",
  "- [Read the home page as Markdown](https://sosie.page/index.md)",
  "- [Read the page index for agents](https://sosie.page/llms.txt)",
  "- [Inspect the sitemap](https://sosie.page/sitemap.xml)",
  "",
].join("\n");

export function mirrorTwins(out: string): string[] {
  const twins = readdirSync(out, { recursive: true, encoding: "utf8" }).filter((path) => path.endsWith(".md") && !path.startsWith(`${MIRROR}/`));
  for (const twin of twins) {
    const target = join(out, MIRROR, `${twin.slice(0, -".md".length)}.html`);
    mkdirSync(dirname(target), { recursive: true });
    copyFileSync(join(out, twin), target);
  }
  mkdirSync(join(out, MIRROR), { recursive: true });
  writeFileSync(join(out, MIRROR, "404.html"), NOT_FOUND);
  return twins;
}

export function markdownMirror(adapter: Adapter, out: string): Adapter {
  return {
    ...adapter,
    name: `${adapter.name}+markdown-mirror`,
    async adapt(builder) {
      await adapter.adapt(builder);
      builder.log.minor(`Mirrored ${mirrorTwins(out).join(", ")} to ${out}/${MIRROR}`);
    },
  };
}
