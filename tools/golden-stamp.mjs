import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { isDeepStrictEqual } from "node:util";

const STAMPS = "tests/golden/stamps.json";
const LOCK = "tests/golden/pixels.lock.json";
const GOLDEN_ROOTS = ["tests/golden/synthetic", "tests/golden/page"];
const FONTS = "assets/fonts.lock.json";
const UPSTREAM = "assets/upstream.lock.json";
const PAGE_FIXTURES = "tests/fixtures/github/markdown";
const PAGE_GEOMETRY = "tests/golden/page/markdown";
const COMMENT_GEOMETRY = "tests/golden/page/comment";
const REVIEW_FIXTURES = "tests/fixtures/github/review";
const REVIEW_GEOMETRY = "tests/golden/page/review";
const TASK_REVIEW_FIXTURES = "tests/fixtures/github/review-tasks";
const TASK_REVIEW_GEOMETRY = "tests/golden/page/review-tasks";
const AVATARS = "tests/fixtures/github/avatars";
const MEDIA = "tests/fixtures/github/media";

const sha = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");
const hashes = (paths) => Object.fromEntries(paths.map((p) => [p, sha(p)]));

function files(dir) {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? files(p) : [relative(".", p)];
  });
}

function capture(logs, reference) {
  const runs = logs.map((l) => JSON.parse(readFileSync(l, "utf8").trim().split("\n").pop()));
  if (runs.some((r) => r.browser !== reference.browser)) throw new Error("capture browser differs from the verified browser");
  const dprs = [...new Set(runs.map((r) => r.dpr ?? 2))];
  return {
    image: reference.image,
    reference,
    browser: reference.browser,
    launchArgs: runs[0].args,
    clock: runs[0].clock,
    locale: "en-US",
    timezone: "UTC",
    dpr: dprs.length === 1 ? dprs[0] : dprs,
    fonts: referenceFonts(),
    masks: [],
    date: new Date().toISOString().slice(0, 10),
  };
}

const json = (path) => JSON.parse(readFileSync(path, "utf8"));
const shaText = (text) => createHash("sha256").update(text).digest("hex");

function referenceFonts() {
  return { [`${FONTS}#reference`]: shaText(JSON.stringify(json(FONTS).reference)) };
}

function fontHash(key) {
  return key.endsWith("#reference") ? referenceFonts()[key] : sha(key);
}

function verified(path) {
  const v = json(path);
  if (!v.ok) throw new Error(`${path} records a failed verify run`);
  return { image: v.image, host: v.host, arch: v.arch, container: v.container, browser: v.browser, date: v.date };
}

function pageCapture(dir, masks) {
  const stamp = json(join(dir, "stamp.json"));
  const host = join(dir, "host.json");
  return {
    reference: { ...verified(join(dir, "verify.json")), ...(existsSync(host) ? { runner: json(host) } : {}) },
    browser: stamp.browser,
    ...(stamp.harness ? { harness: stamp.harness } : {}),
    launchArgs: stamp.launchArgs,
    ...(stamp.blockedUrls ? { blockedUrls: stamp.blockedUrls } : {}),
    clock: stamp.clock,
    locale: "en-US",
    timezone: "UTC",
    dpr: 2,
    fonts: referenceFonts(),
    masks,
    date: stamp.takenAt.slice(0, 10),
  };
}

function upstream(dir) {
  const stamp = json(join(dir, "stamp.json"));
  const sheets = new Map();
  for (const page of stamp.pages) for (const css of page.stylesheets) sheets.set(css.url, css.sha256);
  return {
    version: 1,
    captured: stamp.takenAt,
    browser: stamp.browser,
    pages: [...new Set(stamp.pages.map((p) => p.url))].sort(),
    stylesheets: [...sheets].sort(([a], [b]) => a.localeCompare(b)).map(([url, sha256]) => ({ url, sha256 })),
  };
}

