import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { extname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { byPack, PACK_FILES, packSource, type Asset, type Assets } from "../src/lib/sosie/assets.ts";

type Plugin = {
  name: string;
  setup(build: {
    onResolve(options: { filter: RegExp }, callback: (args: { path: string }) => { path: string; namespace: string }): void;
    onLoad(options: { filter: RegExp; namespace: string }, callback: () => { contents: string; loader: "js" }): void;
  }): void;
};

declare const Bun: {
  build(options: { entrypoints: string[]; target: "browser"; format: "esm"; minify: { whitespace: boolean }; plugins: Plugin[] }): Promise<{ success: boolean; logs: unknown[]; outputs: Array<{ text(): Promise<string> }> }>;
};

type Row = { file: string; pack: string; bytes: number; sha256: string };

const LOCKS = { "assets/fonts.lock.json": "fonts", "assets/dictionaries.lock.json": "dictionaries" } as const;

export type Input = { wasm: string; root: string; entry: string };

export type Planned = { files: Map<string, Uint8Array>; assets: Assets; generated: string };

const SITE = resolve(fileURLToPath(new URL("..", import.meta.url)));
const ROOT = resolve(SITE, "..");
const GLUE = /static\/wasm\/sosie_web\.js$/;

export const defaults = (): Input => ({
  wasm: join(SITE, "static/wasm"),
  root: ROOT,
  entry: join(SITE, "src/lib/sosie/demo-worker.ts"),
});

export const OUT = join(SITE, "static/demo");
export const GENERATED = join(SITE, "src/lib/sosie/assets.gen.ts");

const sha256 = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");

function named(stem: string, hash: string, ext: string): string {
  return `${stem}.${hash.slice(0, 16)}${ext}`;
}

async function bundle(entry: string, wasm: string): Promise<Uint8Array> {
  const glue: Plugin = {
    name: "sosie-demo-glue",
    setup(build) {
      build.onResolve({ filter: GLUE }, () => ({ path: "sosie_web.js", namespace: "sosie-glue" }));
      build.onLoad({ filter: /.*/, namespace: "sosie-glue" }, () => ({ contents: readFileSync(join(wasm, "sosie_web.js"), "utf8"), loader: "js" }));
    },
  };
  const built = await Bun.build({ entrypoints: [entry], target: "browser", format: "esm", minify: { whitespace: true }, plugins: [glue] });
  if (!built.success || built.outputs.length !== 1) throw new Error(`${entry}: ${built.logs.map(String).join("\n")}`);
  return new TextEncoder().encode(await built.outputs[0]!.text());
}

function lazyRows(root: string): Row[] {
  return Object.entries(LOCKS).flatMap(([lock, key]) => (JSON.parse(readFileSync(join(root, lock), "utf8"))[key] as Row[]).filter((row) => row.pack !== "core"));
}

export async function plan(input: Input): Promise<Planned> {
  const module = join(input.wasm, "sosie_web_bg.wasm");
  if (!existsSync(module)) throw new Error(`${module} is missing; run crates/sosie-web/scripts/build-wasm.sh site/static/wasm`);
  const files = new Map<string, Uint8Array>();
  const asset = (name: string, bytes: Uint8Array, hash: string): Asset => {
    files.set(name, bytes);
    return { url: `/demo/${name}`, bytes: bytes.length, sha256: hash };
  };

  const wasmBytes = readFileSync(module);
  const wasmHash = sha256(wasmBytes);
  const wasm = asset(named("sosie_web_bg", wasmHash, ".wasm"), wasmBytes, wasmHash);

  const lazy = lazyRows(input.root);
  const listed = lazy.map((row) => row.file).sort();
  if (JSON.stringify(listed) !== JSON.stringify([...PACK_FILES].sort())) {
    throw new Error(`${Object.keys(LOCKS).join(" and ")} list the lazy packs ${listed.join(", ")}; PACK_FILES lists ${PACK_FILES.join(", ")}`);
  }
  const packs = byPack((file) => {
    const row = lazy.find((r) => r.file === file)!;
    const bytes = readFileSync(join(input.root, packSource(file)));
    if (bytes.length !== row.bytes || sha256(bytes) !== row.sha256) throw new Error(`${packSource(file)} differs from its lock row`);
    const ext = extname(file);
    return asset(named(file.slice(0, -ext.length), row.sha256, ext), bytes, row.sha256);
  });

  const workerBytes = await bundle(input.entry, input.wasm);
  const workerName = named("worker", sha256(workerBytes), ".js");
  files.set(workerName, workerBytes);

  const assets: Assets = { worker: `/demo/${workerName}`, wasm, packs };
  const generated = `import type { Assets } from "./assets.ts";\n\nexport const ASSETS = ${JSON.stringify(assets, null, 2)} as const satisfies Assets;\n`;
  return { files, assets, generated };
}

export function write(planned: Planned, out = OUT, generated = GENERATED): void {
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  for (const [name, bytes] of planned.files) writeFileSync(join(out, name), bytes);
  writeFileSync(generated, planned.generated);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const planned = await plan(defaults());
  write(planned);
  console.log(`demo: ${planned.files.size} files in static/demo, worker ${planned.assets.worker}`);
}
