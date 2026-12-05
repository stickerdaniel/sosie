import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { get } from "node:https";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { brotliDecompressSync, gunzipSync } from "node:zlib";
import { extract } from "../../../tools/site-artifact.mjs";
import { PACK_FILES, type Asset, type Assets } from "../../src/lib/sosie/assets.ts";
import { BUILDS } from "../../plugins/demo.ts";
import { brotli, RECORD, RECORDED, type Observed, type Record, type Served } from "../pace.ts";

const REPO = "stickerdaniel/sosie";

const sha256 = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");

export function inventory(dir: string): string {
  return readdirSync(dir)
    .toSorted()
    .map((name) => {
      const bytes = readFileSync(join(dir, name));
      return `${name} ${bytes.length} ${sha256(bytes)}\n`;
    })
    .join("");
}

const fileOf = (url: string) => url.slice("/demo/".length);

const hashed = (assets: Assets): Array<[string, Asset]> => [["wasm", assets.wasm], ...PACK_FILES.map((file): [string, Asset] => [file, assets.packs[file]])];

export function check(extracted: string, local: string, assets: Assets, roots: string[] = []): void {
  const urls = [assets.worker, ...hashed(assets).map(([, asset]) => asset.url)];
  const want = inventory(local);
  const listed = want.split("\n").filter(Boolean).map((line) => line.split(" ")[0]);
  if (JSON.stringify(listed) !== JSON.stringify(urls.map(fileOf).toSorted())) throw new Error(`${local} does not hold the files assets.gen.ts names; run bun run build`);
  for (const [name, asset] of hashed(assets)) {
    const bytes = readFileSync(join(local, fileOf(asset.url)));
    const actual = { bytes: bytes.length, sha256: sha256(bytes) };
    if (actual.bytes !== asset.bytes || actual.sha256 !== asset.sha256) throw new Error(`assets.gen.ts names ${name} with ${asset.bytes} bytes and ${asset.sha256}; ${asset.url} has ${actual.bytes} bytes and ${actual.sha256}`);
    if (!asset.url.includes(`.${asset.sha256.slice(0, 16)}.`)) throw new Error(`${asset.url} does not carry its hash ${asset.sha256.slice(0, 16)}`);
  }
  const worker = sha256(readFileSync(join(local, fileOf(assets.worker))));
  if (!assets.worker.includes(`.${worker.slice(0, 16)}.`)) throw new Error(`${assets.worker} does not carry the hash of its bundle, ${worker.slice(0, 16)}`);
  const got = inventory(join(extracted, "build", "demo"));
  if (got !== want) throw new Error(`the artifact's build/demo differs from the local build:\nartifact\n${got}local\n${want}`);
  for (const root of roots) {
    const built = inventory(join(root, "demo"));
    if (built !== want) throw new Error(`${root}/demo differs from ${local}:\n${root}\n${built}local\n${want}`);
  }
}

export type Fetched = { status: number; headers: { [name: string]: string }; body: Buffer };

function decoded(encoding: string, body: Buffer): Buffer {
  if (encoding === "br") return brotliDecompressSync(body);
  if (encoding === "gzip") return gunzipSync(body);
  if (encoding === "identity") return body;
  throw new Error(`unknown Content-Encoding ${encoding}`);
}

export type Meta = { run: number; digest: string; head: string; merge: string };

export type Adoption = { extracted: string; local: string; assets: Assets; target: string; recorded: string; fetch: (url: string) => Promise<Fetched>; meta: Meta; roots?: string[] };

export async function adopt({ extracted, local, assets, target, recorded, fetch, meta, roots = [] }: Adoption): Promise<Record> {
  check(extracted, local, assets, roots);
  const staged = mkdtempSync(join(tmpdir(), "sosie-staged-"));
  try {
    const files: { [path: string]: Served } = {};
    const observed: Observed[] = [];
    for (const url of [assets.worker, ...hashed(assets).map(([, asset]) => asset.url)]) {
      const answer = await fetch(url);
      if (answer.status !== 200) throw new Error(`${url}: HTTP ${answer.status}`);
      const encoding = answer.headers["content-encoding"] ?? "identity";
      const plain = decoded(encoding, answer.body);
      const want = readFileSync(join(extracted, "build", url));
      if (plain.length !== want.length || sha256(plain) !== sha256(want)) throw new Error(`${url}: the preview differs from the artifact`);
      const type = answer.headers["content-type"] ?? "";
      observed.push({ url, status: answer.status, type, encoding, cacheControl: answer.headers["cache-control"] ?? "", csp: answer.headers["content-security-policy"] ?? "", wire: answer.body.length, decoded: plain.length, sha256: sha256(plain) });
      const body = `${fileOf(url)}.${encoding}`;
      writeFileSync(join(staged, body), answer.body);
      files[url] = { encoding, type, body };
    }
    const record: Record = { mode: "preview", ...meta, roots, files, observed };
    writeFileSync(join(staged, "record.json"), `${JSON.stringify(record, null, 2)}\n`);
    rmSync(target, { recursive: true, force: true });
    cpSync(join(extracted, "build"), target, { recursive: true });
    rmSync(recorded, { recursive: true, force: true });
    mkdirSync(dirname(recorded), { recursive: true });
    cpSync(staged, recorded, { recursive: true });
    return record;
  } finally {
    rmSync(staged, { recursive: true, force: true });
  }
}

