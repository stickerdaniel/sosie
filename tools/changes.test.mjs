import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { flags, pullRequest, verdict } from "./changes.mjs";

const script = join(dirname(fileURLToPath(import.meta.url)), "changes.mjs");

const ALL = { rust: true, web: true, site: true };
const RUST = { rust: true, web: false, site: false };
const RUST_SITE = { rust: true, web: false, site: true };
const RUST_WEB = { rust: true, web: true, site: false };
const SITE = { rust: false, web: false, site: true };
const WEB_SITE = { rust: false, web: true, site: true };

const CASES = {
  "crates/sosie-core/src/lib.rs": ALL,
  "crates/sosie-resolve/src/review.rs": ALL,
  "crates/sosie-web/src/lib.rs": ALL,
  "crates/sosie-web/tests/traces/comment.json": ALL,
  "crates/sosie-web/tests/traces/review-25.resolved.json": ALL,
  "crates/sosie-web/scripts/build-wasm.sh": ALL,
  "crates/sosie-resolve/tests/traces.rs": ALL,
  "crates/sosie-cli/src/main.rs": RUST_WEB,
  "crates/sosie-cli/Cargo.toml": ALL,
  "crates/sosie-cli/src/input.rs": ALL,
  "crates/sosie-resolve-net/src/lib.rs": RUST,
  "assets/fonts/fonts.lock.json": ALL,
  "Cargo.toml": ALL,
  "Cargo.lock": ALL,
  "rust-toolchain.toml": ALL,
  "examples/comment/resolved.json": ALL,
  "examples/expected.json": ALL,
  "tests/fixtures/github/markdown/m34-rust.json": ALL,
  "tests/fixtures/github/avatars/u1.png": ALL,
  "tests/fixtures/github/review/r1.json": ALL,
  "tests/golden/page/comment/light-390/m34-rust.json": ALL,
  "tests/fixtures/github/review/resolved/r1-across-deleted.json": ALL,
  "tests/fixtures/github/links/comment.json": RUST_WEB,
  "tests/golden/page/markdown/light-390/m15-h3-h6.json": RUST_WEB,
  "tests/golden/stamps.json": RUST_WEB,
  "tests/canary.rs": RUST,
  "docs/gallery/manifest.json": ALL,
  "docs/gallery/m36-python-390-light-sosie.png": ALL,
  "tools/gallery.mjs": ALL,
  "tools/slots.mjs": ALL,
  "tools/loss.mjs": ALL,
  "tools/trace-renders.mjs": ALL,
  "site/scripts/demo.ts": { rust: false, web: false, site: true },
  "examples/chart/metrics.json": ALL,
  "tools/check-docs.mjs": ALL,
  "tools/changes.mjs": ALL,
  ".github/workflows/ci.yml": ALL,
  ".github/actions/playwright/action.yml": ALL,
  ".github/actions/toolchain/action.yml": ALL,
  ".github/workflows/release.yml": RUST,
  "tools/oracle/capture.sh": RUST,
  "tools/canary/run.mjs": RUST,
  "tools/release/package.sh": RUST,
  "tools/release/targets.json": RUST_SITE,
  "SPEC.md": RUST,
  ".github/SECURITY.md": RUST,
  "tools/bench-budgets.json": RUST,
  "README.md": RUST_SITE,
  "docs/GALLERY.md": RUST_SITE,
  "tools/golden-stamp.mjs": RUST_SITE,
  "unknown/new.txt": RUST_SITE,
  "site/src/lib/sosie/worker.ts": SITE,
  "site/src/lib/sosie/driver.ts": SITE,
  "site/src/lib/sosie/cooldown.ts": SITE,
  "site/tests/mock.ts": SITE,
  "site/tests/transport.served.spec.ts": SITE,
  "site/tests/replay/worker.ts": SITE,
  "site/static/_headers": WEB_SITE,
  "site/static/install": RUST_SITE,
  "site/static/install.ps1": RUST_SITE,
  "site/tests/windows-install.mjs": SITE,
  "site/package.json": SITE,
  "site/renders.json": WEB_SITE,
  "site/chart.json": WEB_SITE,
  "site/renders.lock.json": WEB_SITE,
  "site/scripts/renders.ts": WEB_SITE,
};

