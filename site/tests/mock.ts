import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { createServer as http, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { createServer as https } from "node:https";
import type { AddressInfo, Socket } from "node:net";
import { tmpdir } from "node:os";
import { extname, join, normalize } from "node:path";
import { test as base, expect, type BrowserServer } from "@playwright/test";
import { variant } from "../plugins/demo.ts";
import { headersFor, siteHeaders, typeOf, TYPES } from "./headers.ts";

const MiB = 1 << 20;

export const RENDERED = { timeout: 30_000 };

export const HOSTS = ["api.github.com:443", "avatars.githubusercontent.com:443"];
export const EXPOSE = { "access-control-allow-origin": "*", "access-control-expose-headers": "X-RateLimit-Remaining, X-RateLimit-Reset, Retry-After" };

export type Body = { text: string } | { base64: string } | { filler: number };

export type Exchange = {
  method: "GET" | "POST";
  url: string;
  accept: string;
  requestBody: string | null;
  status: number;
  headers: Record<string, string>;
  body: Body;
};

export type Seen = { method: string; url: string; headers: IncomingMessage["headers"]; body: string };

export type Handler = (request: Seen, response: ServerResponse, mismatch: (what: string) => void) => void;

export function bytes(body: Body): Buffer {
  if ("text" in body) return Buffer.from(body.text, "utf8");
  if ("base64" in body) return Buffer.from(body.base64, "base64");
  return Buffer.from(`"${"x".repeat(body.filler - 2)}"`, "utf8");
}

export function stream(response: ServerResponse, total: number, bitsPerSecond?: number): void {
  response.writeHead(200, { ...EXPOSE, "content-type": "application/json" });
  const chunk = Buffer.alloc(bitsPerSecond ? 16_384 : MiB, 0x20);
  const start = Date.now();
  let sent = 0;
  let stopped = false;
  const closed = once(response, "close").then(() => (stopped = true));
  void (async () => {
    while (!stopped && sent < total) {
      sent += chunk.length;
      if (bitsPerSecond) {
        const due = start + (sent * 8 * 1000) / bitsPerSecond - Date.now();
        if (due > 0) await new Promise((resolve) => setTimeout(resolve, due));
      }
      if (!response.write(chunk)) await Promise.race([once(response, "drain"), closed]);
    }
    response.end();
  })();
}

export function sequence(exchanges: readonly Exchange[], { chunked = false } = {}): Handler & { next(): number } {
  let next = 0;
  const handler: Handler = (request, response, mismatch) => {
    const want = exchanges[next];
    const matches =
      want !== undefined &&
      request.method === want.method &&
      request.url === want.url &&
      request.headers.accept === want.accept &&
      request.body === (want.requestBody ?? "") &&
      (want.method !== "POST" || request.headers["content-type"] === "application/json");
    if (!matches) {
      mismatch(`${request.method} ${request.url} accept=${request.headers.accept} as exchange ${next + 1}, want ${want ? `${want.method} ${want.url} accept=${want.accept}` : "none"}`);
      return;
    }
    next += 1;
    response.writeHead(want.status, { ...EXPOSE, ...want.headers });
    if (chunked) {
      response.write(bytes(want.body));
      response.end();
    } else {
      response.end(bytes(want.body));
    }
  };
  return Object.assign(handler, { next: () => next });
}

export type Mock = {
  proxy: string;
  listener: string;
  control: string;
  demo: string;
  demoHits: string[];
  heldClosed: string[];
  refused: string[];
  mismatches: string[];
  preflights: string[];
  requests: Seen[];
  listenerHits: string[];
  closed: string[];
  handle(handler?: Handler): void;
  hold(path: string, options: { firstBytes: number }): Hold;
  fail(path: string): void;
  forget(): void;
};

function listen(server: Server): Promise<number> {
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve((server.address() as AddressInfo).port)));
}

function certificate(dir: string): { key: Buffer; cert: Buffer } {
  const key = join(dir, "key.pem");
  const cert = join(dir, "cert.pem");
  execFileSync("openssl", [
    "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=sosie mock",
    "-addext", "subjectAltName=DNS:api.github.com,DNS:avatars.githubusercontent.com,IP:127.0.0.1",
    "-keyout", key, "-out", cert,
  ], { stdio: "ignore" });
  return { key: readFileSync(key), cert: readFileSync(cert) };
}

