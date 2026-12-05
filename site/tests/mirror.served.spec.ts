import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";

test.beforeEach(({ browserName }) => test.skip(browserName !== "chromium", "the served bytes and headers do not depend on the engine"));

for (const [path, twin] of [["/_md/", "index.md"], ["/_md/about", "about.md"], ["/_md/contact", "contact.md"], ["/_md/privacy", "privacy.md"]]) {
  test(`${path} serves ${twin} as text/markdown`, async ({ request }) => {
    const response = await request.get(path!, { maxRedirects: 0 });
    expect(response.status()).toBe(200);
    expect(response.headers()["content-type"]).toBe("text/markdown; charset=utf-8");
    expect(await response.text()).toBe(readFileSync(`build/${twin}`, "utf8"));
  });
}

for (const path of ["/_md/nowhere", "/_md/__probe-404/deeper"]) {
  test(`${path} answers 404 with the Markdown not-found page`, async ({ request }) => {
    const response = await request.get(path, { maxRedirects: 0 });
    expect(response.status()).toBe(404);
    expect(response.headers()["content-type"]).toBe("text/markdown; charset=utf-8");
    expect(await response.text()).toBe(readFileSync("build/_md/404.html", "utf8"));
  });
}
