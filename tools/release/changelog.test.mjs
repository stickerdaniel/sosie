import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { bulletSentences, ChangelogError, check, fold, HIGHLIGHTS, MAX_CHARS, parseName, readFragments, readHighlights } from "./changelog.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const script = join(here, "changelog.mjs");
const notes = join(here, "notes.sh");
const prepare = join(here, "prepare.sh");
const root = join(here, "..", "..");

const CHANGELOG = `# Changelog

This file lists the changes in each release of the \`sosie\` CLI.

## [0.4.0] - 2026-12-05

### Changed

- \`sosie render\` exits 3 on content loss ([#75](https://github.com/stickerdaniel/sosie/pull/75)).

## [0.3.0] - 2026-12-05

### Added

- \`sosie render\` draws GitHub tables ([#68](https://github.com/stickerdaniel/sosie/pull/68)).

[0.4.0]: https://github.com/stickerdaniel/sosie/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/stickerdaniel/sosie/compare/v0.2.0...v0.3.0
`;

const FOLDED = `# Changelog

This file lists the changes in each release of the \`sosie\` CLI.

## [0.5.0] - 2026-12-20

### Breaking changes

- \`sosie resolve\` reads \`SOSIE_TOKEN\` only. ([#84](https://github.com/stickerdaniel/sosie/pull/84) by @stickerdaniel)

### Added

- \`sosie chart\` takes \`--title\`. ([#81](https://github.com/stickerdaniel/sosie/pull/81) by @ghost)
- \`sosie render\` draws task lists. ([#90](https://github.com/stickerdaniel/sosie/pull/90) by @octocat)

### Fixed

- \`sosie render\` keeps the last line of a quote. ([#82](https://github.com/stickerdaniel/sosie/pull/82) by @renovate[bot])

## [0.4.0] - 2026-12-05

### Changed

- \`sosie render\` exits 3 on content loss ([#75](https://github.com/stickerdaniel/sosie/pull/75)).

## [0.3.0] - 2026-12-05

### Added

- \`sosie render\` draws GitHub tables ([#68](https://github.com/stickerdaniel/sosie/pull/68)).

[0.5.0]: https://github.com/stickerdaniel/sosie/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/stickerdaniel/sosie/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/stickerdaniel/sosie/compare/v0.2.0...v0.3.0
`;

const FRAGMENTS = {
  "90.feat.md": "`sosie render` draws task lists.\n",
  "82.fix.md": "`sosie render` keeps the last line of a quote.\n",
  "84.breaking.md": "`sosie resolve` reads `SOSIE_TOKEN` only.\n",
  "81.feat.md": "`sosie chart` takes `--title`.\n",
};
const AUTHORS = new Map([[81, "ghost"], [82, "renovate[bot]"], [84, "stickerdaniel"], [90, "octocat"]]);

const GH = `#!/usr/bin/env node
const [api, graphql, , query] = process.argv.slice(2);
if (api !== "api" || graphql !== "graphql") process.exit(1);
const authors = { 81: null, 82: { __typename: "Bot", login: "renovate" }, 90: { __typename: "User", login: "octocat" } };
const found = [...query.matchAll(/(p\\d+): pullRequest\\(number: (\\d+)\\)/g)].map(([, alias, number]) => [
  alias,
  { number: Number(number), author: number in authors ? authors[number] : { __typename: "User", login: "stickerdaniel" } },
]);
console.log(JSON.stringify({ data: { repository: Object.fromEntries(found) } }));
`;

function checkout(files, cargoVersion = "0.4.0") {
  const dir = mkdtempSync(join(tmpdir(), "sosie-changelog-"));
  mkdirSync(join(dir, "changelog.d"));
  mkdirSync(join(dir, "docs"));
  writeFileSync(join(dir, "changelog.d", "README.md"), "# Changelog fragments\n");
  writeFileSync(join(dir, "docs", "CHANGELOG.md"), CHANGELOG);
  writeFileSync(join(dir, "Cargo.toml"), `[workspace.package]\nversion = "${cargoVersion}"\n`);
  for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, "changelog.d", name), text);
  const bin = join(dir, "bin");
  mkdirSync(bin);
  writeFileSync(join(bin, "gh"), GH);
  chmodSync(join(bin, "gh"), 0o755);
  return dir;
}

