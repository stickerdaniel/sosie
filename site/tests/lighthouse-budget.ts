import { readFileSync } from "node:fs";

export const CATEGORIES = ["performance", "accessibility", "best-practices", "seo", "agentic-browsing"] as const;
export type Category = (typeof CATEGORIES)[number];

export const METRICS = {
  "first-contentful-paint": { label: "FCP", unit: " ms" },
  "largest-contentful-paint": { label: "LCP", unit: " ms" },
  "total-blocking-time": { label: "TBT", unit: " ms" },
  "cumulative-layout-shift": { label: "CLS", unit: "" },
  "speed-index": { label: "SI", unit: " ms" },
} as const;
export type Metric = keyof typeof METRICS;
export const METRIC_IDS = Object.keys(METRICS) as Metric[];

export type FormFactor = "mobile" | "desktop";

export type FormFactorBudget = { minScore: number; max: Record<Metric, number> };
export type LighthouseBudget = Record<FormFactor, FormFactorBudget>;

export type Sample = { scores: Record<Category, number>; metrics: Record<Metric, number> };

export function readBudget(file = "lighthouse-budget.json"): LighthouseBudget {
  const budget: LighthouseBudget = JSON.parse(readFileSync(file, "utf8"));
  for (const formFactor of ["mobile", "desktop"] as const) {
    const { minScore, max } = budget[formFactor] ?? {};
    const missing = [minScore, ...METRIC_IDS.map((id) => max?.[id])].some((value) => typeof value !== "number");
    if (missing) throw new Error(`${file}: ${formFactor} needs a numeric minScore and a max for ${METRIC_IDS.join(", ")}`);
  }
  return budget;
}

export function median(values: readonly number[]): number {
  if (values.length === 0) throw new Error("Expected at least one value");
  const sorted = values.toSorted((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[middle]! : (sorted[middle - 1]! + sorted[middle]!) / 2;
}

const record = <K extends string>(keys: readonly K[], value: (key: K) => number) =>
  Object.fromEntries(keys.map((key) => [key, value(key)])) as Record<K, number>;

export const summarize = (samples: readonly Sample[]): Sample => ({
  scores: record(CATEGORIES, (id) => median(samples.map(({ scores }) => scores[id]))),
  metrics: record(METRIC_IDS, (id) => median(samples.map(({ metrics }) => metrics[id]))),
});

const plain = (id: Metric, value: number) => (id === "cumulative-layout-shift" ? value.toFixed(3) : String(Math.round(value)));
export const format = (id: Metric, value: number) => `${plain(id, value)}${METRICS[id].unit}`;

export const minScore = (id: Category, budget: FormFactorBudget) => (id === "performance" ? budget.minScore : 100);

export function breaches(measured: Sample, budget: FormFactorBudget): string[] {
  const scores = CATEGORIES.filter((id) => measured.scores[id] < minScore(id, budget)).map((id) => `${id} ${measured.scores[id]} < ${minScore(id, budget)}`);
  const metrics = METRIC_IDS.filter((id) => measured.metrics[id] > budget.max[id]).map(
    (id) => `${METRICS[id].label} ${format(id, measured.metrics[id])} > ${format(id, budget.max[id])}`,
  );
  return [...scores, ...metrics];
}
