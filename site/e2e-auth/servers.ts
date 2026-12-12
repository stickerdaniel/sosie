import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer as http, type Server } from "node:http";
import { createServer as https } from "node:https";
import type { AddressInfo, Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ADMISSION } from "../auth/app.ts";
import { Proxy } from "./proxy.ts";
import { SECRET, Stub } from "./stub.ts";

export const STAGED = ".pages-auth";
export const STAGED_OFF = ".pages-auth-off";
export const KEY = Buffer.from(Array.from({ length: 32 }, (_, i) => (i * 53 + 7) & 255)).toString("base64");

export type Servers = { origin: string; stub: Stub; proxy: Proxy; wrangler: string; budget(count?: number): Promise<void>; close(): Promise<void> };

const PER_MINUTE = ADMISSION.perMinute - 2;

function certificate(dir: string): { key: string; cert: string } {
  const key = join(dir, "key.pem");
  const cert = join(dir, "cert.pem");
  execFileSync("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1", "-keyout", key, "-out", cert], { stdio: "ignore" });
  return { key, cert };
}

function listen(server: Server, port = 0): Promise<number> {
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", () => resolve((server.address() as AddressInfo).port));
  });
}

const clientId = () => (JSON.parse(readFileSync("auth.json", "utf8")) as { clientId: string }).clientId;

const READY = /Ready on (https:\/\/127\.0\.0\.1:\d+)/;

async function healthy(url: string, ca: Buffer): Promise<boolean> {
  const { request } = await import("node:https");
  return new Promise((resolve) => {
    const probe = request(url, { ca, agent: false }, (answer) => {
      answer.resume();
      resolve(answer.statusCode === 200);
    });
    probe.on("error", () => resolve(false));
    probe.end();
  });
}

async function ready(child: ChildProcess, ca: Buffer, log: () => string): Promise<URL> {
  const deadline = Date.now() + 60_000;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) throw new Error(`wrangler exited with ${child.exitCode}:\n${log()}`);
    const announced = READY.exec(log())?.[1];
    if (announced && (await healthy(`${announced}/auth/health`, ca))) return new URL(announced);
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  throw new Error(`wrangler did not answer /auth/health:\n${log()}`);
}

export async function startServers(staged = STAGED): Promise<Servers> {
  const dir = mkdtempSync(join(tmpdir(), "sosie-auth-"));
  const paths = certificate(dir);
  const tls = { key: readFileSync(paths.key), cert: readFileSync(paths.cert) };
  const front = https(tls);
  const port = await listen(front);
  const origin = `https://127.0.0.1:${port}`;
  const stub = new Stub(clientId(), `${origin}/`);
  const stubHttp = http(stub.handle);
  const stubHttps = https(tls, stub.handle);
  const api = await listen(stubHttp);
  const authorize = await listen(stubHttps);

  const bindings = {
    AUTH_ORIGIN: origin,
    GITHUB_AUTHORIZE_URL: `https://127.0.0.1:${authorize}/login/oauth/authorize`,
    GITHUB_TOKEN_URL: `http://127.0.0.1:${api}/login/oauth/access_token`,
    GITHUB_API: `http://127.0.0.1:${api}`,
    GITHUB_CLIENT_SECRET: SECRET,
    AUTH_COOKIE_KEY: KEY,
  };
  let output = "";
  const child = spawn(
    "npx",
    [
      "wrangler", "pages", "dev", staged, "--ip", "127.0.0.1", "--port", "0", "--inspector-port", "0",
      "--local-protocol", "https", "--https-key-path", paths.key, "--https-cert-path", paths.cert,
      "--persist-to", join(dir, "state"), "--show-interactive-dev-session=false", "--log-level", "info",
      ...Object.entries(bindings).flatMap(([name, value]) => ["--binding", `${name}=${value}`]),
    ],
    { env: { ...process.env, WRANGLER_SEND_METRICS: "false", FORCE_COLOR: "0" }, stdio: ["ignore", "pipe", "pipe"], detached: true },
  );
  child.stdout?.on("data", (part: Buffer) => (output += part.toString()));
  child.stderr?.on("data", (part: Buffer) => (output += part.toString()));
  const wrangler = await ready(child, tls.cert, () => output);
  const proxy = new Proxy(Number(wrangler.port), `127.0.0.1:${port}`, tls.cert);
  front.on("request", proxy.handle);

  const sockets = new Set<Socket>();
  for (const server of [front, stubHttp, stubHttps]) {
    server.on("connection", (socket: Socket) => {
      sockets.add(socket);
      socket.on("close", () => sockets.delete(socket));
    });
  }
  const spent = new Map<number, number>();
  return {
    origin,
    stub,
    proxy,
    wrangler: wrangler.origin,
    budget: async (count = 1) => {
      for (;;) {
        const minute = Math.floor(Date.now() / 60_000);
        const used = spent.get(minute) ?? 0;
        if (used + count <= PER_MINUTE) {
          spent.set(minute, used + count);
          return;
        }
        await new Promise((resolve) => setTimeout(resolve, (minute + 1) * 60_000 - Date.now() + 500));
      }
    },
    close: async () => {
      for (const release of stub.held.splice(0)) release();
      proxy.reset();
      for (const socket of sockets) socket.destroy();
      await Promise.all([front, stubHttp, stubHttps].map((server) => new Promise((resolve) => server.close(resolve))));
      if (child.pid) {
        try {
          process.kill(-child.pid, "SIGTERM");
        } catch {
          child.kill("SIGTERM");
        }
      }
      rmSync(dir, { recursive: true, force: true });
    },
  };
}
