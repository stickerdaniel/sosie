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
  "tools/changes.mjs",
  "site/static/_headers",
  "site/renders.json",
  "site/chart.json",
  "site/renders.lock.json",
  "site/scripts/renders.ts",
  "tools/slots.mjs",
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
  const [base, head] = process.argv.slice(2);
  if (base === undefined || !head) {
    console.error("usage: node tools/changes.mjs <base> <head> | --last-green <head> <green>... | --verdict");
    process.exit(2);
  }
  for (const [flag, value] of Object.entries(changes(process.cwd(), base, head))) console.log(`${flag}=${value}`);
}
