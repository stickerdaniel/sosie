import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";

test("only an explicitly selected synthetic capture replaces its original and compatibility record", (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "sosie-stamp-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const run = (...args) => execFileSync(process.execPath, [resolve("tools/golden-stamp.mjs"), ...args], { cwd, stdio: "pipe" });
  const stage = join(cwd, "target/oracle");
  mkdirSync(stage, { recursive: true });
  mkdirSync(join(cwd, "tests/golden"), { recursive: true });
  for (const path of ["tools", "assets", "tests/fixtures", "tests/golden/synthetic", "tests/golden/page", "tests/golden/pixels.lock.json"]) {
    symlinkSync(resolve(path), join(cwd, path));
  }
  const path = "tests/golden/stamps.json";
  copyFileSync(path, join(cwd, path));
  const stamps = () => JSON.parse(readFileSync(join(cwd, path))).goldens;
  const old = stamps();
  const { browser, clock, launchArgs } = old["synthetic-text"].capture;
  const reference = { ok: true, image: "synthetic", browser };
  writeFileSync(join(cwd, "verify.json"), JSON.stringify(reference));
  for (const mode of ["geometry", "paint"]) {
    for (const n of [1, 2]) {
      writeFileSync(join(stage, `${mode}-${n}.log`), JSON.stringify({ mode, browser, clock, args: launchArgs }));
    }
  }
  writeFileSync(join(stage, "image-id"), "script-faces");
  writeFileSync(join(stage, "verify-record"), "script.json");
  writeFileSync(join(cwd, "script.json"), JSON.stringify({ ...reference, image: "script-faces" }));
  run("--write");
  run("--check");
  assert.deepEqual(stamps(), old);
  assert.throws(() => run("--write", "--synthetic", "text"), /synthetic-text/);
  run("--record", "text,paint", "verify.json");
  run("--write");
  assert.deepEqual(stamps(), old);
  run("--write", "--verify", "script.json");
  const verified = stamps();
  for (const [name, stamp] of Object.entries(verified)) {
    assert.deepEqual(stamp.capture, old[name].capture);
    assert.equal(stamp.compatible.reference.image, "script-faces");
  }
  run("--write", "--synthetic", "text");
  run("--check");
  const fresh = stamps();
  assert.equal(fresh["synthetic-text"].capture.image, "synthetic");
  assert.equal(fresh["synthetic-text"].compatible, undefined);
  assert.deepEqual(fresh["synthetic-paint"], verified["synthetic-paint"]);
});