const BINDING = /^var sha = "([0-9a-f]{40})";$/gm;

export type Preview = Extract<Record, { mode: "preview" }>;

export function deviceRecord(assets: Assets, file = RECORD): Preview {
  if (!existsSync(file)) throw new Error(`${file} is missing; run bun tests/bench/record.ts --run <ci.yml run id> <preview origin> first`);
  const record: Record = JSON.parse(readFileSync(file, "utf8"));
  if (record.mode !== "preview") throw new Error(`${file} is a ${record.mode} record, and the device gates need a preview record`);
  const sha = /^[0-9a-f]{40}$/;
  if (!Number.isInteger(record.run) || !/^sha256:[0-9a-f]{64}$/.test(record.digest) || !sha.test(record.head) || !sha.test(record.merge)) throw new Error(`${file} lacks the run, digest, head or merge`);
  for (const url of [assets.wasm.url, assets.worker]) {
    const served = record.files[url];
    if (!served || !existsSync(join(dirname(file), served.body))) throw new Error(`${file} has no recorded payload for ${url}`);
  }
  const missing = [BUILDS.flag.dir, BUILDS.other.dir].filter((root) => !record.roots?.includes(root));
  if (missing.length) throw new Error(`${file} did not check ${missing.join(" and ")} against the artifact; build both variants, then adopt the run again`);
  return record;
}

export function baked(worker: string): string {
  const bindings = [...worker.matchAll(BINDING)];
  if (bindings.length !== 1) throw new Error(`build/_worker.js holds ${bindings.length} sha bindings, want 1`);
  const sha = bindings[0]![1]!;
  const occurrences = worker.split(sha).length - 1;
  if (occurrences !== 1) throw new Error(`build/_worker.js names ${sha} ${occurrences} times, want 1`);
  return sha;
}

const gh = (path: string) => JSON.parse(execFileSync("gh", ["api", path], { encoding: "utf8", maxBuffer: 1 << 26 }));

function raw(url: string): Promise<Fetched> {
  return new Promise((resolve, reject) => {
    get(url, { headers: { "accept-encoding": "br, gzip" } }, (response) => {
      const parts: Buffer[] = [];
      response.on("data", (part: Buffer) => parts.push(part));
      response.on("end", () => {
        const headers = Object.fromEntries(Object.entries(response.headers).map(([name, value]) => [name, String(value)]));
        resolve({ status: response.statusCode ?? 0, headers, body: Buffer.concat(parts) });
      });
    }).on("error", reject);
  });
}

async function health(origin: string): Promise<string> {
  const response = await fetch(`${origin}/auth/health`);
  if (response.status !== 200) throw new Error(`${origin}/auth/health: HTTP ${response.status}`);
  const { sha } = (await response.json()) as { sha: string };
  return sha;
}

function artifact(run: number): { dir: string; digest: string; head: string } {
  const canonical = gh(`repos/${REPO}/actions/workflows/ci.yml`).id;
  const meta = gh(`repos/${REPO}/actions/runs/${run}`);
  if (meta.workflow_id !== canonical || meta.path !== ".github/workflows/ci.yml") throw new Error(`run ${run} is not a ci.yml run`);
  if (meta.conclusion !== "success") throw new Error(`run ${run} ended ${meta.conclusion}`);
  if (meta.head_repository?.full_name !== REPO) throw new Error(`run ${run} comes from ${meta.head_repository?.full_name}`);
  const list = gh(`repos/${REPO}/actions/runs/${run}/artifacts?name=site-build`).artifacts;
  if (list.length !== 1 || list[0].expired || list[0].workflow_run.head_sha !== meta.head_sha || !/^sha256:[0-9a-f]{64}$/.test(list[0].digest)) {
    throw new Error(`run ${run} has no single valid site-build artifact`);
  }
  const work = mkdtempSync(join(tmpdir(), "sosie-record-"));
  const zip = join(work, "site-build.zip");
  writeFileSync(zip, execFileSync("gh", ["api", `repos/${REPO}/actions/artifacts/${list[0].id}/zip`], { maxBuffer: 1 << 28 }));
  const dir = join(work, "extracted");
  mkdirSync(dir);
  extract(readFileSync(zip), list[0].digest, dir);
  return { dir, digest: list[0].digest, head: meta.head_sha };
}

