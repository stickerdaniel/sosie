import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { pathToFileURL } from "node:url";
import type { Adapter } from "@sveltejs/kit";
import type { Plugin } from "vite";
import { BUILDS, variant, type Variant } from "./demo.ts";

export type Chunk = { imports: string[]; dynamicImports: string[]; modules: string[] };

export type Graph = {
  out: string;
  chunks: Record<string, Chunk>;
  scripts: Record<string, string[]>;
  roots: string[];
  app: Record<string, string>;
  published: Record<string, string>;
};

export const GRAPHS = ".chunk-graph";
export const SCRIPTS = "_app/immutable/scripts/";
export const PUBLISHED_JS = [/^demo\/worker\.[0-9a-f]+\.js$/, /^wasm\/sosie_web\.js$/, /^_worker\.js$/];

const IMPORT = /(?:import\(\s*|from\s*|import\s*)"([^"]+)"/g;
const ROOT = /<script[^>]*\ssrc="([^"]+)"|<link[^>]*rel="modulepreload"[^>]*href="([^"]+)"|<link[^>]*href="([^"]+)"[^>]*rel="modulepreload"/g;

const sha256 = (file: string) => createHash("sha256").update(readFileSync(file)).digest("hex");
const files = (dir: string) => readdirSync(dir, { recursive: true, encoding: "utf8" }).map((path) => path.split("\\").join("/"));
const local = (url: string) => (url.startsWith("/") ? url.slice(1) : url);

export function bootstrapImports(code: string): string[] {
  return [...code.matchAll(IMPORT)].map((match) => local(match[1]!));
}

export function documentRoots(html: string): string[] {
  return [...html.matchAll(ROOT)].map((match) => local((match[1] ?? match[2] ?? match[3])!));
}

let chunks: Record<string, Chunk> = {};

export function chunkGraph(): Plugin {
  return {
    name: "sosie-chunk-graph",
    applyToEnvironment: (environment) => environment.name === "client",
    generateBundle(_, bundle) {
      chunks = {};
      for (const output of Object.values(bundle)) {
        if (output.type !== "chunk") continue;
        chunks[output.fileName] = { imports: [...output.imports], dynamicImports: [...output.dynamicImports], modules: [...output.moduleIds] };
      }
    },
  };
}

export function graphOf(out: string): Graph {
  const all = files(out);
  const scripts = Object.fromEntries(all.filter((path) => path.startsWith(SCRIPTS) && path.endsWith(".js")).map((path) => [path, bootstrapImports(readFileSync(join(out, path), "utf8"))]));
  const roots = [...new Set(all.filter((path) => path.endsWith(".html")).flatMap((path) => documentRoots(readFileSync(join(out, path), "utf8"))))].sort();
  const app = Object.fromEntries(all.filter((path) => path.startsWith("_app/") && path.endsWith(".js")).map((path) => [path, sha256(join(out, path))]));
  const published = Object.fromEntries(all.filter((path) => PUBLISHED_JS.some((rule) => rule.test(path))).map((path) => [path, sha256(join(out, path))]));
  return { out, chunks, scripts, roots, app, published };
}

export function writeGraph(site: string, out: string, which: Variant): string {
  const dir = join(site, GRAPHS);
  mkdirSync(dir, { recursive: true });
  const file = join(dir, `${which}.json`);
  writeFileSync(file, `${JSON.stringify({ ...graphOf(out), out: relative(site, out) }, null, 2)}\n`);
  return file;
}

export function chunkGraphAdapter(adapter: Adapter, site: string, out: string, which: Variant): Adapter {
  return {
    ...adapter,
    name: `${adapter.name}+chunk-graph`,
    async adapt(builder) {
      await adapter.adapt(builder);
      const root = join(site, out);
      if (!existsSync(root)) throw new Error(`${root} is missing after the adapter ran`);
      builder.log.minor(`Wrote the ${which} chunk graph to ${relative(site, writeGraph(site, root, which))}`);
    },
  };
}

export function sealGraph(site: string, out: string): string {
  const which = (["on", "off"] as const).find((candidate) => variant(site, candidate).dir === out);
  if (!which) throw new Error(`${out} is neither ${BUILDS.flag.dir} nor ${BUILDS.other.dir}`);
  const file = join(site, GRAPHS, `${which}.json`);
  if (!existsSync(file)) throw new Error(`${file} is missing, build ${out} first`);
  const graph: Graph = JSON.parse(readFileSync(file, "utf8"));
  if (graph.out !== out) throw new Error(`${file} names ${graph.out}, and the ${which} variant builds into ${out}`);
  const root = join(site, out);
  if (!existsSync(join(root, "_worker.js"))) throw new Error(`${root}/_worker.js is missing, seal the graph after the auth worker is written`);
  writeFileSync(file, `${JSON.stringify({ ...graph, published: graphOf(root).published }, null, 2)}\n`);
  return file;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [command, out] = process.argv.slice(2);
  if (command !== "seal" || !out) throw new Error("usage: bun plugins/chunk-graph.ts seal <build dir>");
  console.log(`Sealed ${relative(process.cwd(), sealGraph(process.cwd(), out))} with the published scripts of ${out}`);
}
