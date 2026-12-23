import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { GRAPHS, PUBLISHED_JS, SCRIPTS, sealGraph, writeGraph, type Graph } from "../plugins/chunk-graph.ts";
import { demoFlag, variant, type Variant } from "../plugins/demo.ts";
import { MIRROR } from "../plugins/markdown-mirror.ts";
import { ERROR_COPY, REVIEW_NOTICE, SIGN_IN_NOTICE, signInNotice, WARNING_COPY } from "../src/lib/demo/on/copy.ts";
import { codeMethods, errorCodes, warningCodes } from "./codes.ts";

const site = resolve(".");
const root = resolve("..");
const VARIANTS = ["off", "on"] as const;
const FORBIDDEN = ["src/lib/demo/on/", "src/lib/sosie/", "src/lib/auth/"].map((dir) => join(site, dir));
const OFF_PRIVACY = "Apart from those error reports, the pages load fonts, images and scripts from sosie.page only. They send no request to GitHub or to any other host.";

const dirOf = (which: Variant) => variant(site, which).dir;
const sha256 = (file: string) => createHash("sha256").update(readFileSync(file)).digest("hex");
const files = (dir: string) => readdirSync(dir, { recursive: true, encoding: "utf8" }).map((path) => path.split("\\").join("/"));

function graphFailures(graph: Graph, which: Variant, base = site): string[] {
  const out = join(base, graph.out);
  const failures: string[] = [];
  const known = (file: string) => file in graph.chunks || file in graph.scripts || file === "_app/env.js";
  for (const [file, hash] of Object.entries({ ...graph.app, ...graph.published })) {
    if (!existsSync(join(out, file)) || sha256(join(out, file)) !== hash) failures.push(`${file}: the graph's hash differs from the file on disk`);
  }
  for (const file of files(out).filter((path) => path.endsWith(".js"))) {
    if (file.startsWith("_app/")) {
      if (!known(file)) failures.push(`${file}: an application script that is no client chunk, bootstrap script or _app/env.js`);
      if (!(file in graph.app)) failures.push(`${file}: missing from the graph's application inventory`);
    } else if (!PUBLISHED_JS.some((rule) => rule.test(file))) failures.push(`${file}: a script outside _app/ that is not published`);
    else if (!(file in graph.published)) failures.push(`${file}: missing from the graph's published inventory`);
  }
  if (!("_worker.js" in graph.published)) failures.push("_worker.js: the graph was not sealed after the auth worker was written");
  const edges = (file: string) => (graph.chunks[file] ? [...graph.chunks[file].imports, ...graph.chunks[file].dynamicImports] : (graph.scripts[file] ?? []));
  for (const rootFile of graph.roots) if (!known(rootFile)) failures.push(`${rootFile}: a document loads it, and the graph has no entry`);
  for (const file of [...Object.keys(graph.chunks), ...Object.keys(graph.scripts)]) {
    for (const edge of edges(file)) {
      if (PUBLISHED_JS.some((rule) => rule.test(edge))) {
        if (which === "off") failures.push(`${file} -> ${edge}: the off variant links a renderer asset`);
      } else if (edge.startsWith("_app/") && !known(edge)) failures.push(`${file} -> ${edge}: the edge points to a file without an entry`);
    }
  }
  if (which === "off") {
    const seen = new Set<string>();
    const queue = [...graph.roots];
    while (queue.length) {
      const file = queue.pop()!;
      if (seen.has(file)) continue;
      seen.add(file);
      for (const module of graph.chunks[file]?.modules ?? []) {
        const hit = FORBIDDEN.find((dir) => module.startsWith(dir));
        if (hit) failures.push(`${file} holds ${module.slice(site.length + 1)}, which the off variant must not reach`);
      }
      queue.push(...edges(file));
    }
  }
  return failures;
}

const graphOf = (which: Variant): Graph => JSON.parse(readFileSync(join(site, GRAPHS, `${which}.json`), "utf8"));

