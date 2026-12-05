import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { moved } from "./moved.mjs";

const dir = mkdtempSync(join(tmpdir(), "moved-"));
writeFileSync(join(dir, "m43.json"), JSON.stringify({ box: { x: 33, y: 541, w: 324, h: 84 } }));
writeFileSync(join(dir, "m02.json"), JSON.stringify({ frame: { x: 16, y: 607, w: 358, h: 188 } }));

test("a capture 100 px above the stored box names the shift", () => {
  assert.equal(moved(dir, "m43", "box", { y: 441 }), "m43 box.y is 441, git has 541 (-100 px)");
});

test("a comment frame below the stored frame names the shift", () => {
  assert.equal(moved(dir, "m02", "frame", { y: 707 }), "m02 frame.y is 707, git has 607 (+100 px)");
});

test("a capture at the stored position passes", () => {
  assert.equal(moved(dir, "m43", "box", { y: 541 }), null);
});

test("a fixture without stored geometry passes", () => {
  assert.equal(moved(dir, "k99", "box", { y: 10 }), null);
});
