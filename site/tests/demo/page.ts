import * as glue from "../../static/wasm/sosie_web.js";
import { byPack, type Assets, type DemoUrl, type PackFile } from "../../src/lib/sosie/assets.ts";
import { ASSETS } from "../../src/lib/sosie/assets.gen.ts";
import { demo, type Demo, type Redrawn, type Shown } from "../../src/lib/sosie/client.ts";
import { drawFirst, painter, type Painter } from "../../src/lib/sosie/draw.ts";
import { loadPacks } from "../../src/lib/sosie/fonts.ts";
import type { JobWorker } from "../../src/lib/sosie/cooldown.ts";
import { fields, type Drawn, type Fallback, type FromWorker, type Progress, type ToWorker, type View } from "../../src/lib/sosie/job.ts";
import { loadModule, type Sosie } from "../../src/lib/sosie/load.ts";

export type Setup = {
  now?: number;
  frozen?: boolean;
  firstMessageMs?: number;
  moduleMs?: number;
  worker?: DemoUrl;
  wasm?: DemoUrl;
  packs?: Partial<Record<PackFile, DemoUrl>>;
  holdBudget?: boolean;
  breaks?: "spawn" | "post";
};

export type Summary = {
  kind: Redrawn["kind"];
  resolved?: string;
  fetches?: number;
  sha256?: string;
  bytes?: number;
  pixels?: { width: number; height: number };
  decoded?: { width: number; height: number };
  view?: View;
  warnings?: string[];
  wasmBytes?: number;
  fallback?: { text: string; file: PackFile; reason: string; code: string };
  error?: { code: string; message: string; waitSeconds?: number | undefined; remaining?: number | undefined; reset?: number | undefined };
};

const hex = (digest: ArrayBuffer) => Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");

async function summary(shown: Redrawn): Promise<Summary> {
  switch (shown.kind) {
    case "image": {
      const { png, pixels, view, warnings, wasmBytes } = shown.image;
      const buffer = await png.arrayBuffer();
      const img = new Image();
      img.id = "shown";
      img.src = URL.createObjectURL(png);
      await img.decode();
      document.getElementById("shown")?.replaceWith(img);
      return {
        kind: "image",
        resolved: shown.resolved,
        fetches: shown.counts.fetches,
        sha256: hex(await crypto.subtle.digest("SHA-256", buffer)),
        bytes: buffer.byteLength,
        pixels,
        decoded: { width: img.naturalWidth, height: img.naturalHeight },
        view,
        warnings: warnings.map((w) => `${w.code}:${w.element}`),
        wasmBytes,
      };
    }
    case "text":
      return { kind: "text", resolved: shown.resolved, fetches: shown.counts.fetches, fallback: shown.fallback };
    case "error": {
      const { code, message, waitSeconds, remaining, reset } = shown.error;
      return { kind: "error", fetches: shown.counts.fetches, error: { code, message, waitSeconds, remaining, reset } };
    }
    default:
      return { kind: shown.kind };
  }
}

function assets(setup: Setup): Assets {
  const packs = byPack((file) => ({ ...ASSETS.packs[file], url: setup.packs?.[file] ?? ASSETS.packs[file].url }));
  const wasm = setup.wasm ? { ...ASSETS.wasm, url: setup.wasm } : ASSETS.wasm;
  return { ...ASSETS, worker: setup.worker ?? ASSETS.worker, wasm, packs };
}

class BudgetHeld implements JobWorker {
  private readonly listeners: Array<(event: MessageEvent<FromWorker>) => void> = [];

  constructor(
    private readonly worker: Worker,
    private readonly session: Session,
  ) {
    worker.addEventListener("message", (event: MessageEvent<FromWorker>) => {
      if (this.session.holding && "budget" in event.data) this.session.held.push(() => this.deliver(event));
      else this.deliver(event);
    });
  }

  private deliver(event: MessageEvent<FromWorker>): void {
    for (const listener of this.listeners) listener(event);
  }

  postMessage(message: ToWorker): void {
    this.worker.postMessage(message);
  }