function repo(files) {
  const root = mkdtempSync(join(tmpdir(), "changes-"));
  const run = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();
  run("init", "-q", "-b", "main");
  run("config", "user.email", "test@example.com");
  run("config", "user.name", "test");
  run("config", "commit.gpgsign", "false");
  const write = (path, text) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  };
  const move = (from, to) => {
    mkdirSync(dirname(join(root, to)), { recursive: true });
    run("mv", from, to);
  };
  for (const [path, text] of Object.entries(files)) write(path, text);
  run("add", "-A");
  run("commit", "-qm", "base");
  return { root, run, write, move, base: run("rev-parse", "HEAD") };
}

function commit(r, change) {
  change(r);
  r.run("add", "-A");
  r.run("commit", "-qm", "change");
  return r.run("rev-parse", "HEAD");
}

const flagsFor = (r, base, head) => {
  const out = execFileSync("node", [script, base, head], { cwd: r.root, encoding: "utf8" });
  return Object.fromEntries(out.trim().split("\n").map((line) => line.split("=")).map(([k, v]) => [k, v === "true"]));
};

const content = (n) => Array.from({ length: n }, (_, i) => `line ${i}\n`).join("");

for (const [path, expected] of Object.entries(CASES)) {
  test(`a change to ${path} sets ${JSON.stringify(expected)}`, () => {
    assert.deepEqual(flags([path]), expected);
  });
}

test("a fixture renamed into site/ counts the old and the new path", (t) => {
  const r = repo({ "tests/fixtures/github/markdown/m34-rust.json": content(40) });
  t.after(() => rmSync(r.root, { recursive: true }));
  const head = commit(r, () => r.move("tests/fixtures/github/markdown/m34-rust.json", "site/m34-rust.json"));
  assert.match(r.run("diff", "--name-status", "-M", `${r.base}...${head}`), /^R100/);
  assert.deepEqual(flagsFor(r, r.base, head), ALL);
});

test("a file renamed out of site/ into tests/ counts the old and the new path", (t) => {
  const r = repo({ "site/fixture.json": content(40) });
  t.after(() => rmSync(r.root, { recursive: true }));
  const head = commit(r, () => r.move("site/fixture.json", "tests/fixtures/github/markdown/fixture.json"));
  assert.deepEqual(flagsFor(r, r.base, head), ALL);
});

test("a deleted gallery entry file sets web", (t) => {
  const r = repo({ "docs/gallery/m36-python-390-light-sosie.png": content(40), "site/a.txt": "a" });
  t.after(() => rmSync(r.root, { recursive: true }));
  const head = commit(r, () => r.run("rm", "-q", "docs/gallery/m36-python-390-light-sosie.png"));
  assert.deepEqual(flagsFor(r, r.base, head), ALL);
});

test("a deleted canary fixture sets rust and web", (t) => {
  const r = repo({ "tests/fixtures/github/links/r1.json": content(40) });
  t.after(() => rmSync(r.root, { recursive: true }));
  const head = commit(r, () => r.run("rm", "-q", "tests/fixtures/github/links/r1.json"));
  assert.deepEqual(flagsFor(r, r.base, head), RUST_WEB);
});

test("a deleted review fixture sets every flag, because the site renders it", (t) => {
  const r = repo({ "tests/fixtures/github/review/resolved/r1.json": content(40) });
  t.after(() => rmSync(r.root, { recursive: true }));
  const head = commit(r, () => r.run("rm", "-q", "tests/fixtures/github/review/resolved/r1.json"));
  assert.deepEqual(flagsFor(r, r.base, head), ALL);
});

test("a change to the render prebuild alone sets web and site", (t) => {
  const r = repo({ "site/scripts/renders.ts": "a" });
  t.after(() => rmSync(r.root, { recursive: true }));
  const head = commit(r, () => r.write("site/scripts/renders.ts", "b"));
  assert.deepEqual(flagsFor(r, r.base, head), WEB_SITE);
});

test("a path with spaces and non-ASCII characters keeps its class", (t) => {
  const r = repo({ "keep.txt": "x" });
  t.after(() => rmSync(r.root, { recursive: true }));
  const head = commit(r, () => r.write("site/static/über uns.txt", "x"));
  assert.deepEqual(flagsFor(r, r.base, head), SITE);
});

