import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { extract, missingHeaders, ROUTES, validate } from "./site-artifact.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const ci = readFileSync(join(root, ".github/workflows/ci.yml"), "utf8");
const deploy = readFileSync(join(root, ".github/workflows/site-deploy.yml"), "utf8");
const preview = readFileSync(join(root, ".github/workflows/site-preview.yml"), "utf8");
const CANONICAL_ID = 429286294;

function blocks(lines, from, indent) {
  let end = from;
  while (end < lines.length && (lines[end].trim() === "" || lines[end].search(/\S/) > indent)) end++;
  return end;
}

function map(lines, from, to) {
  const indent = lines[from].search(/\S/);
  const result = {};
  for (let i = from; i < to; i++) {
    const match = /^\s*([\w-]+):\s?(.*)$/.exec(lines[i]);
    if (match && lines[i].search(/\S/) === indent) result[match[1]] = match[2];
  }
  return result;
}

function steps(text) {
  const lines = text.split("\n");
  const found = [];
  for (let i = 0; i < lines.length; i++) {
    const header = /^(\s*)steps:\s*$/.exec(lines[i]);
    if (!header) continue;
    const end = blocks(lines, i + 1, header[1].length);
    for (let s = i + 1; s < end; s++) {
      const item = /^(\s*)- /.exec(lines[s]);
      if (!item) continue;
      const stop = blocks(lines, s + 1, item[1].length);
      const body = [lines[s].replace("- ", "  "), ...lines.slice(s + 1, stop)];
      const keyIndent = item[1].length + 2;
      const step = { first: s, last: stop - 1, env: {}, run: "" };
      for (let k = 0; k < body.length; k++) {
        const key = /^\s*([\w-]+):\s?(.*)$/.exec(body[k]);
        if (!key || body[k].search(/\S/) !== keyIndent) continue;
        const nested = blocks(body, k + 1, keyIndent);
        if (key[1] === "env") step.env = map(body, k + 1, nested);
        else if (key[1] === "run" && key[2] !== "|") step.run = key[2];
        else if (key[1] === "run") {
          const block = body.slice(k + 1, nested);
          const cut = block.find((line) => line.trim()).search(/\S/);
          step.run = block.map((line) => line.slice(cut)).join("\n");
        } else step[key[1]] = key[2];
      }
      found.push(step);
      s = stop - 1;
    }
  }
  return found;
}

function job(text) {
  const lines = text.split("\n");
  const start = lines.findIndex((line) => /^ {4}if: >-$/.test(line));
  const end = blocks(lines, start + 1, 4);
  const envStart = lines.findIndex((line) => /^ {4}env:$/.test(line));
  return {
    if: lines.slice(start + 1, end).join(" ").trim(),
    env: map(lines, envStart + 1, blocks(lines, envStart + 1, 4)),
  };
}

const lookup = (context, path) => path.split(".").reduce((value, key) => value?.[key], context);

function resolve(value, context) {
  return value.replace(/\$\{\{\s*([\w.]+)\s*\}\}/g, (_, path) => String(lookup(context, path)));
}

function evaluate(condition, context) {
  return condition.split("&&").every((clause) => {
    const [left, right] = clause.split("==").map((side) => side.trim());
    const value = (side) => (/^'.*'$/.test(side) ? side.slice(1, -1) : lookup(context, side));
    return value(left) === value(right);
  });
}

function context(fields = {}) {
  return {
    github: {
      repository: "stickerdaniel/sosie",
      token: "ghs_test",
      event: {
        workflow_run: {
          conclusion: "success",
          event: "push",
          head_branch: "main",
          path: ".github/workflows/ci.yml",
          head_repository: { full_name: "stickerdaniel/sosie" },
          head_sha: "a".repeat(40),
          id: 42,
          run_attempt: 3,
          workflow_id: CANONICAL_ID,
          ...fields,
        },
      },
    },
  };
}

