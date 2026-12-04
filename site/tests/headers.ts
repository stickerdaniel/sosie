import { readFileSync } from "node:fs";

export function siteHeaders(file = "static/_headers"): Record<string, string> {
  const [path, ...lines] = readFileSync(file, "utf8").trimEnd().split("\n");
  if (path !== "/*") throw new Error(`${file}: expected one rule for /*, found ${path}`);
  return Object.fromEntries(
    lines.map((line) => {
      const at = line.indexOf(":");
      return [line.slice(0, at).trim().toLowerCase(), line.slice(at + 1).trim()];
    }),
  );
}
