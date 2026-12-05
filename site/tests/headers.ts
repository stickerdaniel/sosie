import { readFileSync } from "node:fs";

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
