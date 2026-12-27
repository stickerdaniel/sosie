import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { stripCode, stripComments, targets } from "./check-docs.mjs";

export const GALLERY = "docs/gallery";
export const MANIFEST = `${GALLERY}/manifest.json`;
const THEMES = ["light", "dark"];
const CLOCK = "2026-12-02T00:00:00Z";
const LOGIN = "stickerdaniel";
const BADGES = ["Owner", "Author"];
const MIN = { gallery: 20, comments: 10, charts: 2, reviews: 6 };
const COMPARED = ["comment", "review"];
const REVIEWS = "tests/fixtures/github/review";

export function images(entry) {
  const sources = COMPARED.includes(entry.kind) ? ["chromium", "sosie"] : ["sosie"];
  return THEMES.flatMap((theme) =>
    sources.map((source) => ({ theme, source, file: `${GALLERY}/${entry.id}-${theme}-${source}.png` })),
  );
}

const readJson = (root, path) => JSON.parse(readFileSync(join(root, path), "utf8"));

function capture(root, entry, theme) {
  return readJson(root, `tests/golden/page/comment/${theme}-${entry.width}/${entry.fixture}.json`);
}

export function resolved(root, entry) {
  const fixture = readJson(root, `tests/fixtures/github/markdown/${entry.fixture}.json`);
  if (fixture.suite !== "parity") throw new Error(`${entry.id}: fixture ${entry.fixture} is not in the parity suite`);
  const cap = capture(root, entry, "light");
  const avatar = cap.avatar && readFileSync(join(root, "tests/fixtures/github/avatars", `${cap.avatar}.png`)).toString("base64");
  return {
    kind: "comment",
    page: cap.kind,
    author: { login: LOGIN, ...(avatar && { avatar }), badges: BADGES },
    createdAt: fixture.createdAt,
    now: CLOCK,
    body: { html: fixture.bodyHtml, origin: "posted" },
  };
}

export function inParity(root, key) {
  const id = key.startsWith("review-") ? Number(key.slice("review-".length)) : undefined;
  const threads = readdirSync(join(root, REVIEWS))
    .filter((f) => f.endsWith(".json") && f !== "pull.json")
    .map((f) => ({ key: f.slice(0, -".json".length), ...readJson(root, `${REVIEWS}/${f}`) }))
    .filter((f) => (id === undefined ? f.key === key : f.review?.id === id));
  return threads.length > 0 && threads.every((f) => (f.suite ?? "parity") === "parity");
}

function review(root, entry) {
  if (!inParity(root, entry.fixture)) throw new Error(`${entry.id}: fixture ${entry.fixture} is not in the parity suite`);
  return join(root, REVIEWS, "resolved", `${entry.fixture}.json`);
}

function render(root, bin, entry, work) {
  const prefix = join(work, entry.id);
  if (entry.kind === "review") {
    execFileSync(bin, ["render", review(root, entry), prefix, "--width", String(entry.width), "--format", "png"], { stdio: ["ignore", "ignore", "inherit"] });
  } else if (entry.kind === "comment") {
    const input = `${prefix}.json`;
    writeFileSync(input, JSON.stringify(resolved(root, entry)));
    execFileSync(bin, ["render", input, prefix, "--width", String(entry.width), "--format", "png"], { stdio: ["ignore", "ignore", "inherit"] });
  } else if (entry.kind === "chart") {
    execFileSync(bin, ["chart", join(root, entry.input), prefix, "--width", String(entry.width), "--format", "png"], { stdio: ["ignore", "ignore", "inherit"] });
  } else {
    throw new Error(`${entry.id}: unknown kind ${entry.kind}`);
  }
  return (theme) => `${prefix}-${theme}.png`;
}

function source(root, goldens, bin, entry, work) {
  const rendered = render(root, bin, entry, work);
  return ({ theme, source }) =>
    source === "sosie" ? rendered(theme) : join(goldens, `page-${entry.kind}`, `${theme}-${entry.width}`, `${entry.fixture}.png`);
}

const NAME = /^(?<id>.+)-(?<theme>light|dark)-(?<source>chromium|sosie)\.png$/;
const attr = (tag, name) => tag.match(new RegExp(`\\s${name}\\s*=\\s*"([^"]*)"`, "i"))?.[1];

