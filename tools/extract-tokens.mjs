import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

const run = promisify(execFile);
const OUT = new URL("../assets/primer-tokens.json", import.meta.url);
const TOKENS = [
  "bgColor-default",
  "bgColor-muted",
  "bgColor-neutral-muted",
  "bgColor-success-emphasis",
  "bgColor-danger-emphasis",
  "borderColor-default",
  "borderColor-muted",
  "borderColor-emphasis",
  "fgColor-default",
  "fgColor-muted",
  "fgColor-success",
  "fgColor-danger",
  "fgColor-accent",
  "fgColor-attention",
  "fgColor-done",
  "fgColor-onEmphasis",
  "borderColor-accent-emphasis",
  "borderColor-success-emphasis",
  "borderColor-done-emphasis",
  "borderColor-attention-emphasis",
  "borderColor-danger-emphasis",
  "bgColor-accent-muted",
  "bgColor-success-muted",
  "bgColor-danger-muted",
  "timelineBadge-bgColor",
  "button-default-bgColor-rest",
  "button-default-borderColor-rest",
  ...[
    "additionLine-bgColor", "additionNum-bgColor", "additionWord-bgColor", "deletionLine-bgColor", "deletionNum-bgColor",
    "deletionWord-bgColor", "hunkLine-bgColor", "hunkLine-fgColor", "hunkNum-bgColor-rest",
  ].map((t) => `diffBlob-${t}`),
  ...[
    "brackethighlighter-angle", "brackethighlighter-unmatched", "carriage-return-bg", "carriage-return-text", "comment",
    "constant", "constant-other-reference-link", "entity", "entity-tag", "invalid-illegal-bg", "invalid-illegal-text",
    "keyword", "markup-bold", "markup-changed-bg", "markup-changed-text", "markup-deleted-bg", "markup-deleted-text",
    "markup-heading", "markup-ignored-bg", "markup-ignored-text", "markup-inserted-bg", "markup-inserted-text",
    "markup-italic", "markup-list", "meta-diff-range", "storage-modifier-import", "string", "string-regexp",
    "sublimelinter-gutter-mark", "variable",
  ].map((t) => `color-prettylights-syntax-${t}`),
];

const dir = await mkdtemp(join(tmpdir(), "primer-"));
try {
  const { stdout } = await run("npm", ["pack", "@primer/primitives@11.10.0", "--silent", "--pack-destination", dir]);
  await run("tar", ["xzf", join(dir, stdout.trim()), "-C", dir]);
  const pkg = JSON.parse(await readFile(join(dir, "package/package.json"), "utf8"));
  const read = async (theme) => {
    const css = await readFile(join(dir, `package/dist/css/functional/themes/${theme}.css`), "utf8");
    const value = (token, depth = 0) => {
      const match = css.match(new RegExp(`--${token}:\\s*([^;]+);`));
      if (!match || depth > 8) throw new Error(`${theme}.css has no --${token}`);
      const v = match[1].trim();
      const ref = v.match(/^var\(--([^,)]+)\)$/);
      return ref ? value(ref[1], depth + 1) : v;
    };
    return Object.fromEntries(TOKENS.map((token) => [token, value(token)]));
  };
  const typography = await readFile(join(dir, "package/dist/css/functional/typography/typography.css"), "utf8");
  const fontStack = typography.match(/--fontStack-system:\s*([^;]+);/)?.[1].trim();
  if (!fontStack) throw new Error("typography.css has no --fontStack-system");
  const tokens = {
    package: `@primer/primitives@${pkg.version}`,
    fontStack,
    themes: { light: await read("light"), dark: await read("dark") },
  };
  await writeFile(OUT, `${JSON.stringify(tokens, null, "\t")}\n`);
  console.log(tokens.package);
} finally {
  await rm(dir, { recursive: true, force: true });
}
