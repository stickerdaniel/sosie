const f = "```";
const s = (text) => `${f}suggestion\n${text}${text ? "\n" : ""}${f}`;

export const PULL = {
  key: "rv-pull",
  title: "Review fixtures",
  base: "fixture-review-base",
  head: "fixture-reviews",
  body: "Reviews on this pull request are review fixtures for sosie. It stays open and is never merged.",
  baseMessage: "Add the base files of the review fixtures",
  headMessage: "Change the files that the review fixtures comment on",
};

const parserBase = `use std::collections::HashMap;

pub struct Item {
    pub name: String,
    pub weight: u32,
}

pub fn parse_line(line: &str) -> Option<Item> {
    let mut parts = line.split(',');
    let name = parts.next()?.trim().to_string();
    let weight = parts.next()?.trim().parse().ok()?;
    Some(Item { name, weight })
}

pub fn total_weight(items: &[Item]) -> u32 {
    let mut total = 0;
    for item in items {
        total += item.weight;
    }
    total
}

pub fn heaviest(items: &[Item]) -> Option<&Item> {
    items.iter().max_by_key(|item| item.weight)
}

pub fn index_by_name(items: &[Item]) -> HashMap<String, u32> {
    let mut map = HashMap::new();
    for item in items {
        map.insert(item.name.clone(), item.weight);
    }
    map
}

pub fn describe(item: &Item) -> String {
    format!("{} weighs {}", item.name, item.weight)
}

pub fn lightest(items: &[Item]) -> Option<&Item> {
    items.iter().min_by_key(|item| item.weight)
}

pub fn names(items: &[Item]) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        out.push(item.name.clone());
    }
    out
}

pub fn summary(items: &[Item]) -> String {
    let count = items.len();
    let total = total_weight(items);
    format!("{count} items, {total} in total")
}

pub fn filter_heavy(items: &[Item], limit: u32) -> Vec<&Item> {
    items.iter().filter(|item| item.weight > limit).collect()
}
`;

const parserHead = `use std::collections::HashMap;

pub struct Item {
    pub name: String,
    pub weight: u32,
}

pub fn parse_line(line: &str) -> Option<Item> {
    let mut parts = line.split(',');
    let name = parts.next()?.trim().to_string();
    let weight: u32 = parts.next()?.trim().parse().ok()?;
    Some(Item { name, weight })
}

pub fn total_weight(items: &[Item]) -> u32 {
    let mut total: u32 = 0;
    for item in items {
        total = total.saturating_add(item.weight);
    }
    total
}

pub fn heaviest(items: &[Item]) -> Option<&Item> {
    items.iter().max_by_key(|item| item.weight)
}

pub fn index_by_name(items: &[Item]) -> HashMap<&str, u32> {
    let mut map = HashMap::new();
    // Names repeat, the last weight wins.
    for item in items {
        map.insert(item.name.as_str(), item.weight);
    }
    map
}

pub fn describe(item: &Item) -> String {
    format!("{} weighs {} units", item.name,item.weight)
}

pub fn lightest(items: &[Item]) -> Option<&Item> {
    items.iter().min_by_key(|item| item.weight).filter(|item| item.weight > 0)
}

pub fn names(items: &[Item]) -> Vec<String> {
    let mut out = Vec::with_capacity(items.len());
    out.extend(items.iter().map(|item| item.name.clone()));
    out
}

pub fn summary(items: &[Item]) -> String {
    let count = items.len();
    let total = total_weight(items);
    format!("{count} items weigh {total} in total, the heaviest is {}", heaviest(items).map_or("none", |item| item.name.as_str()))
}

pub fn filter_heavy(items: &[Item], limit: u32) -> Vec<&Item> {
    let mut heavy: Vec<&Item> = items.iter().filter(|item| item.weight > limit).collect();
    heavy.sort_by_key(|item| std::cmp::Reverse(item.weight));
    heavy
}
`;

const clientBase = `export interface Options {
  baseUrl: string;
  timeoutMs: number;
  retries: number;
}

export const defaults: Options = {
  baseUrl: "https://example.com/api",
  timeoutMs: 5000,
  retries: 2,
};

export function endpoint(options: Options, path: string): string {
  return \`\${options.baseUrl}/\${path}\`;
}

export function banner(name: string): string {
  return "Client " + name;
}

export async function fetchJson(url: string, options: Options): Promise<unknown> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), options.timeoutMs);
  try {
    const response = await fetch(url, { signal: controller.signal });
    return await response.json();
  } finally {
    clearTimeout(timer);
  }
}

export function backoff(attempt: number): number {
  return 100 * 2 ** attempt;
}

export function describe(options: Options): string {
  return \`\${options.baseUrl} with \${options.retries} retries\`;
}
`;