const runFold = (dir, ...args) =>
  spawnSync("node", [script, "fold", ...args], { cwd: dir, encoding: "utf8", env: { ...process.env, PATH: `${join(dir, "bin")}:${process.env.PATH}` } });

const dirs = [];
process.on("exit", () => dirs.forEach((dir) => rmSync(dir, { recursive: true, force: true })));

const fragmentsOf = (files) => Object.entries(files).map(([name, text]) => ({ ...parseName(name), name, text }));
function dirOf(files) {
  const dir = checkout(files);
  dirs.push(dir);
  return dir;
}

test("fold groups fragments by section in PR order and links each PR and author", () => {
  const folded = fold({ changelog: CHANGELOG, fragments: fragmentsOf(FRAGMENTS), version: "0.5.0", date: "2026-12-20", authors: AUTHORS });
  assert.equal(folded, FOLDED);
});

test("the release notes of a folded version list every fragment and nothing older", () => {
  const dir = dirOf({});
  writeFileSync(join(dir, "folded.md"), FOLDED);
  const body = execFileSync(notes, ["0.5.0", join(dir, "folded.md")], { encoding: "utf8" });
  assert.equal(
    body,
    `### Breaking changes

- \`sosie resolve\` reads \`SOSIE_TOKEN\` only. ([#84](https://github.com/stickerdaniel/sosie/pull/84) by @stickerdaniel)

### Added

- \`sosie chart\` takes \`--title\`. ([#81](https://github.com/stickerdaniel/sosie/pull/81) by @ghost)
- \`sosie render\` draws task lists. ([#90](https://github.com/stickerdaniel/sosie/pull/90) by @octocat)

<details>
<summary><b>Fixed (1)</b></summary>

- \`sosie render\` keeps the last line of a quote. ([#82](https://github.com/stickerdaniel/sosie/pull/82) by @renovate[bot])

</details>
`,
  );
});

test("fold refuses a release it cannot describe", () => {
  const fragments = fragmentsOf(FRAGMENTS);
  const refuse = (overrides, message) =>
    assert.throws(() => fold({ changelog: CHANGELOG, fragments, version: "0.5.0", date: "2026-12-20", authors: AUTHORS, ...overrides }), (error) => error instanceof ChangelogError && message.test(error.message));
  refuse({ fragments: [] }, /no fragment/);
  refuse({ version: "0.4.0" }, /already holds/);
  refuse({ version: "0.3.1" }, /not newer than 0\.4\.0/);
  refuse({ changelog: CHANGELOG.replace("## [0.4.0]", "## [Unreleased]\n\n## [0.4.0]") }, /Unreleased/);
  refuse({ authors: new Map() }, /no author/);
});

test("fold writes nothing until Cargo.toml holds the version", () => {
  const dir = dirOf(FRAGMENTS);
  const result = runFold(dir, "0.5.0", "--date", "2026-12-20");
  assert.equal(result.status, 1);
  assert.match(result.stderr, /bump it to 0\.5\.0 first/);
  assert.equal(readFileSync(join(dir, "docs", "CHANGELOG.md"), "utf8"), CHANGELOG);
  assert.equal(readdirSync(join(dir, "changelog.d")).length, 5);
});

test("a dry run prints the folded changelog and keeps the fragments", () => {
  const dir = dirOf(FRAGMENTS);
  const result = runFold(dir, "0.5.0", "--dry-run", "--date", "2026-12-20");
  assert.equal(result.stderr, "");
  assert.equal(result.stdout, FOLDED);
  assert.equal(readFileSync(join(dir, "docs", "CHANGELOG.md"), "utf8"), CHANGELOG);
  assert.equal(readdirSync(join(dir, "changelog.d")).length, 5);
});

test("fold after the bump writes CHANGELOG.md and removes the fragments", () => {
  const dir = dirOf(FRAGMENTS);
  writeFileSync(join(dir, "Cargo.toml"), `[workspace.package]\nversion = "0.5.0"\n`);
  const result = runFold(dir, "0.5.0", "--date", "2026-12-20");
  assert.equal(result.status, 0, result.stderr);
  assert.equal(readFileSync(join(dir, "docs", "CHANGELOG.md"), "utf8"), FOLDED);
  assert.deepEqual(readdirSync(join(dir, "changelog.d")), ["README.md"]);
});

