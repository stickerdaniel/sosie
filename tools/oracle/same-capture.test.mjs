import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, deflateSync } from "node:zlib";
import { decodePng, sameCapture } from "./same-capture.mjs";

const DATA = new URL("testdata/same-capture/", import.meta.url).pathname;
const SHOT = "light-390/m58-long-comment";

function encodePng({ width, height, rgba }) {
  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) rgba.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const frame = Buffer.alloc(8 + body.length);
    frame.writeUInt32BE(data.length, 0);
    body.copy(frame, 4);
    frame.writeUInt32BE(crc32(body), 4 + body.length);
    return frame;
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 6, 0, 0, 0], 8);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", header), chunk("IDAT", deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

function copyOfB(edit) {
  const dir = mkdtempSync(join(tmpdir(), "same-capture-"));
  cpSync(join(DATA, "b"), dir, { recursive: true });
  edit(dir);
  return dir;
}

function flip(dir, x, y) {
  const path = join(dir, `${SHOT}.png`);
  const png = decodePng(readFileSync(path));
  png.rgba[(y * png.width + x) * 4] ^= 1;
  writeFileSync(path, encodePng(png));
}

test("two m58 captures that differ only at the masked copy button pass", () => {
  const a = readFileSync(join(DATA, "a", `${SHOT}.png`));
  const b = readFileSync(join(DATA, "b", `${SHOT}.png`));
  assert.ok(!a.equals(b));
  assert.deepEqual(sameCapture(join(DATA, "a"), join(DATA, "b")), {
    compared: 2,
    masked: [`${SHOT}.png: 20 px differ inside the masks`],
    problems: [],
  });
});

test("one pixel outside the masks fails the comparison", () => {
  const b = copyOfB((dir) => flip(dir, 10, 10));
  assert.deepEqual(sameCapture(join(DATA, "a"), b).problems, [`${SHOT}.png: 1 px differ outside the masks, first at device (10, 10)`]);
});

test("the mask covers the device pixels of its CSS box and no more", () => {
  for (const [x, y] of [[563, 40], [632, 40], [600, 13], [600, 84]]) {
    const b = copyOfB((dir) => flip(dir, x, y));
    assert.match(sameCapture(join(DATA, "a"), b).problems.join("\n"), new RegExp(`device \\(${x}, ${y}\\)`));
  }
  for (const [x, y] of [[564, 40], [631, 40], [600, 14], [600, 83]]) {
    const b = copyOfB((dir) => flip(dir, x, y));
    assert.deepEqual(sameCapture(join(DATA, "a"), b).problems, []);
  }
});

function moveMask(dir) {
  const path = join(dir, `${SHOT}.json`);
  writeFileSync(path, readFileSync(path, "utf8").replace('"x":282', '"x":281'));
}

test("geometry that differs fails even when the pixels match", () => {
  const b = copyOfB((dir) => {
    moveMask(dir);
    cpSync(join(DATA, "a", `${SHOT}.png`), join(dir, `${SHOT}.png`));
  });
  assert.deepEqual(sameCapture(join(DATA, "a"), b).problems, [`${SHOT}.json: bytes differ`]);
});

test("pixels inside a mask count as differences when the geometry differs", () => {
  const b = copyOfB(moveMask);
  const result = sameCapture(join(DATA, "a"), b);
  assert.deepEqual(result.problems, [`${SHOT}.json: bytes differ`, `${SHOT}.png: bytes differ`]);
  assert.deepEqual(result.masked, []);
});

test("the command exits 1 on a problem and 0 without one", () => {
  const run = (b) => {
    try {
      execFileSync(process.execPath, [new URL("same-capture.mjs", import.meta.url).pathname, join(DATA, "a"), b], { stdio: "pipe" });
      return 0;
    } catch (e) {
      return e.status;
    }
  };
  assert.equal(run(join(DATA, "b")), 0);
  assert.equal(run(copyOfB((dir) => flip(dir, 10, 10))), 1);
});