function displayed(root, doc) {
  const file = join(root, doc);
  const text = stripCode(stripComments(readFileSync(file, "utf8")));
  const path = (t) => relative(root, resolve(dirname(file), decodeURIComponent(t.split(/[?#]/)[0])));
  const errors = [];
  const shown = [];
  const outside = text.replace(/<picture>[\s\S]*?<\/picture>/gi, (picture) => {
    const sources = [...picture.matchAll(/<source\b[^>]*>/gi)].map((m) => m[0]);
    const imgs = [...picture.matchAll(/<img\b[^>]*>/gi)].map((m) => m[0]);
    const dark = sources.length === 1 && /^\(\s*prefers-color-scheme:\s*dark\s*\)$/.test(attr(sources[0], "media") ?? "") ? attr(sources[0], "srcset") : undefined;
    const light = imgs.length === 1 ? attr(imgs[0], "src") : undefined;
    if (!dark || !light) {
      errors.push(`${doc}: a picture needs one dark source and one img`);
      return "";
    }
    const [d, l] = [dark, light].map((t) => path(t));
    const [dm, lm] = [d, l].map((p) => dirname(p) === GALLERY && basename(p).match(NAME)?.groups);
    if (!dm && !lm) return "";
    if (!dm || !lm || dm.theme !== "dark" || lm.theme !== "light" || dm.id !== lm.id || dm.source !== lm.source) {
      errors.push(`${doc}: picture pairs ${d} with ${l}`);
      return "";
    }
    shown.push({ id: lm.id, source: lm.source });
    return picture.replace(/<(source|img)\b[^>]*>/gi, "");
  });
  const stray = [
    ...[...outside.matchAll(/<img\b[^>]*>/gi)].map((m) => attr(m[0], "src")),
    ...[...outside.matchAll(/!\[[^\]]*\]\(\s*<?([^)\s>]+)/g)].map((m) => m[1]),
  ];
  for (const t of stray.filter(Boolean)) {
    const p = path(t);
    if (p.startsWith(`${GALLERY}/`)) errors.push(`${doc}: ${p} is shown outside a picture`);
  }
  return { shown, errors, linked: targets(text).map(path).filter((p) => p.startsWith(`${GALLERY}/`) && p.endsWith(".png")) };
}

export function references(root, manifest) {
  const errors = [];
  const files = new Map(manifest.entries.flatMap((e) => images(e).map((i) => [i.file, e.id])));
  const kinds = new Map(manifest.entries.map((e) => [e.id, e]));
  const order = (e) => (COMPARED.includes(e.kind) ? ["chromium", "sosie"] : ["sosie"]);
  const shown = (doc) => {
    const found = displayed(root, doc);
    errors.push(...found.errors);
    for (const ref of found.linked) if (!files.has(ref)) errors.push(`${doc}: ${ref} is no gallery image`);
    const complete = [];
    for (const e of manifest.entries) {
      const seen = found.shown.filter((s) => s.id === e.id).map((s) => s.source);
      if (seen.length === 0) continue;
      if (seen.join() === order(e).join()) complete.push(e);
      else errors.push(`${doc}: ${e.id} shows ${seen.join(", ")}, expected ${order(e).join(", ")}`);
    }
    return complete;
  };
  const gallery = shown("docs/GALLERY.md");
  if (gallery.length !== manifest.entries.length) {
    const missing = manifest.entries.filter((e) => !gallery.includes(e)).map((e) => e.id);
    errors.push(`docs/GALLERY.md: missing ${missing.join(", ")}`);
  }
  const comments = manifest.entries.filter((e) => e.kind === "comment");
  const charts = manifest.entries.filter((e) => e.kind === "chart");
  if (manifest.entries.length < MIN.gallery) errors.push(`gallery: ${manifest.entries.length} entries, at least ${MIN.gallery} required`);
  if (comments.length < MIN.comments) errors.push(`gallery: ${comments.length} comments, at least ${MIN.comments} required`);
  if (charts.length < MIN.charts) errors.push(`gallery: ${charts.length} charts, at least ${MIN.charts} required`);
  const reviews = manifest.entries.filter((e) => e.kind === "review");
  if (reviews.length < MIN.reviews) errors.push(`gallery: ${reviews.length} reviews, at least ${MIN.reviews} required`);
  const pages = new Set(comments.map((e) => capture(root, e, "light").kind));
  for (const page of ["issue", "pull"]) if (!pages.has(page)) errors.push(`gallery: no comment from a ${page} page`);
  const onDisk = readdirSync(join(root, GALLERY)).filter((f) => f.endsWith(".png"));
  for (const f of onDisk) if (!files.has(`${GALLERY}/${f}`)) errors.push(`${GALLERY}/${f}: not in the manifest`);
  if (kinds.size !== manifest.entries.length) errors.push("gallery: entry ids repeat");
  return errors;
}

export function check(root, bin, goldens) {
  const manifest = readJson(root, MANIFEST);
  const errors = references(root, manifest);
  const work = mkdtempSync(join(tmpdir(), "gallery-"));
  try {
    for (const entry of manifest.entries) {
      const from = source(root, goldens, bin, entry, work);
      for (const image of images(entry)) {
        const want = from(image);
        if (!existsSync(want)) {
          errors.push(`${image.file}: ${relative(root, want)} is missing; run tools/fetch-goldens.sh`);
          continue;
        }
        const have = join(root, image.file);
        if (!existsSync(have)) errors.push(`${image.file}: file missing`);
        else if (!readFileSync(have).equals(readFileSync(want))) {
          errors.push(`${image.file}: differs from ${image.source === "sosie" ? "a fresh sosie render" : relative(root, want)}`);
        }
      }
    }
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  return errors;
}

export function write(root, bin, goldens) {
  const manifest = readJson(root, MANIFEST);
  const work = mkdtempSync(join(tmpdir(), "gallery-"));
  try {
    for (const entry of manifest.entries) {
      const from = source(root, goldens, bin, entry, work);
      for (const image of images(entry)) copyFileSync(from(image), join(root, image.file));
    }
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [mode, bin] = process.argv.slice(2);
  if (!["--check", "--write"].includes(mode) || !bin) {
    console.error("usage: node tools/gallery.mjs --check | --write <sosie binary>");
    process.exit(2);
  }
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const goldens = resolve(process.env.GOLDENS_DIR ?? join(root, "target/goldens"));
  const binary = resolve(bin);
  const missing = COMPARED.map((kind) => `page-${kind}`).filter((name) => !existsSync(join(goldens, name)));
  if (missing.length) {
    console.error(`${goldens} lacks ${missing.join(" and ")}. Run tools/fetch-goldens.sh, or set GOLDENS_DIR to a folder with the captures.`);
    process.exit(1);
  }
  if (mode === "--write") {
    write(root, binary, goldens);
    console.log(`wrote ${GALLERY}`);
  } else {
    const errors = check(root, binary, goldens);
    if (errors.length) {
      console.error(errors.join("\n"));
      process.exit(1);
    }
    console.log(`gallery ok: ${readJson(root, MANIFEST).entries.length} entries match their renders and the pinned captures`);
  }
}
