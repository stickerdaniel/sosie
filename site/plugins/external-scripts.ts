import { createHash } from "node:crypto";
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Adapter } from "@sveltejs/kit";

const INLINE = /<script>([\s\S]*?)<\/script>/g;
const DIR = "_app/immutable/scripts";

const pages = (dir: string): string[] =>
  readdirSync(dir, { recursive: true, encoding: "utf8" })
    .filter((path) => path.endsWith(".html"))
    .map((path) => join(dir, path));

export function externalize(out: string): number {
  mkdirSync(join(out, DIR), { recursive: true });
  let count = 0;
  for (const page of pages(out)) {
    const html = readFileSync(page, "utf8").replace(INLINE, (_, code: string) => {
      const name = `${createHash("sha256").update(code).digest("hex").slice(0, 16)}.js`;
      writeFileSync(join(out, DIR, name), code);
      count += 1;
      return `<script src="/${DIR}/${name}"></script>`;
    });
    writeFileSync(page, html);
  }
  return count;
}

export function externalScripts(adapter: Adapter, out: string): Adapter {
  return {
    ...adapter,
    name: `${adapter.name}+external-scripts`,
    async adapt(builder) {
      await adapter.adapt(builder);
      builder.log.minor(`Moved ${externalize(out)} inline scripts to ${out}/${DIR}`);
    },
  };
}