const HARNESS = [
  "tools/oracle/text-parity.mjs",
  "tools/oracle/lib.mjs",
  "tools/oracle/themes.mjs",
  "tools/oracle/capture.sh",
  "tools/oracle/ref/Dockerfile",
  "tools/oracle/ref/fonts.conf",
];

function describe() {
  return {
    "synthetic-text": {
      class: "synthetic",
      viewport: { width: 1000, height: 800 },
      crop: "none: line geometry only",
      inputs: hashes(["tests/golden/synthetic/text/corpus-1.json", "tests/golden/synthetic/text/corpus-2.json"]),
      geometry: hashes(["tests/golden/synthetic/text/chrome-1.json", "tests/golden/synthetic/text/chrome-2.json"]),
      harness: hashes([...HARNESS, "tools/oracle/corpus.mjs"]),
      logs: ["target/oracle/geometry-1.log", "target/oracle/geometry-2.log"],
    },
    "synthetic-paint": {
      class: "synthetic",
      viewport: { width: 800, height: 800 },
      crop: "border box of each case, rounded up to whole CSS px",
      inputs: hashes(["tests/golden/synthetic/paint/cases-1.json", "tests/golden/synthetic/paint/cases-2.json"]),
      geometry: hashes(["tests/golden/synthetic/paint/boxes-1.json", "tests/golden/synthetic/paint/boxes-2.json"]),
      harness: hashes([...HARNESS, "tools/oracle/paint-cases.mjs"]),
      logs: ["target/oracle/paint-1.log", "target/oracle/paint-2.log"],
    },
    "synthetic-inline": {
      class: "synthetic",
      viewport: { width: 1000, height: 800 },
      crop: "none: glyph, box and background geometry only",
      inputs: hashes(["tests/golden/synthetic/inline/cases.json"]),
      geometry: hashes(["tests/golden/synthetic/inline/chrome-d1.json", "tests/golden/synthetic/inline/chrome-d2.json"]),
      harness: hashes(["tools/oracle/inline-parity.mjs", "tools/oracle/lib.mjs", "tools/oracle/capture-inline.sh", "tools/oracle/ref/Dockerfile", "tools/oracle/ref/fonts.conf"]),
      logs: ["target/oracle/inline-d1.log", "target/oracle/inline-d2.log"],
    },
    "synthetic-rows": {
      class: "synthetic",
      viewport: { width: 400, height: "up to 12000 device px per page" },
      crop: "none: first and last device rows with ink, and the text width",
      inputs: hashes(["tests/golden/synthetic/rows/cases.json"]),
      geometry: hashes(["tests/golden/synthetic/rows/chrome.json"]),
      harness: hashes(["tools/oracle/text-rows.mjs", "tools/oracle/lib.mjs", "tools/oracle/capture-rows.sh", "tools/oracle/ref/Dockerfile", "tools/oracle/ref/fonts.conf"]),
      logs: ["target/oracle/rows.log"],
    },
    "synthetic-strike": {
      class: "synthetic",
      viewport: { width: 400, height: "up to 12000 device px of cases per page, plus 40 CSS px of margin" },
      crop: "none: device rows where at least 3 pixels change by more than 64 levels between the paragraph with span and with del, s or strike",
      inputs: hashes(["tests/golden/synthetic/strike/cases.json"]),
      geometry: hashes(["tests/golden/synthetic/strike/chrome.json"]),
      harness: hashes(["tools/oracle/strike-rows.mjs", "tools/oracle/lib.mjs", "tools/oracle/capture-strike.sh", "tools/oracle/ref/Dockerfile", "tools/oracle/ref/fonts.conf"]),
      logs: ["target/oracle/strike.log"],
    },
    "page-markdown": {
      class: "page",
      source: "--pages",
      masks: ["clipboard-copy"],
      viewport: { widths: [390, 800], themes: ["light", "dark"] },
      crop: "content box of the comment's innermost .markdown-body",
      inputs: hashes([...files(PAGE_FIXTURES), ...files(MEDIA)].sort()),
      geometry: hashes(files(PAGE_GEOMETRY).sort()),
      harness: hashes(["tools/oracle/pages.mjs", "tools/oracle/capture-rules.mjs", "tools/oracle/tasks.mjs", "tools/oracle/lib.mjs", "tools/oracle/moved.mjs", "tools/oracle/media.mjs", "tools/oracle/capture-pages.sh", "tools/oracle/ref/verify.mjs", "tools/oracle/ref/verify.sh", "tools/oracle/ref/Dockerfile", "tools/oracle/ref/fonts.conf", "tools/canary/seed.mjs"]),
    },
    "page-comment": {
      class: "page",
      source: "--comments",
      masks: ["control", "clipboard-copy"],
      viewport: { widths: [390, 800], themes: ["light", "dark"], pages: ["issue", "pull"] },
      crop: "border box of the whole timeline comment, header and body",
      inputs: hashes([...files(PAGE_FIXTURES), ...files(AVATARS)].sort()),
      geometry: hashes(files(COMMENT_GEOMETRY).sort()),
      harness: hashes(["tools/oracle/comments.mjs", "tools/oracle/tasks.mjs", "tools/oracle/lib.mjs", "tools/oracle/moved.mjs", "tools/oracle/capture-comments.sh", "tools/oracle/ref/verify.mjs", "tools/oracle/ref/verify.sh", "tools/oracle/ref/Dockerfile", "tools/oracle/ref/fonts.conf", "tools/canary/seed.mjs"]),
    },
    "page-review": {
      class: "page",
      source: "--reviews",
      masks: ["control"],
      viewport: { widths: [390, 800], themes: ["light", "dark"], pages: ["pull"] },
      crop: "border box of each review thread, and of each whole review timeline item",
      inputs: hashes([...files(REVIEW_FIXTURES), ...files(AVATARS)].sort()),
      geometry: hashes(files(REVIEW_GEOMETRY).sort()),
      harness: hashes(["tools/oracle/reviews.mjs", "tools/oracle/lib.mjs", "tools/oracle/capture-reviews.sh", "tools/oracle/ref/verify.mjs", "tools/oracle/ref/verify.sh", "tools/oracle/ref/Dockerfile", "tools/oracle/ref/fonts.conf"]),
    },
    "page-review-tasks": {
      class: "page",
      source: "--review-tasks",
      masks: ["control"],
      viewport: { widths: [390, 800], themes: ["light", "dark"], pages: ["pull"] },
      crop: "border box of each review thread, and of each whole review timeline item",
      inputs: hashes([...files(TASK_REVIEW_FIXTURES), ...files(AVATARS)].sort()),
      geometry: hashes(files(TASK_REVIEW_GEOMETRY).sort()),
      harness: hashes(["tools/oracle/reviews.mjs", "tools/oracle/tasks.mjs", "tools/oracle/lib.mjs", "tools/oracle/capture-reviews.sh", "tools/oracle/ref/verify.mjs", "tools/oracle/ref/verify.sh", "tools/oracle/ref/Dockerfile", "tools/oracle/ref/fonts.conf"]),
    },
  };
}

