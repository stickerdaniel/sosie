import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import type { Plugin } from "vite";
import { INSTALL, install, installLines, shownLines } from "../../tools/check-docs.mjs";
import { WHEN_TO_USE } from "../src/lib/agents.ts";
import { HOME, ORIGIN } from "../src/lib/home.ts";
import { PAGES, pagesFor, type Inline, type Page } from "../src/lib/pages.ts";
import { TILES } from "../src/lib/surfaces.ts";
import { build, release } from "./readme.ts";
import { hero, ogImage, slotData } from "./slots.ts";

type Licence = { title: string; path: string; text: string };

const FONT_LICENCES = "assets/fonts/licenses";
export const ICU_LICENCE = "assets/chromium/icu/LICENSE";
const SITE_FONTS = [
  ["Sosie Sans, a subset of Mona Sans, site font", "site/src/lib/fonts/mona-sans-OFL.txt"],
  ["JetBrains Mono, site font", "site/src/lib/fonts/jetbrains-mono-OFL.txt"],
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

type InstallTab = { label: string; command: string; shell: "sh" | "powershell" };

export function installTabs(root: string): InstallTab[] {
  const { version } = release(root);
  const lines = installBlocks(root).flat();
  for (const line of [SHELL, POWERSHELL]) {
    if (!lines.includes(line)) throw new Error(`README.md: the Install section lacks "${line}"`);
  }
  const cargo = shownLines(root, INSTALL).find((line) => line.startsWith("cargo install "));
  if (!cargo?.includes(` --tag ${version} `)) throw new Error(`${INSTALL}: "${cargo}" installs no ${version}`);
  return [
    { label: "macOS", command: SHELL, shell: "sh" },
    { label: "Linux", command: SHELL, shell: "sh" },
    { label: "Windows", command: POWERSHELL, shell: "powershell" },
  ];
}

function licences(root: string): Licence[] {
  const read = (title: string, path: string): Licence => ({ title, path, text: readFileSync(join(root, path), "utf8") });
  const fonts = readdirSync(join(root, FONT_LICENCES))
    .filter((name) => name.endsWith(".copyright"))
    .sort()
    .map((name) => read(name.replace(/\.copyright$/, ""), `${FONT_LICENCES}/${name}`));
  const site = SITE_FONTS.map(([title, path]) => read(title, path));
  return [read("Apache License 2.0", "LICENSE"), read("Notice", "NOTICE"), read("ICU and the Thai, Lao, Khmer and Burmese word lists", ICU_LICENCE), ...fonts, ...site];
}

export function licenceText(root: string): string {
  return licences(root)
    .map((licence) => `${licence.title}\n${licence.path}\n\n${licence.text.trimEnd()}\n`)
    .join(`\n${"=".repeat(72)}\n\n`);
}

const frontmatter = (entries: Record<string, string>) =>
  ["---", ...Object.entries(entries).map(([key, value]) => `${key}: ${JSON.stringify(value)}`), "---"].join("\n");

export function homeMarkdown(root: string): string {
  const { version, url, repository } = release(root);
  const { path, url: example } = hero(root);
  return [
    frontmatter({ title: HOME.title, description: HOME.description, canonical: `${ORIGIN}/` }),
    `# ${HOME.headline}`,
    HOME.lede,
    `The example on the page is a review comment on ${path}, drawn by sosie from [its resolved input](${example}).`,
    "## Install",
    `[${version} is out](${url}).`,
    ...installTabs(root).map((tab) => `### ${tab.label}\n\n\`\`\`${tab.shell}\n${tab.command}\n\`\`\``),
    `## ${HOME.surfaces.heading}`,
    HOME.surfaces.text,
    TILES.map((tile) => `- **${tile.title}**: ${tile.text}`).join("\n"),
    "## Links",
    [
      `- [README for agents](${ORIGIN}/llms.txt)`,
      `- [Source on GitHub](${repository})`,
      `- [Latest release](${repository}/releases/latest)`,
      `- [Licences](${ORIGIN}/licences.txt)`,
    ].join("\n"),
  ].join("\n\n") + "\n";
}

const inline = (part: Inline) => (typeof part === "string" ? part : `[${part.text}](${part.href})`);

export const pageMarkdown = (page: Page) =>
  [
    frontmatter({ title: page.title, description: page.description, canonical: `${ORIGIN}${page.path}` }),
    `# ${page.headline}`,
    ...page.blocks.flatMap((block) => [`## ${block.heading}`, ...block.paragraphs.map((paragraph) => paragraph.map(inline).join(""))]),
  ].join("\n\n") + "\n";

export function llmsTxt(root: string): string {
  const readme = readFileSync(join(root, "README.md"), "utf8");
  const at = readme.indexOf("\n## Install\n") + 1;
  if (at === 0) throw new Error("README.md: no Install section to put the agent guidance before");
  return absoluteLinks(root, readme.slice(0, at) + WHEN_TO_USE + readme.slice(at));
}

export const robotsTxt = () => ["User-agent: *", "Allow: /", "", `Sitemap: ${ORIGIN}/sitemap.xml`, ""].join("\n");

export const sitemapXml = () =>
  [
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">',
    ...["/", ...PAGES.map((page) => page.path)].map((path) => `  <url><loc>${ORIGIN}${path}</loc></url>`),
    "</urlset>",
    "",
  ].join("\n");

const RELATIVE = /^(?![a-z][a-z0-9+.-]*:|#|\/)/i;

export function absoluteLinks(root: string, markdown: string): string {
  const { repository } = release(root);
  const file = (path: string) => `${repository.replace("https://github.com/", "https://raw.githubusercontent.com/")}/main/${path}`;
  const page = (target: string) => {
    const path = decodeURIComponent(target.split(/[?#]/)[0]!);
    return `${repository}/${statSync(join(root, path)).isDirectory() ? "tree" : "blob"}/main/${target}`;
  };
  const relative = (target: string, absolute: (target: string) => string) => (RELATIVE.test(target) ? absolute(target) : target);
  const rewrite = (prose: string) =>
    prose
      .replace(/(!\[[^\]]*\]\()([^)\s]+)\)/g, (_, head: string, target: string) => `${head}${relative(target, file)})`)
      .replace(/\]\(([^)\s]+)\)/g, (_, target: string) => `](${relative(target, page)})`)
      .replace(/\b(src|srcset)="([^"]+)"/g, (_, name: string, target: string) => `${name}="${relative(target, file)}"`);
  return markdown
    .split(/(^```[\s\S]*?^```)/m)
    .map((part, index) => (index % 2 ? part : rewrite(part)))
    .join("");
}

export const publishedFor = (demo: boolean) =>
  ({
    "llms.txt": llmsTxt,
    "licences.txt": licenceText,
    "index.md": homeMarkdown,
    ...Object.fromEntries(pagesFor(demo).map((page) => [`${page.path.slice(1)}.md`, () => pageMarkdown(page)])),
    "robots.txt": robotsTxt,
    "sitemap.xml": sitemapXml,
  }) satisfies Record<string, (root: string) => string>;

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
    `export const hero = ${JSON.stringify(hero(root))}; export const slots = ${JSON.stringify(slotData(root, join(root, RENDERS)))}; export const og = ${JSON.stringify(ogImage(join(root, RENDERS)))};`,
} satisfies Record<string, (root: string) => string>;

type Id = keyof typeof modules;

const isId = (id: string): id is Id => Object.hasOwn(modules, id);

export function publish(root: string, demo: boolean): Plugin {
  return {
    name: "sosie-publish",
    applyToEnvironment: (environment) => environment.name === "client",
    generateBundle() {
      for (const [fileName, text] of Object.entries(publishedFor(demo))) this.emitFile({ type: "asset", fileName, source: text(root) });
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
