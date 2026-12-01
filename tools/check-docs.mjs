import { existsSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const DOCS = ["README.md", "CONTRIBUTING.md", "SECURITY.md"];

const EXTERNAL = /^[a-z][a-z0-9+.-]*:/i;

const stripFences = (text) => text.replace(/^([ \t]*)(`{3,}|~{3,})[^\n]*\n[\s\S]*?^\1\2[^\n]*$/gm, "");
const stripCode = (text) => stripFences(text).replace(/(`+)[\s\S]*?\1/g, "");

export function slugs(markdown) {
  const seen = new Map();
  const out = new Set();
  for (const [, raw] of stripFences(markdown).matchAll(/^#{1,6}[ \t]+(.+?)[ \t#]*$/gm)) {
    const text = raw
      .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
      .replace(/<[^>]+>/g, "")
      .replace(/[`*~]/g, "");
    const base = text.toLowerCase().replace(/[^\p{L}\p{M}\p{N}\p{Pc} -]/gu, "").replace(/ /g, "-");
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    out.add(n === 0 ? base : `${base}-${n}`);
  }
  for (const [, id] of markdown.matchAll(/<a\s[^>]*(?:name|id)="([^"]+)"/g)) out.add(id);
  return out;
}

export function targets(markdown) {
  const text = stripCode(markdown);
  const found = [];
  for (const [, target] of text.matchAll(/!?\[[^\]]*\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)/g)) found.push(target);
  for (const [, target] of text.matchAll(/^\s*\[[^\]]+\]:\s*<?(\S+?)>?(?:\s+"[^"]*")?\s*$/gm)) found.push(target);
  for (const [, target] of text.matchAll(/\s(?:href|src)="([^"]+)"/g)) found.push(target);
  for (const [, set] of text.matchAll(/\ssrcset="([^"]+)"/g)) {
    for (const entry of set.split(",")) found.push(entry.trim().split(/\s+/)[0]);
  }
  return found.filter(Boolean);
}

export function check(root, docs = DOCS) {
  const errors = [];
  const slugCache = new Map();
  const slugsOf = (file) => {
    if (!slugCache.has(file)) slugCache.set(file, slugs(readFileSync(file, "utf8")));
    return slugCache.get(file);
  };
  for (const doc of docs) {
    const file = join(root, doc);
    if (!existsSync(file)) {
      errors.push(`${doc}: file missing`);
      continue;
    }
    for (const target of targets(readFileSync(file, "utf8"))) {
      if (EXTERNAL.test(target) || target.startsWith("//")) continue;
      const [pathPart, fragment] = target.split("#", 2);
      const path = decodeURIComponent(pathPart);
      const dest = path === "" ? file : path.startsWith("/") ? join(root, path) : resolve(dirname(file), path);
      const shown = relative(root, dest) || ".";
      if (shown.startsWith("..")) {
        errors.push(`${doc}: ${target} leaves the repository`);
        continue;
      }
      if (!existsSync(dest)) {
        errors.push(`${doc}: ${target} points at missing ${shown}`);
        continue;
      }
      if (fragment !== undefined && /\.md$/i.test(dest) && statSync(dest).isFile() && !slugsOf(dest).has(decodeURIComponent(fragment))) {
        errors.push(`${doc}: ${target} names no heading in ${shown}`);
      }
    }
  }
  return errors;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const errors = check(root);
  if (errors.length) {
    console.error(errors.join("\n"));
    process.exit(1);
  }
  console.log(`docs ok: ${DOCS.join(", ")}`);
}
