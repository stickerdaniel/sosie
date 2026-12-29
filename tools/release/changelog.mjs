import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

export const DIR = "changelog.d";
export const HIGHLIGHTS = ".github/release-highlights.md";
export const MAX_HIGHLIGHTS = 3;
export const REPO = "stickerdaniel/sosie";
export const MAX_CHARS = 90;
export const EXEMPT_SCOPES = ["site", "ci", "deps"];
export const HEADINGS = { breaking: "Breaking changes", feat: "Added", fix: "Fixed", perf: "Performance" };

const TYPES = Object.keys(HEADINGS);
const NAME = new RegExp(`^([1-9][0-9]*)\\.(${TYPES.join("|")})\\.md$`);
const TITLE = /^([a-z]+)(?:\(([^()\s]+)\))?(!)?: \S/;
const RELEASE = /^## \[(\d+)\.(\d+)\.(\d+)\] - \d{4}-\d{2}-\d{2}$/m;
const PR_LINK = /(?<![\w&])#\d+\b|\/pull\/\d/;

const PR = String.raw`\[#\d+\]\(https://github\.com/${REPO}/pull/\d+\)`;
const CREDIT = new RegExp(String.raw` \(${PR}(?:, ${PR})*(?: by @[A-Za-z0-9-]+(?:\[bot\])?)?\)$`);

export class ChangelogError extends Error {}

export function bulletSentences(changelog) {
  const bullets = [];
  let open = false;
  for (const row of changelog.split("\n")) {
    const bullet = /^[-*] /.test(row);
    const continued = open && /^\s+\S/.test(row);
    if (bullet) bullets.push(row.slice(2).trim());
    else if (continued) bullets[bullets.length - 1] += ` ${row.trim()}`;
    open = bullet || continued;
  }
  return bullets.map((bullet) => bullet.replace(CREDIT, ""));
}

export function requiredType(title) {
  const match = TITLE.exec(title);
  if (!match) throw new ChangelogError(`the title "${title}" lacks the form <type>(<scope>): <Subject>`);
  const [, type, scope, breaking] = match;
  if (scope && EXEMPT_SCOPES.includes(scope)) return null;
  if (breaking) return "breaking";
  return TYPES.includes(type) ? type : null;
}

export function parseName(name) {
  const match = NAME.exec(name);
  return match && { number: Number(match[1]), type: match[2] };
}

