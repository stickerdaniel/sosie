import { test } from "node:test";
import assert from "node:assert/strict";
import { redact, sources } from "./media.mjs";

const SIGNED = "https://private-user-images.githubusercontent.com/1/2-a.png?jwt=eyJ.synthetic.token&amp;x=1";

test("redact drops the query of a media URL and keeps other URLs", () => {
  const html = `<a href="${SIGNED}"><img src="${SIGNED}" alt="a"></a> <a href="https://github.com/o/r?tab=1">r</a>`;
  const out = redact(html);
  assert.ok(!out.includes("jwt"), out);
  assert.ok(out.includes('src="https://private-user-images.githubusercontent.com/1/2-a.png"'), out);
  assert.ok(out.includes("https://github.com/o/r?tab=1"), out);
});

test("sources lists image and picture sources in body order", () => {
  const html = `<p><img src="https://a/1.png"></p><picture><source media="(prefers-color-scheme: dark)" srcset="https://a/2.png 2x"><img alt="t" src="https://a/3.png"></picture>`;
  assert.deepEqual(sources(html), ["https://a/1.png", "https://a/2.png", "https://a/3.png"]);
});