const clientHead = `// Client for the example API.
export interface Options {
  baseUrl: string;
  timeoutMs: number;
  retries: number;
}

export const defaults: Options = {
  baseUrl: "https://example.com/api",
  timeoutMs: 10_000,
  retries: 3,
};

export function endpoint(options: Options, path: string): string {
  return new URL(path, options.baseUrl).toString();
}

export function banner(name: string): string {
  return \`Client \${name}
ready\`;
}

export async function fetchJson(url: string, options: Options): Promise<unknown> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), options.timeoutMs);
  try {
    const response = await fetch(url, { signal: controller.signal, headers: { accept: "application/json" } });
    if (!response.ok) throw new Error(\`HTTP \${response.status}\`);
    return await response.json();
  } finally {
    clearTimeout(timer);
  }
}

export function backoff(attempt: number): number {
  return Math.min(100 * 2 ** attempt, 10_000);
}

export function describe(options: Options): string {
  return \`\${options.baseUrl} with \${options.retries} retries and \${options.timeoutMs} ms\`;
}
`;

const reportBase = `import json
import sys


def load(path):
    with open(path) as handle:
        return json.load(handle)


def total(rows):
    result = 0
    for row in rows:
        result += row["amount"]
    return result


def render(rows):
    lines = []
    for row in rows:
        lines.append(f"{row['name']}: {row['amount']}")
    return "\\n".join(lines)


def main():
    rows = load(sys.argv[1])
    print(render(rows))
    print("total", total(rows))


if __name__ == "__main__":
    main()
`;

const reportHead = `import json
import sys


def load(path):
    with open(path, encoding="utf-8") as handle:
        return json.load(handle)


def total(rows):
    result = 0
    for row in rows:
        result += int(row["amount"])
    return result


def render(rows):
    lines = [f"{row['name']}: {row['amount']}" for row in rows]
    return "\\n".join(lines)


def main():
    rows = load(sys.argv[1])
    print(render(rows))
    print("rows", len(rows))
    print(f"total: {total(rows)}")


if __name__ == "__main__":
    main()
`;

const guideBase = `# Guide

Install the package and call \`load\` with a path.

    report data.json

The report lists every row.
`;

const guideHead = `# Guide

Install the package and call \`load\` with a path.

Run:

    report data.json

The report lists every row and the total.
`;

export const FILES = {
  "src/parser.rs": { base: parserBase, head: parserHead },
  "src/client.ts": { base: clientBase, head: clientHead },
  "scripts/report.py": { base: reportBase, head: reportHead },
  "docs/guide.md": { base: guideBase, head: guideHead },
  "data/lines.txt": { base: "alpha\r\nbeta\r\ngamma\r\ndelta\r\n", head: "alpha\r\nbeta two\r\ngamma\r\ndelta\r\n" },
  "build/Makefile": { base: "build:\n\tcargo build\n\ntest:\n\tcargo test\n", head: "build:\n\tcargo build --release\n\ntest:\n\tcargo test\n" },
  "docs/notes.md": { base: "# Notes\n\nKeep the notes short.", head: "# Notes\n\nKeep the notes short and dated." },
};

const R = "RIGHT";
const L = "LEFT";

