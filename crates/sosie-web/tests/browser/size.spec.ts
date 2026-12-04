import { readFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, constants } from "node:zlib";
import { expect, test } from "@playwright/test";
import { PKG } from "./paths.ts";

const BUDGET = 2_400_000;

test(`the module stays within ${BUDGET} bytes of brotli`, () => {
  const wasm = readFileSync(join(PKG, "sosie_web_bg.wasm"));
  const brotli = brotliCompressSync(wasm, {
    params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: wasm.length },
  }).length;
  test.info().annotations.push({ type: "module", description: `${wasm.length} bytes raw, ${brotli} bytes brotli` });
  console.log(`sosie_web_bg.wasm: ${wasm.length} bytes raw, ${brotli} bytes brotli, budget ${BUDGET}`);
  expect(brotli).toBeLessThanOrEqual(BUDGET);
});
