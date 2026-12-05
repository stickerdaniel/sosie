import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const rust = (root: string, dir: string) =>
  readdirSync(join(root, dir), { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".rs"))
    .map((file) => readFileSync(join(root, dir, file), "utf8"));

const literals = (text: string, pattern: RegExp) => [...text.matchAll(pattern)].map((match) => match[1]!);

function body(text: string, from: number): string {
  let depth = 1;
  let at = from;
  for (; depth && at < text.length; at += 1) {
    if (text[at] === "{") depth += 1;
    else if (text[at] === "}") depth -= 1;
  }
  return text.slice(from, at);
}

export type CodeMethod = { owner: string; codes: string[]; delegates: string[] };

export function codeMethods(text: string): CodeMethod[] {
  const methods: CodeMethod[] = [];
  for (const impl of text.matchAll(/impl\s+(?:<[^>]*>\s*)?(\w+)(?:<[^>]*>)?\s*\{/g)) {
    const block = body(text, impl.index! + impl[0].length);
    for (const method of block.matchAll(/fn code\((?:self|&self)\)[^{]*\{/g)) {
      const code = body(block, method.index! + method[0].length);
      methods.push({ owner: impl[1]!, codes: literals(code, /"([a-z0-9-]+)"/g), delegates: literals(code, /\b(\w+)\.code\(\)/g) });
    }
  }
  return methods;
}

export function errorCodes(root: string): Set<string> {
  const methods = ["crates/sosie-core/src", "crates/sosie-resolve/src"].flatMap((dir) => rust(root, dir).flatMap(codeMethods));
  const codes = new Set(methods.flatMap((method) => method.codes));
  for (const text of rust(root, "crates/sosie-web/src")) for (const code of literals(text, /SosieError::new\(\s*"([a-z0-9-]+)"/g)) codes.add(code);
  const driver = readFileSync(join(root, "site/src/lib/sosie/driver.ts"), "utf8");
  const failure = driver.match(/export type Failure = ([^;]+);/)![1]!;
  for (const code of literals(failure, /"([a-z0-9-]+)"/g)) codes.add(code);
  for (const file of ["job", "cooldown", "client", "draw"]) {
    for (const code of literals(readFileSync(join(root, `site/src/lib/sosie/${file}.ts`), "utf8"), /code: "([a-z0-9-]+)"/g)) codes.add(code);
  }
  return codes;
}

export function warningCodes(root: string): string[] {
  const spec = readFileSync(join(root, "SPEC.md"), "utf8");
  const section = spec.slice(spec.indexOf("### Warnings"), spec.indexOf("## Goldens"));
  return literals(section, /^\| `([a-z0-9-]+)` \| (?:loss|info) \|$/gm);
}
