import { existsSync, readFileSync, writeFileSync } from "node:fs";

const [requests, out] = process.argv.slice(2);
if (!requests || !out) {
  console.error("usage: highlight.mjs <blocks.jsonl> <highlight.json>");
  process.exit(2);
}
const CONTEXT = "stickerdaniel/sosie-canary";
const PAUSE_MS = 1000;
const token = process.env.GITHUB_TOKEN;

const kept = existsSync(out) ? JSON.parse(readFileSync(out, "utf8")) : [];
const known = new Set(kept.map((a) => a.markdown));
const asked = readFileSync(requests, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l).markdown);
const blocks = [...new Set(asked)].filter((m) => !known.has(m)).sort();
const answers = [];
for (const markdown of blocks) {
  const r = await fetch("https://api.github.com/markdown", {
    method: "POST",
    headers: { accept: "application/vnd.github+json", "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: JSON.stringify({ text: markdown, mode: "gfm", context: CONTEXT }),
  });
  if (!r.ok) throw new Error(`POST /markdown: HTTP ${r.status}`);
  const html = (await r.text()).trim();
  if ((html.match(/<pre[ >]/g) ?? []).length !== 1) throw new Error(`answer holds no single code block: ${html.slice(0, 200)}`);
  answers.push({ markdown, html });
  await new Promise((done) => setTimeout(done, PAUSE_MS));
}
const all = [...kept, ...answers].sort((a, b) => (a.markdown < b.markdown ? -1 : a.markdown > b.markdown ? 1 : 0));
writeFileSync(out, JSON.stringify(all, null, 1) + "\n");
console.log(JSON.stringify({ kept: kept.length, asked: answers.length, bytes: answers.reduce((n, a) => n + a.html.length, 0) }));
