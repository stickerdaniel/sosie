import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";
import { DESCRIPTIONS, FALLBACK, ISSUES, KEYWORD_ISSUE, KEYWORD_PULL, ON_PULL, PULL, SUPPORTED, TABLE_ISSUE, TABLES, TASK_ISSUE, TASK_ISSUE_B, TASK_PULL, TASK_PULL_B, TASKS_ISSUE, TASKS_ISSUE_B, TASKS_PULL, TASKS_PULL_B, IMAGE_ISSUE, IMAGES, LEGACY_ISSUE, LEGACY, STRIKE_ISSUE, STRIKE } from "./fixtures/markdown.mjs";
import { download, isMedia, key, redact, sources } from "../oracle/media.mjs";

const REPO = process.env.SOSIE_CANARY_REPO ?? "stickerdaniel/sosie-canary";
const API = "https://api.github.com";
const INDEX = "tests/fixtures/github/index.json";
const FIXTURES = "tests/fixtures/github/markdown";
const MEDIA = "tests/fixtures/github/media";
const MAGIC = [["png", [0x89, 0x50, 0x4e, 0x47]], ["jpg", [0xff, 0xd8, 0xff]], ["gif", [0x47, 0x49, 0x46, 0x38]], ["webp", [0x52, 0x49, 0x46, 0x46]]];
const MAX_WRITES = 30;
const PER_PAGE = 10;
const GAP_MS = 3000;
const token = process.env.SOSIE_CANARY_TOKEN;
const dry = process.argv.includes("--dry-run");
const refresh = process.argv.includes("--refresh");

if (!token && !dry) {
  console.error("seed.mjs: SOSIE_CANARY_TOKEN is not set");
  process.exit(2);
}

const index = existsSync(INDEX) ? JSON.parse(readFileSync(INDEX, "utf8")) : {};
index.markdown ??= {};
mkdirSync("tests/fixtures/github", { recursive: true });
const save = () => writeFileSync(INDEX, JSON.stringify(index, null, 2) + "\n");
let writes = 0;

class Stop extends Error {}

async function call(method, path, body, accept = "application/vnd.github.full+json") {
  const res = await fetch(`${API}${path}`, {
    method,
    headers: {
      accept,
      authorization: `Bearer ${token}`,
      "x-github-api-version": "2022-11-28",
      "user-agent": "sosie-seed",
      ...(body ? { "content-type": "application/json" } : {}),
    },
    body: body ? JSON.stringify(body) : undefined,
  });
  const text = await res.text();
  if (res.status === 403 || res.status === 429) throw new Stop(`${method} ${path}: HTTP ${res.status}: ${text.slice(0, 300)}`);
  if (!res.ok) throw new Error(`${method} ${path}: HTTP ${res.status}: ${text.slice(0, 300)}`);
  return accept === "text/html" ? text : text ? JSON.parse(text) : null;
}

async function write(key, method, path, body, pick) {
  if (index.markdown[key]) return index.markdown[key];
  if (writes >= MAX_WRITES) throw new Stop(`write budget of ${MAX_WRITES} reached before ${key}`);
  if (dry) {
    console.log(`would ${method} ${path} for ${key}`);
    return null;
  }
  if (writes > 0) await sleep(GAP_MS);
  writes += 1;
  const json = await call(method, path, body);
  index.markdown[key] = { ...pick(json), createdAt: json.created_at ?? null };
  save();
  console.log(`${key} ${index.markdown[key].url ?? ""}`);
  return index.markdown[key];
}

