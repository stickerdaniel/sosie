import { cpSync, existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

declare const Bun: {
  build(options: { entrypoints: string[]; outdir: string; naming: string; target: "browser"; format: "esm" }): Promise<{ success: boolean; logs: unknown[] }>;
};

const SERVED = ".pages";
const CSP_CHECK = "csp-check";
const REPLAY = join(SERVED, "replay-test");
const TEST_MODULE = "../target/sosie-web-test";
const EMPTY_MODULE = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

if (!existsSync(join(TEST_MODULE, "sosie_web_bg.wasm"))) {
  throw new Error(`${TEST_MODULE}/sosie_web_bg.wasm is missing; run crates/sosie-web/scripts/build-wasm.sh target/sosie-web-test replay-test`);
}

rmSync(SERVED, { recursive: true, force: true });
cpSync("build", SERVED, { recursive: true });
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
