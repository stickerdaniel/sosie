import { readFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, constants } from "node:zlib";
import { expect, test } from "@playwright/test";
import { PKG } from "./paths.ts";

const BUDGET = 2_400_000;

test(`the module stays within ${BUDGET} bytes of brotli`, () => {
  const wasm = readFileSync(join(PKG, "sosie_web_bg.wasm"));
  const brotli = (quality: number) =>
    brotliCompressSync(wasm, {
      params: { [constants.BROTLI_PARAM_QUALITY]: quality, [constants.BROTLI_PARAM_SIZE_HINT]: wasm.length },
    }).length;
  const [gated, served] = [brotli(11), brotli(2)];
  const line = `${wasm.length} bytes raw, ${gated} bytes brotli quality 11, ${served} bytes brotli quality 2 (served estimate)`;
  test.info().annotations.push({ type: "module", description: line });
  console.log(`sosie_web_bg.wasm: ${line}, budget ${BUDGET} at quality 11`);
  expect(gated).toBeLessThanOrEqual(BUDGET);
});
