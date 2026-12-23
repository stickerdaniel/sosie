import { execFileSync } from "node:child_process";
import { createHash, X509Certificate } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
import type { ServerResponse } from "node:http";
import { createServer } from "node:https";
import { extname, join, normalize } from "node:path";
import { pathToFileURL } from "node:url";
import { brotliCompressSync, constants } from "node:zlib";
import { MODULE } from "../../tools/site-artifact.mjs";
import { headersFor, typeOf } from "./headers.ts";

export const PACE_PORT = 8790;
export const RECORDED = "tests/bench/recorded";
export const RECORD = join(RECORDED, "record.json");

export type Served = { encoding: string; type: string; body: string };

export type Observed = { url: string; status: number; type: string; encoding: string; cacheControl: string; csp: string; wire: number; decoded: number; sha256: string };

export type Record =
  | { mode: "preview"; run: number; digest: string; head: string; merge: string; roots: string[]; files: { [path: string]: Served }; observed: Observed[] }
  | { mode: "calibrate"; base: string; quality: number; live: number; chosen: number; difference: number };

export type Wire = { [path: string]: { encoding: string; bytes: number; done: boolean } };


const COMPRESSED = new Set([".html", ".js", ".wasm", ".ttf", ".ttc"]);

export const brotli = (bytes: Uint8Array, quality: number) =>
  brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: quality, [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length } });

export const PACE_TLS = ".pace-tls";

export function certificate(dir = PACE_TLS): { key: Buffer; cert: Buffer; spki: string } {
  const [key, cert] = [join(dir, "key.pem"), join(dir, "cert.pem")];
  const valid = existsSync(cert) && Date.parse(new X509Certificate(readFileSync(cert)).validTo) > Date.now() + 3_600_000;
  if (!valid) {
    mkdirSync(dir, { recursive: true });
    execFileSync("openssl", [
      "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "30", "-subj", "/CN=sosie pace",
      "-addext", "subjectAltName=IP:127.0.0.1", "-keyout", key, "-out", cert,
    ], { stdio: "ignore" });
  }
  const pem = readFileSync(cert);
  const spki = createHash("sha256").update(new X509Certificate(pem).publicKey.export({ type: "spki", format: "der" })).digest("base64");
  return { key: readFileSync(key), cert: pem, spki };
}

async function paced(response: ServerResponse, body: Uint8Array, mbps: number, done: () => void): Promise<void> {
  const chunk = 16_384;
  const start = Date.now();
  for (let at = 0; at < body.length; at += chunk) {
    const due = start + ((at + chunk) * 8) / (mbps * 1000) - Date.now();
    if (due > 0) await new Promise((resolve) => setTimeout(resolve, due));
    if (response.destroyed) return;
    response.write(body.subarray(at, at + chunk));
  }
  response.end(done);
}

export function serve(pages: string, port = PACE_PORT): void {
  const record: Record | undefined = existsSync(RECORD) ? JSON.parse(readFileSync(RECORD, "utf8")) : undefined;
  const compressed = new Map<string, Uint8Array>();
  const pace = { mbps: 10, rttMs: 40 };
  let wire: Wire = {};

  createServer(certificate(), (request, response) => {
    const url = new URL(request.url ?? "/", "https://127.0.0.1");
    if (url.pathname === "/__pace") {
      pace.mbps = Number(url.searchParams.get("mbps") ?? pace.mbps);
      pace.rttMs = Number(url.searchParams.get("rtt") ?? pace.rttMs);
      response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(pace));
      return;
    }
    if (url.pathname === "/__pace/reset") {
      wire = {};
      response.writeHead(204).end();
      return;
    }
    if (url.pathname === "/__pace/wire") {
      response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(wire));
      if (!url.searchParams.has("peek")) wire = {};
      return;
    }
    const resolved = normalize(join(pages, url.pathname));
    const file = url.pathname.endsWith("/") ? join(resolved, "index.html") : resolved;
    if (!file.startsWith(pages) || !existsSync(file) || statSync(file).isDirectory()) {
      response.writeHead(404).end();
      return;
    }
    const accepts = String(request.headers["accept-encoding"] ?? "");
    const ext = extname(file);
    const recorded = record?.mode === "preview" ? record.files[url.pathname] : undefined;
    if (record?.mode === "preview" && url.pathname.startsWith("/demo/") && !recorded) {
      response.writeHead(500).end(`${url.pathname} has no recorded preview payload in ${RECORD}`);
      return;
    }
    let body: Uint8Array = readFileSync(file);
    let encoding = "identity";
    let type = typeOf(url.pathname, file);
    if (recorded) {
      if (recorded.encoding !== "identity" && !accepts.includes(recorded.encoding)) {
        response.writeHead(500).end(`${url.pathname} was recorded as ${recorded.encoding}, and the request accepts ${accepts}`);
        return;
      }
      body = readFileSync(join(RECORDED, recorded.body));
      encoding = recorded.encoding;
      type = recorded.type;
    } else if (record?.mode === "calibrate" && COMPRESSED.has(ext) && accepts.includes("br")) {
      const cached = compressed.get(file) ?? brotli(body, MODULE.test(url.pathname.slice(1)) ? 11 : record.quality);
      compressed.set(file, cached);
      body = cached;
      encoding = "br";
    }
    const entry = { encoding, bytes: body.length, done: false };
    wire[url.pathname] = entry;
    const headers = { ...headersFor(url.pathname), "content-type": type, "content-length": String(body.length), ...(encoding === "identity" ? {} : { "content-encoding": encoding }) };
    setTimeout(() => {
      response.writeHead(200, headers);
      void paced(response, body, pace.mbps, () => (entry.done = true));
    }, pace.rttMs);
  }).listen(port, "127.0.0.1", () => console.log(`pace: https://127.0.0.1:${port}, ${record?.mode ?? "no record, identity"}`));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) serve(join(process.cwd(), process.argv[2] ?? ".pages"));