test("fold refuses a malformed fragment before it writes", () => {
  const dir = dirOf({ ...FRAGMENTS, "83.docs.md": "Typo.\n" });
  writeFileSync(join(dir, "Cargo.toml"), `[workspace.package]\nversion = "0.5.0"\n`);
  const result = runFold(dir, "0.5.0");
  assert.equal(result.status, 1);
  assert.match(result.stderr, /83\.docs\.md: name it/);
  assert.equal(readFileSync(join(dir, "docs", "CHANGELOG.md"), "utf8"), CHANGELOG);
});

const CARGO = (version) => ({
  "Cargo.toml": `[workspace]\nmembers = ["crates/sosie-core"]\n\n[workspace.package]\nversion = "${version}"\n`,
  "Cargo.lock": `version = 4

[[package]]
name = "png"
version = "0.4.0"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "sosie-cli"
version = "${version}"
dependencies = [
 "sosie-core",
]

[[package]]
name = "sosie-core"
version = "${version}"
`,
});
const highlight = (lead, sentence, number) => `- **${lead}** ${sentence} ([#${number}](https://github.com/stickerdaniel/sosie/pull/${number}) by @stickerdaniel)`;

function runPrepare(highlights) {
  const dir = dirOf(FRAGMENTS);
  for (const [name, text] of Object.entries(CARGO("0.4.0"))) writeFileSync(join(dir, name), text);
  mkdirSync(join(dir, ".github"));
  if (highlights) writeFileSync(join(dir, HIGHLIGHTS), `${highlights.join("\n")}\n`);
  const env = { ...process.env, PATH: `${join(dir, "bin")}:${process.env.PATH}`, RELEASE_DATE: "2026-12-20" };
  const result = spawnSync(prepare, ["0.5.0"], { cwd: dir, encoding: "utf8", env });
  return { ...result, dir, read: (name) => readFileSync(join(dir, name), "utf8") };
}

test("prepare bumps the workspace crates and folds with the given date", () => {
  const { status, stderr, dir, read } = runPrepare();
  assert.equal(status, 0, stderr);
  for (const [name, text] of Object.entries(CARGO("0.5.0"))) assert.equal(read(name), text);
  assert.equal(read("docs/CHANGELOG.md"), FOLDED);
  assert.deepEqual(readdirSync(join(dir, "changelog.d")), ["README.md"]);
});

test("prepare puts the highlights on top of the new section and deletes their file", () => {
  const bullets = [highlight("Task lists.", "`sosie render` draws them.", 90), highlight("Titles.", "Charts have one.", 81)];
  const { status, stderr, dir, read } = runPrepare(bullets);
  assert.equal(status, 0, stderr);
  assert.equal(read("docs/CHANGELOG.md"), FOLDED.replace("### Breaking changes", `### Highlights\n\n${bullets.join("\n")}\n\n### Breaking changes`));
  assert.equal(existsSync(join(dir, HIGHLIGHTS)), false);
});