export const REVIEWS = [
  {
    key: "rv-r1",
    body: "Review fixtures, part 1: suggestion classes on Rust code.",
    comments: [
      { key: "r1-one-line", class: "one-line", path: "src/parser.rs", at: [R, "    let weight: u32 = parts.next()?.trim().parse().ok()?;"], body: s("    let weight = parts.next()?.trim().parse::<u32>().ok()?;") },
      { key: "r1-multi-line", class: "multi-line", path: "src/parser.rs", from: [R, "    let mut out = Vec::with_capacity(items.len());"], at: [R, "    out.extend(items.iter().map(|item| item.name.clone()));"], body: s("    let out: Vec<String> = items.iter().map(|item| item.name.clone()).collect();") },
      { key: "r1-across-deleted", class: "across-deleted", path: "src/parser.rs", from: [R, "    let mut total: u32 = 0;"], at: [R, "        total = total.saturating_add(item.weight);"], body: `${s("    let total: u32 = items.iter().map(|item| item.weight).sum();")}\n\nOne iterator replaces the loop.` },
      { key: "r1-insertion", class: "insertion", path: "src/parser.rs", at: [R, "        map.insert(item.name.as_str(), item.weight);"], body: s("        let previous = map.insert(item.name.as_str(), item.weight);\n        debug_assert!(previous.is_none());") },
      { key: "r1-deletion", class: "deletion", path: "src/parser.rs", at: [R, "    // Names repeat, the last weight wins."], body: `${s("")}\n\nThe comment repeats the code.` },
      { key: "r1-whitespace", class: "whitespace", path: "src/parser.rs", at: [R, '    format!("{} weighs {} units", item.name,item.weight)'], body: s('    format!("{} weighs {} units", item.name, item.weight)') },
      { key: "r1-identical", class: "identical", path: "src/parser.rs", at: [R, "    items.iter().min_by_key(|item| item.weight).filter(|item| item.weight > 0)"], body: `${s("    items.iter().min_by_key(|item| item.weight).filter(|item| item.weight > 0)")}\n\nThis suggestion repeats the line unchanged.` },
      { key: "r1-left", class: "left", path: "src/parser.rs", at: [L, "    for item in items {", "names"], body: s("    for item in items.iter() {") },
      { key: "r1-context", class: "right-context", path: "src/parser.rs", at: [R, "    items.iter().max_by_key(|item| item.weight)"], body: `${s("    items.iter().max_by_key(|item| (item.weight, item.name.len()))")}\n\nA suggestion on an unchanged context line.` },
      { key: "r1-wrap", class: "wrap", path: "src/parser.rs", at: [R, '    format!("{count} items weigh {total} in total, the heaviest is {}", heaviest(items).map_or("none", |item| item.name.as_str()))'], body: s('    let heaviest = heaviest(items).map_or("none", |item| item.name.as_str());\n    format!("{count} items weigh {total} in total, the heaviest is {heaviest}")') },
    ],
  },
  {
    key: "rv-r2",
    body: "",
    comments: [
      { key: "r2-u22-template", class: "multi-line", path: "src/client.ts", from: [R, "  return `Client ${name}"], at: [R, "ready`;"], body: s("  return `Client ${name}\nis ready`;") },
      { key: "r2-two-blocks", class: "two-blocks", path: "src/client.ts", at: [R, "  retries: 3,"], body: `${s("  retries: 4,")}\n\nOr a higher value:\n\n${s("  retries: 5,")}` },
      { key: "r2-short", class: "one-line", path: "src/client.ts", at: [R, "  timeoutMs: 10_000,"], body: s("  timeoutMs: 15_000,") },
      { key: "r2-hunk-start", class: "plain-hunk-start", path: "src/client.ts", at: [R, "// Client for the example API."], body: "A plain comment on the first row of a hunk." },
      { key: "r2-long-range", class: "plain-range", path: "src/client.ts", from: [R, "  const controller = new AbortController();"], at: [R, "    return await response.json();"], body: "A plain comment on a seven-row range." },
      { key: "r2-left-plain", class: "plain-left", path: "src/client.ts", at: [L, "    const response = await fetch(url, { signal: controller.signal });"], body: "A plain comment on a deleted line." },
      { key: "r2-one-line-wrap", class: "one-line", path: "src/client.ts", at: [R, "  return Math.min(100 * 2 ** attempt, 10_000);"], body: s("  return Math.min(100 * 2 ** attempt, options.maxBackoffMs ?? 10_000) + Math.floor(Math.random() * 50);") },
      { key: "r2-across-deleted", class: "across-deleted", path: "src/client.ts", from: [R, "  const timer = setTimeout(() => controller.abort(), options.timeoutMs);"], at: [R, "    if (!response.ok) throw new Error(`HTTP ${response.status}`);"], body: s('  const timer = setTimeout(() => controller.abort(new Error("timeout")), options.timeoutMs);\n  try {\n    const response = await fetch(url, { signal: controller.signal });') },
      { key: "r2-context-wrap", class: "right-context", path: "src/client.ts", at: [R, "  const timer = setTimeout(() => controller.abort(), options.timeoutMs);"], body: s('  const timer = setTimeout(() => controller.abort(new Error("timeout")), options.timeoutMs);') },
      { key: "r2-insertion-wrap", class: "insertion", path: "src/client.ts", at: [R, "  return `${options.baseUrl} with ${options.retries} retries and ${options.timeoutMs} ms`;"], body: s('  const retries = options.retries === 1 ? "1 retry" : `${options.retries} retries`;\n  return `${options.baseUrl} with ${retries} and a timeout of ${options.timeoutMs} ms`;') },
    ],
  },
  {
    key: "rv-r3",
    body: "",
    comments: [
      { key: "r3-code-fence", class: "code-fence", path: "docs/guide.md", at: [R, "    report data.json"], body: `${f}${f}suggestion\n${f}sh\nreport data.json\n${f}\n${f}${f}` },
      { key: "r3-crlf", class: "crlf", path: "data/lines.txt", at: [R, "beta two"], body: "```suggestion\r\nbeta 2\r\n```\r\n\r\nThis body uses CRLF line endings." },
      { key: "r3-tabs", class: "tabs", path: "build/Makefile", at: [R, "\tcargo build --release"], body: s("\tcargo build --release --locked") },
      { key: "r3-no-newline", class: "no-final-newline", path: "docs/notes.md", at: [R, "Keep the notes short and dated."], body: s("Keep the notes short, dated and signed.") },
      { key: "r3-one-line-py", class: "one-line", path: "scripts/report.py", at: [R, '    with open(path, encoding="utf-8") as handle:'], body: s('    with open(path, encoding="utf-8", errors="strict", newline="") as handle:') },
      { key: "r3-multi-line-py", class: "multi-line", path: "scripts/report.py", from: [R, "    lines = [f\"{row['name']}: {row['amount']}\" for row in rows]"], at: [R, '    return "\\n".join(lines)'], body: s("    return \"\\n\".join(f\"{row['name']}: {row['amount']}\" for row in rows)") },
      { key: "r3-across-deleted-py", class: "across-deleted", path: "scripts/report.py", from: [R, "    result = 0"], at: [R, '        result += int(row["amount"])'], body: s('    result = sum(int(row["amount"]) for row in rows)') },
      { key: "r3-left-range", class: "left-range", path: "scripts/report.py", from: [L, "    lines = []"], at: [L, "    for row in rows:", "render"], start_side: L, body: s('    lines: list[str] = []\n    for row in sorted(rows, key=lambda row: row["name"]):') },
      { key: "r3-deletion-range", class: "deletion", path: "scripts/report.py", from: [R, '    print("rows", len(rows))'], at: [R, '    print(f"total: {total(rows)}")'], body: `${s("")}\n\nThe two lines print what the report already holds.` },
      { key: "r3-prose", class: "plain-prose", path: "scripts/report.py", at: [R, "    rows = load(sys.argv[1])"], body: "This line reads `sys.argv[1]` without a check.\n\n- Pass the path as an argument.\n- Print the **usage** when it is missing." },
    ],
  },
  {
    key: "rv-r4",
    body: "Review fixtures, part 4: ranges across deleted lines and long rows.",
    comments: [
      { key: "r4-across-deleted", class: "across-deleted", path: "src/parser.rs", from: [R, "pub fn filter_heavy(items: &[Item], limit: u32) -> Vec<&Item> {"], at: [R, "    heavy.sort_by_key(|item| std::cmp::Reverse(item.weight));"], body: s("pub fn filter_heavy(items: &[Item], limit: u32) -> Vec<&Item> {\n    let mut heavy: Vec<&Item> = items.iter().filter(|item| item.weight > limit).collect();\n    heavy.sort_unstable_by_key(|item| std::cmp::Reverse(item.weight));") },
      { key: "r4-short", class: "one-line", path: "src/parser.rs", at: [R, "    heavy"], body: s("    heavy.into_iter().collect()") },
      { key: "r4-one-line-wrap", class: "one-line", path: "src/parser.rs", at: [R, "    let mut heavy: Vec<&Item> = items.iter().filter(|item| item.weight > limit).collect();"], body: s("    let mut heavy: Vec<&Item> = items.iter().filter(|item| item.weight >= limit).collect();") },
      { key: "r4-context", class: "right-context", path: "src/parser.rs", at: [R, "    let name = parts.next()?.trim().to_string();"], body: s("    let name = parts.next()?.trim().to_owned();") },
      { key: "r4-one-line-ts", class: "one-line", path: "src/client.ts", at: [R, "  return new URL(path, options.baseUrl).toString();"], body: s("  return new URL(path, options.baseUrl).href;") },
      { key: "r4-across-deleted-ts", class: "across-deleted", path: "src/client.ts", from: [R, "export function endpoint(options: Options, path: string): string {"], at: [R, "  return new URL(path, options.baseUrl).toString();"], body: s("export function endpoint(options: Options, path: string): URL {\n  return new URL(path, options.baseUrl);") },
      { key: "r4-one-line-py", class: "one-line", path: "scripts/report.py", at: [R, "    lines = [f\"{row['name']}: {row['amount']}\" for row in rows]"], body: s("    lines = [f\"{row['name']}: {row['amount']:>8}\" for row in rows if row.get(\"amount\") is not None]") },
      { key: "r4-fenced-body", class: "plain-code", path: "src/client.ts", at: [R, "  timeoutMs: 10_000,"], body: `Consider a constant:\n\n${f}ts\nconst TIMEOUT_MS = 10_000;\n${f}` },
      { key: "r4-left-py", class: "left", path: "scripts/report.py", at: [L, "        lines.append(f\"{row['name']}: {row['amount']}\")"], body: s("        lines.append(f\"{row['name']}: {row['amount']:.2f}\")") },
      { key: "r4-format-py", class: "one-line", path: "scripts/report.py", at: [R, '    print(f"total: {total(rows)}")'], body: s('    print(f"total: {total(rows):,}")') },
    ],
  },
  {
    key: "rv-r5",
    body: "Review fixtures, part 5: a whole review of parity classes.",
    comments: [
      { key: "r5-one-line", class: "one-line", path: "src/client.ts", at: [R, "  retries: 3,"], body: s("  retries: 6,") },
      { key: "r5-multi-line", class: "multi-line", path: "src/parser.rs", from: [R, "    let mut out = Vec::with_capacity(items.len());"], at: [R, "    out.extend(items.iter().map(|item| item.name.clone()));"], body: s("    let out: Vec<String> = items.iter().map(|item| item.name.to_string()).collect();") },
      { key: "r5-across-deleted", class: "across-deleted", path: "scripts/report.py", from: [R, "    result = 0"], at: [R, '        result += int(row["amount"])'], body: s('    result = sum(int(row["amount"]) for row in rows if row["amount"])') },
      { key: "r5-plain-context", class: "plain-context", path: "src/parser.rs", at: [R, "    let name = parts.next()?.trim().to_string();"], body: "A plain comment on a context line, in the fifth review." },
      { key: "r5-plain-left", class: "plain-left", path: "src/client.ts", at: [L, "    const response = await fetch(url, { signal: controller.signal });"], body: "A plain comment on a deleted line, in the fifth review." },
    ],
  },
];

