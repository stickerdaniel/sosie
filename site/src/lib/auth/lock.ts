export const LOCK = "sosie-session";
export const WAIT_MS = 15_000;

export type Held<T> = { kind: "ran"; value: T } | { kind: "cancelled" } | { kind: "timeout" };

export type Locks = Pick<LockManager, "request">;

export type Hold = <T>(callback: () => Promise<T>) => Promise<Held<T>>;

export function holder(locks: Locks, life: AbortSignal, waitMs = WAIT_MS): Hold {
  return async <T>(callback: () => Promise<T>): Promise<Held<T>> => {
    if (life.aborted) return { kind: "cancelled" };
    const wait = new AbortController();
    const onLife = () => wait.abort();
    life.addEventListener("abort", onLife);
    const timer = setTimeout(() => wait.abort(), waitMs);
    let ran = false;
    try {
      const value = await locks.request(LOCK, { mode: "exclusive", signal: wait.signal }, () => {
        ran = true;
        clearTimeout(timer);
        return callback();
      });
      return { kind: "ran", value };
    } catch {
      if (ran) throw new Error("a lock callback threw");
      return life.aborted ? { kind: "cancelled" } : { kind: "timeout" };
    } finally {
      clearTimeout(timer);
      life.removeEventListener("abort", onLife);
    }
  };
}
