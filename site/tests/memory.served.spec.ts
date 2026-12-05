import { execFileSync } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";
import { expect, stream, test } from "./mock.ts";
import type { Ran } from "./replay/worker.ts";

const MiB = 1 << 20;
const CEILING_MIB = { chromium: 46.6, firefox: 16.4, webkit: 41 };
const CONTENT = { chromium: / --type=renderer /, firefox: / tab$/, webkit: /WebProcess / };

type Row = { pid: number; ppid: number; kib: number; args: string };

function processes(): Row[] {
  return execFileSync("ps", ["-A", "-o", "pid=,ppid=,rss=,args="], { encoding: "utf8" })
    .trim()
    .split("\n")
    .flatMap((line) => {
      const [, pid, ppid, kib, args] = /^\s*(\d+)\s+(\d+)\s+(\d+)\s+(.*)$/.exec(line) ?? [];
      return pid ? [{ pid: Number(pid), ppid: Number(ppid), kib: Number(kib), args: args! }] : [];
    });
}

function contentPids(root: number, content: RegExp): Set<number> {
  const rows = processes();
  const tree = new Set([root]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const { pid, ppid } of rows) {
      if (tree.has(ppid) && !tree.has(pid)) {
        tree.add(pid);
        grew = true;
      }
    }
  }
  return new Set(rows.filter(({ pid, args }) => tree.has(pid) && content.test(args)).map(({ pid }) => pid));
}

function kibOf(pids: Set<number>): number {
  return execFileSync("ps", ["-o", "rss=", "-p", [...pids].join(",")], { encoding: "utf8" })
    .trim()
    .split(/\s+/)
    .reduce((sum, kib) => sum + Number(kib), 0);
}

test("a 256 MiB answer at 10 Mbps ends with fetch-timeout inside the engine's memory ceiling", async ({ playwright, browserName, mock, baseURL }) => {
  test.skip(browserName === "webkit" && process.platform === "darwin", "WebKit on macOS runs pages in XPC services outside the browser's process tree");
  test.setTimeout(120_000);
  const server = await playwright[browserName].launchServer({ proxy: { server: mock.proxy, bypass: "127.0.0.1" } });
  try {
    const browser = await playwright[browserName].connect(server.wsEndpoint());
    const page = await (await browser.newContext({ ignoreHTTPSErrors: true, baseURL })).newPage();
    await page.goto("/replay-test/");
    expect(await page.evaluate(() => window.sosie.ready)).toMatchObject({ ready: true });
    mock.handle((_request, response) => stream(response, 256 * MiB, 10e6));
    await page.requestGC();
    await sleep(1_000);
    const pids = contentPids(server.process().pid!, CONTENT[browserName]);
    expect(pids.size, "content processes of the browser").toBeGreaterThan(0);
    const baseline = kibOf(pids);
    let peak = baseline;
    const sampler = setInterval(() => (peak = Math.max(peak, kibOf(pids))), 25);
    const ran = (await page.evaluate(() => window.sosie.run({ kind: "calls", count: 1, nowMs: 0 }))) as Ran;
    await sleep(1_000);
    clearInterval(sampler);
    await browser.close();
    const growth = (peak - baseline) / 1024;
    const line = `${browserName}: ${"error" in ran.result ? ran.result.error.code : "done"} after ${Math.round(ran.ms)} ms, ${ran.result.read} bytes read, ${ran.result.delivered} delivered, content peak growth ${growth.toFixed(1)} MiB in ${pids.size} processes, ceiling ${CEILING_MIB[browserName]} MiB`;
    test.info().annotations.push({ type: "memory", description: line });
    console.log(line);
    expect("error" in ran.result && ran.result.error.code).toBe("fetch-timeout");
    expect(ran.result.delivered).toBe(0);
    expect(growth).toBeLessThan(CEILING_MIB[browserName]);
  } finally {
    await server.close();
  }
});
