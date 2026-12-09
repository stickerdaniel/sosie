#!/usr/bin/env node
import { readFileSync, writeFileSync } from "node:fs";

const FILE = new URL("../../tests/fixtures/github/soft-wrap.json", import.meta.url);
const THREAD = /<review-thread-collapsible[\s\S]*?<\/review-thread-collapsible>/g;
const PATH = /class="text-mono text-small Link--primary[^"]*">([^<]+)<\/a>/;
const TABLE = /<table class="(diff-table[^"]*)"/;
const DEFERRED = /data-deferred-content-url="([^"]+)"/;
const HEADERS = { "User-Agent": "Mozilla/5.0 sosie-canary" };

const unescape = (s) =>
  s.replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&#39;/g, "'");

async function text(url, headers = HEADERS) {
  const res = await fetch(url, { headers });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return res.text();
}

async function table(thread, page) {
  const inline = thread.match(TABLE);
  if (inline) return inline[1];
  const deferred = thread.match(DEFERRED);
  if (!deferred) return undefined;
  const url = new URL(unescape(deferred[1]), page);
  return (await text(url, { ...HEADERS, "X-Requested-With": "XMLHttpRequest" })).match(TABLE)?.[1];
}

async function threads(page) {
  const found = new Map();
  for (const [thread] of (await text(page)).matchAll(THREAD)) {
    const path = thread.match(PATH);
    const classes = path && (await table(thread, page));
    if (classes) found.set(unescape(path[1].trim()), classes.split(/\s+/).includes("soft-wrap"));
  }
  return found;
}

const fixture = JSON.parse(readFileSync(FILE, "utf8"));
const pages = new Map();
for (const t of fixture.threads) {
  if (!pages.has(t.page)) pages.set(t.page, await threads(t.page));
  const softWrap = pages.get(t.page).get(t.path);
  if (softWrap === undefined) throw new Error(`${t.page} shows no review thread on ${t.path}`);
  t.softWrap = softWrap;
}
fixture.recorded = new Date().toISOString().slice(0, 10);
writeFileSync(FILE, `${JSON.stringify(fixture, null, 2)}\n`);
