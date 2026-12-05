#!/usr/bin/env node
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { recorded } from "../oracle/media.mjs";

const API = "https://api.github.com";
const CANARY = "stickerdaniel/sosie-canary";
const REVIEW_COMMENT = 4767159577;
const PULL = 14;
const REVIEWS = [6147756268, 6147757898, 6147764557, 6147768842, 6151527002, 6184509965];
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
    headers: {
      Accept: accept,
      "X-GitHub-Api-Version": "2022-11-28",
      "User-Agent": "sosie-canary",
      ...(process.env.GH_TOKEN ? { Authorization: `Bearer ${process.env.GH_TOKEN}` } : {}),
    },
  });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return recorded(Buffer.from(await res.arrayBuffer()), res.headers.get("content-type"));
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
const list = await get(`${API}/repos/${CANARY}/pulls/${PULL}/comments?per_page=100&page=1`, json);
const reviewComments = JSON.parse(list);
if (reviewComments.length >= 100) throw new Error(`pull ${PULL} has 100 or more review comments; read the next page`);
const listed = reviewComments.find((c) => c.id === REVIEW_COMMENT);
if (!isDeepStrictEqual(listed, JSON.parse(single))) {
  throw new Error(`review comment ${REVIEW_COMMENT} differs between the list and its own answer`);
}
writeFileSync(join(out, `pull-${PULL}-comments.json`), list);
for (const id of REVIEWS) {
  const review = await get(`${API}/repos/${CANARY}/pulls/${PULL}/reviews/${id}`, json);
  if (!reviewComments.some((c) => c.pull_request_review_id === id)) throw new Error(`review ${id} has no comment in the list`);
  writeFileSync(join(out, `review-${id}.json`), review);
}
const known = readdirSync(join(fixtures, "avatars")).map((name) => name.split(".")[0]);
async function knownAvatar(url) {
  const sha = createHash("sha256").update(await get(`${url}&size=48`, "*/*")).digest("hex");
  if (!known.includes(sha)) throw new Error(`avatar ${sha} of ${url} is not in tests/fixtures/github/avatars`);
  return sha;
}
const first = JSON.parse(readFileSync(join(out, `comment-${comments[0].id}.json`), "utf8"));
const sha = await knownAvatar(first.user.avatar_url);
const reviewer = JSON.parse(readFileSync(join(out, `review-${REVIEWS[0]}.json`), "utf8"));
await knownAvatar(reviewer.user.avatar_url);
console.log(
  `${comments.length} comments, ${issues.length} issues, ${reviewComments.length} review comments, ${REVIEWS.length} reviews, avatar ${sha}`,
);
