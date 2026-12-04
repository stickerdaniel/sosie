import type { Step } from "./driver.ts";

export interface Resolve {
  readonly budget: number | undefined;
  step(): Step;
  answer(init: unknown): void;
  fail(init: unknown): void;
}

export interface SosieError {
  readonly code: string;
  readonly message: string;
  readonly waitSeconds: number | undefined;
  readonly remaining: number | undefined;
  readonly reset: number | undefined;
}

export interface Sosie {
  default(init: { module_or_path: WebAssembly.Module }): Promise<{ memory: WebAssembly.Memory }>;
  Resolve: {
    link(url: string, nowMs: number): Resolve;
    spec?(bytes: Uint8Array, nowMs: number): Resolve;
    calls?(count: number, nowMs: number): Resolve;
  };
  SosieError: {
    new (...args: never[]): SosieError;
    rateLimited(remaining: number, reset: number, waitSeconds: number): SosieError;
  };
}

export type Loaded = { sosie: Sosie; memory: WebAssembly.Memory; bytes: number };

export async function load(base: string, onBytes?: (loaded: number) => void): Promise<Loaded> {
  const response = await fetch(`${base}/sosie_web_bg.wasm`);
  if (!response.ok || !response.body) throw new Error(`${base}/sosie_web_bg.wasm answered HTTP ${response.status}`);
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
  const module = await WebAssembly.compileStreaming(new Response(counted, { headers: { "content-type": "application/wasm" } }));
  const sosie: Sosie = await import(/* @vite-ignore */ `${base}/sosie_web.js`);
  const { memory } = await sosie.default({ module_or_path: module });
  return { sosie, memory, bytes };
}
