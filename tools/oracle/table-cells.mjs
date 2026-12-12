import { readFileSync, writeFileSync } from "node:fs";
import { launch, newPage, visit } from "./lib.mjs";

const FIXTURE = "tests/fixtures/github/table-cells.json";
const PAGE = "https://github.com/stickerdaniel/sosie-canary/issues/8";
const COMMENT = "7323897794";
const BLOCKS = "table, p, ul, ol, li, div.highlight, pre";
const VARIANTS = [
  ["light", 800],
  ["dark", 800],
  ["light", 390],
  ["dark", 390],
];

const fixture = JSON.parse(readFileSync(FIXTURE, "utf8"));
const browser = await launch();
try {
  for (const c of fixture.cases) c.variants = [];
  for (const [theme, viewport] of VARIANTS) {
    const { context, page } = await newPage(browser, { width: viewport, height: 1400, dpr: 2, theme });
    let at = null;
    for (const c of fixture.cases) {
      if (at !== (c.page ?? PAGE)) {
        at = c.page ?? PAGE;
        await visit(page, at);
      }
      const got = await page.evaluate(([html, selector, id]) => {
        const anchor = id && document.getElementById(`issuecomment-${id}`);
        const box = anchor ? (anchor.closest(".react-issue-comment, .timeline-comment, .js-timeline-item") ?? anchor) : document.querySelector('[data-testid="issue-body"]');
        const body = [...box.querySelectorAll(".markdown-body")].find((e) => !e.querySelector(".markdown-body"));
        if (anchor) body.innerHTML = html;
        for (const pre of body.querySelectorAll(".highlight > pre")) {
          pre.insertAdjacentHTML("afterend", '<div class="zeroclipboard-container position-absolute right-0 top-0"></div>');
        }
        const origin = body.getBoundingClientRect();
        const task = (e) => e.localName === "li" && e.querySelector("input[type=checkbox]");
        const blocks = [...body.querySelectorAll(selector)].filter((e) => !task(e)).map((e) => {
          const r = e.getBoundingClientRect();
          const tag = e.tagName.toLowerCase();
          const block = { tag, x: r.x - origin.x, y: r.y - origin.y, w: r.width, h: r.height };
          if (tag === "p" || tag === "pre") {
            const range = document.createRange();
            range.selectNodeContents(e);
            const first = range.getClientRects()[0];
            if (first && e.textContent.trim()) block.textX = first.x - origin.x;
          }
          return block;
        });
        return { width: origin.width, font: getComputedStyle(body).font, blocks };
      }, [c.html, BLOCKS, c.page ? null : COMMENT]);
      c.variants.push({ theme, viewport, ...got });
    }
    await context.close();
  }
  fixture.source = `${browser.version()} in sosie-ref, the HTML of POST /markdown or, for bare-lines and wrapped-lines, pre samples from code-blocks.json in the body of comment ${COMMENT} on ${PAGE}, or for a case with a page the description there as posted at dpr 2, Noto Sans by the fallback of GitHub's font stack, each highlighted pre followed by the div.zeroclipboard-container that GitHub's script adds there, also in table cells as on github/markup#1640; x and y relative to the markdown body; by tools/oracle/table-cells.mjs on ${new Date().toISOString().slice(0, 10)}`;
} finally {
  await browser.close();
}
writeFileSync(FIXTURE, `${JSON.stringify(fixture, null, 1)}\n`);
