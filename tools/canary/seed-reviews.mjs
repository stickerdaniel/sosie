import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const SET = process.argv.includes("--set") ? process.argv[process.argv.indexOf("--set") + 1] : "";
const { FILES, PULL, REVIEWS, SINGLES, U16_PROBE } = await import(SET ? `./fixtures/reviews-${SET}.mjs` : "./fixtures/reviews.mjs");

const REPO = process.env.SOSIE_CANARY_REPO ?? "stickerdaniel/sosie-canary";
const API = "https://api.github.com";
const INDEX = "tests/fixtures/github/index.json";
const OUT = SET ? `tests/fixtures/github/review-${SET}` : "tests/fixtures/github/review";
const MAX_WRITES = 30;
const GAP_MS = 5000;
const MAX_THREADS_PER_REVIEW = 10;
const MAX_THREADS_PER_PAGE = 60;
const token = process.env.SOSIE_CANARY_TOKEN ?? process.env.GH_TOKEN;
const dry = process.argv.includes("--dry-run");

const index = existsSync(INDEX) ? JSON.parse(readFileSync(INDEX, "utf8")) : {};
index.review ??= {};
const save = () => writeFileSync(INDEX, JSON.stringify(index, null, 2) + "\n");
let writes = 0;
let lastWrite = 0;

class Stop extends Error {}

async function call(method, path, body, accept = "application/vnd.github.full+json") {
  const res = await fetch(`${API}${path}`, {
    method,
    headers: {
      accept,
      ...(token ? { authorization: `Bearer ${token}` } : {}),
      "x-github-api-version": "2022-11-28",
      "user-agent": "sosie-seed",
      ...(body ? { "content-type": "application/json" } : {}),
    },
    body: body ? JSON.stringify(body) : undefined,
  });
  const text = await res.text();
  if (res.status === 403 || res.status === 429) throw new Stop(`${method} ${path}: HTTP ${res.status}: ${text.slice(0, 300)}`);
  return { status: res.status, ok: res.ok, text, json: () => (text ? JSON.parse(text) : null) };
}

async function read(path, accept) {
  const r = await call("GET", path, undefined, accept);
  if (!r.ok) throw new Error(`GET ${path}: HTTP ${r.status}: ${r.text.slice(0, 300)}`);
  return accept === "application/vnd.github.raw" || accept === "text/html" ? r.text : r.json();
}

async function write(key, method, path, body, { tolerate = false } = {}) {
  if (index.review[key]) return index.review[key];
  if (writes >= MAX_WRITES) throw new Stop(`write budget of ${MAX_WRITES} reached before ${key}`);
  if (dry) {
    console.log(`would ${method} ${path} for ${key}: ${JSON.stringify(body)}`);
    return null;
  }
  const wait = lastWrite + GAP_MS - Date.now();
  if (wait > 0) await sleep(wait);
  lastWrite = Date.now();
  writes += 1;
  const r = await call(method, path, body);
  if (!r.ok && !tolerate) throw new Error(`${method} ${path} for ${key}: HTTP ${r.status}: ${r.text.slice(0, 500)}`);
  index.review[key] = { status: r.status, request: body, answer: r.json() };
  save();
  console.log(`${key}: HTTP ${r.status}`);
  return index.review[key];
}

const lines = (text) => text.split("\n").map((l) => l.replace(/\r$/, ""));

const remotePatch = {};

function diff(path) {
  if (remotePatch[path] !== undefined) return remotePatch[path];
  const dir = mkdtempSync(join(tmpdir(), "sosie-diff-"));
  writeFileSync(join(dir, "a"), FILES[path].base);
  writeFileSync(join(dir, "b"), FILES[path].head);
  let out = "";
  try {
    execFileSync("git", ["diff", "--no-index", "--no-color", "-U3", "a", "b"], { cwd: dir, encoding: "utf8" });
  } catch (e) {
    out = e.stdout;
  }
  return out.slice(out.indexOf("@@"));
}

