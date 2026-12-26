export const PACK_FILES = ["NotoColorEmoji.ttf", "NotoSansCJK-Regular.ttc", "NotoSansArabic-Regular.ttf", "NotoSansHebrew-Regular.ttf", "NotoSans-Italic.ttf", "NotoSans-BoldItalic.ttf", "LiberationMono-Italic.ttf", "LiberationMono-BoldItalic.ttf", "thaidict.dict", "laodict.dict", "khmerdict.dict", "burmesedict.dict", "NotoSansArmenian-Regular.ttf", "NotoSansBengali-Regular.ttf", "NotoSansDevanagari-Regular.ttf", "NotoSansGeorgian-Regular.ttf", "NotoSansKhmer-Regular.ttf", "NotoSansLao-Regular.ttf", "NotoSansTamil-Regular.ttf", "NotoSansThai-Regular.ttf"] as const;

export type PackFile = (typeof PACK_FILES)[number];

export type DemoUrl = `/demo/${string}`;

export type Asset = { url: DemoUrl; bytes: number; sha256: string };

export type Assets = { worker: DemoUrl; wasm: Asset; packs: Record<PackFile, Asset> };

export const packSource = (file: PackFile) => `assets/${file.endsWith(".dict") ? "chromium/icu" : "fonts"}/${file}`;

export const isPackFile = (file: string): file is PackFile => (PACK_FILES as readonly string[]).includes(file);

export function byPack<T>(make: (file: PackFile) => T): Record<PackFile, T> {
  return {
    "NotoColorEmoji.ttf": make("NotoColorEmoji.ttf"),
    "NotoSansCJK-Regular.ttc": make("NotoSansCJK-Regular.ttc"),
    "NotoSansArabic-Regular.ttf": make("NotoSansArabic-Regular.ttf"),
    "NotoSansHebrew-Regular.ttf": make("NotoSansHebrew-Regular.ttf"),
    "NotoSans-Italic.ttf": make("NotoSans-Italic.ttf"),
    "NotoSans-BoldItalic.ttf": make("NotoSans-BoldItalic.ttf"),
    "LiberationMono-Italic.ttf": make("LiberationMono-Italic.ttf"),
    "LiberationMono-BoldItalic.ttf": make("LiberationMono-BoldItalic.ttf"),
    "thaidict.dict": make("thaidict.dict"),
    "laodict.dict": make("laodict.dict"),
    "khmerdict.dict": make("khmerdict.dict"),
    "burmesedict.dict": make("burmesedict.dict"),
    "NotoSansArmenian-Regular.ttf": make("NotoSansArmenian-Regular.ttf"),
    "NotoSansBengali-Regular.ttf": make("NotoSansBengali-Regular.ttf"),
    "NotoSansDevanagari-Regular.ttf": make("NotoSansDevanagari-Regular.ttf"),
    "NotoSansGeorgian-Regular.ttf": make("NotoSansGeorgian-Regular.ttf"),
    "NotoSansKhmer-Regular.ttf": make("NotoSansKhmer-Regular.ttf"),
    "NotoSansLao-Regular.ttf": make("NotoSansLao-Regular.ttf"),
    "NotoSansTamil-Regular.ttf": make("NotoSansTamil-Regular.ttf"),
    "NotoSansThai-Regular.ttf": make("NotoSansThai-Regular.ttf"),
  };
}
