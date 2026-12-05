import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import type { Plugin } from "vite";

export type Variant = "on" | "off";

export const BUILDS = { flag: { dir: "build", staged: ".pages", port: 8788 }, other: { dir: "build-other", staged: ".pages-other", port: 8789 } } as const;

export type Build = (typeof BUILDS)[keyof typeof BUILDS];

export function demoFlag(site: string): boolean {
  const file = join(site, "demo.json");
  let parsed: unknown;
  try {
    parsed = JSON.parse(readFileSync(file, "utf8"));
  } catch (error) {
    throw new Error(`${file}: ${String(error)}`, { cause: error });
  }
  const keys = parsed && typeof parsed === "object" ? Object.keys(parsed) : [];
  const enabled = (parsed as { enabled?: unknown } | null)?.enabled;
  if (keys.length !== 1 || typeof enabled !== "boolean") throw new Error(`${file}: expected exactly { "enabled": true } or { "enabled": false }`);
  return enabled;
}

export const isOther = (env: NodeJS.ProcessEnv = process.env): boolean => {
  const value = env.SOSIE_VARIANT;
  if (value === undefined || value === "") return false;
  if (value === "other") return true;
  throw new Error(`SOSIE_VARIANT=${value}: only "other" is allowed`);
};

export const building = (env: NodeJS.ProcessEnv = process.env): Build => (isOther(env) ? BUILDS.other : BUILDS.flag);

export const demoEnabled = (site: string, env: NodeJS.ProcessEnv = process.env): boolean => demoFlag(site) !== isOther(env);

export function variant(site: string, which: Variant): Build {
  const flagIsOn = demoFlag(site);
  return (which === "on") === flagIsOn ? BUILDS.flag : BUILDS.other;
}

const ID = "virtual:sosie/demo";

export function demo(site: string, enabled: boolean): Plugin {
  const entry = resolve(site, "src/lib/demo", enabled ? "on" : "off", "index.ts");
  return {
    name: "sosie-demo",
    resolveId: (id) => (id === ID ? `\0${ID}` : undefined),
    load: (id) => (id === `\0${ID}` ? `export * from ${JSON.stringify(entry)};` : undefined),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const which = process.argv[2];
  if (which !== "on" && which !== "off") throw new Error("usage: bun plugins/demo.ts on|off");
  const { dir, staged, port } = variant(process.cwd(), which);
  console.log(`${dir} ${staged} ${port}`);
}
