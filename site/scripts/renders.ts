import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { isPackFile, packSource } from "../src/lib/sosie/assets.ts";
import { compare, images, LOCK, sha256, SLOTS, slots } from "../../tools/slots.mjs";

type Lock = Record<string, string>;

interface Warning {
  code: string;
  element: string;
  impact: "loss" | "info";
  origin: "resolve" | "render";
}

interface Rendered {
  readonly bytes: Uint8Array;
  readonly warnings: Warning[];
  free(): void;
}

interface Module {
  initSync(options: { module: Uint8Array }): unknown;
  packs(resolved: Uint8Array, width: number): string[];
  register_pack(bytes: Uint8Array): void;
  text(resolved: Uint8Array): string;
  render(resolved: Uint8Array, theme: number, format: number, width: number): Rendered;
  chart(metrics: Uint8Array, theme: number, format: number, width: number): Uint8Array;
  Theme: { Light: number; Dark: number };
  Format: { Png: number; Webp: number };
}

export interface Options {
  root: string;
  wasm: string;
  out: string;
  slots?: string;
  lock?: string;
  list?: ReturnType<typeof slots>;
}

const SITE = resolve(fileURLToPath(new URL("..", import.meta.url)));

export const defaults = (): Options => ({
  root: resolve(SITE, ".."),
  wasm: join(SITE, "static/wasm"),
  out: join(SITE, "static/renders"),
});

export async function load(wasm: string): Promise<Module> {
  const module: Module = await import(pathToFileURL(join(wasm, "sosie_web.js")).href);
  module.initSync({ module: readFileSync(join(wasm, "sosie_web_bg.wasm")) });
  return module;
}

export function hashes(dir: string): Lock {
  return Object.fromEntries(
    readdirSync(dir)
      .sort()
      .map((file) => [file, sha256(readFileSync(join(dir, file)))]),
  );
}

export function verify(dir: string, lock: Lock): string[] {
  return compare(lock, hashes(dir)).map((error) => `${dir}/${error}`);
}

export function registerPacks(sosie: Module, root: string, input: Uint8Array, width: number): void {
  for (const pack of sosie.packs(input, width)) {
    if (!isPackFile(pack)) throw new Error(`${pack} is no published pack`);
    sosie.register_pack(readFileSync(join(root, packSource(pack))));
  }
}

export async function generate(options: Options): Promise<number> {
  const sosie = await load(options.wasm);
  const list = options.list ?? slots(options.root, options.slots ?? SLOTS);
  const theme = { light: sosie.Theme.Light, dark: sosie.Theme.Dark };
  const format = { png: sosie.Format.Png, webp: sosie.Format.Webp };
  rmSync(options.out, { recursive: true, force: true });
  mkdirSync(options.out, { recursive: true });
  for (const { slot, width, theme: name, format: encoding, file } of images(list)) {
    const input = new TextEncoder().encode(slot.input);
    if (slot.export === "chart") {
      writeFileSync(join(options.out, file), sosie.chart(input, theme[name], format[encoding], width));
      continue;
    }
    registerPacks(sosie, options.root, input, width);
    const rendered = sosie.render(input, theme[name], format[encoding], width);
    const { bytes, warnings } = rendered;
    rendered.free();
    const lost = warnings.filter((w) => w.impact === "loss");
    if (lost.length) throw new Error(`${file}: ${lost.map((w) => `${w.code}: ${w.element} (${w.origin})`).join(", ")} simplifies the render`);
    writeFileSync(join(options.out, file), bytes);
  }
  const lock: Lock = JSON.parse(readFileSync(join(options.root, options.lock ?? LOCK), "utf8"));
  const errors = verify(options.out, lock);
  if (errors.length) throw new Error(`renders differ from ${LOCK}:\n${errors.join("\n")}`);
  return Object.keys(lock).length;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const count = await generate(defaults());
  console.log(`renders: ${count} files match ${LOCK}`);
}
