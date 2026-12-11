import { auth } from "#lib/auth/page.ts";
import { demo, type Demo, type Redrawn, type Shown } from "#lib/sosie/client.ts";
import { AUTH_CHANGED, type Bearer } from "#lib/sosie/cooldown.ts";
import type { JobSource, Progress, View } from "#lib/sosie/job.ts";

let instance: Demo | undefined;
let warming = false;
let addressUsed = false;

const session = (): Demo => {
  if (instance) return instance;
  instance = demo();
  auth().onIdentity(() => instance?.cancel());
  return instance;
};

const ZERO = { fetches: 0, answers: 0, delivered: 0, read: 0 };
const refused = (code: string): Shown => ({ kind: "error", counts: ZERO, error: { code, message: "", sosieError: false } });

export function warm(): void {
  if (warming) return;
  warming = true;
  const start = () => session().warm();
  if (document.readyState === "complete") start();
  else addEventListener("load", start, { once: true });
}

export function takeAddress(): boolean {
  if (addressUsed) return false;
  addressUsed = true;
  return true;
}

export async function run(source: JobSource, view: View, onProgress: (progress: Progress) => void): Promise<Shown> {
  if (!("link" in source)) return session().submit(source, view, onProgress);
  instance?.cancel();
  const tab = auth();
  const admit = await tab.gate();
  if (admit.kind === "refused") return refused(`auth-${admit.notice}`);
  const bearer: Bearer | undefined = admit.kind === "auth" ? { token: admit.token, identity: `user:${admit.id}`, admit: () => tab.stillCurrent(admit.sid) } : undefined;
  const shown = await session().submit(source, view, onProgress, bearer);
  if (shown.kind === "error" && shown.authRejected && admit.kind === "auth") await tab.rejected(admit.token);
  if (shown.kind === "error" && shown.error.code === AUTH_CHANGED) tab.visible();
  return shown;
}

export const redraw = (view: View): Promise<Redrawn> => session().redraw(view);

export const cancel = (): void => instance?.cancel();

export function onSignOut(listener: () => void): () => void {
  const forget = auth().onIdentity((tab) => {
    if (tab.kind === "anon") listener();
  });
  return () => void forget();
}