test("only the changes of the head branch count", (t) => {
  const r = repo({ "keep.txt": "x" });
  t.after(() => rmSync(r.root, { recursive: true }));
  r.run("checkout", "-qb", "topic");
  const head = commit(r, () => r.write("site/index.html", "x"));
  r.run("checkout", "-q", "main");
  const base = commit(r, () => r.write("crates/sosie-core/src/lib.rs", "x"));
  assert.deepEqual(flagsFor(r, base, head), SITE);
});

test("a missing or zero base sets every flag", (t) => {
  const r = repo({ "keep.txt": "x" });
  t.after(() => rmSync(r.root, { recursive: true }));
  const head = commit(r, () => r.write("site/index.html", "x"));
  assert.deepEqual(flagsFor(r, "0".repeat(40), head), ALL);
  assert.deepEqual(flagsFor(r, "", head), ALL);
  assert.deepEqual(flagsFor(r, "1".repeat(40), head), ALL);
});

const lastGreen = (r, head, ...greens) => execFileSync("node", [script, "--last-green", head, ...greens], { cwd: r.root, encoding: "utf8" }).trim();

test("a push covers every commit since the last green one", (t) => {
  const r = repo({ "keep.txt": "x" });
  t.after(() => rmSync(r.root, { recursive: true }));
  const cancelled = commit(r, () => r.write("crates/sosie-core/src/lib.rs", "x"));
  const head = commit(r, () => r.write("docs/install.md", "x"));
  assert.equal(lastGreen(r, head, r.base), r.base);
  assert.deepEqual(flagsFor(r, lastGreen(r, head, r.base), head), ALL);
  assert.equal(lastGreen(r, head, cancelled, r.base), cancelled);
});

test("a repeated run ignores its own green commit, newer ones and other branches", (t) => {
  const r = repo({ "keep.txt": "x" });
  t.after(() => rmSync(r.root, { recursive: true }));
  r.run("checkout", "-qb", "topic");
  const other = commit(r, () => r.write("topic.txt", "x"));
  r.run("checkout", "-q", "main");
  const head = commit(r, () => r.write("site/index.html", "x"));
  const newer = commit(r, () => r.write("site/index.html", "y"));
  assert.equal(lastGreen(r, head, newer, head, other, "1".repeat(40), r.base), r.base);
  assert.equal(lastGreen(r, head, newer, head), "");
  assert.equal(lastGreen(r, head), "");
  assert.deepEqual(flagsFor(r, lastGreen(r, head), head), ALL);
});

const NONE = { rust: false, web: false, site: false };

const GREEN = {
  id: 51575027523,
  path: ".github/workflows/ci.yml",
  event: "pull_request",
  conclusion: "success",
  html_url: "https://github.com/stickerdaniel/sosie/actions/runs/51575027523",
  head_sha: "621b6090de71f05c3a6e01e3780bcdd38a35ef1d",
  repository: { full_name: "stickerdaniel/sosie" },
  head_repository: { full_name: "stickerdaniel/sosie" },
};

const JOBS = {
  changes: "success",
  check: "success",
  "test (linux-x64)": "success",
  "test (darwin-arm64)": "success",
  "determinism (linux-arm64)": "success",
  "determinism (darwin-x64)": "success",
  "determinism (win32-x64)": "success",
  wasm: "success",
  site: "success",
  "windows-install": "success",
  ci: "success",
};

function answers(run, artifact, { jobs = JOBS, statuses = [{ context: "Lighthouse", state: "success" }] } = {}) {
  return (path) => {
    const name = /^actions\/artifacts\?name=([\w-]+)&per_page=100$/.exec(path)?.[1];
    if (name) return { artifacts: [artifact].filter((a) => a.name === name) };
    if (path === `actions/runs/${run.id}/jobs?per_page=100`) {
      return { jobs: Object.entries(jobs).map(([job, conclusion]) => ({ name: job, conclusion })) };
    }
    if (path === `commits/${run.head_sha}/status`) return { statuses };
    assert.equal(path, `actions/runs/${run.id}`);
    return run;
  };
}

const ask = (get) => ({ get: async (path) => get(path), repository: "stickerdaniel/sosie", run: 1 });

const none = ask(() => ({ artifacts: [] }));

const treeOf = (r, rev) => r.run("rev-parse", `${rev}^{tree}`);

