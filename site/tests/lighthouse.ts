import { once } from "node:events";
import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { connect } from "node:tls";
import { parseArgs } from "node:util";
import { chromium } from "@playwright/test";
import lighthouse, { desktopConfig, type Result } from "lighthouse";
import { breaches, CATEGORIES, format, METRIC_IDS, readBudget, summarize, type FormFactor, type Sample } from "./lighthouse-budget.ts";

const PORT = 9333;
const ATTEMPTS = 3;
const FORM_FACTORS = ["mobile", "desktop"] as const satisfies FormFactor[];

const { values } = parseArgs({
  options: {
    url: { type: "string" },
    "expect-version": { type: "string" },
    runs: { type: "string", default: "5" },
    out: { type: "string", default: "lighthouse-reports" },
  },
});

async function servedVersion(origin: string): Promise<unknown> {
  const response = await fetch(new URL("/_app/version.json", origin), {
    redirect: "error",
    headers: { "cache-control": "no-cache" },
    signal: AbortSignal.timeout(20_000),
  });
  if (!response.ok) throw new Error(`${response.url} returned HTTP ${response.status}`);
  const body: unknown = await response.json();
  return typeof body === "object" && body !== null && "version" in body ? body.version : undefined;
}

async function offeredProtocol(origin: string): Promise<string> {
  const { hostname, port } = new URL(origin);
  const socket = connect({ host: hostname, port: Number(port) || 443, servername: hostname, ALPNProtocols: ["h2", "http/1.1"] });
  try {
    await once(socket, "secureConnect", { signal: AbortSignal.timeout(20_000) });
    return socket.alpnProtocol || "no protocol";
  } finally {
    socket.destroy();
  }
}

async function until(read: () => Promise<unknown>, expected: string, failure: (last: unknown) => string, waitMs: number) {
  const deadline = Date.now() + waitMs;
  for (;;) {
    const last = await read().catch((error: NodeJS.ErrnoException) => error.message || error.code);
    if (last === expected) return;
    if (Date.now() > deadline) throw new Error(failure(last));
    await new Promise((resolve) => setTimeout(resolve, 5_000));
  }
}

const expectVersion = (origin: string, expected: string, waitMs: number) =>
  until(() => servedVersion(origin), expected, (served) => `${origin} serves version ${JSON.stringify(served)}, not ${expected}`, waitMs);

const expectHttp2 = (origin: string, waitMs: number) =>
  until(() => offeredProtocol(origin), "h2", (offered) => `${origin} offers ${offered} after ${waitMs / 1000} s, not h2`, waitMs);

const failingAudits = (lhr: Result) =>
  CATEGORIES.flatMap((category) =>
    lhr.categories[category]!.auditRefs.filter((ref) => ref.weight > 0 && (lhr.audits[ref.id]!.score ?? 1) < 1).map((ref) => {
      const audit = lhr.audits[ref.id]!;
      return `${category}/${ref.id} ${audit.displayValue ?? audit.explanation ?? audit.score}`;
    }),
  );

function sample(lhr: Result, url: string): Sample | string {
  if (lhr.runtimeError) return `${lhr.runtimeError.code}: ${lhr.runtimeError.message}`;
  if (lhr.finalDisplayedUrl !== url) return `audited ${lhr.finalDisplayedUrl} instead of ${url}`;
  const missing = CATEGORIES.filter((id) => typeof lhr.categories[id]?.score !== "number");
  if (missing.length > 0) return `no score for ${missing.join(", ")}`;
  return {
    scores: Object.fromEntries(CATEGORIES.map((id) => [id, Math.round(lhr.categories[id]!.score! * 100)])) as Sample["scores"],
    metrics: Object.fromEntries(METRIC_IDS.map((id) => [id, lhr.audits[id]!.numericValue!])) as Sample["metrics"],
  };
}

