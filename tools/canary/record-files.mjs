#!/usr/bin/env node
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { extname, join } from "node:path";
import { isMedia, key, redact, sources } from "../oracle/media.mjs";

const REPO = "stickerdaniel/sosie-canary";
const SHA = "c5d51b3c5583dbbae8b5184bd62d7bc6a3cc7240";
const PAGES = ["files/docs/guide.md", "files/guide.md", "files/docs/missing.md", "files/CHANGELOG.md", "files/markdown/README.markdown"];
const REFUSED = ["files/source.rs", "files/docs"];
const out = join(new URL("../..", import.meta.url).pathname, "tests/fixtures/github/files");

async function get(url, accept) {
  const token = url.startsWith("https://api.github.com/") && process.env.GH_TOKEN;
  const res = await fetch(url, { headers: { Accept: accept, "User-Agent": "sosie-canary", ...(token ? { Authorization: `Bearer ${token}` } : {}) } });
  return { status: res.status, bytes: Buffer.from(await res.arrayBuffer()) };
}

const contents = (path) => `https://api.github.com/repos/${REPO}/contents/${path.split("/").map(encodeURIComponent).join("/")}?ref=${SHA}`;

function richText(value) {
  if (typeof value !== "object" || value === null) return undefined;
  if (typeof value.richText === "string") return value.richText;
  for (const v of Object.values(value)) {
    const found = richText(v);
    if (found) return found;
  }
  return undefined;
}

async function page(path) {
  const { bytes } = await get(`https://github.com/${REPO}/blob/${SHA}/${path}`, "text/html");
  for (const [, data] of bytes.toString("utf8").matchAll(/<script type="application\/json" data-target="react-app.embeddedData">(.*?)<\/script>/gs)) {
    const found = richText(JSON.parse(data));
    if (found) return found;
  }
  throw new Error(`${path}: the page holds no rendered file`);
}

async function image(url, path) {
  const own = !/^[a-z]+:/i.test(url);
  if (!own && !isMedia(url)) return "unfetched";
  const at = own ? new URL(url, `https://file/${path}`).pathname.slice(1) : url;
  const { status, bytes } = await get(own ? contents(decodeURIComponent(at)) : url, own ? "application/vnd.github.raw+json" : "*/*");
  if (status !== 200) return "broken";
  const name = `${createHash("sha256").update(bytes).digest("hex")}${extname(at)}`;
  writeFileSync(join(out, "media", name), bytes);
  return name;
}

mkdirSync(join(out, "media"), { recursive: true });
for (const path of [...PAGES, ...REFUSED]) {
  const { bytes } = await get(contents(path), "application/vnd.github.html+json");
  const answer = redact(bytes.toString("utf8"));
  const record = { repo: REPO, sha: SHA, path, answer };
  if (PAGES.includes(path)) {
    record.page = redact(await page(path));
    record.media = {};
    for (const url of sources(answer)) record.media[key(url)] = await image(url, path);
  }
  const name = path.replaceAll("/", "-");
  writeFileSync(join(out, `${name}.json`), `${JSON.stringify(record, null, 1)}\n`);
  console.log(name, answer.length, record.media ?? "");
}
