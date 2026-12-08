import { type Controller, createController } from "./controller.ts";
import { documentJar } from "./jar.ts";
import { sender } from "./request.ts";

const CHANNEL = "sosie-auth";

let controller: Controller | undefined;

async function hash(token: string): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(token)));
  return [...digest.subarray(0, 8)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

function channel() {
  if (typeof BroadcastChannel !== "function") return undefined;
  const open = new BroadcastChannel(CHANNEL);
  return {
    post: () => open.postMessage({ type: "changed" }),
    listen: (handler: () => void) => open.addEventListener("message", handler),
  };
}

export function auth(): Controller {
  controller ??= createController({
    jar: documentJar(),
    locks: typeof navigator !== "undefined" && navigator.locks && typeof crypto?.subtle?.digest === "function" ? navigator.locks : undefined,
    sender,
    storage: () => sessionStorage,
    random: (bytes) => crypto.getRandomValues(new Uint8Array(bytes)),
    digest: (data) => crypto.subtle.digest("SHA-256", data),
    hash,
    channel: channel(),
    places: {
      origin: location.origin,
      here: () => new URL(location.href),
      rewrite: (url) => history.replaceState(history.state, "", url),
      replace: (url) => location.replace(url),
      assign: (url) => location.assign(url),
    },
    now: () => Date.now(),
  });
  return controller;
}

export function startAuth(): void {
  const tab = auth();
  addEventListener("pagehide", () => tab.pagehide());
  addEventListener("pageshow", (event) => tab.pageshow(event.persisted));
  document.addEventListener("visibilitychange", () => tab.visible());
  tab.start();
}
