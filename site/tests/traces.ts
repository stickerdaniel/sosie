import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Exchange } from "./mock.ts";

export const TRACES = "../crates/sosie-web/tests/traces";

export type Trace = {
  name: string;
  input: { link: string } | { spec: string } | { calls: number };
  now: number;
  exchanges: Exchange[];
  expected: string;
};

export function trace(name: string): Trace {
  const file = JSON.parse(readFileSync(join(TRACES, `${name}.json`), "utf8"));
  const kind = ["resolved", "error"].find((k) => readdirSync(TRACES).includes(`${name}.${k}.json`));
  if (!kind) throw new Error(`${name}: no resolved or error file`);
  return { name, ...file, expected: readFileSync(join(TRACES, `${name}.${kind}.json`), "utf8") };
}

export function traces(): Trace[] {
  return readdirSync(TRACES)
    .filter((file) => file.split(".").length === 2 && file.endsWith(".json"))
    .sort()
    .map((file) => trace(file.slice(0, -".json".length)));
}

export function specBytes(t: Trace): number[] {
  if (!("spec" in t.input)) throw new Error(`${t.name} is no spec trace`);
  return [...readFileSync(join("..", t.input.spec))];
}
