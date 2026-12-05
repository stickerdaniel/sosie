import type { Asset, Assets, PackFile } from "./assets.ts";

export type PackDeps = {
  fetch(url: string, init: RequestInit): Promise<Response>;
  digest(bytes: Uint8Array<ArrayBuffer>): Promise<ArrayBuffer>;
  register(bytes: Uint8Array): string | undefined;
  signal: AbortSignal;
  onProgress(file: PackFile, loaded: number, total: number): void;
};

export type PackFailure = { file: PackFile; reason: "pack-failed" | "pack-invalid" | "pack-stopped"; code: string };

export type PackOutcome = { ok: true } | ({ ok: false } & PackFailure);

const fail = (file: PackFile, reason: PackFailure["reason"], code: string): PackOutcome => ({ ok: false, file, reason, code });

export const stopped = (file: PackFile): PackOutcome => fail(file, "pack-stopped", "pack-stopped");

const hex = (digest: ArrayBuffer) => Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");

function joined(parts: Uint8Array[], length: number): Uint8Array<ArrayBuffer> {
  const body = new Uint8Array(length);
  let at = 0;
  for (const part of parts) {
    body.set(part, at);
    at += part.length;
  }
  return body;
}

export async function loadPacks(files: readonly PackFile[], assets: Assets, deps: PackDeps): Promise<PackOutcome> {
  for (const file of files) {
    const request = new AbortController();
    const follow = () => request.abort();
    deps.signal.addEventListener("abort", follow, { once: true });
    try {
      const outcome = await loadPack(file, assets.packs[file], deps, request);
      if (outcome) return outcome;
    } finally {
      deps.signal.removeEventListener("abort", follow);
    }
  }
  return { ok: true };
}

async function loadPack(file: PackFile, asset: Asset, deps: PackDeps, request: AbortController): Promise<PackOutcome | undefined> {
  const { signal } = deps;
  if (signal.aborted) return stopped(file);
  let response: Response;
  try {
    response = await deps.fetch(asset.url, { credentials: "omit", signal: request.signal });
  } catch {
    return signal.aborted ? stopped(file) : fail(file, "pack-failed", "pack-network");
  }
  if (signal.aborted) return stopped(file);
  if (!response.ok || !response.body) {
    await response.body?.cancel().catch(() => undefined);
    return fail(file, "pack-failed", `pack-http-${response.status}`);
  }
  const reader = response.body.getReader();
  const parts: Uint8Array[] = [];
  let read = 0;
  for (;;) {
    let chunk: ReadableStreamReadResult<Uint8Array>;
    try {
      chunk = await reader.read();
    } catch {
      return signal.aborted ? stopped(file) : fail(file, "pack-failed", "pack-network");
    }
    if (chunk.done) break;
    read += chunk.value.length;
    if (read > asset.bytes) {
      await reader.cancel("oversize").catch(() => undefined);
      request.abort();
      return fail(file, "pack-invalid", "pack-mismatch");
    }
    if (signal.aborted) {
      await reader.cancel("stopped").catch(() => undefined);
      return stopped(file);
    }
    parts.push(chunk.value);
    deps.onProgress(file, read, asset.bytes);
  }
  if (signal.aborted) return stopped(file);
  if (read !== asset.bytes) return fail(file, "pack-invalid", "pack-mismatch");
  const bytes = joined(parts, read);
  const hash = hex(await deps.digest(bytes));
  if (signal.aborted) return stopped(file);
  if (hash !== asset.sha256) return fail(file, "pack-invalid", "pack-mismatch");
  const refused = deps.register(bytes);
  if (refused !== undefined) return fail(file, "pack-invalid", refused);
  return undefined;
}
