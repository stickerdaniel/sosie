import init, { chart, Format, packs, register_pack, render, SosieError, Theme } from "/pkg/sosie_web.js";
import type { FormatName, Job, Outcome, Reply, Request, ThemeName, Warning } from "./protocol.ts";

const THEMES: Record<ThemeName, Theme> = { light: Theme.Light, dark: Theme.Dark };
const FORMATS: Record<FormatName, Format> = { png: Format.Png, webp: Format.Webp };

const ready = init({ module_or_path: "/pkg/sosie_web_bg.wasm" });
const registered = new Set<string>();

async function load(resolved: Uint8Array, width: number): Promise<string[]> {
  const files = packs(resolved, width);
  for (const file of files) {
    if (registered.has(file)) continue;
    const url = `/${file.endsWith(".dict") ? "dictionaries" : "fonts"}/${file}`;
    const response = await fetch(url);
    if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
    register_pack(new Uint8Array(await response.arrayBuffer()));
    registered.add(file);
  }
  return files;
}

async function sha256(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new Uint8Array(bytes));
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

async function run(job: Job): Promise<Outcome> {
  try {
    await ready;
    const input = new TextEncoder().encode(job.input);
    const files = job.kind === "render" && job.packs === "load" ? await load(input, job.width) : [];
    const start = performance.now();
    let image: Uint8Array;
    let warnings: Warning[] = [];
    if (job.kind === "chart") {
      image = chart(input, THEMES[job.theme], FORMATS[job.format], job.width);
    } else {
      const rendered = render(input, THEMES[job.theme], FORMATS[job.format], job.width);
      image = rendered.bytes;
      warnings = rendered.warnings;
      rendered.free();
    }
    const ms = performance.now() - start;
    const memory = (await ready).memory.buffer.byteLength;
    return { ok: true, sha256: await sha256(image), bytes: image.length, ms, memory, warnings, packs: files };
  } catch (error) {
    if (error instanceof SosieError) {
      const outcome: Outcome = { ok: false, code: error.code, message: error.message, trapped: false };
      error.free();
      return outcome;
    }
    return { ok: false, code: "thrown", message: String(error), trapped: error instanceof WebAssembly.RuntimeError };
  }
}

addEventListener("message", async (event: MessageEvent<Request>) => {
  const reply: Reply = { id: event.data.id, outcome: await run(event.data.job) };
  postMessage(reply);
});