export const SINGLES = [
  { key: "s1-file-one", class: "file-one", path: "src/parser.rs", subject_type: "file", body: s("use std::collections::BTreeMap;") },
  { key: "s2-file-three", class: "file-three", path: "src/client.ts", subject_type: "file", body: s('// Client for the example API.\n// It retries with exponential backoff.\nexport const VERSION = "1";') },
  { key: "s3-file-plain", class: "file-plain", path: "scripts/report.py", subject_type: "file", body: "This file needs a module docstring." },
  { key: "s4-line-one", class: "one-line", path: "docs/guide.md", at: [R, "The report lists every row and the total."], body: s("The report lists every row, then the total.") },
  { key: "s5-line-plain", class: "plain-context", path: "src/client.ts", at: [R, "    clearTimeout(timer);"], body: "A plain single comment on a context line." },
  { key: "s6-line-multi", class: "multi-line", path: "src/client.ts", from: [R, "  timeoutMs: 10_000,"], at: [R, "  retries: 3,"], body: s("  timeoutMs: 15_000,\n  retries: 4,") },
  { key: "u15-left-across-added", class: "u15-left-across-added", path: "src/parser.rs", from: [L, "    let mut total = 0;"], at: [L, "        total += item.weight;"], start_side: L, body: s("    let total: u32 = items.iter().map(|item| item.weight).sum();") },
  { key: "u15-left-to-right", class: "u15-left-to-right", path: "src/parser.rs", from: [L, "    let mut total = 0;"], at: [R, "        total = total.saturating_add(item.weight);"], start_side: L, body: s("    let total: u32 = items.iter().map(|item| item.weight).sum();") },
  { key: "u15-right-to-left", class: "u15-right-to-left", path: "src/parser.rs", from: [R, "    let mut total: u32 = 0;"], at: [L, "        total += item.weight;"], start_side: R, body: s("    let total: u32 = items.iter().map(|item| item.weight).sum();") },
];

export const U16_PROBE = {
  key: "u16-probe",
  pull: 2,
  body: "",
  comment: { path: "src/greet.rs", subject_type: "file", body: "A probe: a file comment inside a create-review call." },
};
