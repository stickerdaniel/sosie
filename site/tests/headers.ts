import { readFileSync } from "node:fs";
import { extname } from "node:path";

export function headerRules(file = "static/_headers"): Record<string, Record<string, string>> {
  const rules: Record<string, Record<string, string>> = {};
  let rule: Record<string, string> | undefined;
  for (const line of readFileSync(file, "utf8").split("\n")) {
    if (!line.trim()) continue;
    if (!/^\s/.test(line)) {
      rules[line.trim()] = rule = {};
      continue;
    }
    const at = line.indexOf(":");
    if (!rule || at < 0) throw new Error(`${file}: no rule or no colon in ${JSON.stringify(line)}`);
    rule[line.slice(0, at).trim().toLowerCase()] = line.slice(at + 1).trim();
  }
  return rules;
}

export function siteHeaders(file = "static/_headers"): Record<string, string> {
  const every = headerRules(file)["/*"];
  if (!every) throw new Error(`${file}: no rule for /*`);
  return every;
}

export function headersFor(path: string, file = "static/_headers"): Record<string, string> {
  const headers: Record<string, string> = {};
  for (const [rule, values] of Object.entries(headerRules(file))) {
    if (rule.endsWith("*") ? path.startsWith(rule.slice(0, -1)) : path === rule) Object.assign(headers, values);
  }
  return headers;
}

export const TYPES: Record<string, string> = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".wasm": "application/wasm",
  ".ts": "text/plain",
  ".ttf": "font/ttf",
  ".ttc": "font/collection",
  ".css": "text/css",
  ".json": "application/json",
  ".woff2": "font/woff2",
  ".webp": "image/webp",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".ico": "image/x-icon",
  ".md": "text/markdown; charset=utf-8",
  ".txt": "text/plain; charset=utf-8",
  ".xml": "application/xml",
  ".webmanifest": "application/manifest+json",
};

export const typeOf = (path: string, file = path): string => headersFor(path)["content-type"] ?? TYPES[extname(file)] ?? "application/octet-stream";
