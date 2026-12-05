import assert from "node:assert/strict";
import test from "node:test";
import { compare, names } from "./trace-renders.mjs";

const lock = Object.fromEntries(names().map((name, i) => [name, String(i).padStart(64, "0")]));

test("a lock that matches every planned render passes", () => {
  assert.deepEqual(compare(lock, { ...lock }), []);
});

test("a wrong hash fails", () => {
  const [first] = names();
  assert.match(compare({ ...lock, [first]: "f".repeat(64) }, lock).join("\n"), new RegExp(`${first}: native`));
});

test("a missing row fails", () => {
  const [first, ...rest] = names();
  const short = Object.fromEntries(rest.map((name) => [name, lock[name]]));
  assert.match(compare(short, lock).join("\n"), new RegExp(`${first}: planned but missing`));
});

test("an extra row fails", () => {
  assert.match(compare({ ...lock, "extra-390-light.png": "0".repeat(64) }, lock).join("\n"), /extra-390-light\.png: in .* but not planned/);
});