function rows(patch) {
  const out = [];
  let left = 0;
  let right = 0;
  let hunk = -1;
  for (const raw of patch.split("\n")) {
    const line = raw.replace(/\r$/, "");
    const h = line.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
    if (h) {
      left = +h[1];
      right = +h[2];
      hunk += 1;
      out.push({ kind: "hunk", hunk, text: line });
    } else if (line.startsWith("-")) out.push({ kind: "del", hunk, left: left++, text: line.slice(1) });
    else if (line.startsWith("+")) out.push({ kind: "add", hunk, right: right++, text: line.slice(1) });
    else if (line.startsWith(" ")) out.push({ kind: "ctx", hunk, left: left++, right: right++, text: line.slice(1) });
  }
  return out;
}

function lineOf(path, [side, text, within]) {
  const all = lines(side === "LEFT" ? FILES[path].base : FILES[path].head);
  let from = 0;
  if (within) {
    from = all.findIndex((l) => new RegExp(`^(pub )?(fn|def|export function) ${within}\\b|^def ${within}\\(`).test(l.trim()));
    if (from < 0) throw new Error(`${path}: no function ${within}`);
  }
  const hits = all.map((l, i) => (i >= from && l === text ? i + 1 : 0)).filter(Boolean);
  if (!hits.length) throw new Error(`${path}: no ${side} line ${JSON.stringify(text)}`);
  if (!within && hits.length > 1) throw new Error(`${path}: ${hits.length} ${side} lines ${JSON.stringify(text)}`);
  return hits[0];
}

function rowIndex(all, side, line) {
  return all.findIndex((r) => (side === "LEFT" ? r.left === line && r.kind !== "add" : r.right === line && r.kind !== "del"));
}

function place(c, { expectValid = true } = {}) {
  if (c.subject_type === "file") return { path: c.path, subject_type: "file", body: c.body };
  const line = lineOf(c.path, c.at);
  const out = { path: c.path, line, side: c.at[0], body: c.body };
  if (c.from) Object.assign(out, { start_line: lineOf(c.path, c.from), start_side: c.from[0] });
  const all = rows(diff(c.path));
  const end = rowIndex(all, out.side, line);
  const start = c.from ? rowIndex(all, out.start_side, out.start_line) : end;
  const valid = end >= 0 && start >= 0 && all[start].hunk === all[end].hunk && start <= end;
  if (expectValid && !valid) throw new Error(`${c.key}: the range lies outside one hunk of the local diff`);
  return out;
}

async function pageCheck(number, want) {
  for (const started = Date.now(); ; ) {
    const res = await fetch(`https://github.com/${REPO}/pull/${number}`, { headers: { "user-agent": "Mozilla/5.0 sosie-seed" } });
    const html = await res.text();
    const onPage = new Set([...html.matchAll(/discussion_r(\d+)/g)].map((m) => m[1]));
    const missing = want.filter((id) => !onPage.has(String(id)));
    const forms = (html.match(/js-review-hidden-comment-ids/g) ?? []).length;
    if (forms) throw new Stop(`pull ${number}: ${forms} hidden-conversation forms`);
    if (!missing.length) return console.log(`pull ${number}: ${want.length} threads on the logged-out page`);
    if (Date.now() - started > 120000) throw new Stop(`pull ${number}: ${missing.length} threads missing after 120 s: ${missing.join(", ")}`);
    await sleep(10000);
  }
}

async function threadIds(number) {
  const ids = [];
  for (let page = 1; ; page++) {
    const batch = await read(`/repos/${REPO}/pulls/${number}/comments?per_page=100&page=${page}`);
    ids.push(...batch.filter((c) => !c.in_reply_to_id).map((c) => c.id));
    if (batch.length < 100) return ids;
  }
}

async function commitFiles(key, branch, parent, baseTree, side, message) {
  const tree = await write(`${key}-tree`, "POST", `/repos/${REPO}/git/trees`, {
    base_tree: baseTree,
    tree: Object.entries(FILES).map(([path, f]) => ({ path, mode: "100644", type: "blob", content: f[side] })),
  });
  const commit = await write(`${key}-commit`, "POST", `/repos/${REPO}/git/commits`, { message, tree: tree?.answer.sha, parents: [parent] });
  await write(`${key}-ref`, "POST", `/repos/${REPO}/git/refs`, { ref: `refs/heads/${branch}`, sha: commit?.answer.sha });
  return { commit: commit?.answer.sha, tree: tree?.answer.sha };
}

