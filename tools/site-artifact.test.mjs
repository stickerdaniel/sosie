import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { brotliDecompressSync } from "node:zlib";
import { checkModule, expectedHeaders, extract, missingHeaders, ROUTES, validate } from "./site-artifact.mjs";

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
      stderr: result.stderr,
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

test("only the project lookup, the rehearsal and the production deploy see Cloudflare values, and none calls gh", () => {
  const all = steps(deploy);
  const cloudflare = all.filter((step) => ["deployed", "rehearsal", "deploy"].includes(step.id));
  assert.equal(cloudflare.length, 3);
  deploy.split("\n").forEach((line, i) => {
    if (!/CLOUDFLARE_|secrets\./.test(line)) return;
    assert.ok(
      cloudflare.some((step) => i >= step.first && i <= step.last),
      `line ${i + 1} outside the three steps: ${line.trim()}`,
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

test("the preview _headers keep the /* block and detach the noindex header on the preview hosts", () => {
  assert.deepEqual(previewHeaders("/*\n  X-Content-Type-Options: nosniff\n"), {
    status: 0,
    headers: "/*\n  X-Content-Type-Options: nosniff\n\nhttps://:version.sosie-2zn.pages.dev/*\n  ! X-Robots-Tag\n",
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

const MODULE = "demo/sosie_web.0123456789abcdef.wasm";
const BUILD = {
  "_headers": readFileSync(join(root, "site/static/_headers")),
  "index.html": "<!doctype html><title>sosie</title>\n",
  "llms.txt": "sosie\n",
  "favicon.svg": "<svg xmlns='http://www.w3.org/2000/svg'/>\n",
  "_app/immutable/entry/start.Bx1-z_9.js": "export {};\n",
  "wasm/sosie_web_bg.3f9a.wasm": Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]),
  [MODULE]: Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x00, 0x02, 0x01, 0x78]),
  "_worker.js": "export default { fetch: () => new Response() };\n",
  "_routes.json": ROUTES,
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

test("packing changes only the module and adds its Content-Encoding", () => {
  const zip = artifact();
  const dir = mkdtempSync(join(tmpdir(), "site-pack-"));
  try {
    extract(zip, digest(zip), dir, true);
    const at = (path) => readFileSync(join(dir, "build", path));
    assert.deepEqual(brotliDecompressSync(at(MODULE)), BUILD[MODULE]);
    for (const [path, bytes] of Object.entries(BUILD)) if (![MODULE, "_headers"].includes(path)) assert.deepEqual(at(path), Buffer.from(bytes), path);
    const headers = (rules, path) => Object.fromEntries(expectedHeaders(rules.toString(), path));
    assert.deepEqual(headers(at("_headers"), `/${MODULE}`), { ...headers(BUILD._headers, `/${MODULE}`), "content-encoding": "br" });
    const preserved = headers(at("_headers"), "/demo/sosie_web.fedcba9876543210.wasm");
    assert.equal(preserved["content-encoding"], "br", "Pages serves a module of an earlier deployment with these rules");
    for (const path of ["/", "/demo/worker.0123456789abcdef.js", "/demo/sosie_web_bg.0123456789abcdef.wasm"]) assert.deepEqual(headers(at("_headers"), path), headers(BUILD._headers, path));
    const listed = createHash("sha256").update(BUILD[MODULE]).digest("hex");
    assert.ok(readFileSync(join(dir, "manifest.sha256"), "utf8").includes(`${listed}  ${MODULE}\n`));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("packing fails unless the module is the only file under its rule", () => {
  const { [MODULE]: module, ...without } = BUILD;
  const refused = [
    without,
    { ...without, "demo/sosie_web_bg.0123456789abcdef.wasm": module },
    { ...BUILD, "demo/sosie_web.fedcba9876543210.wasm": module },
    { ...BUILD, "demo/sosie_web.0123456789abcdef.js": "export {};\n" },
    { ...without, "demo/sosie_web.wasm": module },
  ];
  for (const files of refused) {
    const zip = artifact({ files });
    const dir = mkdtempSync(join(tmpdir(), "site-pack-"));
    try {
      assert.throws(() => extract(zip, digest(zip), dir, true), /expected only the module demo\/sosie_web\.<hash>\.wasm under the rule/, Object.keys(files).join(" "));
      assert.deepEqual(readdirSync(dir), []);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }
});

test("packing fails when the build already has a rule for the module", () => {
  const zip = artifact({ files: { ...BUILD, "_headers": `${BUILD._headers}\n/demo/sosie_web.*\n  Content-Encoding: br\n` } });
  const dir = mkdtempSync(join(tmpdir(), "site-pack-"));
  try {
    assert.throws(() => extract(zip, digest(zip), dir, true), /already has a rule/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the module check fails when the manifest lists no module", () => {
  const dir = mkdtempSync(join(tmpdir(), "site-module-"));
  try {
    writeFileSync(join(dir, "manifest.sha256"), `${"0".repeat(64)}  index.html\n`);
    assert.throws(() => checkModule(UPLOADED, dir), /lists no module/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the preview and the production deploy pack the module, and ci.yml leaves it as built", () => {
  const named = (text, name) => steps(text).find((step) => step.name === name);
  const encoding = (step, built, setup) => {
    const run = `cd "$RUNNER_TEMP/repo"\n${step.run}\ngrep -c Content-Encoding "${built}/build/_headers" || true`;
    const zip = artifact();
    const result = runStep({ run }, { DIGEST: digest(zip) }, "exit 9", {}, (dir) => {
      mkdirSync(join(dir, "repo/tools"), { recursive: true });
      copyFileSync(join(root, "tools/site-artifact.mjs"), join(dir, "repo/tools/site-artifact.mjs"));
      setup(dir, zip);
    });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout.trim().split("\n").at(-1);
  };
  for (const workflow of [preview, deploy]) {
    const download = (dir, zip) => {
      mkdirSync(join(dir, "site-zip"));
      writeFileSync(join(dir, "site-zip/site-build.zip"), zip);
    };
    assert.equal(encoding(named(workflow, "Validate and extract"), "$RUNNER_TEMP/site", download), "1");
  }
  const staged = (dir, zip) => {
    writeFileSync(join(dir, "staged.zip"), zip);
    execFileSync("unzip", ["-q", join(dir, "staged.zip"), "-d", join(dir, "repo/site-build")]);
  };
  assert.equal(encoding(named(ci, "Validate the staged artifact"), "$RUNNER_TEMP/site-check", staged), "0");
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

test("a functions directory or a _worker.js directory fails", () => {
  rejects(artifact({ files: { ...BUILD, "functions/api.js": "export default {}" } }), /build\/functions\/?: Pages runtime entrypoint/);
  rejects(artifact({ files: { ...BUILD, "functions/api.js": "export default {}" }, directories: false }), /build\/functions\/api\.js: Pages runtime entrypoint/);
  const files = { ...BUILD, "_worker.js/index.js": "export default {}" };
  delete files["_worker.js"];
  rejects(artifact({ files, directories: false }), /build\/_worker\.js\/index\.js: Pages runtime entrypoint/);
});

test("a directory at _worker.js or _routes.json fails, explicit and empty or implied by a child", () => {
  for (const name of ["_worker.js", "_routes.json"]) {
    const files = { ...BUILD };
    delete files[name];
    rejects(artifact({ files, after: (dir) => mkdirSync(join(dir, "build", name)) }), new RegExp(`build/${name.replace(".", "\\.")}: Pages runtime entrypoint`));
    rejects(artifact({ files: { ...files, [`${name}/probe.txt`]: "fixture" }, directories: false }), new RegExp(`build/${name.replace(".", "\\.")}/probe\\.txt: Pages runtime entrypoint`));
  }
});

test("_routes.json must equal the fixed /auth/* routes", () => {
  for (const routes of ['{"version":1,"include":["/*"],"exclude":[]}', '{"version":1,"include":["/auth/*"],"exclude":[]}\n', '{"version":1,"include":["/auth/*","/"],"exclude":[]}']) {
    rejects(artifact({ files: { ...BUILD, "_routes.json": routes } }), /build\/_routes\.json: differs from/);
  }
});

test("_worker.js must be nonempty UTF-8, so Wrangler uploads the hashed bytes", () => {
  for (const worker of ["", Buffer.concat([Buffer.from(BUILD["_worker.js"]), Buffer.from([0xff, 0x0a])])]) {
    rejects(artifact({ files: { ...BUILD, "_worker.js": worker } }), /build\/_worker\.js: empty or not UTF-8/);
  }
});

test("a _worker.js that differs from the manifest fails", () => {
  rejects(artifact({ after: (dir) => writeFileSync(join(dir, "build/_worker.js"), "export default {};\n") }), /build\/_worker\.js: differs from manifest\.sha256/);
});

test("a replay test build fails", () => {
  const files = { ...BUILD, "replay-test/wasm/sosie_web_bg.wasm": BUILD["wasm/sosie_web_bg.3f9a.wasm"] };
  rejects(artifact({ files }), /build\/replay-test\/?: replay test build/);
  rejects(artifact({ files, directories: false }), /build\/replay-test\/wasm\/sosie_web_bg\.wasm: replay test build/);
});

test("a demo test page or fault fixture fails", () => {
  for (const path of ["demo-test/page.js", "demo/faults/flipped.ttf"]) {
    const files = { ...BUILD, [path]: BUILD["index.html"] };
    rejects(artifact({ files, directories: false }), new RegExp(`build/${path.replaceAll(".", "\\.")}: demo test fixture`));
  }
});

test("the other variant's test build, staged roots and bench files fail, in build/ and next to it", () => {
  for (const path of ["build-other/index.html", ".pages/index.html", ".pages-other/index.html", "bench-overlay.js"]) {
    const files = { ...BUILD, [path]: BUILD["index.html"] };
    rejects(artifact({ files, directories: false }), new RegExp(`build/${path.replaceAll(".", "\\.")}: test build of the other variant or a bench file`));
  }
  rejects(artifact({ after: (dir) => (mkdirSync(join(dir, "build-other")), writeFileSync(join(dir, "build-other/index.html"), "x")) }), /build-other\/?: unexpected top-level entry/);
});

test("a module declaring the replay test exports fails", () => {
  const types = "export class Resolve {\n  free(): void;\n}\n";
  const clean = artifact({ files: { ...BUILD, "wasm/sosie_web.d.ts": types } });
  assert.ok(validate(clean, digest(clean)).files.has("wasm/sosie_web.d.ts"));
  for (const method of ["spec(): string;", "calls(): number;"]) {
    rejects(artifact({ files: { ...BUILD, "wasm/sosie_web.d.ts": types.replace("free", `${method}\n  free`) } }), /sosie_web\.d\.ts: declares the replay test exports/);
  }
});

test("a build without _headers, index.html, the auth worker, its routes or a module fails", () => {
  for (const [path, message] of [
    ["_headers", /build\/_headers is missing/],
    ["index.html", /build\/index\.html is missing/],
    ["_worker.js", /build\/_worker\.js is missing/],
    ["_routes.json", /build\/_routes\.json is missing/],
    ["wasm/sosie_web_bg.3f9a.wasm", /wasm\/\*\.wasm is missing/],
  ]) {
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

const FAKE_CURL = `import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, gzipSync } from "node:zlib";
import { expectedHeaders } from ${JSON.stringify(join(root, "tools/site-artifact.mjs"))};
const args = process.argv.slice(2);
const takes = new Set(["-o", "-D", "-w", "-H", "--retry"]);
let out, dump, format, accept, head = false, url;
for (let i = 0; i < args.length; i++) {
  if (takes.has(args[i])) {
    const value = args[++i];
    if (args[i - 1] === "-o") out = value;
    if (args[i - 1] === "-D") dump = value;
    if (args[i - 1] === "-w") format = value;
    if (args[i - 1] === "-H" && value.startsWith("Accept-Encoding: ")) accept = value.slice(17);
  } else if (/^-[a-zA-Z]+$/.test(args[i]) && args[i].includes("I")) head = true;
  else if (/^https?:\\/\\//.test(args[i])) url = new URL(args[i]);
}
const env = process.env;
const site = join(env.RUNNER_TEMP, "site/build");
let status = 200, headers = "", encoding = "", body;
if (head) {
  process.stdout.write("HTTP/2 200\\r\\n" + [...expectedHeaders(readFileSync(join(site, "_headers"), "utf8"), url.pathname)].map(([k, v]) => k + ": " + v + "\\r\\n").join(""));
  process.exit(0);
}
if (url.hostname === "api.cloudflare.com") body = env.FAKE_PROJECT;
else if (url.pathname === "/auth/health") {
  body = env.FAKE_HEALTH;
  headers = [...expectedHeaders(readFileSync(join(site, "_headers"), "utf8"), "/auth/health")].filter(([k]) => k !== env.FAKE_HEALTH_DROP).map(([k, v]) => k + ": " + v + "\\r\\n").join("");
}
else if (url.pathname === "/auth/nope") [status, headers, body] = [Number(env.FAKE_NOPE_STATUS), env.FAKE_NOPE_HEADERS, '{"error":"not found"}'];
else {
  const file = join(env.RUNNER_TEMP, "origin", url.pathname === "/" ? "index.html" : url.pathname.slice(1));
  if (!existsSync(file)) process.exit(22);
  body = readFileSync(file);
  if (accept) {
    const pack = { br: brotliCompressSync, gzip: gzipSync, identity: (bytes) => bytes };
    const [host, client, fault] = (env.FAKE_MODULE ?? "").split(" ");
    const broken = host === url.hostname && client === accept;
    if (broken && fault === "packed-twice") body = brotliCompressSync(body);
    encoding = broken && fault === "unasked" ? "br" : accept;
    body = pack[encoding](body);
    if (encoding === "identity") encoding = "";
  }
}
if (dump === "-") process.stdout.write("HTTP/2 " + status + "\\r\\n" + headers + "\\r\\n");
else if (dump) writeFileSync(dump, "HTTP/2 " + status + "\\r\\n" + headers);
if (out) writeFileSync(out, body);
else process.stdout.write(body);
if (format) process.stdout.write(format.replace("%{http_code}", String(status)).replace("%header{content-encoding}", encoding));
`;

const SHA = "a".repeat(40);
const UPLOADED = "https://0123abcd.sosie-2zn.pages.dev";

function served({ origin = {}, module = "", health, healthDrop = "", nopeStatus = 404, nopeHeaders = "cache-control: no-store\r\ncontent-type: application/json; charset=utf-8\r\n" } = {}) {
  const files = { ...BUILD, "_worker.js": "export default {};\n" };
  return {
    env: {
      FAKE_HEALTH: health ?? JSON.stringify({ sha: SHA, defaults: true, origins: {}, secrets: true }),
      FAKE_HEALTH_DROP: healthDrop,
      FAKE_NOPE_STATUS: String(nopeStatus),
      FAKE_NOPE_HEADERS: nopeHeaders,
      FAKE_MODULE: module,
    },
    bins: { curl: 'exec node "$RUNNER_TEMP/fake-curl.mjs" "$@"' },
    setup(dir) {
      writeFileSync(join(dir, "fake-curl.mjs"), FAKE_CURL);
      const manifest = [];
      for (const [path, bytes] of Object.entries(files)) {
        for (const base of ["site/build", "origin"]) {
          mkdirSync(join(dir, base, dirname(path)), { recursive: true });
          writeFileSync(join(dir, base, path), (base === "origin" && origin[path]) || bytes);
        }
        if (origin[path] === null) rmSync(join(dir, "origin", path));
        manifest.push(`${createHash("sha256").update(files[path]).digest("hex")}  ${path}`);
      }
      writeFileSync(join(dir, "site/manifest.sha256"), manifest.sort((a, b) => a.slice(66).localeCompare(b.slice(66))).join("\n") + "\n");
    },
  };
}

function deployCheck(name, options) {
  const step = steps(deploy).find((candidate) => candidate.name === name);
  const site = served(options);
  return runStep(step, { DEPLOYED_URL: UPLOADED, HEAD_SHA: SHA, AUTH_WAIT_SECONDS: "0", ...site.env }, "exit 9", site.bins, site.setup);
}

const REHEARSED = "https://fedcba98.sosie-2zn.pages.dev";
const UPLOADS = ["rehearsal", "Served module before production", "deploy"];
const RELEASE = ["deployed", "fresh", ...UPLOADS, "Served bytes and headers", "Auth worker of this commit"];

function release({ production, compare = "ahead", ...options }) {
  const site = served(options);
  const project = {
    success: true,
    result: {
      name: "sosie",
      canonical_deployment: production && { environment: "production", url: production.url, deployment_trigger: { metadata: { commit_hash: production.commit } } },
    },
  };
  const upload = (environment, url) => JSON.stringify({ type: "pages-deploy-detailed", environment, deployment_trigger: { metadata: { commit_hash: SHA } }, url });
  const npx = `case "$*" in *--branch=main*) echo '${upload("production", UPLOADED)}' ;; *) echo '${upload("preview", REHEARSED)}' ;; esac > "$WRANGLER_OUTPUT_FILE_PATH"`;
  const ctx = {
    github: { token: "ghs_test", repository: "stickerdaniel/sosie" },
    secrets: { CLOUDFLARE_API_TOKEN: "fake-token-for-test" },
    vars: { CLOUDFLARE_ACCOUNT_ID: "acct" },
    steps: { artifact: { outputs: { found: "true" } } },
  };
  const ran = [];
  const calls = [];
  for (const step of steps(deploy).filter((candidate) => RELEASE.includes(candidate.id ?? candidate.name))) {
    if (step.if && !evaluate(step.if, ctx)) continue;
    const env = Object.fromEntries(Object.entries(step.env).map(([k, v]) => [k, resolve(v, ctx).replace(/^undefined$/, "")]));
    const result = runStep(step, { HEAD_SHA: SHA, ...site.env, FAKE_PROJECT: JSON.stringify(project), ...env }, `echo ${compare}`, { ...site.bins, npx }, site.setup);
    ran.push(step.id ?? step.name);
    calls.push(...result.calls);
    if (result.status !== 0) return { failed: step.id ?? step.name, ran, calls };
    if (step.id) ctx.steps[step.id] = { outputs: Object.fromEntries(result.output.split("\n").filter(Boolean).map((line) => line.split(/=(.*)/s).slice(0, 2))) };
  }
  return { failed: null, ran, calls };
}

const uploads = (run) => run.calls.filter((call) => call.startsWith("npx ") && call.includes("--branch=main")).length;

test("a module that a client cannot unpack on the preview stops the deploy before production", () => {
  const production = { commit: "b".repeat(40), url: "https://89abcdef.sosie-2zn.pages.dev" };
  const healthy = release({ production });
  assert.equal(healthy.failed, null, JSON.stringify(healthy));
  assert.deepEqual(healthy.ran.slice(2, 5), UPLOADS);
  assert.equal(uploads(healthy), 1);
  for (const fault of ["br packed-twice", "gzip packed-twice", "identity packed-twice", "gzip unasked", "identity unasked"]) {
    const stopped = release({ production, module: `${new URL(REHEARSED).hostname} ${fault}` });
    assert.equal(stopped.failed, "Served module before production", fault);
    assert.equal(uploads(stopped), 0, fault);
  }
});

test("a module that differs on the deployment or on sosie.page fails the check after the deploy", () => {
  for (const host of [new URL(UPLOADED).hostname, "sosie.page"]) {
    assert.equal(release({ production: null, module: `${host} br packed-twice` }).failed, "Served bytes and headers", host);
  }
});

test("a retry of the commit production already serves uploads nothing and runs every check against that deployment", () => {
  const checks = ["Served bytes and headers", "Auth worker of this commit"];
  const broken = { health: JSON.stringify({ sha: SHA, defaults: true, origins: {}, secrets: false }) };

  const first = release({ production: null, ...broken });
  assert.equal(first.failed, "Auth worker of this commit", JSON.stringify(first));
  assert.equal(uploads(first), 1);

  const live = { commit: SHA, url: UPLOADED };
  const retry = release({ production: live, compare: "identical", ...broken });
  assert.equal(retry.failed, "Auth worker of this commit", JSON.stringify(retry));
  assert.equal(uploads(retry), 0);

  const healed = release({ production: live, compare: "identical" });
  assert.equal(healed.failed, null, JSON.stringify(healed));
  assert.equal(uploads(healed), 0);
  assert.deepEqual(healed.ran, ["deployed", "fresh", ...checks]);
  assert.ok(healed.calls.some((call) => call.startsWith("curl ") && call.includes(`${UPLOADED}/auth/health`)));

  const superseded = release({ production: { commit: "b".repeat(40), url: "https://89abcdef.sosie-2zn.pages.dev" }, compare: "behind" });
  assert.deepEqual(superseded, { failed: null, ran: ["deployed", "fresh"], calls: superseded.calls });
  assert.equal(uploads(superseded), 0);
});

test("the served-bytes loop skips exactly _headers, _worker.js and _routes.json and fetches every other manifest file", () => {
  const ok = deployCheck("Served bytes and headers");
  assert.equal(ok.status, 0, ok.stderr);
  const fetched = ok.calls.filter((call) => /^curl --compressed /.test(call)).map((call) => new URL(call.split(" ").at(-1)).pathname.slice(1));
  assert.deepEqual(fetched.sort(), Object.keys(BUILD).filter((path) => !["_headers", "_worker.js", "_routes.json"].includes(path)).sort());
  assert.notEqual(deployCheck("Served bytes and headers", { origin: { "llms.txt": null } }).status, 0);
  assert.notEqual(deployCheck("Served bytes and headers", { origin: { "llms.txt": "changed\n" } }).status, 0);
});

test("the auth probe needs this commit's SHA, the _headers values on /auth/health, the worker's 404 and the built index.html at /", () => {
  const ok = deployCheck("Auth worker of this commit");
  assert.equal(ok.status, 0, ok.stderr);
  const wrong = [
    { health: JSON.stringify({ sha: "b".repeat(40), defaults: true, secrets: true }) },
    { health: JSON.stringify({ sha: "a".repeat(40), defaults: false, secrets: true }) },
    { health: JSON.stringify({ sha: "a".repeat(40), defaults: true, secrets: false }) },
    { health: "<!doctype html>" },
    { healthDrop: "content-security-policy" },
    { healthDrop: "strict-transport-security" },
    { nopeStatus: 200 },
    { nopeHeaders: "cache-control: public, max-age=0\r\n" },
    { origin: { "index.html": "<!doctype html><title>other</title>\n" } },
  ];
  for (const options of wrong) assert.notEqual(deployCheck("Auth worker of this commit", options).status, 0, JSON.stringify(options));
});