function option(name) {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : undefined;
}

function synthetic(groups, descriptions) {
  const names = groups.split(",").map((group) => `synthetic-${group}`);
  for (const name of names) {
    if (!descriptions[name]?.logs) throw new Error(`unknown synthetic group: ${name}`);
  }
  return names;
}

function record(groups, path) {
  const descriptions = describe();
  const reference = verified(path);
  for (const name of synthetic(groups, descriptions)) {
    const { logs, ...description } = descriptions[name];
    const taken = capture(logs, reference);
    writeFileSync(`target/oracle/${name}.json`, JSON.stringify({ description, capture: taken }) + "\n");
  }
}

function write() {
  const descriptions = describe();
  const selected = process.argv.includes("--synthetic") ? synthetic(option("--synthetic") ?? "", descriptions) : [];
  const lock = json(LOCK);
  const old = json(STAMPS).goldens;
  const verify = option("--verify");
  const pages = option("--pages");
  const goldens = {};
  for (const [name, { logs, source, masks, ...rest }] of Object.entries(descriptions)) {
    const tag = lock.goldens[name];
    let fresh;
    if (source) {
      const dir = option(source);
      if (dir) fresh = pageCapture(dir, masks);
    } else if (selected.includes(name)) {
      const saved = json(`target/oracle/${name}.json`);
      if (!isDeepStrictEqual(saved.description, rest) || !isDeepStrictEqual(saved.capture.fonts, referenceFonts())) {
        throw new Error(`${name}: files changed since capture, recapture before stamping`);
      }
      fresh = saved.capture;
    } else if (logs && old[name] && ["inputs", "geometry"].some((key) => !isDeepStrictEqual(old[name][key], rest[key]))) {
      throw new Error(`${name}: inputs or geometry changed, pass --synthetic ${name.slice("synthetic-".length)} after capture`);
    }
    const taken = fresh ?? old[name]?.capture;
    let compatible;
    if (!fresh) {
      compatible = verify ? { fonts: referenceFonts(), reference: verified(verify) } : old[name]?.compatible;
    }
    if (!taken) throw new Error(`${name}: no capture record; pass ${source ? `${source} <dir>` : "--synthetic <groups>"}`);
    goldens[name] = { ...rest, capture: taken, ...(compatible ? { compatible } : {}), bundle: tag ? { tag, ...lock.bundles[tag] } : null };
  }
  if (pages) writeFileSync(UPSTREAM, JSON.stringify(upstream(pages), null, 2) + "\n");
  writeFileSync(STAMPS, JSON.stringify({ version: 1, goldens }, null, 2) + "\n");
  console.log(`wrote ${STAMPS}`);
}