function pages() {
  const onIssues = SUPPORTED.filter((c) => !ON_PULL.includes(c.key)).map((c) => ({ ...c, suite: "parity" }));
  const fallback = FALLBACK.map((c) => ({ suite: "fallback", ...c }));
  const supportedIssues = ISSUES.slice(0, Math.ceil(onIssues.length / PER_PAGE));
  const fallbackIssues = ISSUES.slice(supportedIssues.length);
  const out = [];
  supportedIssues.forEach((issue, i) => out.push({ page: issue.key, comments: onIssues.slice(i * PER_PAGE, (i + 1) * PER_PAGE) }));
  fallbackIssues.forEach((issue, i) => out.push({ page: issue.key, comments: fallback.slice(i * PER_PAGE, (i + 1) * PER_PAGE) }));
  out.push({ page: TABLE_ISSUE.key, comments: TABLES.map((c) => ({ ...c, suite: "parity" })) });
  out.push({ page: PULL.key, comments: SUPPORTED.filter((c) => ON_PULL.includes(c.key)).map((c) => ({ ...c, suite: "parity" })) });
  out.push({ page: TASK_ISSUE.key, comments: TASKS_ISSUE.map((c) => ({ ...c, suite: "parity" })) });
  out.push({ page: TASK_PULL.key, comments: TASKS_PULL.map((c) => ({ ...c, suite: "parity" })) });
  out.push({ page: TASK_ISSUE_B.key, comments: TASKS_ISSUE_B.map((c) => ({ ...c, suite: "parity" })) });
  out.push({ page: TASK_PULL_B.key, comments: TASKS_PULL_B.map((c) => ({ ...c, suite: "parity" })) });
  out.push({ page: IMAGE_ISSUE.key, comments: IMAGES.map((c) => ({ ...c, suite: "parity" })) });
  out.push({ page: LEGACY_ISSUE.key, comments: LEGACY.map((c) => ({ ...c, suite: "parity" })) });
  out.push({ page: STRIKE_ISSUE.key, comments: STRIKE.map((c) => ({ ...c, suite: "parity" })) });
  const placed = out.flatMap((p) => p.comments).length;
  const total = SUPPORTED.length + FALLBACK.length + TABLES.length + TASKS_ISSUE.length + TASKS_PULL.length + TASKS_ISSUE_B.length + TASKS_PULL_B.length + IMAGES.length + LEGACY.length + STRIKE.length;
  if (placed !== total) throw new Error(`placed ${placed} of ${total} fixtures`);
  if (out.some((p) => p.comments.length > PER_PAGE)) throw new Error(`a page holds more than ${PER_PAGE} fixtures`);
  return out;
}

async function pageRule(page) {
  const html = await (await fetch(page.url, { headers: { "user-agent": "sosie-seed" } })).text();
  const want = Object.values(index.markdown).filter((c) => c.page === page.key).map((c) => String(c.id));
  const onPage = new Set([...html.matchAll(/issuecomment-(\d+)/g)].map((m) => m[1]));
  const missing = want.filter((id) => !onPage.has(id));
  const forms = (html.match(/js-review-hidden-comment-ids/g) ?? []).length;
  if (missing.length || forms) throw new Stop(`${page.key}: capture rule fails, ${missing.length} fixtures missing, ${forms} hidden-conversation forms`);
  console.log(`${page.key}: ${want.length} fixtures on the logged-out page`);
}

async function edit(c, comment) {
  const file = `${FIXTURES}/${c.key}.json`;
  if (!existsSync(file) || JSON.parse(readFileSync(file, "utf8")).body === c.body) return false;
  if (writes >= MAX_WRITES) throw new Stop(`write budget of ${MAX_WRITES} reached before the edit of ${c.key}`);
  if (dry) {
    console.log(`would PATCH comment ${comment.id} for ${c.key}`);
    return false;
  }
  if (writes > 0) await sleep(GAP_MS);
  writes += 1;
  await call("PATCH", `/repos/${REPO}/issues/comments/${comment.id}`, { body: c.body });
  console.log(`${c.key} edited`);
  return true;
}

async function pin(html) {
  const media = {};
  for (const url of sources(html).filter(isMedia)) {
    if (key(url) in media) continue;
    const bytes = await download(url);
    if (typeof bytes === "string") {
      media[key(url)] = bytes;
      continue;
    }
    const ext = MAGIC.find(([, m]) => m.every((b, i) => bytes[i] === b))?.[0] ?? "bin";
    const name = `${createHash("sha256").update(bytes).digest("hex")}.${ext}`;
    mkdirSync(MEDIA, { recursive: true });
    writeFileSync(`${MEDIA}/${name}`, bytes);
    media[key(url)] = name;
  }
  return media;
}

async function pinAll() {
  for (const name of readdirSync(FIXTURES).filter((n) => n.endsWith(".json"))) {
    const file = `${FIXTURES}/${name}`;
    const fixture = JSON.parse(readFileSync(file, "utf8"));
    if (fixture.media || !sources(fixture.bodyHtml).some(isMedia)) continue;
    fixture.media = await pin(fixture.bodyHtml);
    writeFileSync(file, JSON.stringify(fixture, null, 2) + "\n");
    console.log(`${fixture.key}: pinned ${Object.keys(fixture.media).length} images`);
  }
}