  addEventListener(type: "message", listener: (event: MessageEvent<FromWorker>) => void): void;
  addEventListener(type: "error" | "messageerror", listener: (event: Event) => void): void;
  addEventListener(type: "message" | "error" | "messageerror", listener: (event: MessageEvent<FromWorker>) => void): void {
    if (type === "message") this.listeners.push(listener);
    else this.worker.addEventListener(type, listener as (event: Event) => void);
  }

  terminate(): void {
    this.worker.terminate();
  }
}

class PostThrows implements JobWorker {
  constructor(private readonly worker: Worker) {}

  postMessage(): void {
    throw new DOMException("the message could not be cloned", "DataCloneError");
  }

  addEventListener(type: "message", listener: (event: MessageEvent<FromWorker>) => void): void;
  addEventListener(type: "error" | "messageerror", listener: (event: Event) => void): void;
  addEventListener(type: "message" | "error" | "messageerror", listener: (event: MessageEvent<FromWorker>) => void): void {
    this.worker.addEventListener(type, listener as (event: Event) => void);
  }

  terminate(): void {
    this.worker.terminate();
  }
}

class Session {
  holding = false;
  held: Array<() => void> = [];
  now: number;
  progress: Progress[][] = [];
  spawned = 0;
  readonly demo: Demo;
  readonly pending: Array<Promise<Summary>> = [];

  constructor(setup: Setup) {
    this.now = setup.now ?? Date.now();
    const chosen = assets(setup);
    this.demo = demo({
      assets: chosen,
      clock: { now: () => this.now },
      frozen: setup.frozen ?? false,
      ...(setup.firstMessageMs === undefined ? {} : { firstMessageMs: setup.firstMessageMs }),
      ...(setup.moduleMs === undefined ? {} : { moduleMs: setup.moduleMs }),
      spawn: () => {
        this.spawned += 1;
        if (setup.breaks === "spawn") throw new DOMException("worker blocked", "SecurityError");
        const worker = new Worker(chosen.worker, { type: "module" });
        if (setup.breaks === "post") return new PostThrows(worker);
        return setup.holdBudget ? new BudgetHeld(worker, this) : worker;
      },
    });
  }

  start(link: string, view: View): number {
    const seen: Progress[] = [];
    this.progress.push(seen);
    this.pending.push(this.demo.submit(link, view, (p) => seen.push(p)).then(summary));
    return this.pending.length - 1;
  }

  redraw(view: View): number {
    this.progress.push([]);
    this.pending.push(this.demo.redraw(view).then(summary));
    return this.pending.length - 1;
  }

  result(index: number): Promise<Summary> {
    return this.pending[index]!;
  }

  release(): void {
    const held = this.held;
    this.held = [];
    for (const deliver of held) deliver();
  }
}

function legacy(link: string, nowMs: number, partial: boolean): Promise<FromWorker[]> {
  const worker = new Worker("/replay-test/link-worker.js", { type: "module" });
  const seen: FromWorker[] = [];
  return new Promise((resolve) => {
    worker.addEventListener("message", ({ data }: MessageEvent<FromWorker>) => {
      seen.push(data);
      if ("budget" in data) worker.postMessage({ jobId: 1, decision: "go" } satisfies ToWorker);
      if ("result" in data) {
        setTimeout(() => {
          worker.terminate();
          resolve(seen);
        }, 250);
      }
    });
    worker.postMessage({ jobId: 1, link, nowMs, partial, frozen: true } satisfies ToWorker);
  });
}

let session: Session | undefined;

const epoch = () => performance.timeOrigin + performance.now();