function check() {
  const stamps = JSON.parse(readFileSync(STAMPS, "utf8")).goldens;
  const lock = JSON.parse(readFileSync(LOCK, "utf8"));
  const errors = [];
  const stamped = new Set();
  for (const [name, stamp] of Object.entries(stamps)) {
    for (const group of ["inputs", "geometry", "harness"]) {
      for (const [path, want] of Object.entries(stamp[group])) {
        stamped.add(path);
        let got;
        try {
          got = sha(path);
        } catch {
          got = "missing";
        }
        if (got !== want) errors.push(`${name}: ${path} is ${got}, stamp has ${want}`);
      }
    }
    for (const [path, want] of Object.entries((stamp.compatible ?? stamp.capture).fonts)) {
      if (fontHash(path) !== want) errors.push(`${name}: ${path} changed after the capture`);
    }
    const tag = lock.goldens[name];
    const bundle = tag ? { tag, ...lock.bundles[tag] } : null;
    if (JSON.stringify(bundle) !== JSON.stringify(stamp.bundle)) errors.push(`${name}: pixel bundle ${JSON.stringify(bundle)} differs from stamp ${JSON.stringify(stamp.bundle)}`);
  }
  for (const path of GOLDEN_ROOTS.flatMap(files)) {
    if (!stamped.has(path)) errors.push(`${path} has no stamp`);
  }
  for (const name of Object.keys(lock.goldens)) {
    if (!stamps[name]) errors.push(`${name} is in ${LOCK} without a stamp`);
  }
  if (errors.length) {
    console.error(errors.join("\n"));
    process.exit(1);
  }
  console.log(`stamps ok: ${Object.keys(stamps).length} goldens, ${stamped.size} files`);
}

const mode = process.argv[2];
if (mode === "--write") write();
else if (mode === "--check") check();
else if (mode === "--record" && process.argv.length === 5) record(process.argv[3], process.argv[4]);
else {
  console.error("usage: golden-stamp.mjs --write [--synthetic <groups>] | --check | --record <groups> <verify.json>");
  process.exit(2);
}