function pull(t) {
  const r = repo({ "crates/sosie-core/src/lib.rs": "a", "SPEC.md": "a" });
  t.after(() => rmSync(r.root, { recursive: true }));
  const code = commit(r, () => r.write("crates/sosie-core/src/lib.rs", "b"));
  const head = commit(r, () => r.write("SPEC.md", "b"));
  const onto = (rev, parent) => {
    const made = r.run("commit-tree", treeOf(r, rev), "-p", parent, "-m", "again");
    r.run("checkout", "-q", made);
    return made;
  };
  return { ...r, code, head, onto };
}

async function passed(r, { run = {}, artifact = {}, ...rest } = {}) {
  const { trees } = await pullRequest(r.root, r.base, r.head, none);
  const tree = { head_commit: { tree_id: treeOf(r, r.head) } };
  return ask(answers({ ...GREEN, ...tree, ...run }, { name: trees, expired: false, workflow_run: { id: GREEN.id }, ...artifact }, rest));
}

test("a pull request without a green run of its trees runs its jobs and names its trees", async (t) => {
  const r = pull(t);
  assert.deepEqual(await pullRequest(r.root, r.base, r.head, none), {
    ...ALL,
    trees: `green-${treeOf(r, r.head)}-${treeOf(r, r.base)}`,
  });
});

test("a green run of the same trees replaces the jobs of a rebased pull request", async (t) => {
  const r = pull(t);
  const source = await passed(r);
  const base = r.onto(r.base, r.head);
  assert.deepEqual(await pullRequest(r.root, base, r.onto(r.head, base), source), { ...NONE, trees: "" });
});

test("a green run of the same head on another base proves nothing", async (t) => {
  const r = pull(t);
  const source = await passed(r);
  const other = await pullRequest(r.root, r.code, r.head, source);
  assert.deepEqual(other, { ...RUST, trees: `green-${treeOf(r, r.head)}-${treeOf(r, r.code)}` });
  const back = await passed({ ...r, base: r.code });
  assert.deepEqual(flagsOf(await pullRequest(r.root, r.base, r.head, back)), ALL);
});

test("a green run of another head on the same base proves nothing", async (t) => {
  const r = pull(t);
  const source = await passed(r);
  r.run("checkout", "-q", r.code);
  assert.deepEqual(flagsOf(await pullRequest(r.root, r.base, r.code, source)), ALL);
});

const flagsOf = ({ trees, ...rest }) => rest;

const REFUSED = {
  "a red run": { conclusion: "failure" },
  "a cancelled run": { conclusion: "cancelled" },
  "a run that has not ended": { conclusion: null },
  "a run of a fork": { head_repository: { full_name: "fork/sosie" } },
  "a run in another repository": { repository: { full_name: "stickerdaniel/other" } },
  "a run of another workflow file": { path: ".github/workflows/other.yml" },
  "a run on main": { event: "push" },
  "a run of another head": { head_commit: { tree_id: "1".repeat(40) } },
  "a run without a head repository": { head_repository: null },
  "an earlier attempt of the same run": { id: 1 },
};

for (const [name, run] of Object.entries(REFUSED)) {
  test(`${name} proves nothing`, async (t) => {
    const r = pull(t);
    const source = await passed(r, { run, artifact: { workflow_run: { id: run.id ?? GREEN.id } } });
    assert.deepEqual(flagsOf(await pullRequest(r.root, r.base, r.head, source)), ALL);
  });
}

const UNPROVEN = {
  "a skipped job": { jobs: { ...JOBS, site: "skipped" } },
  "a failed part of a job": { jobs: { ...JOBS, "test (darwin-arm64)": "failure" } },
  "a missing job": { jobs: Object.fromEntries(Object.entries(JOBS).filter(([job]) => job !== "wasm")) },
  "a failed Lighthouse audit": { statuses: [{ context: "Lighthouse", state: "failure" }] },
  "no Lighthouse audit yet": { statuses: [] },
};

for (const [name, rest] of Object.entries(UNPROVEN)) {
  test(`a green run with ${name} proves nothing`, async (t) => {
    const r = pull(t);
    const source = await passed(r, rest);
    assert.deepEqual(flagsOf(await pullRequest(r.root, r.base, r.head, source)), ALL);
  });
}

test("a green run may skip the jobs that this pull request skips too", async (t) => {
  const r = pull(t);
  const source = await passed({ ...r, base: r.code }, { jobs: { ...JOBS, wasm: "skipped", site: "skipped", "windows-install": "skipped" } });
  assert.deepEqual(await pullRequest(r.root, r.code, r.head, source), { ...NONE, trees: "" });
});

