import { documentJar } from "../../src/lib/auth/jar.ts";
import { holder } from "../../src/lib/auth/lock.ts";
import { type Route, sender, type Sent } from "../../src/lib/auth/request.ts";

const life = new AbortController();
const send = sender(life.signal);
const hold = holder(navigator.locks, life.signal);
const jar = documentJar();
const shows: boolean[] = [];

addEventListener("pagehide", () => life.abort());
addEventListener("pageshow", (event) => shows.push(event.persisted));

const summary = (sent: Sent) => (sent.kind === "answer" ? { kind: sent.kind, status: sent.status, body: sent.body } : sent);

const g1 = {
  identity: crypto.randomUUID(),
  shows,
  run: (route: Route, body: Record<string, unknown>) => hold(async () => summary(await send(route, body))),
  writeOut: () => jar.writeOut(),
  writeTry: (attempt: string) => jar.writeTry(attempt),
  read: () => jar.read(),
  successor: (exchange: { code: string; verifier: string; attempt: string } | undefined) =>
    hold(async () => {
      jar.writeOut();
      jar.forget();
      const logout = summary(await send("/auth/logout", {}));
      if (!exchange) return { logout };
      jar.writeTry(exchange.attempt);
      return { logout, exchange: summary(await send("/auth/exchange", exchange)) };
    }),
};

Object.assign(globalThis, { g1 });
document.body.dataset.ready = "true";
