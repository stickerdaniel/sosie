import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { expectedHeaders, ROUTES } from "../../tools/site-artifact.mjs";
import { build as commit } from "../plugins/readme.ts";

type Plugin = {
  name: string;
  setup(build: {
    onResolve(options: { filter: RegExp }, callback: (args: { path: string }) => { path: string; namespace: string }): void;
    onLoad(options: { filter: RegExp; namespace: string }, callback: () => { contents: string; loader: "js" }): void;
  }): void;
};

declare const Bun: {
  build(options: {
    entrypoints: string[];
    outdir: string;
    naming: string;
    target: "browser";
    format: "esm";
    plugins: Plugin[];
  }): Promise<{ success: boolean; logs: unknown[] }>;
};

const CLIENT_ID = /^[A-Za-z0-9.]{16,40}$/;

export async function writeWorker(site: string, out: string): Promise<void> {
  const sha = commit(join(site, ".."));
  const { clientId: configured } = JSON.parse(readFileSync(join(site, "auth.json"), "utf8")) as { clientId: unknown };
  const clientId = process.env.SOSIE_AUTH_CLIENT_ID || configured;
  if (typeof clientId !== "string" || !CLIENT_ID.test(clientId)) throw new Error(`auth.json or SOSIE_AUTH_CLIENT_ID: ${JSON.stringify(clientId)} is no OAuth client id`);
  const headers = [...(expectedHeaders(readFileSync(join(site, "static/_headers"), "utf8"), "/auth/health") as Map<string, string>)];
  if (!headers.some(([name]) => name === "content-security-policy")) throw new Error("static/_headers: no Content-Security-Policy applies to /auth/*");

  const virtual: Plugin = {
    name: "sosie-auth-build",
    setup(build) {
      build.onResolve({ filter: /^sosie:auth-build$/ }, (args) => ({ path: args.path, namespace: "sosie" }));
      build.onLoad({ filter: /.*/, namespace: "sosie" }, () => ({
        contents: `export const sha = ${JSON.stringify(sha)};\nexport const clientId = ${JSON.stringify(clientId)};\nexport const headers = ${JSON.stringify(headers)};\n`,
        loader: "js",
      }));
    },
  };
  const built = await Bun.build({ entrypoints: [join(site, "auth/worker.ts")], outdir: out, naming: "_worker.js", target: "browser", format: "esm", plugins: [virtual] });
  if (!built.success) throw new Error(`auth/worker.ts: ${built.logs.map(String).join("\n")}`);
  writeFileSync(join(out, "_routes.json"), ROUTES as string);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const site = fileURLToPath(new URL("..", import.meta.url));
  await writeWorker(site, join(site, "build"));
  console.log("auth: wrote build/_worker.js and build/_routes.json");
}