function runStep(step, env, gh, bins = {}, setup = () => {}) {
  const dir = mkdtempSync(join(tmpdir(), "site-deploy-"));
  try {
    setup(dir);
    const bin = join(dir, "bin");
    mkdirSync(bin);
    const calls = join(dir, "calls");
    writeFileSync(calls, "");
    writeFileSync(join(bin, "gh"), `#!/bin/sh\necho "$*" >> "${calls}"\n${gh}\n`);
    chmodSync(join(bin, "gh"), 0o755);
    for (const [name, body] of Object.entries(bins)) {
      writeFileSync(join(bin, name), `#!/bin/sh\necho "${name} $*" >> "${calls}"\n${body}\n`);
      chmodSync(join(bin, name), 0o755);
    }
    writeFileSync(join(dir, "output"), "");
    const script = join(dir, "step.sh");
    writeFileSync(script, step.run);
    const result = spawnSync("bash", ["--noprofile", "--norc", "-eo", "pipefail", script], {
      encoding: "utf8",
      env: { PATH: `${bin}:${process.env.PATH}`, RUNNER_TEMP: dir, GITHUB_OUTPUT: join(dir, "output"), ...env },
    });
    return {
      status: result.status,
      stdout: result.stdout,
      calls: readFileSync(calls, "utf8").split("\n").filter(Boolean),
      output: readFileSync(join(dir, "output"), "utf8"),
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const GH_ANSWERS = `case "$*" in
  *actions/workflows/ci.yml*) echo ${CANONICAL_ID} ;;
  *artifacts*) echo '{"artifacts":[]}' ;;
  *) exit 9 ;;
esac`;

function runJob(fields, workflow = deploy, answers = GH_ANSWERS) {
  const ctx = context(fields);
  const jobEnv = Object.fromEntries(Object.entries(job(workflow).env).map(([k, v]) => [k, resolve(v, ctx)]));
  const calls = [];
  const outputs = {};
  for (const id of ["identity", "artifact"]) {
    const step = steps(workflow).find((candidate) => candidate.id === id);
    const env = Object.fromEntries(Object.entries(step.env).map(([k, v]) => [k, resolve(v, ctx)]));
    const result = runStep(step, { ...jobEnv, ...env }, answers);
    calls.push(...result.calls);
    outputs[id] = { status: result.status, output: result.output };
    if (result.status !== 0) break;
  }
  return { calls, outputs };
}

test("the job runs only for a successful push run of this repository's ci.yml on main", () => {
  const { if: condition } = job(deploy);
  assert.equal(evaluate(condition, context()), true);
  for (const fields of [
    { conclusion: "failure" },
    { event: "pull_request" },
    { head_branch: "$(touch${IFS}/tmp/pwned)" },
    { path: ".github/workflows/other.yml" },
    { head_repository: { full_name: "fork/sosie" } },
  ]) {
    assert.equal(evaluate(condition, context(fields)), false, JSON.stringify(fields));
  }
});

test("a run of another workflow fails the identity step before any artifact call", () => {
  const { calls, outputs } = runJob({ workflow_id: 1 });
  assert.notEqual(outputs.identity.status, 0);
  assert.equal(outputs.artifact, undefined);
  assert.deepEqual(calls, ["api repos/stickerdaniel/sosie/actions/workflows/ci.yml --jq .id"]);
});

test("a head SHA that is not 40 hex digits fails the identity step", () => {
  const { calls, outputs } = runJob({ head_sha: "main" });
  assert.notEqual(outputs.identity.status, 0);
  assert.ok(calls.every((call) => !call.includes("artifacts")));
});

test("the canonical ci.yml run passes the identity step and lists its artifacts", () => {
  const { calls, outputs } = runJob({});
  assert.equal(outputs.identity.status, 0);
  assert.equal(outputs.artifact.status, 0);
  assert.equal(outputs.artifact.output, "found=false\n");
  assert.deepEqual(calls.at(-1), "api repos/stickerdaniel/sosie/actions/runs/42/artifacts?name=site-build");
});

test("only steps 6a and 7 see Cloudflare values, and neither calls gh", () => {
  const all = steps(deploy);
  const cloudflare = all.filter((step) => step.id === "deployed" || step.id === "deploy");
  assert.equal(cloudflare.length, 2);
  deploy.split("\n").forEach((line, i) => {
    if (!/CLOUDFLARE_|secrets\./.test(line)) return;
    assert.ok(
      cloudflare.some((step) => i >= step.first && i <= step.last),
      `line ${i + 1} outside steps 6a and 7: ${line.trim()}`,
    );
  });
  for (const step of all) {
    const mapsCloudflare = Object.keys(step.env).some((name) => name.startsWith("CLOUDFLARE_"));
    if (/\bgh /.test(step.run)) assert.equal(mapsCloudflare, false, `step ${step.id ?? step.name} calls gh with Cloudflare values`);
  }
  for (const step of cloudflare) assert.equal(step.env.GH_TOKEN, undefined);
});

test("the preview job runs only for a successful pull request run of this repository's ci.yml", () => {
  const { if: condition } = job(preview);
  const pr = { event: "pull_request", head_branch: "feature" };
  assert.equal(evaluate(condition, context(pr)), true);
  for (const fields of [
    { event: "push" },
    { conclusion: "failure" },
    { path: ".github/workflows/other.yml" },
    { head_repository: { full_name: "fork/sosie" } },
  ]) {
    assert.equal(evaluate(condition, context({ ...pr, ...fields })), false, JSON.stringify(fields));
  }
});

test("a run of another workflow fails the preview identity step before any artifact call", () => {
  const { calls, outputs } = runJob({ event: "pull_request", workflow_id: 1 }, preview);
  assert.notEqual(outputs.identity.status, 0);
  assert.equal(outputs.artifact, undefined);
});

test("only the preview deploy step sees Cloudflare values, and it calls no gh", () => {
  const all = steps(preview);
  const step = all.find((candidate) => candidate.id === "deploy");
  preview.split("\n").forEach((line, i) => {
    if (/CLOUDFLARE_|secrets\./.test(line)) assert.ok(i >= step.first && i <= step.last, `line ${i + 1} outside the deploy step: ${line.trim()}`);
  });
  assert.doesNotMatch(step.run, /\bgh /);
  assert.equal(step.env.GH_TOKEN, undefined);
});

function previewDeploy(branch, version = "7") {
  const step = steps(preview).find((candidate) => candidate.id === "deploy");
  const project = JSON.stringify({ success: true, result: { name: "sosie", production_branch: "main" } });
  const deployed = JSON.stringify({
    type: "pages-deploy-detailed",
    environment: "preview",
    deployment_trigger: { metadata: { commit_hash: "a".repeat(40) } },
    url: "https://0123abcd.sosie-2zn.pages.dev",
    alias: "https://feature-x.sosie-2zn.pages.dev",
  });
  return runStep(step, { HEAD_BRANCH: branch, HEAD_SHA: "a".repeat(40), CLOUDFLARE_API_TOKEN: "t", CLOUDFLARE_ACCOUNT_ID: "acct" }, "exit 9", {
    curl: `while [ $# -gt 0 ]; do [ "$1" = -o ] && printf '%s' '${project}' > "$2"; shift; done`,
    npx: `echo '${deployed}' > "$WRANGLER_OUTPUT_FILE_PATH"`,
  }, (dir) => {
    mkdirSync(join(dir, "site/build/_app"), { recursive: true });
    writeFileSync(join(dir, "site/build/_app/version.json"), JSON.stringify({ version }));
  });
}

function previewHeaders(headers) {
  const step = steps(preview).find((candidate) => candidate.id === "headers");
  const dir = mkdtempSync(join(tmpdir(), "site-preview-"));
  try {
    mkdirSync(join(dir, "site/build"), { recursive: true });
    writeFileSync(join(dir, "site/build/_headers"), headers);
    const result = spawnSync("bash", ["-eo", "pipefail", "-c", step.run], { env: { ...process.env, RUNNER_TEMP: dir } });
    return { status: result.status, headers: readFileSync(join(dir, "site/build/_headers"), "utf8") };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("the preview _headers detach the noindex header that Pages adds", () => {
  assert.deepEqual(previewHeaders("/*\n  X-Content-Type-Options: nosniff\n"), {
    status: 0,
    headers: "/*\n  X-Content-Type-Options: nosniff\n\n/*\n  ! X-Robots-Tag\n",
  });
});

test("a build whose _headers sets X-Robots-Tag gets no preview", () => {
  assert.notEqual(previewHeaders("/*\n  x-robots-tag: noindex\n").status, 0);
});

test("a run without a site-build artifact counts as skipped only when its site job was skipped", () => {
  const answers = (site) => `case "$*" in
  *actions/workflows/ci.yml*) echo ${CANONICAL_ID} ;;
  *artifacts*) echo '{"artifacts":[]}' ;;
  *runs/42/attempts/3/jobs*) echo ${site} ;;
  *) exit 9 ;;
esac`;
  const fields = { event: "pull_request", head_branch: "feature" };
  assert.equal(runJob(fields, preview, answers("skipped")).outputs.artifact.output, "found=false\n");
  assert.notEqual(runJob(fields, preview, answers("success")).outputs.artifact.status, 0);
});

test("the preview deploy publishes the deployment URL and its build version", () => {
  const { status, calls, output } = previewDeploy("feature/x");
  assert.equal(status, 0);
  assert.ok(calls.some((call) => call.startsWith("npx ") && call.includes("--branch=feature/x")), calls.join("\n"));
  assert.equal(output, "url=https://0123abcd.sosie-2zn.pages.dev\nversion=7\n");
});

function productionDeploy() {
  const step = steps(deploy).find((candidate) => candidate.id === "deploy");
  const deployed = JSON.stringify({
    type: "pages-deploy-detailed",
    environment: "production",
    deployment_trigger: { metadata: { commit_hash: "a".repeat(40) } },
    url: "https://0123abcd.sosie-2zn.pages.dev",
  });
  return runStep(step, { HEAD_SHA: "a".repeat(40), CLOUDFLARE_API_TOKEN: "fake-token-for-test", CLOUDFLARE_ACCOUNT_ID: "acct" }, "exit 9", {
    npx: `echo '${deployed}' > "$WRANGLER_OUTPUT_FILE_PATH"`,
  });
}

test("the preview and production deploys upload _worker.js as built, without Wrangler bundling it", () => {
  for (const result of [previewDeploy("feature/x"), productionDeploy()]) {
    assert.equal(result.status, 0);
    const wrangler = result.calls.filter((call) => call.startsWith("npx "));
    assert.equal(wrangler.length, 1, result.calls.join("\n"));
    assert.match(wrangler[0], /^npx --yes wrangler@4\.171\.0 pages deploy \S+ .*(^|\s)--no-bundle(\s|$)/);
    assert.doesNotMatch(wrangler[0], /(^|\s)--bundle(\s|=|$)/);
  }
});

test("the preview deploy refuses a version that is not a decimal timestamp before Wrangler runs", () => {
  const { status, calls } = previewDeploy("feature/x", "7\nurl=https://evil.example");
  assert.notEqual(status, 0);
  assert.ok(calls.every((call) => !call.startsWith("npx ")), calls.join("\n"));
});

test("the preview deploy refuses the production branch before Wrangler runs", () => {
  const { status, calls } = previewDeploy("main");
  assert.notEqual(status, 0);
  assert.ok(calls.every((call) => !call.startsWith("npx ")), calls.join("\n"));
});

const BUILD = {
  "_headers": readFileSync(join(root, "site/static/_headers")),
  "index.html": "<!doctype html><title>sosie</title>\n",
  "llms.txt": "sosie\n",
  "favicon.svg": "<svg xmlns='http://www.w3.org/2000/svg'/>\n",
  "_app/immutable/entry/start.Bx1-z_9.js": "export {};\n",
  "wasm/sosie_web_bg.3f9a.wasm": Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]),
};

const stageRun = steps(ci).find((step) => step.name === "Stage the site artifact").run;

function artifact({ files = BUILD, after = () => {}, stream = true, directories = true } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "site-artifact-"));
  try {
    for (const [path, bytes] of Object.entries(files)) {
      mkdirSync(join(dir, "site/build", dirname(path)), { recursive: true });
      writeFileSync(join(dir, "site/build", path), bytes);
    }
    execFileSync("bash", ["-eo", "pipefail", "-c", stageRun], { cwd: dir });
    after(join(dir, "site-build"));
    const out = join(dir, "a.zip");
    const zip = execFileSync("zip", [directories ? "-qry" : "-qryD", stream ? "-" : out, "."], { cwd: join(dir, "site-build"), maxBuffer: 1 << 26 });
    return stream ? zip : readFileSync(out);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const digest = (zip) => `sha256:${createHash("sha256").update(zip).digest("hex")}`;
const rejects = (zip, message, expected = digest(zip)) => assert.throws(() => validate(zip, expected), message);

test("a staged build passes and extracts to build/ and manifest.sha256", () => {
  const zip = artifact();
  const dir = mkdtempSync(join(tmpdir(), "site-extract-"));
  try {
    assert.equal(extract(zip, digest(zip), dir), Object.keys(BUILD).length);
    assert.deepEqual(readdirSync(dir).sort(), ["build", "manifest.sha256"]);
    for (const [path, bytes] of Object.entries(BUILD)) assert.deepEqual(readFileSync(join(dir, "build", path)), Buffer.from(bytes));
    const manifest = readFileSync(join(dir, "manifest.sha256"), "utf8");
    assert.match(manifest, /^[0-9a-f]{64} {2}_app\/immutable\/entry\/start\.Bx1-z_9\.js\n/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a wrong expected digest fails", () => {
  const zip = artifact();
  rejects(zip, /differs from the expected/, `sha256:${"0".repeat(64)}`);
});

test("a listed file missing from the build fails", () => {
  rejects(artifact({ after: (dir) => rmSync(join(dir, "build/llms.txt")) }), /llms\.txt: listed in manifest\.sha256 but missing/);
});

test("an unlisted file in the build fails", () => {
  rejects(artifact({ after: (dir) => writeFileSync(join(dir, "build/extra.js"), "1") }), /extra\.js: not listed/);
});

test("a changed file fails", () => {
  rejects(artifact({ after: (dir) => writeFileSync(join(dir, "build/index.html"), "changed") }), /index\.html: differs/);
});

test("a truncated archive fails", () => {
  const zip = artifact();
  rejects(zip.subarray(0, zip.length - 100), /no end record/);
});

test("a local header whose compression method differs from the central directory fails", () => {
  const zip = Buffer.from(artifact());
  zip.writeUInt16LE(99, 8);
  rejects(zip, /local header disagrees with the central directory/);
});

test("a data descriptor whose CRC differs from the central directory fails", () => {
  const zip = Buffer.from(artifact());
  const descriptor = zip.indexOf(Buffer.from([0x50, 0x4b, 0x07, 0x08]));
  zip.writeUInt32LE((zip.readUInt32LE(descriptor + 4) ^ 1) >>> 0, descriptor + 4);
  rejects(zip, /data descriptor disagrees with the central directory/);
});

test("an entry with a ../ path fails", () => {
  const zip = artifact({ after: (dir) => writeFileSync(join(dir, "xx-escape.txt"), "x") });
  const patched = Buffer.from(zip.toString("latin1").replaceAll("xx-escape.txt", "../escape.txt"), "latin1");
  rejects(patched, /"\.\.\/escape\.txt": not a relative path/);
});

test("a symlink fails", () => {
  rejects(artifact({ after: (dir) => symlinkSync("index.html", join(dir, "build/link.html")), stream: false }), /link\.html: mode 120[0-7]{3} is not a regular file/);
});

const AUTH = { "_worker.js": "export default { fetch: () => new Response() };\n", "_routes.json": ROUTES };

test("a build with the /auth worker and its fixed routes passes", () => {
  const zip = artifact({ files: { ...BUILD, ...AUTH } });
  assert.equal(validate(zip, digest(zip)).files.size, Object.keys(BUILD).length + 2);
});

test("a functions directory or a _worker.js directory fails", () => {
  rejects(artifact({ files: { ...BUILD, "functions/api.js": "export default {}" } }), /build\/functions\/?: Pages runtime entrypoint/);
  rejects(artifact({ files: { ...BUILD, "functions/api.js": "export default {}" }, directories: false }), /build\/functions\/api\.js: Pages runtime entrypoint/);
  rejects(artifact({ files: { ...BUILD, "_worker.js/index.js": "export default {}", "_routes.json": ROUTES }, directories: false }), /build\/_worker\.js\/index\.js: Pages runtime entrypoint/);
});

test("a directory at _worker.js or _routes.json fails, explicit and empty or implied by a child", () => {
  for (const name of ["_worker.js", "_routes.json"]) {
    rejects(artifact({ after: (dir) => mkdirSync(join(dir, "build", name)) }), new RegExp(`build/${name.replace(".", "\\.")}: Pages runtime entrypoint`));
    rejects(artifact({ files: { ...BUILD, [`${name}/probe.txt`]: "fixture" }, directories: false }), new RegExp(`build/${name.replace(".", "\\.")}/probe\\.txt: Pages runtime entrypoint`));
  }
});

test("_worker.js and _routes.json ship only together, and _routes.json must equal the fixed /auth/* routes", () => {
  rejects(artifact({ files: { ...BUILD, "_worker.js": AUTH["_worker.js"] } }), /ship only together/);
  rejects(artifact({ files: { ...BUILD, "_routes.json": ROUTES } }), /ship only together/);
  for (const routes of ['{"version":1,"include":["/*"],"exclude":[]}', `${ROUTES}\n`, '{"version":1,"include":["/auth/*","/"],"exclude":[]}']) {
    rejects(artifact({ files: { ...BUILD, ...AUTH, "_routes.json": routes } }), /build\/_routes\.json: differs from/);
  }
});

test("_worker.js must be nonempty UTF-8, so Wrangler uploads the hashed bytes", () => {
  for (const worker of ["", Buffer.concat([Buffer.from(AUTH["_worker.js"]), Buffer.from([0xff, 0x0a])])]) {
    rejects(artifact({ files: { ...BUILD, ...AUTH, "_worker.js": worker } }), /build\/_worker\.js: empty or not UTF-8/);
  }
});

test("a replay test build fails", () => {
  const files = { ...BUILD, "replay-test/wasm/sosie_web_bg.wasm": BUILD["wasm/sosie_web_bg.3f9a.wasm"] };
  rejects(artifact({ files }), /build\/replay-test\/?: replay test build/);
  rejects(artifact({ files, directories: false }), /build\/replay-test\/wasm\/sosie_web_bg\.wasm: replay test build/);
});

test("a module declaring the replay test exports fails", () => {
  const types = "export class Resolve {\n  free(): void;\n}\n";
  const clean = artifact({ files: { ...BUILD, "wasm/sosie_web.d.ts": types } });
  assert.ok(validate(clean, digest(clean)).files.has("wasm/sosie_web.d.ts"));
  for (const method of ["spec(): string;", "calls(): number;"]) {
    rejects(artifact({ files: { ...BUILD, "wasm/sosie_web.d.ts": types.replace("free", `${method}\n  free`) } }), /sosie_web\.d\.ts: declares the replay test exports/);
  }
});

test("a build without _headers, index.html or a module fails", () => {
  for (const [path, message] of [["_headers", /build\/_headers is missing/], ["index.html", /build\/index\.html is missing/], ["wasm/sosie_web_bg.3f9a.wasm", /wasm\/\*\.wasm is missing/]]) {
    const files = { ...BUILD };
    delete files[path];
    rejects(artifact({ files }), message);
  }
});

test("an extra top-level entry fails", () => {
  rejects(artifact({ after: (dir) => writeFileSync(join(dir, "notes.txt"), "x") }), /notes\.txt: unexpected top-level entry/);
});

test("a served response missing a _headers value is reported", () => {
  const rules = "/*\n  X-Content-Type-Options: nosniff\n  Referrer-Policy: no-referrer\n/wasm/*\n  Cache-Control: max-age=60\n";
  const response = "HTTP/2 200\r\nx-content-type-options: nosniff\r\nreferrer-policy: origin\r\n\r\n";
  assert.deepEqual(missingHeaders(rules, "/", response), ["/: expected referrer-policy: no-referrer, served origin"]);
  assert.deepEqual(missingHeaders(rules, "/wasm/a.wasm", response), [
    "/wasm/a.wasm: expected referrer-policy: no-referrer, served origin",
    "/wasm/a.wasm: expected cache-control: max-age=60, served nothing",
  ]);
});