for (const which of VARIANTS) {
  test(`F1: every ${which} HTML document carries the ${which} meta, and the off ones hold no editable element`, () => {
    const dir = dirOf(which);
    const documents = files(dir).filter((path) => path.endsWith(".html") && !path.startsWith(`${MIRROR}/`) && !path.startsWith("_app/"));
    expect(documents.length).toBeGreaterThanOrEqual(5);
    for (const document of documents) {
      const html = readFileSync(join(dir, document), "utf8");
      expect(html, document).toContain(`<meta name="sosie-demo" content="${which}"`);
      if (which === "off") expect(html.match(/<form|<input|<textarea|<select|contenteditable/g), document).toBeNull();
    }
  });

  test(`F2: the ${which} chunk graph matches the files on disk and keeps the reach rules`, () => {
    const graph = graphOf(which);
    expect(graph.out).toBe(dirOf(which));
    expect(Object.keys(graph.scripts).every((file) => file.startsWith(SCRIPTS))).toBe(true);
    expect(graph.roots.length).toBeGreaterThan(0);
    expect(graphFailures(graph, which)).toEqual([]);
    const reaches = Object.values(graph.chunks).some((chunk) => chunk.modules.some((module) => module.startsWith(join(site, "src/lib/demo/on/"))));
    expect(reaches, "the on variant reaches the demo card").toBe(which === "on");
  });

  test(`T15: /privacy, /privacy.md and the mirror agree in the ${which} variant`, () => {
    const dir = dirOf(which);
    const html = readFileSync(join(dir, "privacy.html"), "utf8");
    const markdown = readFileSync(join(dir, "privacy.md"), "utf8");
    expect(readFileSync(join(dir, MIRROR, "privacy.html"), "utf8")).toBe(markdown);
    if (which === "off") {
      expect(html).toContain(OFF_PRIVACY);
      expect(markdown).toContain(OFF_PRIVACY);
    } else {
      expect(html).not.toContain(OFF_PRIVACY);
      for (const host of ["api.github.com", "avatars.githubusercontent.com"]) {
        expect(html).toContain(host);
        expect(markdown).toContain(host);
      }
    }
  });
}

test("F5: the flag refuses a missing file and any shape but a boolean", () => {
  const dir = mkdtempSync(join(tmpdir(), "sosie-flag-"));
  expect(() => demoFlag(dir)).toThrow(/demo\.json/);
  for (const text of ['{ "enabled": "yes" }', '{ "enabled": true, "more": 1 }', "[]", "true"]) {
    writeFileSync(join(dir, "demo.json"), text);
    expect(() => demoFlag(dir), text).toThrow(/expected exactly/);
  }
  writeFileSync(join(dir, "demo.json"), '{ "enabled": true }');
  expect(demoFlag(dir)).toBe(true);
  rmSync(dir, { recursive: true });
});

test("F4: a true build, then a false build in the same checkout seals the graph of each fresh variant", () => {
  const dir = mkdtempSync(join(tmpdir(), "sosie-seal-"));
  const worker = (out: string, text?: string) => {
    mkdirSync(join(dir, out), { recursive: true });
    if (text === undefined) rmSync(join(dir, out, "_worker.js"), { force: true });
    else writeFileSync(join(dir, out, "_worker.js"), text);
  };
  const build = (flag: boolean, version: string) => {
    writeFileSync(join(dir, "demo.json"), JSON.stringify({ enabled: flag }));
    for (const which of VARIANTS) {
      const out = variant(dir, which).dir;
      worker(out);
      writeGraph(dir, join(dir, out), which);
      worker(out, version);
      expect(sealGraph(dir, out)).toBe(join(dir, GRAPHS, `${which}.json`));
    }
  };
  build(true, "first");
  build(false, "second");
  for (const which of VARIANTS) {
    const graph: Graph = JSON.parse(readFileSync(join(dir, GRAPHS, `${which}.json`), "utf8"));
    expect(graph.out).toBe(variant(dir, which).dir);
    expect(graph.published["_worker.js"], which).toBe(sha256(join(dir, graph.out, "_worker.js")));
  }
  rmSync(dir, { recursive: true });
});

test("T14: ERROR_COPY covers every top-level error code, and dropping a delegated code fails the check", () => {
  const codes = errorCodes(root);
  for (const code of ["encode-failed", "font-unknown", "font-invalid", "width-out-of-range", "review-outdated", "fetch-timeout", "module-failed", "png-invalid"]) expect(codes).toContain(code);
  const missing = (table: Record<string, string>) => [...codes].filter((code) => !(code in table));
  expect(missing(ERROR_COPY)).toEqual([]);
  const resolveLib = readFileSync(join(root, "crates/sosie-resolve/src/lib.rs"), "utf8");
  const methods = codeMethods(resolveLib);
  expect(methods.find((method) => method.owner === "LinkRefusal")?.codes).toContain("review-outdated");
  expect(methods.find((method) => method.owner === "ResolveError")?.delegates).toContain("refusal");
  const { "review-outdated": _dropped, ...without } = ERROR_COPY;
  expect(missing(without)).toEqual(["review-outdated"]);
});

test("T14: WARNING_COPY holds exactly the warning codes of SPEC.md", () => {
  const codes = warningCodes(root);
  expect(codes).toHaveLength(24);
  expect(Object.keys(WARNING_COPY).toSorted()).toEqual(codes.toSorted());
});

test("the sign-in notice names issue titles beside what a review lacks", () => {
  const titles = SIGN_IN_NOTICE["reference-title-unknown"];
  expect(signInNotice(["overflow-clipped"])).toBeUndefined();
  expect(signInNotice(["overflow-clipped", "reference-title-unknown"])).toBe(titles);
  expect(signInNotice(["reactions-unknown", "reference-title-unknown", "thread-state-unknown"])).toBe(`${REVIEW_NOTICE} ${titles}`);
});
