import { chromium } from "@playwright/test";
import lighthouse from "lighthouse";
import { writeFileSync } from "node:fs";

const [url = "http://127.0.0.1:8788/", runs = "5", tag = "base", rate = "1"] = process.argv.slice(2);
const PORT = 9333;
const browser = await chromium.launch({ args: [`--remote-debugging-port=${PORT}`] });
const out = [];
let stop = () => {};
if (Number(rate) > 1) {
  const { webSocketDebuggerUrl } = await (await fetch(`http://127.0.0.1:${PORT}/json/version`)).json();
  const ws = new WebSocket(webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener("open", r, { once: true }));
  let id = 0;
  const pending = new Map();
  ws.addEventListener("message", (e) => { const m = JSON.parse(e.data); pending.get(m.id)?.(m); pending.delete(m.id); });
  const send = (method, params = {}, sessionId) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params, sessionId })); });
  const sessions = new Map();
  const timer = setInterval(async () => {
    const { result } = await send("Target.getTargets");
    for (const t of result?.targetInfos ?? []) {
      if (t.type !== "page") continue;
      if (!sessions.has(t.targetId)) sessions.set(t.targetId, (await send("Target.attachToTarget", { targetId: t.targetId, flatten: true })).result?.sessionId);
      const s = sessions.get(t.targetId);
      if (s) send("Emulation.setCPUThrottlingRate", { rate: Number(rate) }, s);
    }
  }, 20);
  stop = () => { clearInterval(timer); ws.close(); };
}
try {
  for (let run = 0; run < Number(runs); run++) {
    const { lhr } = await lighthouse(url, { port: PORT, onlyCategories: ["performance"], logLevel: "error", output: "json" });
    const a = lhr.audits;
    const m = a.metrics.details.items[0];
    const d = a.diagnostics.details.items[0];
    const reqs = a["network-requests"].details.items.map((r) => ({
      url: r.url.replace(url, "/"),
      start: Math.round(r.networkRequestTime),
      end: Math.round(r.networkEndTime),
      kb: Math.round(r.transferSize / 102.4) / 10,
      prio: r.priority,
      type: r.resourceType,
    }));
    const row = {
      score: Math.round(lhr.categories.performance.score * 100),
      fcp: Math.round(m.firstContentfulPaint),
      lcp: Math.round(m.largestContentfulPaint),
      si: Math.round(m.speedIndex),
      oFcp: Math.round(m.observedFirstContentfulPaint),
      oLcp: Math.round(m.observedLargestContentfulPaint),
      oLoad: Math.round(m.observedLoad),
      rtt: d.rtt,
      maxServerLatency: d.maxServerLatency,
      throughput: d.throughput,
      reqs,
      cls: a["cumulative-layout-shift"].numericValue,
      tbt: Math.round(a["total-blocking-time"].numericValue),
    };
    row.fontsIn = reqs.filter((q) => q.type === "Font" && q.end <= row.oLcp).length;
    row.graphKb = Math.round(reqs.filter((q) => q.end <= row.oLcp && !(q.type === "Image" && q.prio === "Low")).reduce((sum, q) => sum + q.kb, 0));
    out.push(row);
    console.log(`${tag} ${row.score} fcp ${row.fcp} lcp ${row.lcp} si ${row.si} | observed fcp ${row.oFcp} lcp ${row.oLcp} load ${row.oLoad} | server ${row.maxServerLatency?.toFixed?.(1)} | cls ${row.cls.toFixed(3)} tbt ${row.tbt} fontsIn ${row.fontsIn} graphKb ${row.graphKb}`);
  }
} finally {
  stop();
  await browser.close();
}
writeFileSync(`/tmp/probe-${tag}.json`, JSON.stringify(out, null, 1));
const scores = out.map((r) => r.score).sort((x, y) => x - y);
console.log(`${tag} scores ${scores.join(" ")} min ${scores[0]} median ${scores[Math.floor(scores.length / 2)]}`);
