import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Plugin } from "vite";
import { install, installLines } from "../../tools/check-docs.mjs";
import { build, release } from "./readme.ts";
import { hero, slotData } from "./slots.ts";

type Licence = { title: string; path: string; text: string };

const FONT_LICENCES = "assets/fonts/licenses";
const SITE_FONTS = [
  ["Sosie Sans, a subset of Mona Sans, site font", "site/static/fonts/mona-sans-OFL.txt"],
  ["JetBrains Mono, site font", "site/static/fonts/jetbrains-mono-OFL.txt"],
] as const;
const RENDERS = "site/static/renders";

function installBlocks(root: string): string[][] {
  const errors = install(root);
  if (errors.length) throw new Error(errors.join("\n"));
  const blocks = installLines(root);
  if (blocks.length === 0 || blocks.some((block) => block.length === 0)) {
    throw new Error("README.md: the Install section holds no command block");
  }
  return blocks;
}

const SHELL = "curl -fsSL https://sosie.page/install | sh";
const POWERSHELL = "irm https://sosie.page/install.ps1 | iex";

type InstallTab = { label: string; command: string };

export function installTabs(root: string): InstallTab[] {
  const { version } = release(root);
  const lines = installBlocks(root).flat();
  for (const line of [SHELL, POWERSHELL]) {
    if (!lines.includes(line)) throw new Error(`README.md: the Install section lacks "${line}"`);
  }
  const cargo = lines.find((line) => line.startsWith("cargo install "))!;
  if (!cargo.includes(` --tag ${version} `)) throw new Error(`README.md: "${cargo}" installs no ${version}`);
  return [
    { label: "macOS", command: SHELL },
    { label: "Linux", command: SHELL },
    { label: "Windows", command: POWERSHELL },
    { label: "Cargo", command: cargo },
  ];
}

function licences(root: string): Licence[] {
  const read = (title: string, path: string): Licence => ({ title, path, text: readFileSync(join(root, path), "utf8") });
  const fonts = readdirSync(join(root, FONT_LICENCES))
    .filter((name) => name.endsWith(".copyright"))
    .sort()
    .map((name) => read(name.replace(/\.copyright$/, ""), `${FONT_LICENCES}/${name}`));
  const site = SITE_FONTS.map(([title, path]) => read(title, path));
  return [read("Apache License 2.0", "LICENSE"), read("Notice", "NOTICE"), ...fonts, ...site];
}

export function licenceText(root: string): string {
  return licences(root)
    .map((licence) => `${licence.title}\n${licence.path}\n\n${licence.text.trimEnd()}\n`)
    .join(`\n${"=".repeat(72)}\n\n`);
}

export const PUBLISHED = {
  "llms.txt": (root: string) => readFileSync(join(root, "README.md"), "utf8"),
  "licences.txt": licenceText,
} satisfies Record<string, (root: string) => string>;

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
    block("[data-render-theme=light]", "light", tokens.themes.light),
    block("[data-render-theme=dark]", "dark", tokens.themes.dark),
  ].join("\n");
}

const modules = {
  "virtual:sosie/install": (root: string) =>
    `export const tabs = ${JSON.stringify(installTabs(root))}; export const widest = ${JSON.stringify(SHELL.length >= POWERSHELL.length ? SHELL : POWERSHELL)};`,
  "virtual:sosie/primer.css": primerCss,
  "virtual:sosie/identity": (root: string) =>
    `export const release = ${JSON.stringify(release(root))}; export const build = ${JSON.stringify(build(root))}; export const year = ${new Date().getUTCFullYear()};`,
  "virtual:sosie/home": (root: string) =>
    `export const hero = ${JSON.stringify(hero(root))}; export const slots = ${JSON.stringify(slotData(root, join(root, RENDERS)))};`,
} satisfies Record<string, (root: string) => string>;

type Id = keyof typeof modules;

const isId = (id: string): id is Id => Object.hasOwn(modules, id);

export function publish(root: string): Plugin {
  return {
    name: "sosie-publish",
    applyToEnvironment: (environment) => environment.name === "client",
    generateBundle() {
      for (const [fileName, text] of Object.entries(PUBLISHED)) this.emitFile({ type: "asset", fileName, source: text(root) });
    },
  };
}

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
