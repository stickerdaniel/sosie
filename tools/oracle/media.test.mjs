import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { download, MAX_MEDIA_BYTES, recorded, redact, sources, unready } from "./media.mjs";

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

test("recorded API answers keep valid JSON without the signed query", () => {
  const answer = JSON.stringify({ body_html: `<img src="${SIGNED}" alt="a">` });
  const out = recorded(Buffer.from(answer), "application/json; charset=utf-8").toString("utf8");
  assert.ok(!out.includes("eyJ"), out);
  assert.equal(JSON.parse(out).body_html, '<img src="https://private-user-images.githubusercontent.com/1/2-a.png" alt="a">');
});

test("recorded binary answers keep their bytes", () => {
  const avatar = readFileSync(
    new URL("../../tests/fixtures/github/avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png", import.meta.url),
  );
  assert.ok(recorded(avatar, "image/png").equals(avatar));
});

const CAMO = "https://camo.githubusercontent.com/a";
const answer = (status, { location, body = [] } = {}) => ({ status, ok: status >= 200 && status < 300, headers: new Headers(location ? { location } : {}), body });
const serving = (answers) => {
  const seen = [];
  return { seen, get: async (url) => (seen.push(url), answers.shift()) };
};

test("download follows redirects only on the image hosts and caps the bytes", async () => {
  const ok = serving([answer(302, { location: "/b?jwt=eyJ.redirect" }), answer(200, { body: [Buffer.from([1, 2])] })]);
  assert.deepEqual([...(await download(CAMO, ok.get))], [1, 2]);
  assert.deepEqual(ok.seen, [CAMO, "https://camo.githubusercontent.com/b?jwt=eyJ.redirect"]);
  for (const location of ["https://outside.example/a.png?jwt=eyJ.redirect", "http://camo.githubusercontent.com/a"]) {
    const off = serving([answer(302, { location }), answer(200)]);
    await assert.rejects(download(CAMO, off.get), (e) => !e.message.includes("eyJ") && /outside the image hosts/.test(e.message));
    assert.equal(off.seen.length, 1);
  }
  const big = serving([answer(200, { body: [Buffer.alloc(MAX_MEDIA_BYTES), Buffer.alloc(1)] })]);
  await assert.rejects(download(CAMO, big.get), /more than/);
  assert.equal(await download(CAMO, serving([answer(404)]).get), "broken");
});

test("unready names an image without its pinned source", () => {
  const f = { key: "i02", media: { [CAMO]: "card.jpg" } };
  const shown = (src, natural = [240, 160]) => ({ src, natural, complete: true });
  assert.deepEqual(unready(f, [shown(`${CAMO}?x=1`)]), []);
  assert.equal(unready(f, [shown("")]).length, 1);
  assert.equal(unready(f, [shown("https://camo.githubusercontent.com/other")]).length, 1);
  assert.equal(unready(f, [shown(CAMO, [0, 0])]).length, 1);
  assert.equal(unready(f, []).length, 1);
  assert.deepEqual(unready({ key: "m01" }, [shown("")]), []);
});