export type FetchedRun = Meta & { origin: string; extracted: string };

async function fetchRun(run: number, origin: string): Promise<FetchedRun> {
  const { dir, digest, head } = artifact(run);
  const merge = baked(readFileSync(join(dir, "build", "_worker.js"), "utf8"));
  if ((await health(origin)) !== merge) throw new Error(`${origin}/auth/health does not report ${merge}`);
  return { run, digest, head, merge, origin, extracted: dir };
}

function adoptRun({ origin, extracted, ...meta }: FetchedRun, assets: Assets): Promise<Record> {
  const roots = [BUILDS.flag.dir, BUILDS.other.dir].filter((root) => existsSync(root));
  console.log(`checking ${roots.join(" and ")} against static/demo${roots.length < 2 ? `; ${BUILDS.other.dir} is missing, so the record serves no device gate` : ""}`);
  return adopt({ extracted, local: "static/demo", assets, target: BUILDS.flag.dir, recorded: RECORDED, fetch: (url) => raw(`${origin}${url}`), meta, roots });
}

async function calibrate(origin: string, base: string): Promise<Record> {
  const live = await health(origin);
  if (live !== base) throw new Error(`${origin}/auth/health reports ${live}, want the base ${base}`);
  const runs = gh(`repos/${REPO}/actions/workflows/ci.yml/runs?head_sha=${base}&status=success&per_page=20`).workflow_runs as Array<{ id: number; event: string }>;
  const run = runs.find((r) => r.event === "push");
  if (!run) throw new Error(`no successful ci.yml push run for ${base}`);
  const { dir } = artifact(run.id);
  const answer = await raw(`${origin}/wasm/sosie_web_bg.wasm`);
  if (answer.status !== 200) throw new Error(`${origin}/wasm/sosie_web_bg.wasm: HTTP ${answer.status}`);
  const encoding = answer.headers["content-encoding"] ?? "identity";
  if (encoding !== "br") throw new Error(`the live module came as ${encoding}`);
  const module = readFileSync(join(dir, "build", "wasm", "sosie_web_bg.wasm"));
  if (sha256(decoded(encoding, answer.body)) !== sha256(module)) throw new Error("the live module differs from the base artifact");
  const wire = answer.body.length;
  const sizes = Array.from({ length: 12 }, (_, quality) => ({ quality, size: brotli(module, quality).length }));
  const fit = sizes.filter((s) => s.size >= wire).toSorted((a, b) => a.size - b.size)[0];
  if (!fit) throw new Error(`no quality reaches the live size ${wire}`);
  const record: Record = { mode: "calibrate", base, quality: fit.quality, live: wire, chosen: fit.size, difference: fit.size - wire };
  const staged = `${RECORDED}.staged`;
  rmSync(staged, { recursive: true, force: true });
  mkdirSync(staged, { recursive: true });
  writeFileSync(join(staged, "record.json"), `${JSON.stringify(record, null, 2)}\n`);
  rmSync(RECORDED, { recursive: true, force: true });
  renameSync(staged, RECORDED);
  return record;
}

const FETCHED = "tests/bench/fetched.json";

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [mode, first, second] = process.argv.slice(2);
  const usage = "usage: bun tests/bench/record.ts --fetch <ci.yml run id> <preview origin> | --adopt <fetched.json> | --run <ci.yml run id> <preview origin> | --calibrate <origin> <base sha>";
  if (mode === "--fetch" && first && second) {
    const fetched = await fetchRun(Number(first), second);
    writeFileSync(FETCHED, `${JSON.stringify(fetched, null, 2)}\n`);
    console.log(`${FETCHED}: ${JSON.stringify(fetched)}`);
  } else {
    const { ASSETS } = await import("../../src/lib/sosie/assets.gen.ts");
    if (!existsSync("static/demo")) throw new Error("run bun run build in site/ first");
    const sha = /^[0-9a-f]{40}$/;
    const record =
      mode === "--adopt" && first
        ? await adoptRun(JSON.parse(readFileSync(first, "utf8")), ASSETS)
        : mode === "--run" && first && second
          ? await adoptRun(await fetchRun(Number(first), second), ASSETS)
          : mode === "--calibrate" && first && second && sha.test(second)
            ? await calibrate(first, second)
            : undefined;
    if (!record) {
      console.error(usage);
      process.exit(2);
    }
    console.log(`${RECORD}: ${JSON.stringify(record)}`);
  }
}
