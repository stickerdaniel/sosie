#!/usr/bin/env node
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { redact } from "../oracle/media.mjs";

const REPO = "stickerdaniel/sosie-canary";
const SHA = "ff0893bfbb93af37532fcbc63a73988141a1c457";
const API = "https://api.github.com";
const FOLDER = "files/draft/";
const MATH = [
  "$5/US$6", "cost$x$", "$x$y", "($x$)", "$x$-y", "a-$x$", "$x $", "$ x$", "$x$$y$", "**$x$**", "$20 a **b** US$30", "<p>$x$</p>",
  "| $x$ |\n| --- |\n| $y$ |", "[$x$](https://example.com)", "\\$x$", "$x$1", "$x$.", '"$x$"', "$a\nb$", "x=$y$", "a $$x$$ b", "$x$，",
  "，$x$", "# $x$", "- $x$", "`$x$`", "<b>$x$</b>", "<code>$x$</code>", "$9 per seat. Plans start at $10", "$0.5-$0.9", "$a_b$ and $c_d$",
  "$$x$$", "$$\nx\n$$", "a\n$$x$$\nb", "$x$:", "$x$/2", "_$x$_", "$\\text{a}$", "$`x`$", "~$5 or ~$6~", "$x$s", "<!-- $x$ -->",
  "$HOME and $PATH", "$HOME/$PATH", "$HOME$", "$1$", "$x$ $5",
];
const out = join(new URL("../..", import.meta.url).pathname, "tests/fixtures/github/files/drafts.json");

async function ask(url, accept, body) {
  const headers = { Accept: accept, "User-Agent": "sosie-canary", Authorization: `Bearer ${process.env.GH_TOKEN}` };
  const res = await fetch(url, { headers, ...(body ? { method: "POST", body: JSON.stringify(body) } : {}) });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return redact(await res.text());
}

const markdown = (text, mode) => ask(`${API}/markdown`, "application/vnd.github+json", { text, mode, context: REPO });
const contents = (path, accept) => ask(`${API}/repos/${REPO}/contents/${path}?ref=${SHA}`, accept);

const { tree } = JSON.parse(await ask(`${API}/repos/${REPO}/git/trees/${SHA}?recursive=1`, "application/vnd.github+json"));
const files = {};
for (const { path, type } of tree) {
  if (type !== "blob" || !path.startsWith(FOLDER)) continue;
  const source = await contents(path, "application/vnd.github.raw+json");
  files[path.slice(FOLDER.length)] = {
    source,
    markdown: await markdown(source, "markdown"),
    answer: await contents(path, "application/vnd.github.html+json"),
  };
}

const parts = (await markdown(MATH.map((text, i) => `CASE${i}END\n\n${text}`).join("\n\n"), "gfm")).split(/<p[^>]*>CASE\d+END<\/p>/).slice(1);
const math = MATH.map((source, i) => ({ source, math: parts[i].includes("<math-renderer") }));
writeFileSync(out, `${JSON.stringify({ repo: REPO, sha: SHA, folder: FOLDER, files, math }, null, 1)}\n`);
console.log(Object.keys(files).length, "files", math.length, "expressions");
