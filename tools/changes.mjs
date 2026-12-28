import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

export const FLAGS = ["rust", "web", "site"];

const WEB = [
  "crates/sosie-core/",
  "crates/sosie-resolve/",
  "crates/sosie-web/",
  "crates/sosie-cli/",
  "assets/",
  "Cargo.toml",
  "Cargo.lock",
  "rust-toolchain.toml",
  "examples/",
  "tests/fixtures/",
  "tests/golden/",
  "docs/gallery/",
  "tools/gallery.mjs",
  "tools/check-docs.mjs",
  ".github/workflows/ci.yml",
  ".github/actions/playwright/",
  ".github/actions/toolchain/",
  "tools/changes.mjs",
  "site/static/_headers",
  "site/renders.json",
  "site/chart.json",
  "site/renders.lock.json",
  "site/scripts/renders.ts",
  "tools/slots.mjs",
  "tools/loss.mjs",
  "tools/trace-renders.mjs",
];

const NOT_SITE = [
  "tests/",
  "tools/oracle/",
  "tools/canary/",
  "tools/release/",
  ".github/workflows/release.yml",
  "crates/sosie-cli/",
  "crates/sosie-resolve-net/",
  "SPEC.md",
  ".github/SECURITY.md",
  "tools/bench-budgets.json",
];

const SITE = [
  "tools/release/targets.json",
  "crates/sosie-cli/Cargo.toml",
  "crates/sosie-cli/src/input.rs",
  "tests/fixtures/github/markdown/",
  "tests/fixtures/github/review/",
  "tests/fixtures/github/avatars/",
  "tests/golden/page/comment/",
];

export const GATES = { check: "rust", test: "rust", determinism: "rust", wasm: "web", site: "site", "windows-install": "site" };

const matches = (path, patterns) => patterns.some((p) => (p.endsWith("/") ? path.startsWith(p) : path === p));

export function classify(path) {
  return {
    rust: !path.startsWith("site/") || path === "site/static/install" || path === "site/static/install.ps1",
    web: matches(path, WEB),
    site: matches(path, SITE) || !matches(path, NOT_SITE),
  };
}

export function flags(paths) {
  const all = Object.fromEntries(FLAGS.map((flag) => [flag, false]));
  for (const path of paths) for (const flag of FLAGS) all[flag] ||= classify(path)[flag];
  return all;
}

export function changedPaths(nameStatus) {
  const fields = nameStatus.split("\0").filter(Boolean);
  const paths = [];
  for (let i = 0; i < fields.length; ) {
    const count = /^[RC]/.test(fields[i]) ? 2 : 1;
    paths.push(...fields.slice(i + 1, i + 1 + count));
    i += 1 + count;
  }
  return paths;
}

const git = (cwd, ...args) => execFileSync("git", args, { cwd, encoding: "utf8", maxBuffer: 1 << 26 });

function isCommit(cwd, rev) {
  try {
    git(cwd, "cat-file", "-e", `${rev}^{commit}`);
    return true;
  } catch {
    return false;
  }
}

export function changes(cwd, base, head) {
  if (/^0*$/.test(base) || !isCommit(cwd, base)) {
    return Object.fromEntries(FLAGS.map((flag) => [flag, true]));
  }
  return flags(changedPaths(git(cwd, "diff", "--name-status", "-z", "-M", `${base}...${head}`)));
}

export function lastGreen(cwd, head, greens) {
  const below = (rev) => isCommit(cwd, rev) && git(cwd, "merge-base", rev, head).trim() === rev && git(cwd, "rev-parse", head).trim() !== rev;
  return greens.find(below) ?? "";
}

const treeOf = (cwd, rev) => git(cwd, "rev-parse", `${rev}^{tree}`).trim();

function testedTrees(cwd, base, head) {
  if (!isCommit(cwd, base) || treeOf(cwd, "HEAD") !== treeOf(cwd, head)) return null;
  return { head: treeOf(cwd, head), base: treeOf(cwd, git(cwd, "merge-base", base, head).trim()) };
}

