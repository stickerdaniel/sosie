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

function threadsOfLeaves(pid: number): string[] {
  const threads = unlessGone(() => readdirSync(`/proc/${pid}/task`), []).map((id) => `/proc/${pid}/task/${id}`);
  const children = threads.flatMap((thread) => words(`${thread}/children`));
  return children.length === 0 ? threads : children.flatMap((child) => threadsOfLeaves(Number(child)));
}

export const cpuMs = (thread: string) => Number(words(`${thread}/schedstat`)[0] ?? 0) / 1e6;

export async function busiestThread(root: number, run: () => Promise<unknown>): Promise<{ thread: string; ms: number }> {
  const before = threadsOfLeaves(root).map((thread) => ({ thread, ms: cpuMs(thread) }));
  await run();
  const worked = before.map(({ thread, ms }) => ({ thread, ms: cpuMs(thread) - ms }));
  return worked.reduce((busiest, one) => (one.ms > busiest.ms ? one : busiest));
}