function frames(): { stop(): Promise<number[]> } {
  const times = [epoch()];
  let running = true;
  const tick = () => {
    times.push(epoch());
    if (running) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  return {
    async stop() {
      running = false;
      await new Promise((resolve) => requestAnimationFrame(resolve));
      times.push(epoch());
      return times;
    },
  };
}

function worstGap(times: number[], from = -Infinity, to = Infinity): number {
  let worst = 0;
  for (let i = 1; i < times.length; i += 1) {
    const [before, after] = [times[i - 1]!, times[i]!];
    if (before < to && after > from) worst = Math.max(worst, after - before);
  }
  return worst;
}

function held<T>(): { promise: Promise<T>; release(value: T): void } {
  let release!: (value: T) => void;
  const promise = new Promise<T>((resolve) => (release = resolve));
  return { promise, release };
}

async function emojiBytes(): Promise<Uint8Array> {
  return new Uint8Array(await (await fetch(ASSETS.packs["NotoColorEmoji.ttf"].url)).arrayBuffer());
}

const okResponse = (bytes: Uint8Array) => Promise.resolve(new Response(bytes.slice()));

const seams = {
  async stopDuringDigest(): Promise<{ outcome: unknown; registered: number }> {
    const bytes = await emojiBytes();
    const digest = held<ArrayBuffer>();
    const stop = new AbortController();
    let registered = 0;
    let digesting!: (bytes: Uint8Array<ArrayBuffer>) => void;
    const started = new Promise<Uint8Array<ArrayBuffer>>((resolve) => (digesting = resolve));
    const run = loadPacks(["NotoColorEmoji.ttf"], ASSETS, {
      fetch: () => okResponse(bytes),
      digest: (b) => {
        digesting(b);
        return digest.promise;
      },
      register: () => {
        registered += 1;
        return undefined;
      },
      signal: stop.signal,
      onProgress: () => undefined,
    });
    const hashed = await started;
    stop.abort();
    digest.release(await crypto.subtle.digest("SHA-256", hashed));
    return { outcome: await run, registered };
  },

  async stopDuringDigestDrawn(): Promise<{ drawn: Drawn; renders: number; registered: number }> {
    const bytes = await emojiBytes();
    const digest = held<ArrayBuffer>();
    const stop = new AbortController();
    let renders = 0;
    let registered = 0;
    let digesting!: (bytes: Uint8Array<ArrayBuffer>) => void;
    const started = new Promise<Uint8Array<ArrayBuffer>>((resolve) => (digesting = resolve));
    const painter: Painter = {
      text: () => "plain text",
      packs: () => ["NotoColorEmoji.ttf"],
      register: () => {
        registered += 1;
        return undefined;
      },
      render: (_r, view) => {
        renders += 1;
        return { kind: "image", png: new ArrayBuffer(0), pixels: { width: 0, height: 0 }, view, warnings: [], wasmBytes: 0 };
      },
      fail: (error) => ({ code: "thrown", message: String(error), sosieError: false }),
    };
    const run = drawFirst(painter, new Uint8Array(), { view: { theme: "light", width: 390 }, assets: ASSETS }, {
      fetch: () => okResponse(bytes),
      digest: (b) => {
        digesting(b);
        return digest.promise;
      },
      signal: stop.signal,
      phase: { value: "packs" },
      progress: () => undefined,
    });
    const hashed = await started;
    stop.abort();
    digest.release(await crypto.subtle.digest("SHA-256", hashed));
    return { drawn: await run, renders, registered };
  },

  async stopBetweenPacks(): Promise<{ outcome: unknown; fetched: string[] }> {
    const stop = new AbortController();
    const fetched: string[] = [];
    const outcome = await loadPacks(["NotoSansArabic-Regular.ttf", "NotoSansHebrew-Regular.ttf"], ASSETS, {
      fetch: (url, init) => {
        fetched.push(url);
        return fetch(url, init);
      },
      digest: (b) => crypto.subtle.digest("SHA-256", b),
      register: () => {
        stop.abort();
        return undefined;
      },
      signal: stop.signal,
      onProgress: () => undefined,
    });
    return { outcome, fetched };
  },

  async drawResolved(resolved: string, view: View, missing?: PackFile): Promise<{ kind: Drawn["kind"]; sha256?: string; code?: string; fallback?: Fallback; fetched: string[] }> {
    const { sosie, memory } = await loadModule(() => Promise.resolve(glue satisfies Sosie), ASSETS.wasm.url);
    const fetched: string[] = [];
    const drawn = await drawFirst(painter(sosie, memory, (error) => fields(error, sosie)), new TextEncoder().encode(resolved), { view, assets: ASSETS }, {
      fetch: (url, init) => {
        fetched.push(url);
        return missing && url === ASSETS.packs[missing].url ? Promise.resolve(new Response(null, { status: 404 })) : fetch(url, init);
      },
      digest: (bytes) => crypto.subtle.digest("SHA-256", bytes),
      signal: new AbortController().signal,
      phase: { value: "packs" },
      progress: () => undefined,
    });
    if (drawn.kind === "image") return { kind: "image", sha256: hex(await crypto.subtle.digest("SHA-256", drawn.png)), fetched };
    if (drawn.kind === "text") return { kind: "text", fallback: drawn.fallback, fetched };
    return { kind: drawn.kind, code: drawn.error.code, fetched };
  },

  async lateCompile(): Promise<{ error: string; compileStarted: boolean; initialized: boolean }> {
    const compile = held<WebAssembly.Module>();
    let compileStarted = false;
    let initialized = false;
    const glue = () => {
      initialized = true;
      return Promise.reject(new Error("the glue must not load after the deadline"));
    };
    let error = "";
    try {
      await loadModule(glue, "/demo-test/index.html", {
        deadlineMs: 500,
        fetch: async () => new Response(new Uint8Array(8)),
        compile: () => {
          compileStarted = true;
          return compile.promise;
        },
      });
    } catch (e) {
      error = String(e);
    }
    compile.release(await WebAssembly.compile(new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00])));
    await new Promise((resolve) => setTimeout(resolve, 100));
    return { error, compileStarted, initialized };
  },
};