const row = ({ scores, metrics }: Sample) =>
  [...CATEGORIES.map((id) => `${id} ${scores[id]}`), ...METRIC_IDS.map((id) => `${id} ${format(id, metrics[id])}`)].join(", ");

async function audit(url: string, formFactor: FormFactor, run: number, out: string) {
  for (let attempt = 1; attempt <= ATTEMPTS; attempt++) {
    const browser = await chromium.launch({ args: [`--remote-debugging-port=${PORT}`, "--disable-quic"] });
    const result = await lighthouse(
      url,
      { port: PORT, onlyCategories: [...CATEGORIES], logLevel: "error", output: "html" },
      formFactor === "desktop" ? desktopConfig : undefined,
    ).finally(() => browser.close());
    const lhr = result!.lhr;
    if (lhr.configSettings.formFactor !== formFactor) throw new Error(`${formFactor} run audited as ${lhr.configSettings.formFactor}`);
    writeFileSync(join(out, `${formFactor}-${run}-${attempt}.report.html`), result!.report as string);
    const outcome = sample(lhr, url);
    if (typeof outcome !== "string") return { sample: outcome, failing: failingAudits(lhr) };
    console.warn(`${formFactor} run ${run}, attempt ${attempt}: ${outcome}`);
  }
  throw new Error(`${formFactor} run ${run} failed ${ATTEMPTS} times`);
}

function publish(markdown: string, description: string) {
  console.log(markdown);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${markdown}\n`);
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `description=${description.replace(/\s+/g, " ").slice(0, 140)}\n`);
}

async function main(): Promise<{ markdown: string; description: string; passed: boolean }> {
  if (!values.url) throw new Error("Missing --url");
  const runs = Number(values.runs);
  if (!Number.isInteger(runs) || runs < 1) throw new Error("--runs must be a positive integer");
  const url = new URL("/", values.url).href;
  const expected = values["expect-version"];
  if (expected !== undefined) {
    await expectVersion(url, expected, 120_000);
    await expectHttp2(url, 300_000);
  }
  const budget = readBudget();
  mkdirSync(values.out, { recursive: true });

  const results = [];
  for (const formFactor of FORM_FACTORS) {
    const audits = [];
    for (let run = 1; run <= runs; run++) audits.push(await audit(url, formFactor, run, values.out));
    const measured = summarize(audits.map(({ sample }) => sample));
    results.push({ formFactor, audits, measured, failures: breaches(measured, budget[formFactor]) });
  }
  if (expected !== undefined) await expectVersion(url, expected, 30_000);

  const failures = results.flatMap(({ formFactor, failures }) => failures.map((failure) => `${formFactor} ${failure}`));
  const judged = results
    .map(({ formFactor, measured }) => `${formFactor} ${CATEGORIES.map((id) => measured.scores[id]).join("/")}`)
    .join(", ");
  const detail = results.flatMap(({ formFactor, audits, measured }) => [
    `### ${formFactor}`,
    ...audits.map(({ sample, failing }, index) => `- run ${index + 1}: ${row(sample)}${failing.length ? `\n  - failing: ${failing.join("; ")}` : ""}`),
    `- judged: ${row(measured)}`,
  ]);
  return {
    markdown: [`Lighthouse ${url}, ${runs} runs per form factor: the highest performance score, the lowest LCP and the median of the rest`, ...detail, failures.length ? `Over budget: ${failures.join("; ")}` : "Within lighthouse-budget.json."].join("\n\n"),
    description: failures.length ? `Over budget: ${failures.join("; ")}` : `${judged} (${CATEGORIES.join("/")})`,
    passed: failures.length === 0,
  };
}

const outcome = await main().catch((error: Error) => ({
  markdown: `Lighthouse audit failed: ${error.message}`,
  description: `Audit failed: ${error.message}`,
  passed: false,
}));
publish(outcome.markdown, outcome.description);
process.exit(outcome.passed ? 0 : 1);
