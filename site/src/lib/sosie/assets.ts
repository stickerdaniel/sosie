export const PACK_FILES = ["NotoColorEmoji.ttf", "NotoSansCJK-Regular.ttc", "NotoSansArabic-Regular.ttf", "NotoSansHebrew-Regular.ttf", "LiberationMono-Italic.ttf", "LiberationMono-BoldItalic.ttf"] as const;

export type PackFile = (typeof PACK_FILES)[number];

export type DemoUrl = `/demo/${string}`;

export type Asset = { url: DemoUrl; bytes: number; sha256: string };

export type Assets = { worker: DemoUrl; wasm: Asset; packs: Record<PackFile, Asset> };

export const isPackFile = (file: string): file is PackFile => (PACK_FILES as readonly string[]).includes(file);

export function byPack<T>(make: (file: PackFile) => T): Record<PackFile, T> {
  return {
    "NotoColorEmoji.ttf": make("NotoColorEmoji.ttf"),
    "NotoSansCJK-Regular.ttc": make("NotoSansCJK-Regular.ttc"),
    "NotoSansArabic-Regular.ttf": make("NotoSansArabic-Regular.ttf"),
    "NotoSansHebrew-Regular.ttf": make("NotoSansHebrew-Regular.ttf"),
    "LiberationMono-Italic.ttf": make("LiberationMono-Italic.ttf"),
    "LiberationMono-BoldItalic.ttf": make("LiberationMono-BoldItalic.ttf"),
  };
}