export function fragmentError(name, text) {
  if (!parseName(name)) return `${DIR}/${name}: name it ${DIR}/<PR number>.<${TYPES.join("|")}>.md`;
  if (!text.endsWith("\n") || text.slice(0, -1).includes("\n")) return `${DIR}/${name}: write one line that ends in a newline`;
  const line = text.trim();
  if (!line) return `${DIR}/${name}: write one sentence that says what changes for users`;
  const length = [...line].length;
  if (length > MAX_CHARS) return `${DIR}/${name}: ${length} characters, the limit is ${MAX_CHARS}; put details in the PR description`;
  if (PR_LINK.test(line.replace(/`[^`]*`/g, ""))) return `${DIR}/${name}: leave out the PR link, the release bump adds it`;
  return null;
}

export function check({ number, title, files }) {
  const errors = [];
  for (const file of files) {
    if (file.path === DIR && file.status !== "D") errors.push(`${DIR} must stay a directory`);
    if (!file.path.startsWith(`${DIR}/`) || file.status === "D" || file.path === `${DIR}/README.md`) continue;
    const name = file.path.slice(DIR.length + 1);
    const error = file.mode === "100644" ? fragmentError(name, file.text) : `${file.path}: must be a regular file`;
    if (error) errors.push(error);
  }
  const type = requiredType(title);
  const own = `${DIR}/${number}.${type}.md`;
  if (type && !files.some((file) => file.path === own && file.status === "A")) {
    errors.push(`a ${type} pull request adds ${own} with one sentence of at most ${MAX_CHARS} characters`);
  }
  return errors;
}

const versionOf = (text) => text.split(".").map(Number);
const newer = (a, b) => {
  const [x, y] = [versionOf(a), versionOf(b)];
  const i = x.findIndex((part, index) => part !== y[index]);
  return i >= 0 && x[i] > y[i];
};

export function fold({ changelog, fragments, highlights = [], version, date, authors }) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new ChangelogError(`${version} is not a version x.y.z`);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) throw new ChangelogError(`${date} is not a date YYYY-MM-DD`);
  if (!fragments.length) throw new ChangelogError(`${DIR} holds no fragment, so ${version} has no entry`);
  if (/^## \[Unreleased\]/m.test(changelog)) throw new ChangelogError(`CHANGELOG.md holds ## [Unreleased]; move its entries into ${DIR}`);
  if (changelog.includes(`## [${version}]`)) throw new ChangelogError(`CHANGELOG.md already holds ## [${version}]`);
  const latest = RELEASE.exec(changelog);
  if (!latest) throw new ChangelogError("CHANGELOG.md holds no released section ## [x.y.z] - YYYY-MM-DD");
  const previous = latest.slice(1, 4).join(".");
  if (!newer(version, previous)) throw new ChangelogError(`${version} is not newer than ${previous}, the latest section`);

  const lines = [`## [${version}] - ${date}`, ""];
  if (highlights.length) lines.push("### Highlights", "", ...highlights, "");
  for (const type of TYPES) {
    const entries = fragments.filter((fragment) => fragment.type === type).sort((a, b) => a.number - b.number);
    if (!entries.length) continue;
    lines.push(`### ${HEADINGS[type]}`, "");
    for (const { number, text } of entries) {
      const author = authors.get(number);
      if (!author) throw new ChangelogError(`no author for #${number}`);
      lines.push(`- ${text.trim()} ([#${number}](https://github.com/${REPO}/pull/${number}) by @${author})`);
    }
    lines.push("");
  }

  const rows = changelog.split("\n");
  const at = rows.findIndex((row) => row.startsWith("## ["));
  rows.splice(at, 0, ...lines);
  const link = rows.findIndex((row) => /^\[\d+\.\d+\.\d+\]: /.test(row));
  if (link < 0) throw new ChangelogError("CHANGELOG.md holds no link definition [x.y.z]: <url>");
  rows.splice(link, 0, `[${version}]: https://github.com/${REPO}/compare/v${previous}...v${version}`);
  return rows.join("\n");
}

export function readFragments(root) {
  const names = readdirSync(join(root, DIR)).filter((name) => name !== "README.md");
  return names.map((name) => {
    const text = readFileSync(join(root, DIR, name), "utf8");
    const error = fragmentError(name, text);
    if (error) throw new ChangelogError(error);
    return { ...parseName(name), name, text };
  });
}

export function readHighlights(root) {
  const path = join(root, HIGHLIGHTS);
  if (!existsSync(path)) return [];
  const rows = readFileSync(path, "utf8").split("\n").filter((row) => row.trim());
  if (!rows.length || rows.length > MAX_HIGHLIGHTS) throw new ChangelogError(`${HIGHLIGHTS}: ${rows.length} lines, write one to ${MAX_HIGHLIGHTS} bullets`);
  for (const row of rows) {
    if (!/^- \*\*[^*]+\.\*\* \S/.test(row) || !CREDIT.test(row)) {
      throw new ChangelogError(`${HIGHLIGHTS}: write each bullet as - **Lead-in.** Sentence. ([#N](https://github.com/${REPO}/pull/N) by @login)`);
    }
    const length = [...bulletSentences(row)[0]].length;
    if (length > MAX_CHARS) throw new ChangelogError(`${HIGHLIGHTS}: ${length} characters without the PR link, the limit is ${MAX_CHARS}: ${row}`);
  }
  return rows;
}

const run = (command, args, cwd) => execFileSync(command, args, { cwd, encoding: "utf8", maxBuffer: 1 << 26 });

function lookupAuthors(numbers) {
  const [owner, name] = REPO.split("/");
  const fields = numbers.map((number) => `p${number}: pullRequest(number: ${number}) { number author { __typename login } }`);
  const query = `{ repository(owner: "${owner}", name: "${name}") { ${fields.join(" ")} } }`;
  const { data } = JSON.parse(run("gh", ["api", "graphql", "-f", `query=${query}`]));
  return new Map(
    Object.values(data.repository).map(({ number, author }) => [number, author?.__typename === "Bot" ? `${author.login}[bot]` : (author?.login ?? "ghost")]),
  );
}

export function foldCommand(root, args) {
  let parsed;
  try {
    parsed = parseArgs({ args, allowPositionals: true, options: { "dry-run": { type: "boolean" }, date: { type: "string" } } });
  } catch (error) {
    throw new ChangelogError(error.message);
  }
  const { values, positionals } = parsed;
  const [version] = positionals;
  const dryRun = values["dry-run"] ?? false;
  const date = values.date ?? new Date().toLocaleDateString("sv");
  if (positionals.length !== 1) throw new ChangelogError("usage: node tools/release/changelog.mjs fold <version> [--dry-run] [--date YYYY-MM-DD]");
  const workspace = /^version = "(.*)"$/m.exec(readFileSync(join(root, "Cargo.toml"), "utf8"))?.[1];
  if (!dryRun && workspace !== version) {
    throw new ChangelogError(`Cargo.toml holds version ${workspace}; bump it to ${version} first, or pass --dry-run`);
  }
  const fragments = readFragments(root);
  const highlights = readHighlights(root);
  const path = join(root, "docs", "CHANGELOG.md");
  const folded = fold({
    changelog: readFileSync(path, "utf8"),
    fragments,
    highlights,
    version,
    date,
    authors: lookupAuthors(fragments.map((fragment) => fragment.number)),
  });
  if (dryRun) return process.stdout.write(folded);
  writeFileSync(path, folded);
  for (const { name } of fragments) rmSync(join(root, DIR, name));
  rmSync(join(root, HIGHLIGHTS), { force: true });
  console.log(`folded ${fragments.length} fragments into ## [${version}] - ${date}`);
}

export function changedFiles(cwd, base, head) {
  const mergeBase = run("git", ["merge-base", base, head], cwd).trim();
  const fields = run("git", ["diff", "--name-status", "-z", "--no-renames", mergeBase, head, "--", DIR], cwd).split("\0").filter(Boolean);
  const files = [];
  for (let i = 0; i < fields.length; i += 2) {
    const [status, path] = [fields[i][0], fields[i + 1]];
    if (status === "D") {
      files.push({ path, status });
      continue;
    }
    const mode = run("git", ["ls-tree", head, "--", path], cwd).split(" ")[0];
    const text = mode === "100644" ? run("git", ["show", `${head}:${path}`], cwd) : "";
    files.push({ path, status, mode, text });
  }
  return files;
}

export function checkCommand(root, [base, head]) {
  const number = Number(process.env.PR_NUMBER);
  const title = process.env.PR_TITLE ?? "";
  if (!base || !head || !Number.isInteger(number) || number < 1) {
    throw new ChangelogError("usage: PR_NUMBER=<n> PR_TITLE=<title> node tools/release/changelog.mjs check <base> <head>");
  }
  const errors = check({ number, title, files: changedFiles(root, base, head) });
  const version = (text) => /^version = "(.*)"$/m.exec(text)?.[1];
  if (version(run("git", ["show", `${base}:Cargo.toml`], root)) !== version(readFileSync(join(root, "Cargo.toml"), "utf8"))) {
    const pending = readdirSync(join(root, DIR)).filter((name) => name !== "README.md");
    if (pending.length) errors.push(`this bump leaves ${pending.join(", ")} in ${DIR} after merging main; merge main, restore docs/CHANGELOG.md and fold again`);
  }
  for (const error of errors) console.error(error);
  if (errors.length) process.exit(1);
  console.log(`changelog ok: ${requiredType(title) ? `${DIR}/${number}.${requiredType(title)}.md` : "no fragment needed"}`);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [command, ...args] = process.argv.slice(2);
  try {
    if (command === "check") checkCommand(process.cwd(), args);
    else if (command === "fold") foldCommand(process.cwd(), args);
    else throw new ChangelogError("usage: node tools/release/changelog.mjs check <base> <head> | fold <version> [--dry-run] [--date YYYY-MM-DD]");
  } catch (error) {
    if (!(error instanceof ChangelogError)) throw error;
    console.error(error.message);
    process.exit(1);
  }
}
