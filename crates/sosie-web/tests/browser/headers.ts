import { readFileSync } from "node:fs";
import { join } from "node:path";
import { HERE } from "./paths.ts";

export const FIXTURE = join(HERE, "_headers");

interface Rule {
  pattern: RegExp;
  headers: Record<string, string>;
}

function parse(text: string): Rule[] {
  const rules: Rule[] = [];
  for (const line of text.split("\n")) {
    if (!line.trim() || line.trimStart().startsWith("#")) continue;
    if (!/^\s/.test(line)) {
      const source = line.trim().replace(/[.+?^${}()|[\]\\]/g, "\\$&").replaceAll("*", ".*");
      rules.push({ pattern: new RegExp(`^${source}$`), headers: {} });
      continue;
    }
    const rule = rules.at(-1);
    const colon = line.indexOf(":");
    if (!rule || colon < 0) throw new Error(`_headers: no rule or no colon in ${JSON.stringify(line)}`);
    rule.headers[line.slice(0, colon).trim().toLowerCase()] = line.slice(colon + 1).trim();
  }
  return rules;
}

const rules = parse(readFileSync(FIXTURE, "utf8"));

export function headersFor(path: string): Record<string, string> {
  return Object.assign({}, ...rules.filter((r) => r.pattern.test(path)).map((r) => r.headers));
}
