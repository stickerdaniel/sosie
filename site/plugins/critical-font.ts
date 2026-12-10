import { readFileSync } from "node:fs";
import { join } from "node:path";
import subsetFont from "subset-font";
import type { Plugin } from "vite";
import { HOME } from "../src/lib/home.ts";

const ID = "virtual:sosie/critical-font.css";

const CRITICAL_FAMILY = "Sosie Sans Critical";

const SOURCES = [
  { file: "sosie-sans-ascii-wdth-normal.woff2", covers: (code: number) => (code >= 0x20 && code <= 0x7e) || code === 0x2026 },
  { file: "sosie-sans-arrow-wdth-normal.woff2", covers: (code: number) => code === 0x2192 },
] as const;

const hex = (code: number) => `U+${code.toString(16).toUpperCase()}`;

export async function criticalFontCss(fonts: string, text: string): Promise<string> {
  const codes = [...new Set([...text].map((char) => char.codePointAt(0)!))].sort((a, b) => a - b);
  const missing = codes.filter((code) => !SOURCES.some((source) => source.covers(code)));
  if (missing.length) throw new Error(`no site font covers ${missing.map(hex).join(", ")}`);
  const faces = await Promise.all(
    SOURCES.map(async ({ file, covers }) => {
      const own = codes.filter(covers);
      if (own.length === 0) return "";
      const subset = await subsetFont(readFileSync(join(fonts, file)), String.fromCodePoint(...own), { targetFormat: "woff2" });
      return `@font-face{font-family:"${CRITICAL_FAMILY}";src:url(data:font/woff2;base64,${subset.toString("base64")}) format("woff2");font-weight:400 700;font-stretch:100% 112%;font-display:block;unicode-range:${own.map(hex).join(",")}}`;
    }),
  );
  return faces.join("\n");
}

export function criticalFont(fonts: string): Plugin {
  return {
    name: "sosie-critical-font",
    resolveId: (id) => (id === ID ? `\0${ID}` : undefined),
    load: (id) => (id === `\0${ID}` ? criticalFontCss(fonts, HOME.headline) : undefined),
  };
}