async function main() {
  const counts = REVIEWS.map((r) => r.comments.length);
  if (counts.some((n) => n > MAX_THREADS_PER_REVIEW)) throw new Error(`a review holds more than ${MAX_THREADS_PER_REVIEW} threads`);
  const total = counts.reduce((a, b) => a + b, 0) + SINGLES.length;
  if (total > MAX_THREADS_PER_PAGE) throw new Error(`the page would hold ${total} threads`);
  for (const r of REVIEWS) for (const c of r.comments) place(c);
  for (const c of SINGLES) place(c, { expectValid: !c.class.startsWith("u15") });

  const main = await read(`/repos/${REPO}/git/ref/heads/main`);
  const mainCommit = await read(`/repos/${REPO}/git/commits/${main.object.sha}`);
  const base = await commitFiles(PULL.baseKey ?? "rv-base", PULL.base, main.object.sha, mainCommit.tree.sha, "base", PULL.baseMessage);
  const head = await commitFiles(PULL.headKey ?? "rv-head", PULL.head, base.commit, base.tree, "head", PULL.headMessage);
  const pr = await write(PULL.key, "POST", `/repos/${REPO}/pulls`, { title: PULL.title, head: PULL.head, base: PULL.base, body: PULL.body });
  if (!pr) return;
  const number = pr.answer.number;
  const headSha = pr.answer.head.sha;

  const files = await read(`/repos/${REPO}/pulls/${number}/files?per_page=100`);
  for (const path of Object.keys(FILES)) {
    const remote = files.find((x) => x.filename === path)?.patch;
    if (remote === undefined) throw new Error(`${path}: not in the pull request's files`);
    remotePatch[path] = remote;
  }
  for (const r of REVIEWS) for (const c of r.comments) place(c);
  for (const c of SINGLES) place(c, { expectValid: !c.class.startsWith("u15") });

  for (const c of SINGLES.filter((c) => c.class.startsWith("u15"))) {
    await write(c.key, "POST", `/repos/${REPO}/pulls/${number}/comments`, { commit_id: headSha, ...place(c, { expectValid: false }) }, { tolerate: true });
  }
  for (const r of REVIEWS) {
    await write(r.key, "POST", `/repos/${REPO}/pulls/${number}/reviews`, { commit_id: headSha, event: "COMMENT", body: r.body, comments: r.comments.map((c) => place(c)) });
    await pageCheck(number, await threadIds(number));
  }
  for (const c of SINGLES.filter((c) => !c.class.startsWith("u15"))) {
    await write(c.key, "POST", `/repos/${REPO}/pulls/${number}/comments`, { commit_id: headSha, ...place(c) });
  }
  await pageCheck(number, await threadIds(number));
  if (!U16_PROBE) return;
  const pull2 = await read(`/repos/${REPO}/pulls/${U16_PROBE.pull}`);
  await write(U16_PROBE.key, "POST", `/repos/${REPO}/pulls/${U16_PROBE.pull}/reviews`, { commit_id: pull2.head.sha, event: "COMMENT", body: U16_PROBE.body, comments: [U16_PROBE.comment] }, { tolerate: true });
}

