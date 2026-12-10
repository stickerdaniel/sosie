import type { IncomingMessage, ServerResponse } from "node:http";
import { request as upstreamRequest } from "node:https";

export type HoldMode = "before" | "body" | "drop";

export type Answer = { status: number; setCookies: string[]; at: number };

export type Held = {
  readonly route: string;
  reached: Promise<Answer>;
  terminal: Promise<"written" | "closed">;
  release(): void;
};

export type Seen = { method: string; path: string; at: number };

export type HoldOptions = { first?: number; edit?: (setCookies: string[]) => string[] };

type Rule = {
  route: string;
  mode: HoldMode;
  first: number;
  edit: ((setCookies: string[]) => string[]) | undefined;
  reached(answer: Answer): void;
  terminal(end: "written" | "closed"): void;
  waiting: Promise<void>;
  release(): void;
};

export class Proxy {
  readonly seen: Seen[] = [];
  readonly #rules: Rule[] = [];
  readonly #edits = new Map<string, (setCookies: string[]) => string[]>();
  #clients = 0;

  constructor(readonly upstream: number, readonly host: string, readonly ca: Buffer) {}

  hold(route: string, mode: HoldMode, { first = 0, edit }: HoldOptions = {}): Held {
    let reached!: (answer: Answer) => void;
    let terminal!: (end: "written" | "closed") => void;
    let release!: () => void;
    const rule: Rule = {
      route,
      mode,
      first,
      edit,
      reached: (answer) => reached(answer),
      terminal: (end) => terminal(end),
      waiting: new Promise((resolve) => (release = resolve)),
      release: () => release(),
    };
    const held: Held = {
      route,
      reached: new Promise((resolve) => (reached = resolve)),
      terminal: new Promise((resolve) => (terminal = resolve)),
      release: () => rule.release(),
    };
    this.#rules.push(rule);
    return held;
  }

  always(route: string, edit: ((setCookies: string[]) => string[]) | undefined): void {
    if (edit) this.#edits.set(route, edit);
    else this.#edits.delete(route);
  }

  reset(): void {
    for (const rule of this.#rules.splice(0)) rule.release();
    this.#edits.clear();
    this.seen.length = 0;
  }

  count(route: string): number {
    return this.seen.filter((entry) => entry.path === route).length;
  }

  auth(): Seen[] {
    return this.seen.filter((entry) => entry.path.startsWith("/auth/"));
  }

  #client(): string {
    const n = this.#clients++;
    return `198.18.${(n >> 8) & 255}.${n & 255}`;
  }

  handle = (request: IncomingMessage, response: ServerResponse): void => {
    const path = new URL(request.url ?? "/", "https://proxy").pathname;
    this.seen.push({ method: request.method ?? "", path, at: Date.now() });
    const index = this.#rules.findIndex((rule) => rule.route === path);
    const rule = index >= 0 ? this.#rules[index] : undefined;
    if (rule && rule.mode !== "drop") this.#rules.splice(index, 1);
    const edit = rule?.edit ?? this.#edits.get(path);
    let closed = false;
    response.on("close", () => {
      closed = !response.writableFinished;
      if (rule) rule.terminal(response.writableFinished ? "written" : "closed");
    });
    const outgoing = upstreamRequest(
      { host: "127.0.0.1", port: this.upstream, method: request.method, path: request.url, headers: { ...request.headers, host: this.host, "cf-connecting-ip": this.#client() }, ca: this.ca, agent: false },
      (answer) => {
        const parts: Buffer[] = [];
        answer.on("data", (part: Buffer) => parts.push(part));
        answer.on("end", () => {
          void (async () => {
            const raw: string[] = [];
            const setCookies: string[] = [];
            for (let at = 0; at < answer.rawHeaders.length; at += 2) {
              const name = answer.rawHeaders[at]!;
              const value = answer.rawHeaders[at + 1]!;
              if (name.toLowerCase() === "set-cookie") setCookies.push(value);
              else if (!/^(content-length|transfer-encoding|connection|keep-alive)$/i.test(name)) raw.push(name, value);
            }
            const cookies = edit ? edit(setCookies) : setCookies;
            for (const cookie of cookies) raw.push("Set-Cookie", cookie);
            const body = Buffer.concat(parts);
            raw.push("Content-Length", String(body.length));
            const status = answer.statusCode ?? 502;
            const report = { status, setCookies: cookies, at: Date.now() };
            if (!rule) {
              if (!closed) response.writeHead(status, raw).end(body);
              return;
            }
            if (rule.mode === "drop") {
              rule.reached(report);
              response.destroy();
              return;
            }
            if (rule.mode === "body") {
              if (closed) return rule.reached(report);
              response.writeHead(status, raw);
              response.flushHeaders();
              if (rule.first) response.write(body.subarray(0, rule.first));
              rule.reached(report);
              await rule.waiting;
              if (!response.destroyed) response.end(body.subarray(rule.first));
              return;
            }
            rule.reached(report);
            await rule.waiting;
            if (!response.destroyed) response.writeHead(status, raw).end(body);
          })();
        });
      },
    );
    outgoing.on("error", () => response.destroy());
    request.pipe(outgoing);
  };
}