const bench = {
  entered: 0,
  firstProgress: 0,
  image: 0,
  outcome: undefined as Summary | undefined,
};

function armEnter(): void {
  const input = document.getElementById("link") as HTMLInputElement;
  input.addEventListener("keydown", (event) => {
    if (event.key !== "Enter") return;
    bench.entered = performance.now();
    bench.firstProgress = 0;
    bench.image = 0;
    const own = new Session({});
    session = own;
    void own.demo
      .submit(input.value, { theme: "light", width: 390 }, () => {
        if (!bench.firstProgress) bench.firstProgress = performance.now();
      })
      .then(async (shown) => {
        if (shown.kind === "image") {
          const img = new Image();
          img.src = URL.createObjectURL(shown.image.png);
          await img.decode();
          bench.image = performance.now();
        }
        bench.outcome = await summary(shown);
      });
  });
}

const harness = {
  open(setup: Setup): void {
    session?.demo.cancel();
    session = new Session(setup);
  },
  get session(): Session {
    if (!session) throw new Error("open a session first");
    return session;
  },
  start: (link: string, view: View) => harness.session.start(link, view),
  redraw: (view: View) => harness.session.redraw(view),
  result: (index: number) => harness.session.result(index),
  progress: (index: number) => harness.session.progress[index] ?? [],
  spawned: () => harness.session.spawned,
  at: (now: number) => (harness.session.now = now),
  stopPacks: () => harness.session.demo.stopPacks(),
  hold: (on: boolean) => (harness.session.holding = on),
  held: () => harness.session.held.length,
  release: () => harness.session.release(),
  legacy,
  cancel: () => harness.session.demo.cancel(),
  async framed(link: string, view: View): Promise<{ summary: Summary; renderGap: number; wholeGap: number; renderMs: number }> {
    const watch = frames();
    let start = Number.NaN;
    const shown = await harness.session.demo.submit(link, view, (progress) => {
      if (progress.stage === "render") start = progress.at;
    });
    const end = epoch();
    const times = await watch.stop();
    return { summary: await summary(shown), renderGap: worstGap(times, start, end), wholeGap: worstGap(times), renderMs: end - start };
  },
  seams,
  bench,
  assets: ASSETS,
};

armEnter();

declare global {
  interface Window {
    demoTest: typeof harness;
  }
}

window.demoTest = harness;
