import { chromium, expect, test } from "@playwright/test";
import lighthouse, { desktopConfig, type Result } from "lighthouse";
import { breaches, CATEGORIES, format, METRIC_IDS, readBudget, summarize, type FormFactor, type Sample } from "./lighthouse-budget.ts";

const PORT = 9333;
const RUNS = 3;
const budget = readBudget();

const failingAudits = (lhr: Result) =>
  CATEGORIES.flatMap((category) =>
    lhr.categories[category]!.auditRefs.filter((ref) => ref.weight > 0 && (lhr.audits[ref.id]!.score ?? 1) < 1).map((ref) => {
      const audit = lhr.audits[ref.id]!;
      return `${category}/${ref.id} ${audit.displayValue ?? audit.explanation ?? audit.score}`;
    }),
  );

function sample(lhr: Result): Sample {
  if (lhr.runtimeError) throw new Error(`${lhr.runtimeError.code}: ${lhr.runtimeError.message}`);
  return {
    scores: Object.fromEntries(CATEGORIES.map((id) => [id, Math.round(lhr.categories[id]!.score! * 100)])) as Sample["scores"],
    metrics: Object.fromEntries(METRIC_IDS.map((id) => [id, lhr.audits[id]!.numericValue!])) as Sample["metrics"],
  };
}

const row = ({ scores, metrics }: Sample) =>
  [...CATEGORIES.map((id) => `${id} ${scores[id]}`), ...METRIC_IDS.map((id) => `${id} ${format(id, metrics[id])}`)].join(", ");

for (const formFactor of ["mobile", "desktop"] as const satisfies FormFactor[]) {
  test(`Lighthouse ${formFactor} medians of ${RUNS} audits stay within lighthouse-budget.json`, async ({ baseURL }) => {
    test.setTimeout(300_000);
    const browser = await chromium.launch({ args: [`--remote-debugging-port=${PORT}`] });
    const samples: Sample[] = [];
    const failing: string[][] = [];
    try {
      for (let run = 0; run < RUNS; run++) {
        const result = await lighthouse(
          `${baseURL}/`,
          { port: PORT, onlyCategories: [...CATEGORIES], logLevel: "error", output: "json" },
          formFactor === "desktop" ? desktopConfig : undefined,
        );
        const lhr = result!.lhr;
        expect(lhr.configSettings.formFactor).toBe(formFactor);
        samples.push(sample(lhr));
        failing.push(failingAudits(lhr));
      }
    } finally {
      await browser.close();
    }
    const detail = [
      ...samples.map((run, index) => `run ${index + 1}: ${row(run)}${failing[index]!.length ? `\n  failing: ${failing[index]!.join("; ")}` : ""}`),
      `median: ${row(summarize(samples))}`,
    ].join("\n");
    test.info().annotations.push({ type: `lighthouse ${formFactor}`, description: detail });
    expect(breaches(summarize(samples), budget[formFactor]), detail).toEqual([]);
  });
}
