import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, join, resolve, sep } from "node:path";
import ts from "typescript";
import { headersFor } from "./headers.ts";
import { HERE, PKG, PORT, ROOT } from "./paths.ts";

const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".wasm": "application/wasm",
  ".ttf": "font/ttf",
  ".ttc": "font/collection",
  ".dict": "application/octet-stream",
};

const SCRIPTS: Record<string, string> = { "/page.js": "page.ts", "/worker.js": "worker.ts" };
const MOUNTS: ReadonlyArray<readonly [string, string]> = [
  ["/pkg/", PKG],
  ["/fonts/", join(ROOT, "assets/fonts")],
  ["/dictionaries/", join(ROOT, "assets/chromium/icu")],
];

async function script(file: string): Promise<string> {
  const source = await readFile(join(HERE, file), "utf8");
  const options = { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022, verbatimModuleSyntax: true };
  return ts.transpileModule(source, { compilerOptions: options }).outputText;
}

async function body(path: string): Promise<{ type: string; data: string | Buffer } | undefined> {
  if (path === "/") return { type: TYPES[".html"]!, data: await readFile(join(HERE, "index.html")) };
  const source = SCRIPTS[path];
  if (source) return { type: TYPES[".js"]!, data: await script(source) };
  for (const [prefix, dir] of MOUNTS) {
    if (!path.startsWith(prefix)) continue;
    const file = resolve(dir, path.slice(prefix.length));
    const type = TYPES[extname(file)];
    if (!file.startsWith(dir + sep) || !type) return undefined;
    return { type, data: await readFile(file) };
  }
  return undefined;
}

createServer(async (request, response) => {
  const path = decodeURIComponent(new URL(request.url ?? "/", "http://localhost").pathname);
  const found = await body(path).catch(() => undefined);
  const headers = { ...headersFor(path), "cache-control": "no-store" };
  if (!found) {
    response.writeHead(404, headers).end();
    return;
  }
  response.writeHead(200, { ...headers, "content-type": found.type }).end(found.data);
}).listen(PORT, "127.0.0.1");