test("an expired record proves nothing", async (t) => {
  const r = pull(t);
  const source = await passed(r, { artifact: { expired: true } });
  assert.deepEqual(flagsOf(await pullRequest(r.root, r.base, r.head, source)), ALL);
});

test("a missing or odd answer runs the jobs", async (t) => {
  const r = pull(t);
  const { trees } = await pullRequest(r.root, r.base, r.head, none);
  const down = () => {
    throw new Error("502");
  };
  for (const get of [down, () => null, () => ({}), () => ({ artifacts: [{ name: trees, expired: false }] }), () => ({ message: "Not Found" })]) {
    assert.deepEqual(await pullRequest(r.root, r.base, r.head, ask(get)), { ...ALL, trees });
  }
});

test("a head without the newest commit of its base has no trees and asks nothing", async (t) => {
  const r = pull(t);
  r.run("checkout", "-q", r.base);
  const main = commit(r, () => r.write("docs/install.md", "x"));
  r.run("merge", "-q", "--no-edit", r.head);
  const silent = ask((path) => assert.fail(path));
  assert.deepEqual(await pullRequest(r.root, main, r.head, silent), { ...ALL, trees: "" });
});

test("a missing base commit gives no trees and asks nothing", async (t) => {
  const r = pull(t);
  const silent = ask((path) => assert.fail(path));
  assert.deepEqual(await pullRequest(r.root, "1".repeat(40), r.head, silent), { ...ALL, trees: "" });
});

test("the base tree is the one of the merge base, not of the newest base commit", async (t) => {
  const r = pull(t);
  const main = r.onto(r.code, r.base);
  r.run("merge", "-q", "--no-edit", r.head);
  const { trees } = await pullRequest(r.root, main, r.head, none);
  assert.equal(trees, `green-${treeOf(r, r.head)}-${treeOf(r, r.base)}`);
});

test("a record that does not count leaves the next one with the same name", async (t) => {
  const r = pull(t);
  const valid = await passed(r);
  for (const conclusion of ["failure", "success"]) {
    const first = { ...GREEN, id: 2, conclusion, head_sha: "2".repeat(40), head_commit: { tree_id: treeOf(r, r.head) } };
    const unaudited = answers(first, {}, { statuses: [] });
    const source = ask(async (path) => {
      if (/^(actions\/runs|commits)\/2+(\/|$)/.test(path)) return unaudited(path);
      const answer = await valid.get(path);
      if (!answer.artifacts) return answer;
      return { artifacts: [{ ...answer.artifacts[0], workflow_run: { id: 2 } }, ...answer.artifacts] };
    });
    assert.deepEqual(await pullRequest(r.root, r.base, r.head, source), { ...NONE, trees: "" });
  }
});

test("the script asks the API of its repository with the token of the run", async (t) => {
  const r = pull(t);
  const { trees } = await pullRequest(r.root, r.base, r.head, none);
  const get = answers({ ...GREEN, head_commit: { tree_id: treeOf(r, r.head) } }, { name: trees, expired: false, workflow_run: { id: GREEN.id } });
  const server = createServer((request, response) => {
    const path = request.url.replace("/repos/stickerdaniel/sosie/", "");
    response.statusCode = request.headers.authorization === "Bearer ghs_test" ? 200 : 401;
    response.end(JSON.stringify(get(path)));
  });
  await new Promise((listening) => server.listen(0, "127.0.0.1", listening));
  t.after(() => server.close());
  const run = async (token) => {
    const env = {
      ...process.env,
      GITHUB_API_URL: `http://127.0.0.1:${server.address().port}`,
      GITHUB_REPOSITORY: "stickerdaniel/sosie",
      GITHUB_RUN_ID: "1",
      GH_TOKEN: token,
    };
    const { stdout } = await promisify(execFile)("node", [script, "--pull-request", r.base, r.head], { cwd: r.root, env });
    return stdout.trim().split("\n");
  };
  assert.deepEqual(await run("ghs_test"), ["rust=false", "web=false", "site=false", "trees="]);
  assert.deepEqual(await run("ghs_wrong"), ["rust=true", "web=true", "site=true", `trees=${trees}`]);
});

const needs = ({ rust, web, site }, results) => ({
  changes: { result: "success", outputs: { rust: String(rust), web: String(web), site: String(site) } },
  ...Object.fromEntries(Object.entries(results).map(([job, result]) => [job, { result, outputs: {} }])),
});

