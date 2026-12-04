import { execFileSync } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";
import { expect, stream, test } from "./mock.ts";
import type { Ran } from "./replay/worker.ts";

const MiB = 1 << 20;
const CEILING_MIB = { chromium: 63.3, firefox: 76.4, webkit: 70.7 };

function treeKiB(root: number): number {
  const rows = execFileSync("ps", ["-A", "-o", "pid=,ppid=,rss="], { encoding: "utf8" })
    .trim()
    .split("\n")
    .map((line) => line.trim().split(/\s+/).map(Number) as [number, number, number]);
  const tree = new Set([root]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const [pid, ppid] of rows) {
      if (tree.has(ppid) && !tree.has(pid)) {
        tree.add(pid);
        grew = true;
      }
    }
  }
  return rows.filter(([pid]) => tree.has(pid)).reduce((sum, [, , rss]) => sum + rss, 0);
}

test("a 256 MiB answer at 10 Mbps ends with fetch-timeout inside the engine's memory ceiling", async ({ playwright, browserName, mock, baseURL }) => {
  test.setTimeout(120_000);
  const server = await playwright[browserName].launchServer({ proxy: { server: mock.proxy, bypass: "127.0.0.1" } });
  try {
    const browser = await playwright[browserName].connect(server.wsEndpoint());
    const page = await (await browser.newContext({ ignoreHTTPSErrors: true, baseURL })).newPage();
    await page.goto("/replay-test/");
    expect(await page.evaluate(() => window.sosie.ready)).toMatchObject({ ready: true });
    mock.handle((_request, response) => stream(response, 256 * MiB, 10e6));
    await sleep(1_000);
    const pid = server.process().pid!;
    const baseline = treeKiB(pid);
    let peak = baseline;
    const sampler = setInterval(() => (peak = Math.max(peak, treeKiB(pid))), 25);
    const ran = (await page.evaluate(() => window.sosie.run({ kind: "calls", count: 1, nowMs: 0 }))) as Ran;
    await sleep(1_000);
    clearInterval(sampler);
    await browser.close();
    const growth = (peak - baseline) / 1024;
    const line = `${browserName}: ${"error" in ran.result ? ran.result.error.code : "done"} after ${Math.round(ran.ms)} ms, ${ran.result.read} bytes read, ${ran.result.delivered} delivered, peak growth ${growth.toFixed(1)} MiB, ceiling ${CEILING_MIB[browserName]} MiB`;
    test.info().annotations.push({ type: "memory", description: line });
    console.log(line);
    expect("error" in ran.result && ran.result.error.code).toBe("fetch-timeout");
    expect(ran.result.delivered).toBe(0);
    expect(growth).toBeLessThan(CEILING_MIB[browserName]);
  } finally {
    await server.close();
  }
});
