import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const DOCS = ["README.md", "docs/install.md", "docs/GALLERY.md", ".github/CONTRIBUTING.md", ".github/SECURITY.md"];
export const COMMANDS = "examples/commands.sh";
export const EXPECTED = "examples/expected.json";
export const OUTPUTS = "docs/readme";
export const BANNER = "docs/banner";
export const INSTALL = "docs/install.md";

const EXTERNAL = /^[a-z][a-z0-9+.-]*:/i;

export const stripFences = (text) => text.replace(/^([ \t]*)(`{3,}|~{3,})[^\n]*\n[\s\S]*?^\1\2[^\n]*$/gm, "");
export const stripCode = (text) => stripFences(text).replace(/(`+)[\s\S]*?\1/g, "");

const TAG = /<([a-z][a-z0-9-]*)((?:\s+[^\s"'>\/=]+(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s"'=<>`]+))?)*)\s*\/?>/gi;

const INLINE = new RegExp(
  String.raw`(?<fence>\`+)(?<code>[\s\S]*?)\k<fence>|<!--[\s\S]*?-->|${TAG.source}|<\/[a-z][a-z0-9-]*\s*>|\\(?<escaped>[!-\/:-@[-\`{-~])`,
  "gi",
);

const unformat = (text) =>
  text
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(^|[^\p{L}\p{N}_])_{1,3}(?=\S)(.+?)(?<=\S)_{1,3}(?![\p{L}\p{N}_])/gu, "$1$2")
    .replace(/[*~]/g, "");

const plain = (text) => {
  const kept = [];
  const masked = text.replace(INLINE, (...match) => {
    const { code, escaped } = match.at(-1);
    const literal = code ?? escaped;
    return literal === undefined ? "" : `\uE000${kept.push(literal) - 1}\uE001`;
  });
  return unformat(masked).replace(/\uE000(\d+)\uE001/g, (_, i) => kept[Number(i)]);
};

function headings(markdown) {
  const text = stripFences(markdown);
  const atx = [...text.matchAll(/^ {0,3}#{1,6}[ \t]+(.+?)(?:[ \t]+#+)?[ \t]*$/gm)];
  const setext = [...text.matchAll(/^ {0,3}(?!\d{1,9}[.)](?:\s|$))([^\s#|>*+-].*)\n {0,3}(?:=+|-+)[ \t]*$/gm)];
  return [...atx, ...setext].sort((a, b) => a.index - b.index).map((m) => m[1].trim());
}

const ATTR = /\s*([^\s"'>\/=]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/gy;

const attrs = (text, name) => {
  const values = [];
  ATTR.lastIndex = 0;
  for (let m; (m = ATTR.exec(text)) && m[0]; ) {
    if (m[1].toLowerCase() === name) values.push(m[2] ?? m[3] ?? m[4] ?? "");
  }
  return values;
};

export function slugs(markdown) {
  const seen = new Map();
  const out = new Set();
  for (const heading of headings(markdown)) {
    const base = plain(heading).toLowerCase().replace(/[^\p{L}\p{M}\p{N}\p{Pc} -]/gu, "").replace(/ /g, "-");
    let slug = base;
    while (seen.has(slug)) {
      const n = seen.get(base) + 1;
      seen.set(base, n);
      slug = `${base}-${n}`;
    }
    seen.set(slug, 0);
    out.add(slug);
  }
  for (const [, name, tag] of stripFences(markdown).matchAll(TAG)) {
    if (name.toLowerCase() === "a") for (const id of [...attrs(tag, "name"), ...attrs(tag, "id")]) out.add(id);
  }
  return out;
}

const unbracket = (dest) => dest.replace(/^<(.*)>$/, "$1");

const VISIBLE = /^([ \t]*)(`{3,}|~{3,})[^\n]*\n[\s\S]*?^\1\2[^\n]*$|(`+)[\s\S]*?\3|<!--[\s\S]*?(?:-->|$(?![\s\S]))/gm;

export const stripComments = (text) => text.replace(VISIBLE, (m) => (m.startsWith("<!--") ? "" : m));

export function targets(markdown) {
  const text = stripCode(markdown);
  const found = [];
  for (const [, dest] of text.matchAll(/\]\(\s*(<[^>\n]*>|[^\s()]+(?:\([^\s()]*\)[^\s()]*)*)/g)) found.push(unbracket(dest));
  for (const [, dest] of text.matchAll(/^ {0,3}\[[^\]]+\]:\s*(<[^>\n]*>|\S+)/gm)) found.push(unbracket(dest));
  for (const [, , tag] of text.matchAll(TAG)) {
    found.push(...attrs(tag, "href"), ...attrs(tag, "src"));
    for (const set of attrs(tag, "srcset")) {
      for (const entry of set.split(",")) found.push(entry.trim().split(/\s+/)[0]);
    }
  }
  return found.filter(Boolean);
}

function destination(root, file, target) {
  const path = decodeURIComponent(target.split("#", 1)[0].split("?")[0]);
  return path === "" ? file : path.startsWith("/") ? join(root, path) : resolve(dirname(file), path);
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
      const fragment = target.split("#", 2)[1];
      const dest = destination(root, file, target);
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

const FENCE = /^([ \t]*)(`{3,}|~{3,})[^\n]*\n([\s\S]*?)^\1\2[^\n]*$/gm;

function fencedLines(markdown) {
  const lines = [];
  for (const m of markdown.matchAll(FENCE)) {
    lines.push(...m[3].split("\n").map((l) => l.trim()));
  }
  return new Set(lines);
}

export const shownLines = (root, doc) => [...fencedLines(stripComments(readFileSync(join(root, doc), "utf8")))];

export function commands(root, readme = "README.md") {
  const run = new Set(
    readFileSync(join(root, COMMANDS), "utf8")
      .split("\n")
      .map((l) => l.trim()),
  );
  return shownLines(root, readme)
    .filter((l) => /^sosie \S+ examples\//.test(l) && !run.has(l))
    .map((l) => `${readme}: "${l}" is no command line of ${COMMANDS}`);
}

export function outputs(root, readme = "README.md") {
  const expected = JSON.parse(readFileSync(join(root, EXPECTED), "utf8"));
  const shown = existsSync(join(root, OUTPUTS)) ? readdirSync(join(root, OUTPUTS)) : [];
  const stale = shown.flatMap((name) => {
    const path = `${OUTPUTS}/${name}`;
    if (!Object.hasOwn(expected, name)) return [`${path}: ${EXPECTED} names no output ${name}`];
    const hash = createHash("sha256").update(readFileSync(join(root, path))).digest("hex");
    return hash === expected[name] ? [] : [`${path}: differs from the output ${name} in ${EXPECTED}`];
  });
  const file = join(root, readme);
  const elsewhere = images(readFileSync(file, "utf8"))
    .filter((src) => !EXTERNAL.test(src) && !src.startsWith("//"))
    .filter((src) => ![OUTPUTS, BANNER].includes(dirname(relative(root, destination(root, file, src)))))
    .map((src) => `${readme}: ${src} is neither an output in ${OUTPUTS} nor the banner in ${BANNER}`);
  return [...stale, ...elsewhere];
}

function images(markdown) {
  const text = stripCode(stripComments(markdown));
  const found = [...text.matchAll(/!\[[^\]]*\]\(\s*(<[^>\n]*>|[^\s()]+)/g)].map(([, dest]) => unbracket(dest));
  const label = (name) => name.trim().replace(/\s+/g, " ").toLowerCase();
  const definitions = new Map();
  for (const [, name, dest] of text.matchAll(/^ {0,3}\[([^\]]+)\]:\s*(<[^>\n]*>|\S+)/gm)) {
    if (!definitions.has(label(name))) definitions.set(label(name), unbracket(dest));
  }
  for (const [, alt, ref] of text.matchAll(/!\[([^\]]*)\](?:\[([^\]]*)\]|(?!\())/g)) {
    const dest = definitions.get(label(ref || alt));
    if (dest) found.push(dest);
  }
  for (const [, name, tag] of text.matchAll(TAG)) {
    if (name.toLowerCase() === "img") found.push(...attrs(tag, "src"));
    if (name.toLowerCase() === "source") {
      for (const set of attrs(tag, "srcset")) for (const entry of set.split(",")) found.push(entry.trim().split(/\s+/)[0]);
    }
  }
  return found.filter(Boolean);
}

export const SHELL = "curl -fsSL https://sosie.page/install | sh";
export const POWERSHELL = "irm https://sosie.page/install.ps1 | iex";

export function install(root) {
  const errors = [];
  const blocks = installLines(root);
  for (const command of [SHELL, POWERSHELL]) {
    if (!blocks.some((block) => block.length === 1 && block[0] === command)) errors.push(`README.md: the Manual install section lacks "${command}"`);
  }
  const repository = readFileSync(join(root, "Cargo.toml"), "utf8").match(/^repository = "(.+)"$/m)?.[1];
  const latest = `${repository}/releases/latest`;
  for (const doc of ["README.md", INSTALL]) {
    const text = stripComments(readFileSync(join(root, doc), "utf8"));
    if (doc === INSTALL && !targets(text).includes(latest)) errors.push(`${doc}: lacks a link to ${latest}`);
    if (/sosie-\d+\.\d+\.\d+-|\/releases\/tag\/v?\d|--(?:tag|version)[=\s]+["']?v?\d|SOSIE_VERSION\s*=\s*["']?v?\d/.test(text)) {
      errors.push(`${doc}: use the latest release instead of a fixed version`);
    }
    for (const line of fencedLines(text)) {
      if (line.startsWith("cargo install ") && line !== 'cargo install --git https://sosie.page/git --tag "$tag" --locked') {
        errors.push(`${doc}: build the latest stable tag instead of "${line}"`);
      }
    }
  }
  return errors;
}

export function installLines(root, readme = "README.md") {
  const text = stripComments(readFileSync(join(root, readme), "utf8"));
  const fences = [...text.matchAll(FENCE)].map((m) => ({
    start: m.index,
    end: m.index + m[0].length,
    lines: m[3].split("\n").filter((l) => l.trim()),
  }));
  const outside = (index) => !fences.some((f) => index >= f.start && index < f.end);
  const heads = [...text.matchAll(/^ {0,3}(#{1,6})[ \t]+(.+?)[ \t]*$/gm)].filter((m) => outside(m.index));
  const at = heads.findIndex((m) => m[1] === "##" && m[2] === "Manual install");
  if (at < 0) return [];
  const end = heads.slice(at + 1).find((m) => m[1].length <= 2)?.index ?? text.length;
  return fences.filter((f) => f.start > heads[at].index && f.start < end).map((f) => f.lines);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const errors = [...check(root), ...commands(root), ...outputs(root), ...install(root)];
  if (errors.length) {
    console.error(errors.join("\n"));
    process.exit(1);
  }
  console.log(`docs ok: ${DOCS.join(", ")}; README.md runs only lines of ${COMMANDS}, ${OUTPUTS} matches ${EXPECTED}, and the install examples use the latest release`);
}