async function record(c, page, comment, again = false) {
  const file = `${FIXTURES}/${c.key}.json`;
  if (existsSync(file) && !again) return;
  const posted = await call("GET", `/repos/${REPO}/issues/comments/${comment.id}`);
  const rendered = await call("POST", "/markdown", { text: c.body, mode: "gfm", context: REPO }, "text/html");
  mkdirSync(FIXTURES, { recursive: true });
  const fixture = {
    key: c.key,
    suite: c.suite,
    element: c.element ?? null,
    page: { kind: page.kind, number: page.number, url: page.url },
    id: comment.id,
    url: comment.url,
    createdAt: posted.created_at,
    body: c.body,
    bodyHtml: redact(posted.body_html),
    markdownHtml: redact(rendered),
  };
  const media = await pin(posted.body_html);
  if (Object.keys(media).length) fixture.media = media;
  writeFileSync(file, JSON.stringify(fixture, null, 2) + "\n");
}

async function describe(d) {
  const file = `${FIXTURES}/${d.key}.json`;
  const page = { key: d.page, ...index.markdown[d.page] };
  if (dry || (existsSync(file) && !refresh)) return;
  const posted = await call("GET", `/repos/${REPO}/issues/${page.number}`);
  const rendered = await call("POST", "/markdown", { text: posted.body, mode: "gfm", context: REPO }, "text/html");
  const fixture = {
    key: d.key,
    suite: "parity",
    element: null,
    surface: "description",
    page: { kind: page.kind, number: page.number, url: page.url },
    id: posted.id,
    url: page.url,
    createdAt: posted.created_at,
    body: posted.body,
    bodyHtml: redact(posted.body_html),
    markdownHtml: redact(rendered),
  };
  writeFileSync(file, JSON.stringify(fixture, null, 2) + "\n");
}

async function pull(p) {
  if (index.markdown[p.key]) return;
  const main = dry ? null : await call("GET", `/repos/${REPO}/git/ref/heads/main`);
  await write(`${p.key}-branch`, "POST", `/repos/${REPO}/git/refs`, { ref: `refs/heads/${p.branch}`, sha: main?.object.sha }, (j) => ({ ref: j.ref, sha: j.object.sha }));
  await write(`${p.key}-file`, "PUT", `/repos/${REPO}/contents/${p.path}`, { message: p.message, content: Buffer.from(p.content).toString("base64"), branch: p.branch }, (j) => ({ sha: j.commit.sha }));
  await write(p.key, "POST", `/repos/${REPO}/pulls`, { title: p.title, head: p.branch, base: "main", body: p.body }, (j) => ({ kind: "pull", number: j.number, id: j.id, url: j.html_url, head: j.head.sha }));
}

async function main() {
  for (const issue of [...ISSUES, TABLE_ISSUE, TASK_ISSUE, TASK_ISSUE_B, IMAGE_ISSUE, LEGACY_ISSUE, STRIKE_ISSUE, KEYWORD_ISSUE]) {
    await write(issue.key, "POST", `/repos/${REPO}/issues`, { title: issue.title, body: issue.body }, (j) => ({ kind: "issue", number: j.number, id: j.id, url: j.html_url }));
  }
  await pull(PULL);
  await pull(TASK_PULL);
  await pull(TASK_PULL_B);
  await pull(KEYWORD_PULL);
  for (const d of DESCRIPTIONS) await describe(d);
  for (const { page: key, comments } of pages()) {
    const page = { key, ...index.markdown[key] };
    let posted = 0;
    for (const c of comments) {
      const before = writes;
      const comment = await write(c.key, "POST", `/repos/${REPO}/issues/${page.number}/comments`, { body: c.body }, (j) => ({ page: key, id: j.id, url: j.html_url }));
      if (!comment) continue;
      const edited = await edit(c, comment);
      posted += writes - before;
      await record(c, page, comment, edited || refresh);
    }
    if (!dry && (posted || process.argv.includes("--check"))) await pageRule(page);
  }
  if (!dry) await pinAll();
}

try {
  await main();
  console.log(`writes this run: ${writes}; fixtures in the index: ${Object.keys(index.markdown).filter((k) => /^[mftkil]\d\d-/.test(k)).length}`);
} catch (e) {
  save();
  console.error(`seed.mjs: ${e.message}`);
  console.error(`writes this run: ${writes}`);
  process.exit(e instanceof Stop ? 3 : 1);
}
