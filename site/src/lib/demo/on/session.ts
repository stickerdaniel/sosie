import { demo, type Demo, type Redrawn, type Shown } from "#lib/sosie/client.ts";
import type { JobSource, Progress, View } from "#lib/sosie/job.ts";

let instance: Demo | undefined;
let warming = false;
let addressUsed = false;

const session = (): Demo => (instance ??= demo());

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

export const run = (source: JobSource, view: View, onProgress: (progress: Progress) => void): Promise<Shown> => session().submit(source, view, onProgress);

export const redraw = (view: View): Promise<Redrawn> => session().redraw(view);

export const cancel = (): void => instance?.cancel();
