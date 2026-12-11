import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { STAGED, STAGED_OFF } from "./servers.ts";

declare const Bun: {
  build(options: { entrypoints: string[]; outdir: string; naming: string; target: "browser"; format: "esm" }): Promise<{ success: boolean; logs: unknown[] }>;
};

if (!existsSync("build/_worker.js")) throw new Error("build/_worker.js is missing; run bun run build first");
rmSync(STAGED, { recursive: true, force: true });
cpSync("build", STAGED, { recursive: true });
const fixture = join(STAGED, "auth-test");
mkdirSync(fixture);
cpSync("e2e-auth/g1/index.html", join(fixture, "index.html"));
const built = await Bun.build({ entrypoints: ["e2e-auth/g1/page.ts"], outdir: fixture, naming: "g1.js", target: "browser", format: "esm" });
if (!built.success) throw new Error(`e2e-auth/g1/page.ts: ${built.logs.map(String).join("\n")}`);
if (!existsSync("build-other/_worker.js")) throw new Error("build-other/_worker.js is missing; run bun run build:other first");
rmSync(STAGED_OFF, { recursive: true, force: true });
cpSync("build-other", STAGED_OFF, { recursive: true });
console.log(`auth: staged ${STAGED} with the G1 fixture and ${STAGED_OFF}`);