const passed = (gate, jobs) => {
  const own = jobs.filter(({ name }) => name === gate || name.startsWith(`${gate} (`));
  return own.length > 0 && own.every(({ conclusion }) => conclusion === "success");
};

async function greenRun({ get, repository, run }, name, head, wanted) {
  const gates = Object.keys(GATES).filter((gate) => wanted[GATES[gate]]);
  const same = (old) =>
    old.id !== run &&
    old.path === ".github/workflows/ci.yml" &&
    old.event === "pull_request" &&
    old.conclusion === "success" &&
    old.repository.full_name === repository &&
    old.head_repository.full_name === repository &&
    old.head_commit.tree_id === head;
  try {
    const { artifacts } = await get(`actions/artifacts?name=${name}&per_page=100`);
    for (const artifact of artifacts) {
      if (artifact.name !== name || artifact.expired !== false) continue;
      const old = await get(`actions/runs/${artifact.workflow_run.id}`);
      if (!same(old)) continue;
      const { jobs } = await get(`actions/runs/${old.id}/jobs?per_page=100`);
      const { statuses } = await get(`commits/${old.head_sha}/status`);
      const audited = statuses.some(({ context, state }) => context === "Lighthouse" && state === "success");
      if (audited && gates.every((gate) => passed(gate, jobs))) return old.html_url;
    }
  } catch (error) {
    console.error(`no answer about green runs: ${error.message}`);
  }
  return "";
}

export async function pullRequest(cwd, base, head, source) {
  const wanted = changes(cwd, base, head);
  const tested = testedTrees(cwd, base, head);
  if (!tested) return { ...wanted, trees: "" };
  const trees = `green-${tested.head}-${tested.base}`;
  const green = await greenRun(source, trees, tested.head, wanted);
  if (!green) return { ...wanted, trees };
  console.error(`the same trees passed in ${green}, so no other job runs`);
  return { ...flags([]), trees: "" };
}

async function api(path) {
  const { GITHUB_API_URL, GITHUB_REPOSITORY, GH_TOKEN } = process.env;
  const answer = await fetch(`${GITHUB_API_URL}/repos/${GITHUB_REPOSITORY}/${path}`, {
    headers: { accept: "application/vnd.github+json", authorization: `Bearer ${GH_TOKEN}` },
    signal: AbortSignal.timeout(20_000),
  });
  if (!answer.ok) throw new Error(`${path} answered ${answer.status}`);
  return answer.json();
}

export function verdict(needs) {
  const errors = [];
  const { changes: job, ...rest } = needs;
  if (job?.result !== "success") errors.push(`changes: ${job?.result ?? "missing"}`);
  const values = job?.outputs ?? {};
  for (const name of Object.keys(rest)) if (!(name in GATES)) errors.push(`${name}: no rule`);
  for (const [name, flag] of Object.entries(GATES)) {
    const result = rest[name]?.result ?? "missing";
    if (result === "success" || (result === "skipped" && values[flag] === "false")) continue;
    errors.push(`${name}: ${result} while ${flag} is ${values[flag] ?? "unset"}`);
  }
  return errors;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv[2] === "--verdict") {
    const errors = verdict(JSON.parse(process.env.NEEDS ?? "{}"));
    for (const error of errors) console.error(error);
    process.exit(errors.length ? 1 : 0);
  }
  if (process.argv[2] === "--last-green") {
    const [head, ...greens] = process.argv.slice(3);
    console.log(lastGreen(process.cwd(), head, greens));
    process.exit(0);
  }
  const pull = process.argv[2] === "--pull-request";
  const [base, head] = process.argv.slice(pull ? 3 : 2);
  if (base === undefined || !head) {
    console.error("usage: node tools/changes.mjs <base> <head> | --last-green <head> <green>... | --pull-request <base> <head> | --verdict");
    process.exit(2);
  }
  const { GITHUB_REPOSITORY: repository, GITHUB_RUN_ID: run } = process.env;
  const found = pull ? await pullRequest(process.cwd(), base, head, { get: api, repository, run: Number(run) }) : changes(process.cwd(), base, head);
  for (const [name, value] of Object.entries(found)) console.log(`${name}=${value}`);
}