const ON = { rust: true, web: true, site: true };

const rust = (result) => ({ check: result, test: result, determinism: result });

const done = (result) => ({ ...rust(result), wasm: result, site: result, "windows-install": result });

test("installer changes require the Windows job, unrelated changes allow it to skip", () => {
  const { "windows-install": windows, ...others } = done("success");
  assert.deepEqual(verdict(needs(SITE, others)), ["windows-install: missing while site is true"]);
  for (const result of ["skipped", "failure", "cancelled"]) {
    assert.deepEqual(verdict(needs(SITE, { ...others, "windows-install": result })), [`windows-install: ${result} while site is true`]);
  }
  assert.deepEqual(verdict(needs({ ...ON, site: false }, { ...others, "windows-install": "skipped" })), []);
});

test("the updater and its embedded installers require native tests", () => {
  for (const path of ["crates/sosie-cli/src/update/mod.rs", "site/static/install", "site/static/install.ps1"]) {
    assert.deepEqual(verdict(needs(flags([path]), { ...done("success"), determinism: "skipped" })), [
      "determinism: skipped while rust is true",
    ]);
  }
});

test("ci passes when every job succeeded", () => {
  assert.deepEqual(verdict(needs(ON, done("success"))), []);
});

test("ci passes when a green run replaces every job", () => {
  assert.deepEqual(verdict(needs(NONE, done("skipped"))), []);
});

test("ci passes when the Rust jobs skipped while rust is false", () => {
  assert.deepEqual(verdict(needs({ ...ON, rust: false }, { ...done("success"), ...rust("skipped") })), []);
});

test("ci passes when wasm skipped while web is false", () => {
  assert.deepEqual(verdict(needs({ ...ON, web: false }, { ...done("success"), wasm: "skipped" })), []);
});

test("ci passes when site skipped while site is false", () => {
  assert.deepEqual(verdict(needs({ ...ON, site: false }, { ...done("success"), site: "skipped" })), []);
});

test("ci fails when a job skipped while its flag is true", () => {
  assert.deepEqual(verdict(needs(ON, { ...done("success"), test: "skipped" })), ["test: skipped while rust is true"]);
  assert.deepEqual(verdict(needs(ON, { ...done("success"), wasm: "skipped" })), ["wasm: skipped while web is true"]);
  assert.deepEqual(verdict(needs(ON, { ...done("success"), site: "skipped" })), ["site: skipped while site is true"]);
});

test("ci fails on a failed or cancelled job", () => {
  assert.deepEqual(verdict(needs(ON, { ...done("success"), check: "failure", determinism: "cancelled" })), [
    "check: failure while rust is true",
    "determinism: cancelled while rust is true",
  ]);
  assert.deepEqual(verdict(needs({ ...ON, rust: false }, { ...done("success"), ...rust("skipped"), test: "failure" })), ["test: failure while rust is false"]);
  assert.deepEqual(verdict(needs(ON, { ...done("success"), wasm: "failure" })), ["wasm: failure while web is true"]);
  assert.deepEqual(verdict(needs({ ...ON, web: false }, { ...done("success"), wasm: "cancelled" })), ["wasm: cancelled while web is false"]);
  assert.deepEqual(verdict(needs(ON, { ...done("success"), site: "failure" })), ["site: failure while site is true"]);
  assert.deepEqual(verdict(needs({ ...ON, site: false }, { ...done("success"), site: "cancelled" })), ["site: cancelled while site is false"]);
});

test("ci fails when changes did not succeed", () => {
  const failed = { ...needs({ rust: false, web: false, site: false }, done("skipped")), changes: { result: "failure", outputs: {} } };
  assert.deepEqual(verdict(failed), [
    "changes: failure",
    "check: skipped while rust is unset",
    "test: skipped while rust is unset",
    "determinism: skipped while rust is unset",
    "wasm: skipped while web is unset",
    "site: skipped while site is unset",
    "windows-install: skipped while site is unset",
  ]);
});

test("ci fails on a missing job and on a job without a rule", () => {
  const { determinism, site, ...rest } = done("success");
  assert.deepEqual(verdict(needs(ON, { ...rest, deploy: "success" })), [
    "deploy: no rule",
    "determinism: missing while rust is true",
    "site: missing while site is true",
  ]);
});
