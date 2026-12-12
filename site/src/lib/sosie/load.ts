import type { SosieError as GeneratedError } from "../../../static/wasm/sosie_web.js";
import type { Step } from "./driver.ts";

export interface Resolve {
  readonly budget: number | undefined;
  step(): Step;
  answer(init: unknown): void;
  fail(init: unknown): void;
}

export type SosieError = GeneratedError;

export interface Warning {
  code: string;
  element: string;
  impact: "loss" | "info";
  origin: "resolve" | "render";
}

export interface Rendered {
  readonly bytes: Uint8Array;
  readonly warnings: Warning[];
  free(): void;
}

export interface Sosie {
  default(init: { module_or_path: WebAssembly.Module }): Promise<{ memory: WebAssembly.Memory }>;
  Resolve: {
    link(url: string, nowMs: number): Resolve;
    spec?(bytes: Uint8Array, nowMs: number): Resolve;
    calls?(count: number, nowMs: number): Resolve;
  };
  SosieError: typeof GeneratedError;
  text(resolved: Uint8Array): string;
  packs(resolved: Uint8Array, width: number, redrawWidth?: number): string[];
  register_pack(bytes: Uint8Array): void;
  render(resolved: Uint8Array, theme: number, format: number, width: number): Rendered;
  Theme: { readonly Light: number; readonly Dark: number };
  Format: { readonly Png: number; readonly Webp: number };
}

export type Loaded = { sosie: Sosie; memory: WebAssembly.Memory; bytes: number };

export type ModuleOptions = {
  onBytes?: (loaded: number) => void;
  deadlineMs?: number;
  fetch?: (url: string, init: RequestInit) => Promise<Response>;
  compile?: (source: Response) => Promise<WebAssembly.Module>;
};

export class ModuleFailed extends Error {}

export async function loadModule(glue: () => Promise<Sosie>, wasmUrl: string, options: ModuleOptions = {}): Promise<Loaded> {
  const { onBytes, deadlineMs, fetch = globalThis.fetch, compile = (source) => WebAssembly.compileStreaming(source) } = options;
  const request = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const deadline =
    deadlineMs === undefined
      ? undefined
      : new Promise<never>((_, reject) => {
          timer = setTimeout(() => {
            request.abort();
            reject(new ModuleFailed(`${wasmUrl} was not ready within ${deadlineMs} ms`));
          }, deadlineMs);
        });
  const loading = (async () => {
    const response = await fetch(wasmUrl, { signal: request.signal });
    if (!response.ok || !response.body) throw new ModuleFailed(`${wasmUrl} answered HTTP ${response.status}`);
    let bytes = 0;
    const counted = response.body.pipeThrough(
      new TransformStream<Uint8Array, Uint8Array>({
        transform(chunk, controller) {
          bytes += chunk.length;
          onBytes?.(bytes);
          controller.enqueue(chunk);
        },
      }),
    );
    const module = await compile(new Response(counted, { headers: { "content-type": "application/wasm" } }));
    if (request.signal.aborted) throw new ModuleFailed(`${wasmUrl} compiled after its deadline`);
    const sosie = await glue();
    const { memory } = await sosie.default({ module_or_path: module });
    return { sosie, memory, bytes };
  })();
  loading.catch(() => undefined);
  try {
    return await (deadline ? Promise.race([loading, deadline]) : loading);
  } finally {
    clearTimeout(timer);
  }
}

export function load(base: string, onBytes?: (loaded: number) => void): Promise<Loaded> {
  return loadModule(() => import(/* @vite-ignore */ `${base}/sosie_web.js`), `${base}/sosie_web_bg.wasm`, { onBytes });
}
