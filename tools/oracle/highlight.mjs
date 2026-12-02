import { readFileSync, writeFileSync } from "node:fs";

const [requests, out] = process.argv.slice(2);
if (!requests || !out) {
  console.error("usage: highlight.mjs <blocks.jsonl> <highlight.json>");
  process.exit(2);
}
const CONTEXT = "stickerdaniel/sosie-canary";
const PAUSE_MS = 1000;
const token = process.env.GITHUB_TOKEN;

const blocks = [...new Set(readFileSync(requests, "utf8").trim().split("\n").map((l) => JSON.parse(l).markdown))].sort();
const answers = [];
for (const markdown of blocks) {
  const r = await fetch("https://api.github.com/markdown", {
    method: "POST",
    headers: { accept: "application/vnd.github+json", "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: JSON.stringify({ text: markdown, mode: "gfm", context: CONTEXT }),
  });
  if (!r.ok) throw new Error(`POST /markdown: HTTP ${r.status}`);
  const html = (await r.text()).trim();
  if ((html.match(/<div class="highlight /g) ?? []).length !== 1) throw new Error(`answer holds no single highlight block: ${html.slice(0, 200)}`);
  answers.push({ markdown, html });
  await new Promise((done) => setTimeout(done, PAUSE_MS));
}
writeFileSync(out, JSON.stringify(answers, null, 1) + "\n");
console.log(JSON.stringify({ blocks: answers.length, bytes: answers.reduce((n, a) => n + a.html.length, 0) }));