function received(request: IncomingMessage): Promise<Seen> {
  return new Promise((resolve) => {
    const parts: Buffer[] = [];
    request.on("data", (part: Buffer) => parts.push(part));
    request.on("end", () =>
      resolve({
        method: request.method ?? "",
        url: `https://${request.headers.host}${request.url}`,
        headers: request.headers,
        body: Buffer.concat(parts).toString("utf8"),
      }),
    );
  });
}

export type Hold = { reached: Promise<void>; closed: Promise<void>; release(): void };

export const HELD = { pack: "/demo/faults/held.ttf", long: "/demo/faults/held-long.ttf", module: "/demo/faults/held.wasm" } as const;
const HELD_BYTES = 65_536;

function pageFile(root: string, path: string): string | undefined {
  const resolved = normalize(join(root, path));
  if (!resolved.startsWith(root)) return undefined;
  for (const file of [path.endsWith("/") ? join(resolved, "index.html") : resolved, `${resolved}.html`]) {
    if (existsSync(file) && statSync(file).isFile()) return file;
  }
  return undefined;
}

export async function startMock(pages: string, on = pages): Promise<Mock & { close(): Promise<void> }> {
  const dir = mkdtempSync(join(tmpdir(), "sosie-mock-"));
  const tls = certificate(dir);
  const unhandled: Handler = (request, _response, mismatch) => mismatch(`${request.method} ${request.url} with no handler`);
  let handler = unhandled;
  const mock: Mock = {
    proxy: "",
    listener: "",
    control: "",
    demo: "",
    demoHits: [],
    heldClosed: [],
    refused: [],
    mismatches: [],
    preflights: [],
    requests: [],
    listenerHits: [],
    closed: [],
    handle: (next) => {
      handler = next ?? unhandled;
    },
    hold: (path, { firstBytes }) => {
      let reached = () => undefined as void;
      let closed = () => undefined as void;
      let rest: (() => void) | undefined;
      let released = false;
      const release = () => {
        released = true;
        rest?.();
      };
      holds.set(path, { firstBytes, reached: () => reached(), closed: () => closed(), held: (finish) => (released ? finish() : (rest = finish)) });
      return { reached: new Promise((resolve) => (reached = resolve)), closed: new Promise((resolve) => (closed = resolve)), release };
    },
    fail: (path) => {
      failing.add(path);
    },
    forget: () => {
      holds.clear();
      failing.clear();
    },
  };
  const holds = new Map<string, { firstBytes: number; reached(): void; closed(): void; held(finish: () => void): void }>();
  const failing = new Set<string>();
  const github = https(tls, (request, response) => {
    if (request.method === "OPTIONS" && request.headers["access-control-request-method"]) {
      mock.preflights.push(`https://${request.headers.host}${request.url}`);
      response.writeHead(204, { "access-control-allow-origin": "*", "access-control-allow-methods": "GET, POST", "access-control-allow-headers": "Authorization, Content-Type" }).end();
      return;
    }
    response.on("close", () => {
      if (!response.writableFinished) mock.closed.push(`https://${request.headers.host}${request.url}`);
    });
    void received(request).then((seen) => {
      mock.requests.push(seen);
      handler(seen, response, (what) => {
        mock.mismatches.push(what);
        response.writeHead(598, EXPOSE).end();
      });
    });
  });
  const proxy = http((request, response) => {
    mock.refused.push(`${request.method} ${request.url}`);
    response.writeHead(403).end();
  });
  proxy.on("connect", (request, socket) => {
    if (!HOSTS.includes(request.url ?? "")) {
      mock.refused.push(`CONNECT ${request.url}`);
      socket.end("HTTP/1.1 403 Forbidden\r\n\r\n");
      return;
    }
    socket.write("HTTP/1.1 200 Connection Established\r\n\r\n");
    github.emit("connection", socket);
  });
  const listener = https(tls, (request, response) => {
    mock.listenerHits.push(`${request.method} ${request.url}`);
    response.writeHead(200, EXPOSE).end("{}");
  });
  const listenerPort = await listen(listener);
  mock.listener = `https://127.0.0.1:${listenerPort}`;
  const csp = siteHeaders()["content-security-policy"]!.replace("connect-src 'self'", `connect-src 'self' ${mock.listener}`);
  const control = http((request, response) => {
    const path = normalize(join(pages, new URL(request.url ?? "/", "http://x").pathname));
    const file = path.endsWith("/") ? join(path, "index.html") : path;
    if (!file.startsWith(join(pages, "replay-test")) || !existsSync(file) || statSync(file).isDirectory()) {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream", "content-security-policy": csp }).end(readFileSync(file));
  });
  const held: Record<string, string> = { [HELD.pack]: "demo/NotoColorEmoji", [HELD.long]: "demo/NotoColorEmoji", [HELD.module]: "demo/sosie_web" };
  const demo = http((request, response) => {
    const path = new URL(request.url ?? "/", "http://x").pathname;
    mock.demoHits.push(path);
    const prefix = held[path];
    if (prefix) {
      const dir = join(pages, "demo");
      const name = readdirSync(dir).find((file) => `demo/${file}`.startsWith(`${prefix}.`));
      if (!name) throw new Error(`no ${prefix}.* in ${dir}`);
      const source = readFileSync(join(dir, name));
      response.on("close", () => mock.heldClosed.push(path));
      const long = path === HELD.long;
      response.writeHead(200, { ...headersFor(path), "content-type": typeOf(path, name), "content-length": String(source.length + (long ? HELD_BYTES : 0)) });
      response.write(long ? Buffer.concat([source, Buffer.alloc(64)]) : source.subarray(0, HELD_BYTES));
      return;
    }
    const fixture = path.startsWith("/demo-test/") || path.startsWith("/demo/faults/");
    const file = pageFile(fixture ? pages : on, path);
    if (!file) {
      response.writeHead(404).end();
      return;
    }
    if (failing.delete(path)) {
      response.writeHead(404).end();
      return;
    }
    const body = readFileSync(file);
    const hold = holds.get(path);
    if (hold) {
      holds.delete(path);
      response.on("close", () => hold.closed());
      response.writeHead(200, { ...headersFor(path), "content-type": typeOf(path, file), "content-length": String(body.length) });
      response.write(body.subarray(0, hold.firstBytes), () => {
        hold.reached();
        hold.held(() => response.end(body.subarray(hold.firstBytes)));
      });
      return;
    }
    response.writeHead(200, { ...headersFor(path), "content-type": typeOf(path, file) }).end(body);
  });
  mock.demo = `http://127.0.0.1:${await listen(demo)}`;
  mock.proxy = `http://127.0.0.1:${await listen(proxy)}`;
  mock.control = `http://127.0.0.1:${await listen(control)}`;
  await listen(github);
  const servers = [github, proxy, listener, control, demo];
  const sockets = new Set<Socket>();
  for (const server of servers) {
    server.on("connection", (socket: Socket) => {
      sockets.add(socket);
      socket.on("close", () => sockets.delete(socket));
    });
  }
  return Object.assign(mock, {
    close: async () => {
      for (const server of servers) server.closeAllConnections();
      for (const socket of sockets) socket.destroy();
      await Promise.all(servers.map((server) => new Promise((resolve) => server.close(resolve))));
      rmSync(dir, { recursive: true, force: true });
    },
  });
}

export const test = base.extend<{ mock: Mock }, { server: Mock & { close(): Promise<void> }; browserServer: BrowserServer }>({
  server: [
    async ({}, use) => {
      const server = await startMock(join(process.cwd(), ".pages"), join(process.cwd(), variant(process.cwd(), "on").staged));
      await use(server);
      await server.close();
    },
    { scope: "worker" },
  ],
  browserServer: [
    async ({ playwright, browserName, server }, use) => {
      const launched = await playwright[browserName].launchServer({ proxy: { server: server.proxy, bypass: "127.0.0.1" } });
      await use(launched);
      await launched.kill();
    },
    { scope: "worker" },
  ],
  browser: [
    async ({ playwright, browserName, browserServer }, use) => {
      await use(await playwright[browserName].connect(browserServer.wsEndpoint()));
    },
    { scope: "worker" },
  ],
  ignoreHTTPSErrors: true,
  mock: [
    async ({ server }, use) => {
      for (const list of [server.refused, server.mismatches, server.preflights, server.requests, server.listenerHits, server.closed, server.demoHits, server.heldClosed]) list.length = 0;
      server.handle();
      server.forget();
      await use(server);
      expect(server.refused, "requests the test proxy refused").toEqual([]);
    },
    { auto: true },
  ],
});

export { expect };
