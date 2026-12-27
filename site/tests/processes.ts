import { readdirSync, readFileSync } from "node:fs";

function unlessGone<T>(read: () => T, gone: T): T {
  try {
    return read();
  } catch (error) {
    if (["ENOENT", "ESRCH"].includes((error as NodeJS.ErrnoException).code ?? "")) return gone;
    throw error;
  }
}

const words = (file: string) => unlessGone(() => readFileSync(file, "utf8").split(/\s+/).filter(Boolean), []);

function leaves(pid: number): number[] {
  const threads = unlessGone(() => readdirSync(`/proc/${pid}/task`), []);
  const children = threads.flatMap((thread) => words(`/proc/${pid}/task/${thread}/children`));
  return children.length === 0 ? [pid] : children.flatMap((child) => leaves(Number(child)));
}

export const mainThreadMs = (pid: number) => Number(words(`/proc/${pid}/schedstat`)[0] ?? 0) / 1e6;

export async function busiestLeaf(root: number, run: () => Promise<void>): Promise<{ pid: number; ms: number }> {
  const before = leaves(root).map((pid) => ({ pid, ms: mainThreadMs(pid) }));
  await run();
  const worked = before.map(({ pid, ms }) => ({ pid, ms: mainThreadMs(pid) - ms }));
  return worked.reduce((busiest, process) => (process.ms > busiest.ms ? process : busiest));
}
