export type ThemeName = "light" | "dark";
export type FormatName = "png" | "webp";

interface Output {
  input: string;
  theme: ThemeName;
  format: FormatName;
  width: number;
}

export type Job = (Output & { kind: "render"; packs: "load" | "skip" }) | (Output & { kind: "chart" });

export interface Warning {
  code: string;
  element: string;
  impact: "loss" | "info";
  origin: "resolve" | "render";
}

export type Outcome =
  | { ok: true; sha256: string; bytes: number; ms: number; memory: number; warnings: Warning[]; packs: string[] }
  | { ok: false; code: string; message: string; trapped: boolean };

export interface Request {
  id: number;
  job: Job;
}

export interface Reply {
  id: number;
  outcome: Outcome;
}

export interface Harness {
  run(job: Job): Promise<Outcome>;
}

declare global {
  interface Window {
    harness?: Harness;
  }
}
