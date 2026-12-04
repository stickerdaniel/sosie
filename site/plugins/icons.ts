import { readFileSync } from "node:fs";
import { join } from "node:path";
import sharp from "sharp";
import type { Plugin } from "vite";

const INK = "#1f2328";
const PAPER = "#ffffff";
const ICO_SIZES = [16, 32, 48] as const;
const TOUCH = 180;

function logoShapes(svg: string): string {
  const shapes = svg
    .trim()
    .match(/^<svg\b[^>]*\bviewBox="0 0 24 24"[^>]*>([\s\S]*)<\/svg>$/)?.[1]
    ?.replace(/<style>[\s\S]*?<\/style>/, "");
  if (!shapes?.includes("currentColor")) throw new Error("static/favicon.svg: expected a 24 by 24 logo drawn in currentColor");
  return shapes;
}

const tile = (shapes: string, size: number, frame: { box: number; radius: number; inset: number }) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${frame.box} ${frame.box}">` +
  `<rect width="${frame.box}" height="${frame.box}" rx="${frame.radius}" fill="${INK}"/>` +
  `<svg x="${frame.inset}" y="${frame.inset}" width="${frame.box - 2 * frame.inset}" height="${frame.box - 2 * frame.inset}" viewBox="0 0 24 24" fill="none" color="${PAPER}">${shapes}</svg>` +
  `</svg>`;

const png = (svg: string) => sharp(Buffer.from(svg)).png().toBuffer();

function ico(images: Buffer[], sizes: readonly number[]): Buffer {
  const header = Buffer.alloc(6 + 16 * images.length);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  let offset = header.length;
  images.forEach((image, i) => {
    const entry = 6 + 16 * i;
    header.writeUInt8(sizes[i]!, entry);
    header.writeUInt8(sizes[i]!, entry + 1);
    header.writeUInt16LE(1, entry + 4);
    header.writeUInt16LE(32, entry + 6);
    header.writeUInt32LE(image.length, entry + 8);
    header.writeUInt32LE(offset, entry + 12);
    offset += image.length;
  });
  return Buffer.concat([header, ...images]);
}

export async function icons(svg: string): Promise<Record<"favicon.ico" | "apple-touch-icon.png", Buffer>> {
  const shapes = logoShapes(svg);
  const small = await Promise.all(ICO_SIZES.map((size) => png(tile(shapes, size, { box: 32, radius: 7, inset: 4 }))));
  const touch = await sharp(Buffer.from(tile(shapes, TOUCH, { box: TOUCH, radius: 0, inset: 36 })))
    .removeAlpha()
    .png()
    .toBuffer();
  return { "favicon.ico": ico(small, ICO_SIZES), "apple-touch-icon.png": touch };
}

export function siteIcons(site: string): Plugin {
  return {
    name: "sosie-icons",
    applyToEnvironment: (environment) => environment.name === "client",
    async generateBundle() {
      const files = await icons(readFileSync(join(site, "static/favicon.svg"), "utf8"));
      for (const [fileName, source] of Object.entries(files)) this.emitFile({ type: "asset", fileName, source });
    },
  };
}
