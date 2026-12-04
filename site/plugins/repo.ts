import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Plugin } from "vite";
import { install, installLines } from "../../tools/check-docs.mjs";

export type Licence = { title: string; path: string; text: string };

const FONT_LICENCES = "assets/fonts/licenses";

export function installBlocks(root: string): string[][] {
  const errors = install(root);
  if (errors.length) throw new Error(errors.join("\n"));
  const blocks = installLines(root);
  if (blocks.length === 0 || blocks.some((block) => block.length === 0)) {
    throw new Error("README.md: the Install section holds no command block");
  }
  return blocks;
}

export function licences(root: string): Licence[] {
  const read = (title: string, path: string): Licence => ({ title, path, text: readFileSync(join(root, path), "utf8") });
  const fonts = readdirSync(join(root, FONT_LICENCES))
    .filter((name) => name.endsWith(".copyright"))
    .sort()
    .map((name) => read(name.replace(/\.copyright$/, ""), `${FONT_LICENCES}/${name}`));
  return [read("Apache License 2.0", "LICENSE"), read("Notice", "NOTICE"), ...fonts];
}

export function primerCss(root: string): string {
  const tokens: { fontStack: string; themes: Record<"light" | "dark", Record<string, string>> } = JSON.parse(
    readFileSync(join(root, "assets/primer-tokens.json"), "utf8"),
  );
  const block = (selector: string, scheme: string, values: Record<string, string>) =>
    `${selector}{color-scheme:${scheme};${Object.entries(values)
      .map(([name, value]) => `--${name}:${value};`)
      .join("")}}`;
  return [
    `:root{--primer-font-stack:${tokens.fontStack};}`,
    block(":root", "light", tokens.themes.light),
    block(":root.dark", "dark", tokens.themes.dark),
  ].join("\n");
}

const modules = {
  "virtual:sosie/install": (root: string) => `export const blocks = ${JSON.stringify(installBlocks(root))};`,
  "virtual:sosie/licences": (root: string) => `export const licences = ${JSON.stringify(licences(root))};`,
  "virtual:sosie/primer.css": primerCss,
} satisfies Record<string, (root: string) => string>;

type Id = keyof typeof modules;

const isId = (id: string): id is Id => Object.hasOwn(modules, id);

export function repo(root: string): Plugin {
  return {
    name: "sosie-repo",
    resolveId: (id) => (isId(id) ? `\0${id}` : undefined),
    load(id) {
      const name = id.slice(1);
      if (!id.startsWith("\0") || !isId(name)) return undefined;
      return modules[name](root);
    },
  };
}
