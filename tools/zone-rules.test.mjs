import assert from "node:assert/strict";
import { test } from "node:test";
import { plan, RULES } from "./zone-rules.mjs";

const rule = RULES.http_request_transform;
const foreign = { id: "f1", ref: "someone_else", expression: "true", action: "rewrite", enabled: true, version: "3", last_updated: "2026-12-01" };
const served = (overrides = {}) => ({ id: "r1", version: "2", last_updated: "2026-12-05", ...rule, ...overrides });

test("an empty phase gets the rule", () => {
  assert.deepEqual(plan([], rule), { before: null, rules: [rule] });
});

test("a missing rule is appended after the rules already in the phase, which keep their ids", () => {
  const { rules } = plan([foreign], rule);
  assert.deepEqual(rules, [{ id: "f1", ref: "someone_else", expression: "true", action: "rewrite", enabled: true }, rule]);
});

test("a served rule equal to the wanted one needs no write", () => {
  assert.equal(plan([foreign, served()], rule).rules, null);
});

test("a served rule with another expression is replaced in place under its id", () => {
  const { before, rules } = plan([served({ expression: "false" }), foreign], rule);
  assert.equal(before.expression, "false");
  assert.deepEqual(rules[0], { id: "r1", ...rule });
  assert.equal(rules[1].ref, "someone_else");
  assert.equal(rules.length, 2);
});

test("a disabled served rule is enabled again", () => {
  assert.deepEqual(plan([served({ enabled: false })], rule).rules, [{ id: "r1", ...rule }]);
});
