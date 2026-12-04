import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Plugin } from "vite";
import { install, installLines } from "../../tools/check-docs.mjs";
import { build, release, table } from "./readme.ts";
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

const DOWNLOAD = /^curl -fsSLO (?<base>https:\/\/\S+\/releases\/download\/(?<tag>[^/\s]+))\/(?<archive>\S+\.tar\.gz)$/;
const PLATFORMS = [
  { os: "macOS", platform: "macOS, Apple silicon", target: "darwin-arm64" },
  { os: "Linux", platform: "Linux x86-64, glibc 2.35 or newer", target: "linux-x64" },
] as const;

type Target = { target: string; archive: string };

type InstallTab = { label: string; command: string };

const folder = (archive: string) => archive.replace(/\.tar\.gz$/, "");

export function installTabs(root: string): InstallTab[] {
  const { version } = release(root);
  const block = installBlocks(root).find((lines) => lines.some((line) => DOWNLOAD.test(line)));
  const download = block?.map((line) => line.match(DOWNLOAD)?.groups).find(Boolean);
  if (!block || !download) throw new Error("README.md: the Install section downloads no release archive with curl -fsSLO");
  if (download.tag !== version) throw new Error(`README.md: the Install section downloads ${download.tag}, Cargo.toml is at ${version}`);
  const steps = block.filter((line) => line.startsWith("sudo "));
  if (!steps.some((line) => line.startsWith(`sudo mv ${folder(download.archive!)}/sosie `))) {
    throw new Error(`README.md: the Install section moves no ${folder(download.archive!)}/sosie onto the PATH`);
  }
  const cargo = installBlocks(root)
    .flat()
    .find((line) => line.startsWith("cargo install "))!;
  if (!cargo.includes(` --tag ${version} `)) throw new Error(`README.md: "${cargo}" installs no ${version}`);
  const archives = new Map(
    table(readFileSync(join(root, "README.md"), "utf8"), "## Install").map(([platform, archive]) => [platform, archive!.replaceAll("`", "")]),
  );
  const targets: Target[] = JSON.parse(readFileSync(join(root, "tools/release/targets.json"), "utf8"));
  const packaged = (target: string) => {
    const entry = targets.find((candidate) => candidate.target === target);
    if (!entry) throw new Error(`tools/release/targets.json: no target ${target}`);
    return `sosie-${version.slice(1)}-${target}.${entry.archive}`;
  };
  if (download.archive !== packaged(PLATFORMS[0].target)) {
    throw new Error(`README.md: the Install section downloads ${download.archive}, the ${version} release packs ${packaged(PLATFORMS[0].target)}`);
  }
  const archive = PLATFORMS.map(({ os, platform, target }) => {
    const name = archives.get(platform);
    if (name !== packaged(target)) throw new Error(`README.md: the Install table lists ${name} for "${platform}", the ${version} release packs ${packaged(target)}`);
    const moves = steps.map((line) => line.replaceAll(folder(download.archive!), folder(name)));
    return { label: `${os} ${target.split("-")[1]}`, command: [`curl -fsSL ${download.base}/${name} | tar -xz`, ...moves].join(" && ") };
  });
  return [...archive, { label: "Cargo", command: cargo }];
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
  "virtual:sosie/install": (root: string) => `export const tabs = ${JSON.stringify(installTabs(root))};`,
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
