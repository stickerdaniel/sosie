import { cpSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const SERVED = ".pages";
const CSP_CHECK = "csp-check";
const EMPTY_MODULE = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

rmSync(SERVED, { recursive: true, force: true });
cpSync("build", SERVED, { recursive: true });
mkdirSync(join(SERVED, CSP_CHECK));
for (const file of ["index.html", "page.js", "worker.js"]) cpSync(join("tests/csp", file), join(SERVED, CSP_CHECK, file));
writeFileSync(join(SERVED, CSP_CHECK, "empty.wasm"), EMPTY_MODULE);
