import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const TRACES = "crates/sosie-web/tests/traces";
export const LOCK = `${TRACES}/renders.lock.json`;
export const THEMES = ["light", "dark"];

const AT_390 = ["issue-comment", "pull-comment", "description", "review-comment-file", "review-comment-tasks", "review-tasks", "review-6151527002", "issue-comment-emoji"];

export const ROWS = [...AT_390.map((trace) => ({ trace, width: 390 })), { trace: "issue-comment", width: 1011 }];

export const names = (rows = ROWS) => rows.flatMap(({ trace, width }) => THEMES.map((theme) => `${trace}-${width}-${theme}.png`)).sort();

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

export function native(root, bin, rows = ROWS) {
  const dir = mkdtempSync(join(tmpdir(), "sosie-trace-renders-"));
  try {
    const hashes = {};
    for (const { trace, width } of rows) {
      const prefix = join(dir, `${trace}-${width}`);
      execFileSync(bin, ["render", join(root, TRACES, `${trace}.resolved.json`), prefix, "--width", String(width), "--format", "png", "--allow-fallback"], {
        stdio: ["ignore", "ignore", "inherit"],
      });
      for (const theme of THEMES) hashes[`${trace}-${width}-${theme}.png`] = sha256(readFileSync(`${prefix}-${theme}.png`));
    }
    return Object.fromEntries(Object.entries(hashes).sort(([a], [b]) => a.localeCompare(b)));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

export function compare(lock, rendered, planned = names()) {
  const errors = [];
  const keys = Object.keys(lock).sort();
  for (const name of planned) if (!keys.includes(name)) errors.push(`${name}: planned but missing from ${LOCK}`);
  for (const name of keys) if (!planned.includes(name)) errors.push(`${name}: in ${LOCK} but not planned`);
  for (const name of planned) {
    if (name in lock && lock[name] !== rendered[name]) errors.push(`${name}: native ${rendered[name]} differs from ${lock[name]}`);
  }
  return errors;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [mode, bin] = process.argv.slice(2);
  if (!["--check", "--bless"].includes(mode) || !bin) {
    console.error("usage: node tools/trace-renders.mjs --check | --bless <sosie binary>");
    process.exit(2);
  }
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const hashes = native(root, resolve(bin));
  if (mode === "--bless") {
    writeFileSync(join(root, LOCK), `${JSON.stringify(hashes, null, 2)}\n`);
    console.log(`wrote ${LOCK}: ${Object.keys(hashes).length} renders`);
  } else {
    const errors = compare(JSON.parse(readFileSync(join(root, LOCK), "utf8")), hashes);
    if (errors.length) {
      console.error(errors.join("\n"));
      process.exit(1);
    }
    console.log(`trace renders ok: ${Object.keys(hashes).length} native renders match ${LOCK}`);
  }
}
