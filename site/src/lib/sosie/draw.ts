import { isPackFile, type PackFile } from "./assets.ts";
import { loadPacks, stopped, type PackDeps } from "./fonts.ts";
import type { Draw, Drawn, ErrorFields, Progress, View } from "./job.ts";
import type { Sosie } from "./load.ts";
import { pngSize } from "./png.ts";
import { NARROW, WIDE } from "./views.ts";

export type Painter = {
  text(resolved: Uint8Array): string;
  packs(resolved: Uint8Array, width: number): string[];
  register(bytes: Uint8Array): string | undefined;
  render(resolved: Uint8Array, view: View): Drawn;
  fail(error: unknown): ErrorFields;
};

export function painter(sosie: Sosie, memory: WebAssembly.Memory, fail: (error: unknown) => ErrorFields): Painter {
  const themes = { light: sosie.Theme.Light, dark: sosie.Theme.Dark };
  return {
    text: (resolved) => sosie.text(resolved),
    packs(resolved, width) {
      const redraw = width === NARROW ? WIDE : width === WIDE ? NARROW : undefined;
      return sosie.packs(resolved, width, redraw);
    },
    register(bytes) {
      try {
        sosie.register_pack(bytes);
        return undefined;
      } catch (error) {
        return fail(error).code;
      }
    },
    render(resolved, view) {
      try {
        const rendered = sosie.render(resolved, themes[view.theme], sosie.Format.Png, view.width);
        const { bytes, warnings } = rendered;
        rendered.free();
        const pixels = pngSize(bytes);
        if (!pixels) return { kind: "error", error: { code: "png-invalid", message: "the render is not a PNG", sosieError: false } };
        const png = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
        return { kind: "image", png, pixels, view, warnings, wasmBytes: memory.buffer.byteLength };
      } catch (error) {
        return { kind: "error", error: fail(error) };
      }
    },
    fail,
  };
}

export type FirstIo = Pick<PackDeps, "fetch" | "digest" | "signal"> & {
  phase: { value: string };
  progress(progress: Progress): void;
};

export function stepped(total: number, post: (loaded: number) => void): (loaded: number) => void {
  let next = 0;
  return (loaded) => {
    if (loaded < next && loaded < total) return;
    next = loaded + total / 100;
    post(loaded);
  };
}

export async function drawFirst(painter: Painter, resolved: Uint8Array, draw: Draw, io: FirstIo): Promise<Drawn> {
  let text: string;
  let files: PackFile[];
  try {
    text = painter.text(resolved);
    const names = painter.packs(resolved, draw.view.width);
    const unknown = names.find((name) => !isPackFile(name));
    if (unknown !== undefined) return { kind: "error", error: { code: "pack-unknown", message: `${unknown} is no published pack`, sosieError: false } };
    files = names.filter(isPackFile);
  } catch (error) {
    return { kind: "error", error: painter.fail(error) };
  }
  if (files.length) {
    io.progress({ stage: "text", text, pending: files });
    const steps = new Map(files.map((file) => [file, stepped(draw.assets.packs[file].bytes, (loaded) => io.progress({ stage: "pack", file, loaded, total: draw.assets.packs[file].bytes }))]));
    const outcome = await loadPacks(files, draw.assets, {
      fetch: io.fetch,
      digest: io.digest,
      register: painter.register,
      signal: io.signal,
      onProgress: (file, loaded) => steps.get(file)?.(loaded),
    });
    const ended = outcome.ok ? (io.signal.aborted ? stopped(files.at(-1)!) : outcome) : outcome;
    if (!ended.ok) return { kind: "text", fallback: { text, file: ended.file, reason: ended.reason, code: ended.code } };
  }
  io.phase.value = "rendering";
  io.progress({ stage: "render", view: draw.view, at: performance.timeOrigin + performance.now() });
  return painter.render(resolved, draw.view);
}