async function record() {
  const pr = index.review[PULL.key].answer;
  const number = pr.number;
  const pull = await read(`/repos/${REPO}/pulls/${number}`);
  const compare = await read(`/repos/${REPO}/compare/${pull.base.sha}...${pull.head.sha}`);
  const files = await read(`/repos/${REPO}/pulls/${number}/files?per_page=100`);
  const reviews = await read(`/repos/${REPO}/pulls/${number}/reviews?per_page=100`);
  const comments = [];
  for (let page = 1; ; page++) {
    const batch = await read(`/repos/${REPO}/pulls/${number}/comments?per_page=100&page=${page}`);
    comments.push(...batch);
    if (batch.length < 100) break;
  }
  mkdirSync(`${OUT}/api`, { recursive: true });
  const contents = {};
  for (const path of Object.keys(FILES)) {
    for (const [side, sha] of [["base", compare.merge_base_commit.sha], ["head", pull.head.sha]]) {
      contents[`${side}:${path}`] = await read(`/repos/${REPO}/contents/${path}?ref=${sha}`, "application/vnd.github.raw");
      if (contents[`${side}:${path}`] !== FILES[path][side]) throw new Error(`${side}:${path} differs from the fixture source`);
    }
  }
  writeFileSync(
    `${OUT}/pull.json`,
    JSON.stringify(
      {
        repo: REPO,
        number,
        url: pull.html_url,
        author: pull.user.login,
        base: pull.base.sha,
        head: pull.head.sha,
        mergeBase: compare.merge_base_commit.sha,
        files: files.map((x) => ({ filename: x.filename, status: x.status, previous_filename: x.previous_filename ?? null, patch: x.patch })),
        reviews: reviews.map((r) => ({ id: r.id, state: r.state, body: r.body, body_html: r.body_html, submitted_at: r.submitted_at, user: r.user.login, author_association: r.author_association })),
      },
      null,
      2,
    ) + "\n",
  );
  if (SET) await recordAnswers(number, compare.merge_base_commit.sha, pull.head.sha, reviews);
  const byBody = new Map();
  for (const r of REVIEWS) for (const c of r.comments) byBody.set(c.key, { ...c, review: r.key });
  for (const c of SINGLES) byBody.set(c.key, { ...c, review: c.key });
  for (const [key, c] of byBody) {
    const posted = index.review[c.review];
    if (!posted || !posted.answer || posted.status >= 300) {
      writeFileSync(`${OUT}/${key}.json`, JSON.stringify({ key, class: c.class, suite: "negative", request: posted?.request ?? null, status: posted?.status ?? null, answer: posted?.answer ?? null }, null, 2) + "\n");
      continue;
    }
    const reviewId = c.review.startsWith("rv-") ? posted.answer.id : posted.answer.pull_request_review_id;
    const spec = c.review.startsWith("rv-") ? posted.request.comments[REVIEWS.find((r) => r.key === c.review).comments.findIndex((x) => x.key === key)] : posted.request;
    const comment = comments.find((x) => x.pull_request_review_id === reviewId && x.body === spec.body && x.path === spec.path);
    if (!comment) throw new Error(`${key}: no posted comment in review ${reviewId}`);
    const rendered = await call("POST", "/markdown", { text: comment.body, mode: "gfm", context: REPO }, "text/html");
    writeFileSync(
      `${OUT}/${key}.json`,
      JSON.stringify(
        {
          key,
          class: c.class,
          review: { key: c.review, id: reviewId },
          spec,
          comment: {
            id: comment.id,
            url: comment.html_url,
            path: comment.path,
            line: comment.line,
            side: comment.side,
            start_line: comment.start_line,
            start_side: comment.start_side,
            subject_type: comment.subject_type,
            diff_hunk: comment.diff_hunk,
            commit_id: comment.commit_id,
            created_at: comment.created_at,
            author_association: comment.author_association,
            user: comment.user.login,
            body: comment.body,
            body_html: comment.body_html,
          },
          markdownHtml: rendered.text,
        },
        null,
        2,
      ) + "\n",
    );
  }
  console.log(`recorded ${byBody.size} fixtures of pull ${number}`);
}

async function recordAnswers(number, base, head, reviews) {
  const JSON_TYPE = "application/vnd.github+json";
  const save = async (name, path) => writeFileSync(`${OUT}/api/${name}`, JSON.stringify(await read(path, JSON_TYPE), null, 2) + "\n");
  await save(`pull-${number}.json`, `/repos/${REPO}/pulls/${number}`);
  await save(`pull-${number}-files.json`, `/repos/${REPO}/pulls/${number}/files?per_page=100&page=1`);
  await save(`pull-${number}-comments.json`, `/repos/${REPO}/pulls/${number}/comments?per_page=100&page=1`);
  await save("compare.json", `/repos/${REPO}/compare/${base}...${head}`);
  for (const r of reviews) await save(`review-${r.id}.json`, `/repos/${REPO}/pulls/${number}/reviews/${r.id}`);
  for (const path of Object.keys(FILES)) {
    for (const [side, sha] of [["base", base], ["head", head]]) await save(`content-${side}-${path.replaceAll("/", "_")}.json`, `/repos/${REPO}/contents/${path}?ref=${sha}`);
  }
}

try {
  if (!process.argv.includes("--record-only")) await main();
  if (!dry) await record();
  console.log(`writes this run: ${writes}`);
} catch (e) {
  save();
  console.error(`seed-reviews.mjs: ${e.message}`);
  console.error(`writes this run: ${writes}`);
  process.exit(e instanceof Stop ? 3 : 1);
}