test("prepare refuses highlights that do not fit the release page", () => {
  const fits = highlight("Task lists.", "x".repeat(MAX_CHARS - "**Task lists.** ".length), 90);
  assert.equal(runPrepare([fits, fits, fits]).status, 0);
  const cases = [
    [[fits, fits, fits, fits], /4 lines, write one to 3 bullets/],
    [[fits.replace(" ([#90]", "x ([#90]")], /91 characters/],
    [[""], /0 lines/],
    [["- Task lists."], /write each bullet as/],
    [[fits.replace(/ \(\[#90.*/, "")], /write each bullet as/],
  ];
  for (const [bullets, message] of cases) {
    const { status, stderr, read } = runPrepare(bullets);
    assert.equal(status, 1);
    assert.match(stderr, message);
    assert.equal(read("docs/CHANGELOG.md"), CHANGELOG);
  }
});

const added = (name, text) => ({ path: `changelog.d/${name}`, status: "A", mode: "100644", text });

test("check requires the PR's own fragment by title type", () => {
  const cases = [
    ["feat(render): Draw task lists", [], ["a feat pull request adds changelog.d/90.feat.md"]],
    ["feat(render): Draw task lists", [added("90.feat.md", "`sosie render` draws task lists.\n")], []],
    ["feat(render): Draw task lists", [added("90.fix.md", "`sosie render` draws task lists.\n")], ["a feat pull request adds changelog.d/90.feat.md"]],
    ["fix(text)!: Count tabs as four spaces", [added("90.fix.md", "Tabs count as four spaces.\n")], ["a breaking pull request adds changelog.d/90.breaking.md"]],
    ["perf(png): Compress rows on all cores", [added("90.perf.md", "PNG output is 2x faster.\n")], []],
    ["fix(site): Fit the install tabs", [], []],
    ["ci(release): Fold fragments at the bump", [], []],
    ["feat(ci)!: Drop the old job", [], []],
    ["fix(deps): Update rust crate png to 0.18", [], []],
    ["docs(readme): Name the receivers", [], []],
  ];
  for (const [title, files, want] of cases) {
    const got = check({ number: 90, title, files });
    assert.deepEqual(got.map((error) => error.split(" with ")[0]), want, title);
  }
});

test("check refuses malformed fragments whatever the title", () => {
  const title = "docs(readme): Fold fragments";
  const errorsFor = (file) => check({ number: 90, title, files: [file] });
  assert.match(errorsFor(added("90.feature.md", "Text.\n"))[0], /name it/);
  assert.match(errorsFor(added("x.feat.md", "Text.\n"))[0], /name it/);
  assert.match(errorsFor(added("90.feat.md", "Text.\nMore.\n"))[0], /one line/);
  assert.match(errorsFor(added("90.feat.md", "Text."))[0], /one line/);
  assert.match(errorsFor(added("90.feat.md", " \n"))[0], /one sentence/);
  assert.match(errorsFor(added("90.feat.md", `${"x".repeat(91)}\n`))[0], /91 characters/);
  assert.deepEqual(errorsFor(added("90.feat.md", `${"ä".repeat(90)}\n`)), []);
  assert.match(errorsFor(added("90.feat.md", "Tables render (#68).\n"))[0], /PR link/);
  assert.match(errorsFor(added("90.feat.md", "Tables render, see /pull/68.\n"))[0], /PR link/);
  assert.deepEqual(errorsFor(added("90.feat.md", "`sosie chart` draws bars in #1f883d and `#238636`.\n")), []);
  assert.match(errorsFor({ ...added("90.feat.md", ""), mode: "120000" })[0], /regular file/);
  assert.match(errorsFor({ path: "changelog.d", status: "A", mode: "100644", text: "x\n" })[0], /stay a directory/);
  assert.deepEqual(errorsFor({ path: "changelog.d/75.feat.md", status: "D" }), []);
  assert.deepEqual(errorsFor(added("README.md", "# Fragments\n\nMany lines.\n")), []);
});

test("check refuses a title without a conventional type", () => {
  assert.throws(() => check({ number: 90, title: "Draw task lists", files: [] }), ChangelogError);
});

function repo() {
  const dir = mkdtempSync(join(tmpdir(), "sosie-changelog-git-"));
  dirs.push(dir);
  const git = (...args) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...args], { cwd: dir, encoding: "utf8" }).trim();
  git("init", "-q", "-b", "main");
  mkdirSync(join(dir, "changelog.d"));
  writeFileSync(join(dir, "changelog.d", "README.md"), "# Fragments\n");
  writeFileSync(join(dir, "lib.rs"), "fn a() {}\n");
  writeFileSync(join(dir, "Cargo.toml"), 'version = "0.4.0"\n');
  git("add", ".");
  git("commit", "-qm", "base");
  return { dir, git };
}

const runCheck = (dir, title, base, head) =>
  spawnSync("node", [script, "check", base, head], { cwd: dir, encoding: "utf8", env: { ...process.env, PR_NUMBER: "90", PR_TITLE: title } });

test("the CI check fails a feat pull request without a fragment and passes it with one", () => {
  const { dir, git } = repo();
  const base = git("rev-parse", "HEAD");
  git("checkout", "-qb", "feature");
  writeFileSync(join(dir, "lib.rs"), "fn b() {}\n");
  git("commit", "-qam", "feat(render): Draw task lists");
  const bare = git("rev-parse", "HEAD");
  const failed = runCheck(dir, "feat(render): Draw task lists", base, bare);
  assert.equal(failed.status, 1);
  assert.match(failed.stderr, /adds changelog\.d\/90\.feat\.md/);

  writeFileSync(join(dir, "changelog.d", "90.feat.md"), "`sosie render` draws task lists.\n");
  git("add", ".");
  git("commit", "-qm", "fragment");
  const passed = runCheck(dir, "feat(render): Draw task lists", base, git("rev-parse", "HEAD"));
  assert.equal(passed.status, 0, passed.stderr);
  assert.match(passed.stdout, /changelog\.d\/90\.feat\.md/);

  assert.equal(runCheck(dir, "fix(site): Fit the tabs", base, bare).status, 0);
});

test("the CI check fails a bump whose merge with main still holds a fragment", () => {
  const { dir, git } = repo();
  writeFileSync(join(dir, "changelog.d", "81.feat.md"), "`sosie chart` takes `--title`.\n");
  git("add", ".");
  git("commit", "-qm", "feat(chart): Take a title");
  git("checkout", "-qb", "bump");
  writeFileSync(join(dir, "Cargo.toml"), 'version = "0.5.0"\n');
  rmSync(join(dir, "changelog.d", "81.feat.md"));
  git("commit", "-qam", "chore(release): Bump the version to 0.5.0");
  const bump = git("rev-parse", "HEAD");
  const title = "chore(release): Bump the version to 0.5.0";
  assert.equal(runCheck(dir, title, git("rev-parse", "main"), bump).status, 0);

  git("checkout", "-q", "main");
  writeFileSync(join(dir, "changelog.d", "90.fix.md"), "`sosie render` keeps the last line of a quote.\n");
  git("add", ".");
  git("commit", "-qm", "fix(render): Keep the last line");
  const main = git("rev-parse", "HEAD");
  git("checkout", "-q", "--detach", bump);
  git("merge", "-q", "--no-edit", main);
  const result = runCheck(dir, title, main, bump);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /leaves 90\.fix\.md in changelog\.d/);
});

test("the CI check treats a feature merged after a release as a feature, not a bump", () => {
  const { dir, git } = repo();
  git("checkout", "-qb", "feature");
  writeFileSync(join(dir, "changelog.d", "90.feat.md"), "`sosie render` draws task lists.\n");
  git("add", ".");
  git("commit", "-qm", "feat(render): Draw task lists");
  const feature = git("rev-parse", "HEAD");
  git("checkout", "-q", "main");
  writeFileSync(join(dir, "Cargo.toml"), 'version = "0.5.0"\n');
  git("commit", "-qam", "chore(release): Bump the version to 0.5.0");
  const main = git("rev-parse", "HEAD");
  git("checkout", "-q", "--detach", feature);
  git("merge", "-q", "--no-edit", main);
  const result = runCheck(dir, "feat(render): Draw task lists", main, feature);
  assert.equal(result.status, 0, result.stderr);
});

test("the CI check reads a symlinked fragment as a link, not as its target", () => {
  const { dir, git } = repo();
  const base = git("rev-parse", "HEAD");
  symlinkSync("../lib.rs", join(dir, "changelog.d", "90.feat.md"));
  git("add", ".");
  git("commit", "-qm", "link");
  const result = runCheck(dir, "feat(render): Draw task lists", base, git("rev-parse", "HEAD"));
  assert.equal(result.status, 1);
  assert.match(result.stderr, /regular file/);
});

test("every fragment in the repository passes the fragment rules", () => {
  assert.ok(existsSync(join(root, "changelog.d", "README.md")));
  readFragments(root);
  readHighlights(root);
});

test("a bullet counts its sentence without the PR links and the author", () => {
  const link = (number) => `[#${number}](https://github.com/stickerdaniel/sosie/pull/${number})`;
  const foreign = " ([#84](https://example.com/pull/84))";
  const changelog = `## [0.5.0] - 2026-12-20

### Added

- ${"a".repeat(90)} (${link(81)} by @stickerdaniel)
- ${"b".repeat(45)}
  ${"c".repeat(45)} (${link(82)}, ${link(83)} by @renovate[bot])
- ${"d".repeat(80)}${foreign}
* ${"e".repeat(91)}

[0.5.0]: https://github.com/stickerdaniel/sosie/compare/v0.4.0...v0.5.0
`;
  assert.deepEqual(
    bulletSentences(changelog).map((sentence) => [...sentence].length),
    [90, 91, 80 + foreign.length, 91],
  );
});

test("every bullet in CHANGELOG.md fits one line of the release page", () => {
  const sentences = bulletSentences(readFileSync(join(root, "docs", "CHANGELOG.md"), "utf8"));
  assert.ok(sentences.length > 0);
  const long = sentences.filter((sentence) => [...sentence].length > MAX_CHARS);
  assert.deepEqual(long, [], `bullets over ${MAX_CHARS} characters without their PR link and author`);
});
