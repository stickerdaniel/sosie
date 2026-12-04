#!/usr/bin/env node
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";

const API = "https://api.github.com";
const CANARY = "stickerdaniel/sosie-canary";
const REVIEW_COMMENT = 4767159577;
const PULL = 14;
const root = new URL("../..", import.meta.url).pathname;
const fixtures = join(root, "tests/fixtures/github");
const out = join(fixtures, "links");

const keys = readdirSync(join(root, "tests/golden/page/comment/light-800"))
  .filter((name) => name.endsWith(".json"))
  .map((name) => name.slice(0, -5))
  .sort();
const comments = keys.map((key) => {
  const f = JSON.parse(readFileSync(join(fixtures, "markdown", `${key}.json`), "utf8"));
  return { id: f.id, issue: f.page.number };
});
const issues = [...new Set(comments.map((c) => c.issue))].sort((a, b) => a - b);

async function get(url, accept) {
  const res = await fetch(url, {
    headers: { Accept: accept, "X-GitHub-Api-Version": "2022-11-28", "User-Agent": "sosie-canary" },
  });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

const html = "application/vnd.github.html+json";
const json = "application/vnd.github+json";
mkdirSync(out, { recursive: true });
for (const { id } of comments) {
  writeFileSync(join(out, `comment-${id}.json`), await get(`${API}/repos/${CANARY}/issues/comments/${id}`, html));
}
for (const n of issues) {
  writeFileSync(join(out, `issue-${n}.json`), await get(`${API}/repos/${CANARY}/issues/${n}`, html));
}
const single = await get(`${API}/repos/${CANARY}/pulls/comments/${REVIEW_COMMENT}`, json);
writeFileSync(join(out, `review-comment-${REVIEW_COMMENT}.json`), single);
const list = await get(`${API}/repos/${CANARY}/pulls/${PULL}/comments?per_page=100`, json);
const reviewComments = JSON.parse(list);
if (reviewComments.length >= 100) throw new Error(`pull ${PULL} has 100 or more review comments; read the next page`);
const listed = reviewComments.find((c) => c.id === REVIEW_COMMENT);
if (!isDeepStrictEqual(listed, JSON.parse(single))) {
  throw new Error(`review comment ${REVIEW_COMMENT} differs between the list and its own answer`);
}
writeFileSync(join(out, `pull-${PULL}-comments.json`), list);
const first = JSON.parse(readFileSync(join(out, `comment-${comments[0].id}.json`), "utf8"));
const avatar = await get(`${first.user.avatar_url}&size=48`, "*/*");
const sha = createHash("sha256").update(avatar).digest("hex");
const known = readdirSync(join(fixtures, "avatars")).map((name) => name.split(".")[0]);
if (!known.includes(sha)) throw new Error(`avatar ${sha} is not in tests/fixtures/github/avatars`);
console.log(
  `${comments.length} comments, ${issues.length} issues, ${reviewComments.length} review comments, avatar ${sha}`,
);
