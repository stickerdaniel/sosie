import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { BUILDS } from "../plugins/demo.ts";

declare const Bun: {
  build(options: { entrypoints: string[]; outdir: string; naming: string; target: "browser"; format: "esm" }): Promise<{ success: boolean; logs: unknown[] }>;
};

const SERVED = BUILDS.flag.staged;
const OTHER = BUILDS.other.staged;
const OTHER_BUILD = BUILDS.other.dir;
const CSP_CHECK = "csp-check";
const REPLAY = join(SERVED, "replay-test");
const TEST_MODULE = "../target/sosie-web-test";
const EMPTY_MODULE = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

if (!existsSync(join(TEST_MODULE, "sosie_web_bg.wasm"))) {
  throw new Error(`${TEST_MODULE}/sosie_web_bg.wasm is missing; run crates/sosie-web/scripts/build-wasm.sh target/sosie-web-test replay-test`);
}

if (!existsSync(OTHER_BUILD)) throw new Error(`${OTHER_BUILD} is missing; run bun run build:other after bun run build`);
rmSync(SERVED, { recursive: true, force: true });
cpSync("build", SERVED, { recursive: true });
rmSync(OTHER, { recursive: true, force: true });
cpSync(OTHER_BUILD, OTHER, { recursive: true });
mkdirSync(join(SERVED, CSP_CHECK));
for (const file of ["index.html", "page.js", "worker.js"]) cpSync(join("tests/csp", file), join(SERVED, CSP_CHECK, file));
writeFileSync(join(SERVED, CSP_CHECK, "empty.wasm"), EMPTY_MODULE);

cpSync(TEST_MODULE, join(REPLAY, "wasm"), { recursive: true });
cpSync("tests/replay/index.html", join(REPLAY, "index.html"));
for (const [entry, naming] of [
  ["src/lib/sosie/worker.ts", "link-worker.js"],
  ["tests/replay/worker.ts", "test-worker.js"],
  ["tests/replay/page.ts", "page.js"],
]) {
  const built = await Bun.build({ entrypoints: [entry!], outdir: REPLAY, naming: naming!, target: "browser", format: "esm" });
  if (!built.success) throw new Error(`${entry}: ${built.logs.map(String).join("\n")}`);
}

const DEMO = join(SERVED, "demo-test");
const FAULTS = join(SERVED, "demo", "faults");
const FONTS = "../assets/fonts";

mkdirSync(DEMO, { recursive: true });
cpSync("tests/demo/index.html", join(DEMO, "index.html"));
const page = await Bun.build({ entrypoints: ["tests/demo/page.ts"], outdir: DEMO, naming: "page.js", target: "browser", format: "esm" });
if (!page.success) throw new Error(`tests/demo/page.ts: ${page.logs.map(String).join("\n")}`);

const emoji = readFileSync(join(FONTS, "NotoColorEmoji.ttf"));
const flipped = Buffer.from(emoji);
const middle = flipped.length >> 1;
flipped[middle] = flipped[middle]! ^ 0xff;
mkdirSync(FAULTS, { recursive: true });
for (const [name, bytes] of [
  ["flipped.ttf", flipped],
  ["long.ttf", Buffer.concat([emoji, Buffer.alloc(64)])],
  ["short.ttf", emoji.subarray(0, emoji.length >> 1)],
  ["wrong.ttf", readFileSync(join(FONTS, "NotoSansArabic-Regular.ttf"))],
  ["silent.js", Buffer.from("addEventListener(\"message\", () => undefined);\n")],
] as const) {
  writeFileSync(join(FAULTS, name), bytes);
}
