import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { get } from "node:https";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { brotliDecompressSync, gunzipSync } from "node:zlib";
import { extract } from "../../../tools/site-artifact.mjs";
import { PACK_FILES, type Assets } from "../../src/lib/sosie/assets.ts";
import { brotli, RECORD, RECORDED, type Record, type Served } from "../pace.ts";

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

const names = (assets: Assets) => [assets.worker, assets.wasm.url, ...PACK_FILES.map((file) => assets.packs[file].url)].map((url) => url.slice("/demo/".length)).toSorted();

export function adopt(extracted: string, local: string, assets: Assets, target: string): void {
  const want = inventory(local);
  const listed = want.split("\n").filter(Boolean).map((line) => line.split(" ")[0]);
  if (JSON.stringify(listed) !== JSON.stringify(names(assets))) throw new Error(`${local} does not hold the files assets.gen.ts names; run bun run build`);
  const got = inventory(join(extracted, "build", "demo"));
  if (got !== want) throw new Error(`the artifact's build/demo differs from the local build:\nartifact\n${got}local\n${want}`);
  rmSync(target, { recursive: true, force: true });
  cpSync(join(extracted, "build"), target, { recursive: true });
}

const gh = (path: string) => JSON.parse(execFileSync("gh", ["api", path], { encoding: "utf8", maxBuffer: 1 << 26 }));

type Raw = { status: number; encoding: string; type: string; body: Buffer };

function raw(url: string): Promise<Raw> {
  return new Promise((resolve, reject) => {
    get(url, { headers: { "accept-encoding": "br, gzip" } }, (response) => {
      const parts: Buffer[] = [];
      response.on("data", (part: Buffer) => parts.push(part));
      response.on("end", () =>
        resolve({
          status: response.statusCode ?? 0,
          encoding: String(response.headers["content-encoding"] ?? "identity"),
          type: String(response.headers["content-type"] ?? ""),
          body: Buffer.concat(parts),
        }),
      );
    }).on("error", reject);
  });
}

function decoded({ encoding, body }: Raw): Buffer {
  if (encoding === "br") return brotliDecompressSync(body);
  if (encoding === "gzip") return gunzipSync(body);
  if (encoding === "identity") return body;
  throw new Error(`unknown Content-Encoding ${encoding}`);
}

async function health(origin: string): Promise<string> {
  const response = await fetch(`${origin}/auth/health`);
  const { sha } = (await response.json()) as { sha: string };
  return sha;
}

type Artifact = { dir: string; digest: string; head: string };

function artifact(run: number): Artifact {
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

function baked(dir: string): string {
  const found = [...new Set(readFileSync(join(dir, "build", "_worker.js"), "utf8").match(/\b[0-9a-f]{40}\b/g) ?? [])];
  if (found.length !== 1) throw new Error(`build/_worker.js holds ${found.length} 40-hex SHAs, want 1`);
  return found[0]!;
}

async function preview(run: number, origin: string, assets: Assets): Promise<Record> {
  const { dir, digest, head } = artifact(run);
  const merge = baked(dir);
  if ((await health(origin)) !== merge) throw new Error(`${origin}/auth/health does not report ${merge}`);
  adopt(dir, "static/demo", assets, "build");
  rmSync(RECORDED, { recursive: true, force: true });
  mkdirSync(RECORDED, { recursive: true });
  const files: { [path: string]: Served } = {};
  for (const url of [assets.worker, assets.wasm.url, assets.packs["NotoColorEmoji.ttf"].url]) {
    const answer = await raw(`${origin}${url}`);
    if (answer.status !== 200) throw new Error(`${url}: HTTP ${answer.status}`);
    if (sha256(decoded(answer)) !== sha256(readFileSync(join(dir, "build", url)))) throw new Error(`${url}: the preview differs from the artifact`);
    const body = `${url.slice("/demo/".length)}.${answer.encoding}`;
    writeFileSync(join(RECORDED, body), answer.body);
    files[url] = { encoding: answer.encoding, type: answer.type, body };
  }
  return { mode: "preview", run, digest, head, merge, files };
}

async function calibrate(origin: string): Promise<Record> {
  const base = await health(origin);
  const runs = gh(`repos/${REPO}/actions/workflows/ci.yml/runs?head_sha=${base}&status=success&per_page=20`).workflow_runs as Array<{ id: number; event: string }>;
  const run = runs.find((r) => r.event === "push");
  if (!run) throw new Error(`no successful ci.yml push run for ${base}`);
  const { dir } = artifact(run.id);
  const answer = await raw(`${origin}/wasm/sosie_web_bg.wasm`);
  if (answer.encoding !== "br") throw new Error(`the live module came as ${answer.encoding}`);
  const module = readFileSync(join(dir, "build", "wasm", "sosie_web_bg.wasm"));
  if (sha256(decoded(answer)) !== sha256(module)) throw new Error("the live module differs from the base artifact");
  const live = answer.body.length;
  const sizes = Array.from({ length: 12 }, (_, quality) => ({ quality, size: brotli(module, quality).length }));
  const fit = sizes.filter((s) => s.size >= live).toSorted((a, b) => a.size - b.size)[0];
  if (!fit) throw new Error(`no quality reaches the live size ${live}`);
  rmSync(RECORDED, { recursive: true, force: true });
  mkdirSync(RECORDED, { recursive: true });
  return { mode: "calibrate", base, quality: fit.quality, live, chosen: fit.size, difference: fit.size - live };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [mode, first, second] = process.argv.slice(2);
  const { ASSETS } = await import("../../src/lib/sosie/assets.gen.ts");
  if (!existsSync("static/demo")) throw new Error("run bun run build in site/ first");
  const record = mode === "--run" && first && second ? await preview(Number(first), second, ASSETS) : mode === "--calibrate" && first ? await calibrate(first) : undefined;
  if (!record) {
    console.error("usage: bun tests/bench/record.ts --run <ci.yml run id> <preview origin> | --calibrate <origin>");
    process.exit(2);
  }
  writeFileSync(RECORD, `${JSON.stringify(record, null, 2)}\n`);
  console.log(JSON.stringify(record));
}
